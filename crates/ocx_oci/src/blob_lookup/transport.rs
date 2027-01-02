// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The registry-shaped face of the lookup: verification reads blobs, manifests, referrer listings and cosign tags
//! from directories as if from one registry, and never reaches a network.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::AsyncRead;

use crate::client::error::ClientError;
use crate::client::{CappedManifest, DeleteOutcome, ManifestPresence, NotFoundCode, OciTransport, ProgressFn};
use crate::{Descriptor, Digest, Manifest, native};

use super::referrers::{ManifestFacts, Referrer, ReferrerList};
use super::{BlobLookup, LookupError, MAX_REFERRERS_PER_SUBJECT};

/// Ceiling on a manifest read through the lookup.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Ceiling on a blob read whole through the lookup.
const MAX_BLOB_BYTES: u64 = 64 * 1024 * 1024;
/// How many layers of a listed manifest are looked for; a planted manifest could name any number.
const MAX_LAYERS_LOOKED_FOR: usize = 64;
/// Ceiling on the manifests read for the entries of one list; a planted list could name thousands of large ones.
const MAX_LISTED_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

type Result<T> = std::result::Result<T, ClientError>;

/// Whose stored referrers and cosign tags a [`LookupTransport`] answers with.
///
/// A signature check makes each place its own round, so bad signatures of one never use up the limit of another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// The home and every blob directory.
    HomeAndDirs,
    /// What a check accepted into the home.
    HomeAccepted,
    /// The rest of the home.
    HomeOthers,
    /// One blob directory.
    Dir(PathBuf),
    /// The blob cache. Only for a check, which verifies whatever it lists.
    Cache,
}

/// An [`OciTransport`] over the home blob root and a [`BlobLookup`], for one logical registry.
///
/// The `image.registry()` of the reference a caller passes is the physical host after a mirror rewrite and is
/// ignored: reads are keyed on the logical registry given here and on the digest.
///
/// Digest reads try the home, then the lookup, verified, whatever the [`Listing`] is. Tag reads are not found, except
/// through [`OciTransport::stored_tag`]; pushes are refused.
#[derive(Clone)]
pub struct LookupTransport {
    home_blobs: PathBuf,
    /// The lookup with the home read ahead of every directory: the order digest reads walk.
    ordered: BlobLookup,
    lookup: Arc<BlobLookup>,
    registry: String,
    accept_artifact_types: Vec<String>,
    listing: Listing,
}

impl LookupTransport {
    pub fn new(
        home_blobs: PathBuf,
        lookup: Arc<BlobLookup>,
        registry: &str,
        accept_artifact_types: Vec<String>,
        listing: Listing,
    ) -> Self {
        Self {
            ordered: lookup.with_leading_dir(home_blobs.clone()),
            home_blobs,
            lookup,
            registry: registry.to_string(),
            accept_artifact_types,
            listing,
        }
    }

    async fn read_verified(&self, digest: &Digest, cap: u64) -> Result<Option<Vec<u8>>> {
        self.ordered
            .read_metadata(&self.registry, digest, cap)
            .await
            .map_err(lookup_error)
    }

    /// The entries of the lists this transport answers with, one vector for each place.
    async fn stored(&self, subject: &Digest) -> Result<Vec<Vec<Referrer>>> {
        let home = || (self.home_blobs.clone(), false);
        let places: Vec<(PathBuf, bool)> = match &self.listing {
            Listing::HomeAndDirs => std::iter::once(home())
                .chain(self.lookup.dirs().iter().map(|dir| (dir.clone(), false)))
                .collect(),
            Listing::HomeAccepted | Listing::HomeOthers => vec![home()],
            Listing::Dir(dir) => vec![(dir.clone(), false)],
            Listing::Cache => self
                .lookup
                .cache()
                .map(|cache| (cache.root().to_path_buf(), !cache.is_read_only()))
                .into_iter()
                .collect(),
        };
        let (registry, subject, listing) = (self.registry.clone(), subject.clone(), self.listing.clone());
        tokio::task::spawn_blocking(move || {
            places
                .into_iter()
                .map(|(root, record_use)| {
                    let mut entries = ReferrerList::read_or_warn(&root, &registry, &subject, record_use).entries;
                    match listing {
                        Listing::HomeAccepted => entries.retain(|entry| entry.accepted),
                        Listing::HomeOthers => entries.retain(|entry| !entry.accepted),
                        _ => {}
                    }
                    entries
                })
                .collect()
        })
        .await
        .map_err(ClientError::internal)
    }

    /// The manifest of a listed entry, when it is stored with its layers and hashes to its digest; what was read for
    /// it goes off `left`.
    ///
    /// A list names what one place knew once; an entry without its manifest or its data counts as absent, so the
    /// next place is asked.
    async fn stored_manifest(&self, listed: &Digest, left: &mut u64) -> Option<(Vec<u8>, ManifestFacts)> {
        let bytes = match self.read_verified(listed, MAX_MANIFEST_BYTES).await {
            Ok(bytes) => bytes?,
            Err(error) => {
                *left = left.saturating_sub(MAX_MANIFEST_BYTES);
                log::warn!("skipping the stored referrer {listed}: {error}");
                return None;
            }
        };
        *left = left.saturating_sub(bytes.len() as u64);
        let facts = ManifestFacts::parse(&bytes)?;
        let layers: HashSet<Digest> = facts.layers().take(MAX_LAYERS_LOOKED_FOR).collect();
        for layer in layers {
            if !matches!(self.ordered.open_stream(&self.registry, &layer).await, Ok(Some(_))) {
                log::debug!("skipping the stored referrer {listed}: its layer {layer} is not stored");
                return None;
            }
        }
        Some((bytes, facts))
    }

    /// The descriptor of a listed entry, only when its manifest names `subject` and carries an accepted
    /// `artifactType`. A list is a hint and proves nothing.
    async fn accept_candidate(
        &self,
        listed: &Digest,
        subject: &Digest,
        wanted: Option<&str>,
        left: &mut u64,
    ) -> Option<Descriptor> {
        let (bytes, facts) = self.stored_manifest(listed, left).await?;
        let artifact_type = facts.artifact_type()?;
        if !facts.names_subject(subject)
            || !self.accept_artifact_types.contains(&artifact_type)
            || wanted.is_some_and(|wanted| wanted != artifact_type)
        {
            return None;
        }
        Some(Descriptor {
            media_type: facts.media_type(),
            digest: listed.to_string(),
            size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
            urls: None,
            annotations: facts.annotations,
            artifact_type: Some(artifact_type),
        })
    }
}

/// True, with a warning, when the manifests read for one list of `subject` reached their ceiling.
fn is_used_up(left: u64, subject: &Digest) -> bool {
    if left == 0 {
        log::warn!("the stored referrers of {subject} exceed {MAX_LISTED_MANIFEST_BYTES} bytes; the rest are ignored");
    }
    left == 0
}

fn lookup_error(error: LookupError) -> ClientError {
    match error {
        LookupError::DigestMismatch { expected, actual, .. } => ClientError::DigestMismatch { expected, actual },
        other => ClientError::internal(other),
    }
}

fn read_only() -> ClientError {
    ClientError::Registry(Box::new(std::io::Error::other("a blob lookup transport is read-only")))
}

fn digest_of(image: &native::Reference) -> Option<Digest> {
    image.digest().and_then(|digest| Digest::try_from(digest).ok())
}

impl crate::sealed::Sealed for LookupTransport {}

#[async_trait]
impl OciTransport for LookupTransport {
    async fn ensure_auth(&self, _image: &native::Reference, _operation: crate::RegistryOperation) -> Result<()> {
        Ok(())
    }

    async fn list_tags(
        &self,
        _image: &native::Reference,
        _chunk_size: usize,
        _last: Option<String>,
    ) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn catalog(
        &self,
        _image: &native::Reference,
        _chunk_size: usize,
        _last: Option<String>,
    ) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn fetch_manifest_digest(&self, image: &native::Reference) -> Result<String> {
        if let Some(digest) = digest_of(image)
            && self.read_verified(&digest, MAX_MANIFEST_BYTES).await?.is_some()
        {
            return Ok(digest.to_string());
        }
        Err(ClientError::ManifestNotFound(image.to_string()))
    }

    async fn pull_manifest_raw(
        &self,
        image: &native::Reference,
        _accepted_media_types: &[&str],
    ) -> Result<(Vec<u8>, String)> {
        if let Some(digest) = digest_of(image)
            && let Some(bytes) = self.read_verified(&digest, MAX_MANIFEST_BYTES).await?
        {
            return Ok((bytes, digest.to_string()));
        }
        Err(ClientError::ManifestNotFound(image.to_string()))
    }

    async fn pull_manifest_raw_capped(
        &self,
        image: &native::Reference,
        accepted_media_types: &[&str],
        max_bytes: usize,
    ) -> Result<CappedManifest> {
        let (bytes, digest) = self.pull_manifest_raw(image, accepted_media_types).await?;
        Ok(CappedManifest::from_buffered(bytes, digest, max_bytes))
    }

    async fn pull_blob(&self, image: &native::Reference, digest: &Digest) -> Result<Vec<u8>> {
        self.read_verified(digest, MAX_BLOB_BYTES)
            .await?
            .ok_or_else(|| ClientError::blob_not_found(image, digest))
    }

    async fn pull_blob_to_file(&self, image: &native::Reference, digest: &Digest, path: &Path) -> Result<()> {
        let bytes = self.pull_blob(image, digest).await?;
        tokio::fs::write(path, bytes).await.map_err(|source| ClientError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    async fn head_blob(&self, image: &native::Reference, digest: &Digest) -> Result<u64> {
        self.ordered
            .open_stream(&self.registry, digest)
            .await
            .map_err(lookup_error)?
            .map(|stream| stream.size)
            .ok_or_else(|| ClientError::blob_not_found(image, digest))
    }

    /// Reads the verified blob whole and serves it from memory: what verification streams is a bundle or a
    /// manifest, bounded by `MAX_BLOB_BYTES`.
    async fn pull_blob_streaming(
        &self,
        image: &native::Reference,
        digest: &Digest,
    ) -> Result<Box<dyn AsyncRead + Send + Unpin + 'static>> {
        let bytes = self.pull_blob(image, digest).await?;
        Ok(Box::new(std::io::Cursor::new(bytes)))
    }

    async fn push_manifest(&self, _image: &native::Reference, _manifest: &Manifest) -> Result<String> {
        Err(read_only())
    }

    async fn push_manifest_raw(&self, _image: &native::Reference, _data: Vec<u8>, _media_type: &str) -> Result<String> {
        Err(read_only())
    }

    async fn push_blob(
        &self,
        _image: &native::Reference,
        _data: Vec<u8>,
        _digest: &Digest,
        _on_progress: ProgressFn,
    ) -> Result<String> {
        Err(read_only())
    }

    async fn push_blob_from_path(
        &self,
        _image: &native::Reference,
        _path: &Path,
        _digest: &Digest,
        _on_progress: ProgressFn,
    ) -> Result<String> {
        Err(read_only())
    }

    async fn delete_manifest(&self, _image: &native::Reference) -> Result<DeleteOutcome> {
        Err(read_only())
    }

    async fn probe_manifest(&self, image: &native::Reference) -> Result<ManifestPresence> {
        match self.fetch_manifest_digest(image).await {
            Ok(_) => match digest_of(image) {
                Some(digest) => Ok(ManifestPresence::Present(digest)),
                None => Ok(ManifestPresence::Absent(NotFoundCode::ManifestUnknown)),
            },
            Err(ClientError::ManifestNotFound(_)) => Ok(ManifestPresence::Absent(NotFoundCode::ManifestUnknown)),
            Err(error) => Err(error),
        }
    }

    async fn push_referrer_manifest(
        &self,
        _image: &native::Reference,
        _subject_digest: &Digest,
        _manifest_bytes: &[u8],
        _media_type: &str,
    ) -> Result<Descriptor> {
        Err(read_only())
    }

    /// The stored referrers of `subject`: each is kept only when its verified manifest names `subject` and carries an
    /// accepted `artifactType`, and counted against `MAX_REFERRERS_PER_SUBJECT` per place only then. A list that
    /// cannot be read is a warning and lists nothing.
    async fn list_referrers(
        &self,
        _image: &native::Reference,
        subject_digest: &Digest,
        artifact_type: Option<&str>,
    ) -> Result<Vec<Descriptor>> {
        let mut listed: Vec<Descriptor> = Vec::new();
        let mut seen: HashSet<Digest> = HashSet::new();
        for entries in self.stored(subject_digest).await? {
            let mut accepted = 0usize;
            let mut left = MAX_LISTED_MANIFEST_BYTES;
            for entry in entries {
                if seen.contains(&entry.digest) {
                    continue;
                }
                if is_used_up(left, subject_digest) {
                    break;
                }
                if accepted == MAX_REFERRERS_PER_SUBJECT {
                    log::warn!(
                        "more than {MAX_REFERRERS_PER_SUBJECT} accepted referrers of {subject_digest} in one place; the rest are ignored"
                    );
                    break;
                }
                if let Some(descriptor) = self
                    .accept_candidate(&entry.digest, subject_digest, artifact_type, &mut left)
                    .await
                {
                    seen.insert(entry.digest);
                    listed.push(descriptor);
                    accepted += 1;
                }
            }
        }
        Ok(listed)
    }

    async fn stored_tag(&self, subject: &Digest, tag: &str, limit: usize) -> Result<Option<Vec<Digest>>> {
        let tagged: std::collections::BTreeSet<Digest> = self
            .stored(subject)
            .await?
            .into_iter()
            .flatten()
            .filter(|entry| entry.tags.contains(tag))
            .map(|entry| entry.digest)
            .collect();
        let mut found = Vec::new();
        let mut left = MAX_LISTED_MANIFEST_BYTES;
        for digest in tagged {
            if found.len() == limit || is_used_up(left, subject) {
                break;
            }
            if self.stored_manifest(&digest, &mut left).await.is_some() {
                found.push(digest);
            }
        }
        Ok(Some(found))
    }

    fn box_clone(&self) -> Box<dyn OciTransport> {
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_lookup::referrers::{MergeRules, Referrer};
    use crate::blob_lookup::test_support::{put_blob, put_blob_as, sha256};
    use crate::blob_lookup::{BlobCacheDir, MAX_REFERRERS_PER_SUBJECT, blob_dir_path};

    const REG: &str = "registry.test";
    const SIGNATURE: &str = "application/vnd.dev.sigstore.bundle.v0.3+json";
    const SBOM: &str = "application/vnd.cyclonedx+json";

    struct Rig {
        home: tempfile::TempDir,
        dir: tempfile::TempDir,
        cache: tempfile::TempDir,
        subject: Digest,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                home: tempfile::tempdir().unwrap(),
                dir: tempfile::tempdir().unwrap(),
                cache: tempfile::tempdir().unwrap(),
                subject: sha256(b"subject"),
            }
        }

        fn lookup(&self) -> Arc<BlobLookup> {
            Arc::new(BlobLookup::new(
                vec![self.dir.path().to_path_buf()],
                Some(BlobCacheDir::at(self.cache.path().to_path_buf())),
            ))
        }

        fn list(&self, listing: Listing) -> LookupTransport {
            self.list_for(REG, listing)
        }

        fn list_for(&self, registry: &str, listing: Listing) -> LookupTransport {
            LookupTransport::new(
                self.home.path().to_path_buf(),
                self.lookup(),
                registry,
                vec![SIGNATURE.to_string()],
                listing,
            )
        }

        fn dirs_and_home(&self) -> LookupTransport {
            self.list(Listing::HomeAndDirs)
        }

        /// Adds `entry` to the list of the rig's subject under `root`.
        fn name(&self, root: &Path, entry: Referrer) {
            let rules = MergeRules {
                locks: None,
                keep_accepted: true,
                replace_when_full: true,
            };
            ReferrerList::merge(root, REG, &self.subject, &[entry], rules).unwrap();
        }

        /// Stores a referrer manifest of `artifact_type` naming `subject` under `root` and lists it.
        fn referrer(&self, root: &Path, subject: &Digest, artifact_type: &str, nonce: u32) -> Digest {
            let bytes = referrer_manifest(subject, artifact_type, nonce);
            let digest = put_blob(root, REG, &bytes);
            self.name(root, Referrer::of_manifest(&digest, &bytes));
            digest
        }

        /// Like [`Self::referrer`] for many at once, with one write of the list.
        fn referrers(&self, root: &Path, artifact_type: &str, nonces: std::ops::Range<u32>) {
            let entries: Vec<_> = nonces
                .map(|nonce| {
                    let bytes = referrer_manifest(&self.subject, artifact_type, nonce);
                    Referrer::of_manifest(&put_blob(root, REG, &bytes), &bytes)
                })
                .collect();
            let rules = MergeRules {
                locks: None,
                keep_accepted: true,
                replace_when_full: true,
            };
            ReferrerList::merge(root, REG, &self.subject, &entries, rules).unwrap();
        }
    }

    fn referrer_manifest(subject: &Digest, artifact_type: &str, nonce: u32) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "artifactType": artifact_type,
            "config": {"mediaType": "application/vnd.oci.empty.v1+json", "digest": sha256(b"{}").to_string(), "size": 2},
            "layers": [],
            "subject": {"mediaType": "application/vnd.oci.image.index.v1+json", "digest": subject.to_string(), "size": 7},
            "annotations": {"nonce": nonce.to_string()},
        }))
        .unwrap()
    }

    fn reference() -> native::Reference {
        format!("mirror.invalid/team/tool@{}", sha256(b"subject"))
            .parse()
            .expect("a well-formed reference")
    }

    fn digests(listed: &[Descriptor]) -> Vec<String> {
        listed.iter().map(|d| d.digest.clone()).collect()
    }

    async fn listed(transport: LookupTransport, subject: &Digest) -> Vec<String> {
        let mut found = digests(&transport.list_referrers(&reference(), subject, None).await.unwrap());
        found.sort();
        found
    }

    fn sorted(digests: &[&Digest]) -> Vec<String> {
        let mut digests: Vec<_> = digests.iter().map(ToString::to_string).collect();
        digests.sort();
        digests
    }

    #[tokio::test]
    async fn each_listing_shows_only_its_place() {
        let rig = Rig::new();
        let bytes = referrer_manifest(&rig.subject, SIGNATURE, 1);
        let accepted = put_blob(rig.home.path(), REG, &bytes);
        rig.name(rig.home.path(), Referrer::of_manifest(&accepted, &bytes).accepted(true));
        let other = rig.referrer(rig.home.path(), &rig.subject, SIGNATURE, 2);
        let dir = rig.referrer(rig.dir.path(), &rig.subject, SIGNATURE, 3);
        let cached = rig.referrer(rig.cache.path(), &rig.subject, SIGNATURE, 4);

        for (listing, expected) in [
            (Listing::HomeAccepted, sorted(&[&accepted])),
            (Listing::HomeOthers, sorted(&[&other])),
            (Listing::Dir(rig.dir.path().to_path_buf()), sorted(&[&dir])),
            (Listing::Cache, sorted(&[&cached])),
            (Listing::HomeAndDirs, sorted(&[&accepted, &other, &dir])),
        ] {
            let found = listed(rig.list(listing.clone()), &rig.subject).await;
            assert_eq!(found, expected, "{listing:?}");
        }
    }

    #[tokio::test]
    async fn an_entry_that_does_not_hold_up_is_skipped() {
        let rig = Rig::new();
        let root = rig.dir.path();
        let good = rig.referrer(root, &rig.subject, SIGNATURE, 1);
        // Names another subject, and a type that is not requested.
        rig.referrer(root, &sha256(b"another subject"), SIGNATURE, 2);
        rig.referrer(root, &rig.subject, SBOM, 3);
        // No manifest at all.
        let bytes = referrer_manifest(&rig.subject, SIGNATURE, 4);
        rig.name(root, Referrer::of_manifest(&sha256(&bytes), &bytes));
        // A manifest that does not hash to its digest.
        let claimed = sha256(b"claimed");
        put_blob_as(root, REG, &claimed, &referrer_manifest(&rig.subject, SIGNATURE, 5));
        rig.name(root, Referrer::of_manifest(&claimed, &bytes));
        // A layer that is not stored.
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&referrer_manifest(&rig.subject, SIGNATURE, 6)).unwrap();
        manifest["layers"] = serde_json::json!([{"mediaType": SIGNATURE, "digest": sha256(b"gone"), "size": 4}]);
        let bytes = serde_json::to_vec(&manifest).unwrap();
        rig.name(root, Referrer::of_manifest(&put_blob(root, REG, &bytes), &bytes));

        assert_eq!(listed(rig.dirs_and_home(), &rig.subject).await, sorted(&[&good]));
    }

    #[tokio::test]
    async fn a_manifest_known_only_by_a_tag_is_no_referrer() {
        let rig = Rig::new();
        let bytes =
            br#"{"schemaVersion":2,"artifactType":"application/vnd.dev.sigstore.bundle.v0.3+json","layers":[]}"#;
        let tagged = put_blob(rig.dir.path(), REG, bytes);
        let tag = crate::tag::sidecar_tag(&rig.subject, ".sig");
        rig.name(
            rig.dir.path(),
            Referrer::of_manifest(&tagged, bytes).with_tags([tag.clone()]),
        );

        assert!(listed(rig.dirs_and_home(), &rig.subject).await.is_empty());
        let stored = rig.dirs_and_home().stored_tag(&rig.subject, &tag, 8).await.unwrap();
        assert_eq!(stored, Some(vec![tagged]));
    }

    #[tokio::test]
    async fn a_stored_tag_names_every_manifest_in_digest_order() {
        let rig = Rig::new();
        let tag = crate::tag::sidecar_tag(&rig.subject, ".sig");
        let mut expected = Vec::new();
        for (root, nonce) in [(rig.home.path(), 1), (rig.dir.path(), 2), (rig.dir.path(), 3)] {
            let bytes = referrer_manifest(&rig.subject, SIGNATURE, nonce);
            let digest = put_blob(root, REG, &bytes);
            rig.name(root, Referrer::of_manifest(&digest, &bytes).with_tags([tag.clone()]));
            expected.push(digest);
        }
        expected.sort();
        let transport = rig.dirs_and_home();

        let stored = transport.stored_tag(&rig.subject, &tag, 8).await.unwrap();
        assert_eq!(stored, Some(expected.clone()));
        let limited = transport.stored_tag(&rig.subject, &tag, 2).await.unwrap();
        assert_eq!(limited, Some(expected[..2].to_vec()));
        let other = crate::tag::sidecar_tag(&rig.subject, ".att");
        let none = transport.stored_tag(&rig.subject, &other, 8).await.unwrap();
        assert!(none.is_none_or(|found| found.is_empty()));
    }

    #[tokio::test]
    async fn the_limit_counts_after_the_pick_of_accepted_or_other_entries() {
        let rig = Rig::new();
        rig.referrers(rig.home.path(), SIGNATURE, 0..MAX_REFERRERS_PER_SUBJECT as u32 + 40);
        let bytes = referrer_manifest(&rig.subject, SIGNATURE, 9999);
        let accepted = put_blob(rig.home.path(), REG, &bytes);
        rig.name(rig.home.path(), Referrer::of_manifest(&accepted, &bytes).accepted(true));

        assert_eq!(
            listed(rig.list(Listing::HomeAccepted), &rig.subject).await,
            sorted(&[&accepted])
        );
        let others = listed(rig.list(Listing::HomeOthers), &rig.subject).await;
        assert_eq!(others.len(), MAX_REFERRERS_PER_SUBJECT);
    }

    #[tokio::test]
    async fn the_limit_is_for_each_place() {
        let rig = Rig::new();
        rig.referrers(rig.home.path(), SIGNATURE, 0..MAX_REFERRERS_PER_SUBJECT as u32 + 40);
        rig.referrer(rig.dir.path(), &rig.subject, SIGNATURE, 9999);

        let found = listed(rig.dirs_and_home(), &rig.subject).await;

        assert_eq!(found.len(), MAX_REFERRERS_PER_SUBJECT + 1);
    }

    #[tokio::test]
    async fn entries_of_another_type_do_not_consume_the_limit() {
        let rig = Rig::new();
        rig.referrers(rig.dir.path(), SBOM, 0..MAX_REFERRERS_PER_SUBJECT as u32 + 40);
        let signature = rig.referrer(rig.dir.path(), &rig.subject, SIGNATURE, 9999);

        assert_eq!(listed(rig.dirs_and_home(), &rig.subject).await, sorted(&[&signature]));
    }

    /// A damaged manifest counts as the longest one: what it cost to read is not known.
    #[tokio::test]
    async fn the_bytes_read_for_one_list_are_limited() {
        let limit = MAX_LISTED_MANIFEST_BYTES / MAX_MANIFEST_BYTES;
        for (damaged, expected) in [(limit - 1, 1), (limit, 0)] {
            let rig = Rig::new();
            let tag = crate::tag::sidecar_tag(&rig.subject, ".sig");
            let manifest = |nonce| referrer_manifest(&rig.subject, SIGNATURE, nonce);
            // The last in digest order, so that every damaged one is read before it.
            let good = (0..64).map(manifest).max_by_key(|bytes| sha256(bytes)).unwrap();
            let digest = put_blob(rig.dir.path(), REG, &good);
            let named = |digest: &Digest| Referrer::of_manifest(digest, &good).with_tags([tag.clone()]);
            let mut entries = vec![named(&digest)];
            for index in 0..damaged {
                let other = Digest::Sha256(format!("{index:064x}"));
                put_blob_as(rig.dir.path(), REG, &other, b"other bytes");
                entries.push(named(&other));
            }
            let list = ReferrerList {
                entries,
                complete: false,
            };
            list.write(rig.dir.path(), REG, &rig.subject).unwrap();

            let found = listed(rig.dirs_and_home(), &rig.subject).await;
            let tagged = rig.dirs_and_home().stored_tag(&rig.subject, &tag, 8).await.unwrap();

            assert_eq!(found.len(), expected, "{damaged} damaged");
            assert_eq!(tagged.unwrap().len(), expected, "{damaged} damaged");
        }
    }

    #[tokio::test]
    async fn a_list_that_is_no_file_does_not_end_the_listing() {
        let rig = Rig::new();
        let broken = blob_dir_path(rig.home.path(), REG, &rig.subject);
        std::fs::create_dir_all(broken.join("referrers.json")).unwrap();
        let good = rig.referrer(rig.dir.path(), &rig.subject, SIGNATURE, 1);

        assert_eq!(listed(rig.dirs_and_home(), &rig.subject).await, sorted(&[&good]));
    }

    #[tokio::test]
    async fn lists_are_keyed_by_the_logical_registry() {
        let rig = Rig::new();
        let signature = rig.referrer(rig.dir.path(), &rig.subject, SIGNATURE, 0);

        let found = listed(rig.dirs_and_home(), &rig.subject).await;
        let elsewhere = listed(rig.list_for("other.test", Listing::HomeAndDirs), &rig.subject).await;

        assert_eq!(found, sorted(&[&signature]), "the physical host is ignored");
        assert!(elsewhere.is_empty(), "another logical registry has its own subtree");
    }

    #[tokio::test]
    async fn tag_read_not_found() {
        let rig = Rig::new();
        let tagged = "mirror.invalid/team/tool:1".parse().expect("a well-formed reference");

        let error = rig
            .dirs_and_home()
            .pull_manifest_raw(&tagged, &[])
            .await
            .expect_err("a tag is never answered from a directory");

        assert!(matches!(error, ClientError::ManifestNotFound(_)), "{error:?}");
        assert!(rig.dirs_and_home().fetch_manifest_digest(&tagged).await.is_err());
    }

    #[tokio::test]
    async fn push_refused() {
        let rig = Rig::new();
        let transport = rig.dirs_and_home();

        assert!(
            transport
                .push_manifest_raw(&reference(), b"{}".to_vec(), "application/json")
                .await
                .is_err()
        );
        assert!(transport.delete_manifest(&reference()).await.is_err());
    }
}
