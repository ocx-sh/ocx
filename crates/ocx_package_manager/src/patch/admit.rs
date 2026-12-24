// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Rule-set pins and admission (ADR `adr_patch_config_v2.md` § 7.12.3, § 9.6). This module is the only writer of
//! a pin file (structural test, § 15.8).

use std::path::{Path, PathBuf};

use ocx_config::chain::RepositoryKey;
use ocx_oci::client::error::ClientError;
use ocx_oci::client::{DocumentLimits, ReadAddressing};
use ocx_oci::media_type::DocumentKind;
use ocx_oci::{Digest, OciIdentifier, PackageRef, PinnedPackageRef};
use ocx_store::file_structure::FileStructure;
use serde::{Deserialize, Serialize};

use crate::PackageManager;
use crate::patch::rule_set::{MAX_DOCUMENT_BYTES, SUPPORTED_API, read_published};
use crate::tasks::auto_verify::ReferrerSource;
use crate::tasks::config_chain::DocumentError;
use crate::tasks::document_trust::{TrustInputs, decide};
use crate::tasks::patch_discovery::ChainDelegations;

/// The pin-file format this build reads and writes.
const PIN_FORMAT: u32 = 1;

/// The directory under a repository's namespace that holds its pin files. `@` is outside the OCI repository
/// grammar, so no repository can be named like it and a pin file never shares a path with another repository.
const PINS_DIR: &str = "@pins";

/// The directory holding `repository`'s pin files.
fn pin_dir(store: &FileStructure, repository: &PackageRef) -> PathBuf {
    store.patch_rule_set_pins(repository).join(PINS_DIR)
}

/// Whether `path` is a pin file of `repository`: `ocx clean` words a pin failure by the source that owns it.
pub(crate) fn is_pin_of(store: &FileStructure, repository: &PackageRef, path: &Path) -> bool {
    path.parent() == Some(pin_dir(store, repository).as_path())
}

/// The file a pin lives in, inside its repository's pin directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PinKey {
    /// `tag.<tag>.json`: a source written with a tag.
    Tag(String),
    /// `digest.<algorithm>-<hex>.json`: a source written with a digest, a v3 snapshot entry, an import, a freeze.
    Digest(Digest),
}

impl PinKey {
    /// A tag key names a path component, so only the OCI tag grammar may reach one (`:` and `..\\` on Windows).
    fn is_path_safe(&self) -> bool {
        match self {
            Self::Tag(tag) => ocx_oci::tag::is_valid_oci_tag(tag),
            Self::Digest(_) => true,
        }
    }

    /// The file name of this key.
    pub fn file_name(&self) -> String {
        match self {
            Self::Tag(tag) => format!("tag.{tag}.json"),
            Self::Digest(digest) => {
                let (algorithm, hex) = digest.parts();
                format!("digest.{algorithm}-{hex}.json")
            }
        }
    }
}

/// One admitted rule set (§ 7.12.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    /// The reference the source was written as; a tag pin's lookup key.
    pub reference: String,
    /// The manifest digest admitted.
    pub digest: Digest,
    /// The manifest's version annotation, when it carried one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The signer identities that satisfied the covering policies; empty when admitted unverified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verified_by: Vec<String>,
}

/// The on-disk shape: a [`Pin`] plus its `format`.
#[derive(Serialize, Deserialize)]
struct PinFile {
    format: u32,
    #[serde(flatten)]
    pin: Pin,
}

impl Pin {
    /// Serialises the pin file (`format` first, then the pin).
    pub fn to_file_bytes(&self) -> Vec<u8> {
        let file = PinFile {
            format: PIN_FORMAT,
            pin: self.clone(),
        };
        let mut bytes = serde_json::to_vec_pretty(&file).expect("a pin always serialises");
        bytes.push(b'\n');
        bytes
    }

    /// Whether this pin is used by a compose: where signatures are `required` it needs a recorded pass (§ 7.11.5).
    pub fn counts(&self, signatures_required: bool) -> bool {
        !signatures_required || !self.verified_by.is_empty()
    }

    /// Parses a pin file; `Ok(None)` for a `format` this build does not know (reads as no pin, § 7.12.3).
    pub fn from_file_bytes(bytes: &[u8]) -> Result<Option<Self>, serde_json::Error> {
        #[derive(Deserialize)]
        struct Header {
            format: u32,
        }
        if serde_json::from_slice::<Header>(bytes)?.format != PIN_FORMAT {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice::<PinFile>(bytes)?.pin))
    }
}

/// A pin file that cannot be read or written.
// No exit slug of its own (ADR § 9.7 lists none): P-ADMIT folds it into the caller's error, and GC retains everything.
#[derive(Debug, thiserror::Error)]
pub enum PinError {
    /// The file system refused a read or write of a pin.
    #[error("cannot access rule-set pin '{}'", path.display())]
    Io {
        /// The pin file or directory.
        path: std::path::PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A pin of a `format` this build does not know, likely written by a newer ocx.
    #[error("rule-set pin '{}' has a format this ocx does not know", path.display())]
    UnknownFormat {
        /// The pin file.
        path: std::path::PathBuf,
    },
    /// A tag outside the OCI tag grammar cannot name a pin file.
    #[error("'{tag}' is not a valid tag for a rule-set pin")]
    InvalidTag {
        /// The refused tag.
        tag: String,
    },
    /// The file is not a pin.
    #[error("rule-set pin '{}' is malformed", path.display())]
    Malformed {
        /// The pin file.
        path: std::path::PathBuf,
        /// The parse failure.
        #[source]
        source: serde_json::Error,
    },
}

/// Where a rule set to admit is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmitSource {
    /// A reference as written (tag or digest); resolved first.
    Reference(String),
    /// A digest in a repository: a snapshot entry, an import.
    Digest {
        /// The rule set's repository.
        repository: PackageRef,
        /// The manifest digest.
        digest: Digest,
    },
}

impl From<PinError> for crate::Error {
    fn from(error: PinError) -> Self {
        match error {
            PinError::Io { path, source } => ocx_util::error::FileError::new(path, source).into(),
            PinError::InvalidTag { tag } => DocumentError::ArtifactUnexpected {
                reference: tag.clone(),
                detail: "not a valid OCI tag".to_string(),
            }
            .into(),
            PinError::UnknownFormat { path } => crate::patch::PatchError::unsynced(
                "rule-set pin",
                format!("its rule-set pin {} is from a newer ocx", path.display()),
            )
            .into(),
            // The same verdict as an absent pin (78, `patch_source_unsynced`): `ocx patch sync` rewrites the file.
            PinError::Malformed { path, source } => {
                log::debug!("rule-set pin {} does not parse: {source}", path.display());
                crate::patch::PatchError::unsynced(
                    "rule-set pin",
                    format!("its rule-set pin {} is malformed", path.display()),
                )
                .into()
            }
        }
    }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> PinError + '_ {
    move |source| PinError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Test seam: forgets every pin of `repository`, so the pin directory stays this module's alone.
#[cfg(test)]
pub(crate) fn discard_pins(store: &FileStructure, repository: &PackageRef) {
    std::fs::remove_dir_all(pin_dir(store, repository)).unwrap();
}

/// `None`: no file, an unknown `format`, or a file whose `reference` (tag key) or `digest` (digest key) is not
/// the one asked for (§ 7.12.3).
pub fn read_pin(store: &FileStructure, repository: &PackageRef, key: &PinKey) -> Result<Option<Pin>, PinError> {
    if !key.is_path_safe() {
        return Ok(None);
    }
    let path = pin_dir(store, repository).join(key.file_name());
    match std::fs::read(&path) {
        Ok(bytes) => parse_pin(&bytes, &path, repository, key),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io(&path)(error)),
    }
}

/// [`read_pin`] for async callers: the read does not block the runtime.
pub async fn read_pin_async(
    store: &FileStructure,
    repository: &PackageRef,
    key: &PinKey,
) -> Result<Option<Pin>, PinError> {
    if !key.is_path_safe() {
        return Ok(None);
    }
    let path = pin_dir(store, repository).join(key.file_name());
    match tokio::fs::read(&path).await {
        Ok(bytes) => parse_pin(&bytes, &path, repository, key),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io(&path)(error)),
    }
}

fn parse_pin(bytes: &[u8], path: &Path, repository: &PackageRef, key: &PinKey) -> Result<Option<Pin>, PinError> {
    let pin = Pin::from_file_bytes(bytes).map_err(|source| PinError::Malformed {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(pin.filter(|pin| match key {
        PinKey::Digest(digest) => &pin.digest == digest,
        // Two tags differing only in case share a file name on some file systems.
        PinKey::Tag(tag) => PackageRef::parse(&pin.reference).is_ok_and(|written| {
            written.registry() == repository.registry()
                && written.repository() == repository.repository()
                && written.tag() == Some(tag.as_str())
        }),
    }))
}

/// The digests of `repository`'s `digest.*` pin files that cannot be read: empty, malformed or not a file.
/// Sync rewrites these; the digest in the file name is all a rewrite needs.
pub(crate) fn unreadable_digest_pins(store: &FileStructure, repository: &PackageRef) -> Vec<Digest> {
    let Ok(entries) = std::fs::read_dir(pin_dir(store, repository)) else {
        return Vec::new();
    };
    let mut torn: Vec<Digest> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix("digest.")?.strip_suffix(".json")?;
            let digest = Digest::try_from(rest.replacen('-', ":", 1).as_str()).ok()?;
            read_pin(store, repository, &PinKey::Digest(digest.clone()))
                .is_err()
                .then_some(digest)
        })
        .collect();
    torn.sort_by_key(ToString::to_string);
    torn
}

/// Every pin, for GC roots; an unreadable file is an error (the caller retains everything).
pub fn all_pins(store: &FileStructure) -> Result<Vec<(PackageRef, PinKey, Pin)>, PinError> {
    let mut found = Vec::new();
    walk(&store.patch_rule_set_pins_root(), &mut found)?;
    found.sort_by(|a, b| (a.0.to_string(), &a.1).cmp(&(b.0.to_string(), &b.1)));
    Ok(found)
}

fn walk(dir: &Path, found: &mut Vec<(PackageRef, PinKey, Pin)>) -> Result<(), PinError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io(dir)(error)),
    };
    for entry in entries {
        let entry = entry.map_err(io(dir))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let in_pins = dir.file_name().is_some_and(|dir| dir == PINS_DIR);
        if entry.file_type().map_err(io(&path))?.is_dir() {
            // A directory where a pin file belongs is unreadable, not absent: GC must keep everything. Outside
            // a pin directory a `.json` name is a repository segment.
            if in_pins && name.ends_with(".json") {
                return Err(io(&path)(std::io::Error::other("is a directory")));
            }
            walk(&path, found)?;
            continue;
        }
        if !in_pins {
            continue;
        }
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        let key = if let Some(tag) = stem.strip_prefix("tag.") {
            PinKey::Tag(tag.to_string())
        } else if let Some(rest) = stem.strip_prefix("digest.")
            && let Ok(digest) = Digest::try_from(rest.replacen('-', ":", 1).as_str())
        {
            PinKey::Digest(digest)
        } else {
            continue;
        };
        if !key.is_path_safe() {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(io(&path))?;
        let Some(pin) = Pin::from_file_bytes(&bytes).map_err(|source| PinError::Malformed {
            path: path.clone(),
            source,
        })?
        else {
            return Err(PinError::UnknownFormat { path });
        };
        let Ok(repository) = PackageRef::parse(&pin.reference).map(|reference| reference.without_specifiers()) else {
            continue;
        };
        // The same acceptance as a lookup: a pin under the wrong name roots nothing.
        if parse_pin(&bytes, &path, &repository, &key)?.is_some() {
            found.push((repository, key, pin));
        }
    }
    Ok(())
}

/// The write path: temporary file and rename, so the pin is one commit point (§ 7.12.3).
fn write_pin(store: &FileStructure, repository: &PackageRef, key: &PinKey, pin: &Pin) -> Result<(), PinError> {
    if !key.is_path_safe() {
        let PinKey::Tag(tag) = key else {
            unreachable!("a digest key is always path safe")
        };
        return Err(PinError::InvalidTag { tag: tag.clone() });
    }
    let dir = pin_dir(store, repository);
    std::fs::create_dir_all(&dir).map_err(io(&dir))?;
    let path: PathBuf = dir.join(key.file_name());
    // A directory in the pin's place cannot be renamed over; sync owns the file and replaces it. `dir` holds
    // pin files only, so the directory is never another repository's namespace.
    if path.is_dir() {
        // not a package tree: a directory squatting on a pin file name in the pin directory
        std::fs::remove_dir_all(&path).map_err(io(&path))?;
    }
    ocx_util::fs::write_private_file_atomic(&path, &pin.to_file_bytes()).map_err(io(&path))
}

/// `ocx patch freeze` (§ 7.12.5): records an admitted rule set under its `digest.*` key. No fetch, no verification.
pub fn pin_admitted_digest(store: &FileStructure, repository: &PackageRef, pin: &Pin) -> Result<(), PinError> {
    write_pin(store, repository, &PinKey::Digest(pin.digest.clone()), pin)
}

fn client_error(reference: &str, error: ClientError) -> crate::Error {
    match error {
        ClientError::UnexpectedManifestType
        | ClientError::UnexpectedArtifactType { .. }
        | ClientError::UnexpectedLayerMediaType { .. }
        | ClientError::WrongLayerCount { .. }
        | ClientError::InvalidManifest(_) => DocumentError::ArtifactUnexpected {
            reference: reference.to_string(),
            detail: error.to_string(),
        }
        .into(),
        other => other.into(),
    }
}

impl PackageManager {
    /// Rule-set fetches take mirrors and CA roots from the host-local view only (§ 7.9 fetch routing).
    async fn fetch_rule_set(
        &self,
        location: &PackageRef,
        written_digest: Option<&Digest>,
    ) -> crate::Result<ocx_oci::client::FetchedDocument> {
        let client = self.managed_config_client().ok_or(crate::Error::OfflineMode)?;
        let limits = DocumentLimits {
            max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
            max_document_bytes: MAX_DOCUMENT_BYTES as u64,
            max_annotations: DocumentLimits::MAX_ANNOTATIONS,
        };
        let reference = location.to_string();
        // A rule-set blob already in the CAS is read from it: only the manifest (the tag resolution) is requested.
        // The blob is small and capped by `limits`, so the synchronous read stays under the lookup's contract.
        let registry = location.registry().to_owned();
        let blobs = &self.file_structure().blobs;
        let stored = |digest: &Digest| std::fs::read(blobs.data(&registry, digest)).ok();
        let fetched = client
            .fetch_document_stored(
                &OciIdentifier::passthrough(location),
                DocumentKind::Patch,
                ReadAddressing::Mirrored,
                &limits,
                &stored,
            )
            .await
            .map_err(|error| client_error(&reference, error))?
            .ok_or_else(|| DocumentError::NotFound {
                reference: reference.clone(),
            })?;
        if let Some(written) = written_digest
            && written != &fetched.manifest_digest
        {
            return Err(ClientError::DigestMismatch {
                expected: written.to_string(),
                actual: fetched.manifest_digest.to_string(),
            }
            .into());
        }
        Ok(fetched)
    }

    async fn store_blobs(&self, registry: &str, fetched: &ocx_oci::client::FetchedDocument) -> crate::Result<()> {
        let blobs = &self.file_structure().blobs;
        // `write_blob` keeps any non-empty file; a torn blob must be replaced, so the sync remedy repairs it.
        for (digest, bytes) in [
            (&fetched.manifest_digest, &fetched.manifest_bytes),
            (&fetched.document_digest, &fetched.document_bytes),
        ] {
            let intact = std::fs::read(blobs.data(registry, digest))
                .is_ok_and(|stored| digest.algorithm().hash(&stored) == *digest);
            if intact {
                continue;
            }
            blobs.replace_blob(registry, digest, bytes).await?;
        }
        Ok(())
    }

    /// Fetches, verifies and pins one rule set (§ 7.12.3). Takes no lock: the pin write is its commit point.
    ///
    /// # Errors
    ///
    /// Offline without a client; the document errors of the fetch; `rule_set_invalid` (65); a trust refusal
    /// (81 `document_signature_required`, or the verify error). A refused rule set writes no pin.
    pub async fn admit_rule_set(
        &self,
        source: AdmitSource,
        trust: &TrustInputs,
        delegations: &ChainDelegations,
        referrers: ReferrerSource,
    ) -> crate::Result<Pin> {
        let (location, key, written_digest) = match source {
            AdmitSource::Reference(written) => {
                let location =
                    PackageRef::parse_with_default_registry(&written, self.default_registry()).map_err(|error| {
                        DocumentError::ArtifactUnexpected {
                            reference: written.clone(),
                            detail: error.to_string(),
                        }
                    })?;
                match location.digest() {
                    Some(digest) => (location.clone(), PinKey::Digest(digest.clone()), Some(digest)),
                    None => {
                        let tag = location.tag_or_latest().to_string();
                        (location.clone_with_tag(tag.clone()), PinKey::Tag(tag), None)
                    }
                }
            }
            AdmitSource::Digest { repository, digest } => (
                repository.without_specifiers(),
                PinKey::Digest(digest.clone()),
                Some(digest),
            ),
        };
        let repository = location.without_specifiers();
        let fetch_at = match &written_digest {
            Some(digest) => repository.clone_with_digest(digest.clone()),
            None => location.clone(),
        };
        let fetched = self.fetch_rule_set(&fetch_at, written_digest.as_ref()).await?;

        let target = RepositoryKey::new(format!("{}/{}", repository.registry(), repository.repository()));
        let decision = decide(&target, trust, &delegations.for_source(&repository));
        let subject = PinnedPackageRef::pin(&repository, fetched.manifest_digest.clone());
        let verified = self.verify_document(&subject, &decision, referrers).await?;

        read_published(&fetched.document_bytes, SUPPORTED_API)?;

        let reference = match &key {
            PinKey::Tag(_) => location.to_string(),
            PinKey::Digest(digest) => repository.clone_with_digest(digest.clone()).to_string(),
        };
        let pin = Pin {
            reference,
            digest: fetched.manifest_digest.clone(),
            version: fetched.annotations.get(ocx_oci::annotations::VERSION).cloned(),
            verified_by: verified.map(|verified| verified.0).unwrap_or_default(),
        };
        // Blobs first, the pin last: the pin is the commit point.
        self.store_blobs(repository.registry(), &fetched).await?;
        write_pin(self.file_structure(), &repository, &key, &pin)?;
        Ok(pin)
    }

    /// The repair of § 7.12.3: fetch a pinned digest whose blob is missing. No tag resolve, no verification, no
    /// pin write.
    pub async fn restore_pinned(&self, pin: &Pin) -> crate::Result<()> {
        let repository = PackageRef::parse(&pin.reference)
            .map_err(|error| DocumentError::ArtifactUnexpected {
                reference: pin.reference.clone(),
                detail: error.to_string(),
            })?
            .without_specifiers();
        let at = repository.clone_with_digest(pin.digest.clone());
        let fetched = self.fetch_rule_set(&at, Some(&pin.digest)).await?;
        self.store_blobs(repository.registry(), &fetched).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{ "format": 1,
  "reference": "registry.corp/ocx/patches/org:1",
  "digest": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "version": "1.2.0",
  "verified_by": ["patch-ci@corp.example"] }"#;

    fn digest(c: char) -> Digest {
        Digest::Sha256(c.to_string().repeat(64))
    }

    #[test]
    fn pin_file_example_round_trips() {
        let pin = Pin::from_file_bytes(EXAMPLE.as_bytes())
            .unwrap()
            .expect("format 1 is known");
        assert_eq!(pin.reference, "registry.corp/ocx/patches/org:1");
        assert_eq!(pin.digest, digest('a'));
        assert_eq!(pin.version.as_deref(), Some("1.2.0"));
        assert_eq!(pin.verified_by, ["patch-ci@corp.example"]);

        let again = Pin::from_file_bytes(&pin.to_file_bytes()).unwrap().unwrap();
        assert_eq!(again, pin);
        assert!(
            String::from_utf8(pin.to_file_bytes())
                .unwrap()
                .contains("\"format\": 1")
        );
    }

    #[test]
    fn pin_omits_version_and_verified_by_when_absent() {
        let pin = Pin {
            reference: "r/x:1".into(),
            digest: digest('b'),
            version: None,
            verified_by: Vec::new(),
        };
        let text = String::from_utf8(pin.to_file_bytes()).unwrap();
        assert!(
            !text.contains("version") && !text.contains("verified_by"),
            "got: {text}"
        );
        assert_eq!(Pin::from_file_bytes(text.as_bytes()).unwrap().unwrap(), pin);
    }

    #[test]
    fn pin_with_an_unknown_format_reads_as_no_pin() {
        let bytes = EXAMPLE.replace("\"format\": 1", "\"format\": 2");
        assert_eq!(Pin::from_file_bytes(bytes.as_bytes()).unwrap(), None);
    }

    #[test]
    fn malformed_pin_is_the_unsynced_verdict_with_the_sync_remedy() {
        let torn = Pin::from_file_bytes(&EXAMPLE.as_bytes()[..30]).unwrap_err();
        let error = crate::Error::from(PinError::Malformed {
            path: "/pins/tag.1.json".into(),
            source: torn,
        });
        let message = error.to_string();
        assert!(message.contains("/pins/tag.1.json"), "{message}");
        assert!(message.contains("malformed"), "{message}");
        assert!(message.contains("ocx patch sync"), "{message}");
        assert!(!message.contains("EOF"), "{message}");
    }

    #[test]
    fn pin_key_file_names() {
        assert_eq!(PinKey::Tag("1".into()).file_name(), "tag.1.json");
        assert_eq!(
            PinKey::Digest(digest('c')).file_name(),
            format!("digest.sha256-{}.json", "c".repeat(64))
        );
    }

    mod admission {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        use ocx_oci::media_type::{DocumentKind, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
        use ocx_oci::{Algorithm, Client, ImageManifest, Manifest};

        use super::*;

        const REPO: &str = "example.com/patches/org";

        fn manager_over(data: &StubTransportData) -> (tempfile::TempDir, PackageManager) {
            let dir = tempfile::tempdir().unwrap();
            let fs = FileStructure::with_root(dir.path().to_path_buf());
            let local = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&fs),
            });
            let index = ocx_index::Index::from_chained(local, vec![], ocx_index::ChainMode::Offline);
            // Only the managed-config client is set: rule-set reads use the host-local view, never the index's client.
            let client = Client::with_transport(Box::new(StubTransport::new(data.clone())));
            let manager = PackageManager::new(fs, index, None, "example.com").with_managed_config_client(Some(client));
            (dir, manager)
        }

        fn repo() -> PackageRef {
            PackageRef::parse(REPO).unwrap()
        }

        fn key_of(reference: &PackageRef) -> String {
            OciIdentifier::passthrough(reference).canonical_reference().to_string()
        }

        fn seed(data: &StubTransportData, reference: &PackageRef, body: &str) -> Digest {
            let config = ocx_oci::Descriptor {
                media_type: DocumentKind::Patch.document_media_type().to_string(),
                digest: Algorithm::Sha256.hash(body.as_bytes()).to_string(),
                size: body.len() as i64,
                urls: None,
                artifact_type: None,
                annotations: None,
            };
            let manifest = ImageManifest {
                media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
                artifact_type: Some(DocumentKind::Patch.artifact_type().to_string()),
                config,
                layers: vec![],
                annotations: Some([(ocx_oci::annotations::VERSION.to_string(), "1.2.0".to_string())].into()),
                ..Default::default()
            };
            let bytes = serde_json::to_vec(&Manifest::Image(manifest)).unwrap();
            let digest = Algorithm::Sha256.hash(&bytes);
            let mut inner = data.write();
            inner
                .manifests
                .insert(key_of(reference), (bytes.clone(), digest.to_string()));
            inner.manifests.insert(
                key_of(&reference.without_specifiers().clone_with_digest(digest.clone())),
                (bytes, digest.to_string()),
            );
            inner.blobs.insert(
                Algorithm::Sha256.hash(body.as_bytes()).to_string(),
                body.as_bytes().to_vec(),
            );
            digest
        }

        fn trust(required: bool) -> TrustInputs {
            let body = if required {
                "[registries.\"example.com\"]\nsignatures = \"required\"\n"
            } else {
                ""
            };
            TrustInputs::from_local_config(toml::from_str(body).unwrap())
        }

        async fn admit(manager: &PackageManager, required: bool) -> crate::Result<Pin> {
            manager
                .admit_rule_set(
                    AdmitSource::Reference(format!("{REPO}:1")),
                    &trust(required),
                    &ChainDelegations::default(),
                    ReferrerSource::Registry,
                )
                .await
        }

        fn pin_files(store: &FileStructure) -> Vec<PathBuf> {
            let dir = pin_dir(store, &repo());
            std::fs::read_dir(dir)
                .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
                .unwrap_or_default()
        }

        const RULES: &str = "api = 1\n";

        #[tokio::test]
        async fn rule_set_fetches_use_host_local_mirror_view() {
            let data = StubTransportData::new();
            let digest = seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            let pin = admit(&manager, false).await.unwrap();
            assert_eq!(pin.digest, digest);
            assert_eq!(pin.version.as_deref(), Some("1.2.0"));
            assert!(pin.verified_by.is_empty());
            let read = read_pin(manager.file_structure(), &repo(), &PinKey::Tag("1".into()))
                .unwrap()
                .unwrap();
            assert_eq!(read, pin);
        }

        #[tokio::test]
        async fn pin_written_after_blobs_and_by_rename() {
            let data = StubTransportData::new();
            let digest = seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            let blobs = &manager.file_structure().blobs;
            // Crash between the two steps: a blob write that cannot land leaves no pin behind.
            let blocked = blobs.data("example.com", &digest);
            std::fs::create_dir_all(blocked.parent().unwrap().parent().unwrap()).unwrap();
            std::fs::write(blocked.parent().unwrap(), b"in the way").unwrap();
            assert!(admit(&manager, false).await.is_err());
            assert!(pin_files(manager.file_structure()).is_empty());

            std::fs::remove_file(blocked.parent().unwrap()).unwrap();
            admit(&manager, false).await.unwrap();
            assert!(blobs.data("example.com", &digest).exists());
            // By rename: the directory holds the one pin and no temporary sibling.
            assert_eq!(pin_files(manager.file_structure()).len(), 1);
            let source = include_str!("admit.rs");
            assert!(source.contains("write_private_file_atomic(&path"));
        }

        #[tokio::test]
        async fn refused_rule_set_writes_no_pin() {
            let data = StubTransportData::new();
            seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            let error = admit(&manager, true).await.unwrap_err();
            assert!(matches!(error, crate::Error::DocumentTrust(_)), "got {error:?}");
            assert!(pin_files(manager.file_structure()).is_empty());

            let data = StubTransportData::new();
            seed(&data, &repo().clone_with_tag("1"), "\u{0}\u{1} not = [toml");
            let (_dir, manager) = manager_over(&data);
            let error = admit(&manager, false).await.unwrap_err();
            assert!(matches!(error, crate::Error::RuleSet(_)), "got {error:?}");
            assert!(pin_files(manager.file_structure()).is_empty());
        }

        #[tokio::test]
        async fn refused_rule_set_keeps_previous_pin() {
            let data = StubTransportData::new();
            let first = seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            admit(&manager, false).await.unwrap();
            seed(&data, &repo().clone_with_tag("1"), "api = 1\n# moved\n");
            assert!(admit(&manager, true).await.is_err());
            let kept = read_pin(manager.file_structure(), &repo(), &PinKey::Tag("1".into()))
                .unwrap()
                .unwrap();
            assert_eq!(kept.digest, first);
        }

        #[tokio::test]
        async fn sync_verifies_an_unchanged_digest_again() {
            let data = StubTransportData::new();
            seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            admit(&manager, false).await.unwrap();
            // Same digest, pinned already; a policy raised since still judges it.
            assert!(admit(&manager, true).await.is_err());
        }

        #[tokio::test]
        async fn pins_survive_source_leaving_configuration() {
            let data = StubTransportData::new();
            let digest = seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            admit(&manager, false).await.unwrap();
            // Nothing in this module removes a pin; the walk finds it with no configuration at all.
            let pins = all_pins(manager.file_structure()).unwrap();
            assert_eq!(pins.len(), 1);
            assert_eq!(pins[0].0, repo());
            assert_eq!(pins[0].1, PinKey::Tag("1".into()));
            assert_eq!(pins[0].2.digest, digest);
        }

        #[tokio::test]
        async fn pin_admitted_digest_writes_digest_key() {
            let data = StubTransportData::new();
            let (_dir, manager) = manager_over(&data);
            let pin = Pin {
                reference: format!("{REPO}:1"),
                digest: digest('d'),
                version: None,
                verified_by: vec!["ci@corp.example".into()],
            };
            pin_admitted_digest(manager.file_structure(), &repo(), &pin).unwrap();
            let read = read_pin(manager.file_structure(), &repo(), &PinKey::Digest(digest('d'))).unwrap();
            assert_eq!(read, Some(pin));
            assert!(
                pin_files(manager.file_structure())[0]
                    .to_string_lossy()
                    .contains("digest.sha256-")
            );
        }

        #[tokio::test]
        async fn pin_written_for_another_reference_reads_as_no_pin() {
            let data = StubTransportData::new();
            let (_dir, manager) = manager_over(&data);
            let store = manager.file_structure();
            let pin = Pin {
                reference: format!("{REPO}:Other"),
                digest: digest('e'),
                version: None,
                verified_by: Vec::new(),
            };
            let dir = pin_dir(store, &repo());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("tag.1.json"), pin.to_file_bytes()).unwrap();
            assert_eq!(read_pin(store, &repo(), &PinKey::Tag("1".into())).unwrap(), None);
            // A digest pin whose file name names another digest is no pin either.
            std::fs::write(dir.join(PinKey::Digest(digest('f')).file_name()), pin.to_file_bytes()).unwrap();
            assert_eq!(read_pin(store, &repo(), &PinKey::Digest(digest('f'))).unwrap(), None);
            assert!(all_pins(store).unwrap().is_empty());
        }

        fn pin_for(repository: &PackageRef, tag: &str) -> Pin {
            Pin {
                reference: format!("{}/{}:{tag}", repository.registry(), repository.repository()),
                digest: digest('e'),
                version: None,
                verified_by: Vec::new(),
            }
        }

        #[test]
        fn a_pin_file_never_shares_a_path_with_a_nested_repository() {
            let dir = tempfile::tempdir().unwrap();
            let store = FileStructure::with_root(dir.path().to_path_buf());
            let outer = PackageRef::parse("example.com/a").unwrap();
            let nested = PackageRef::parse("example.com/a/tag.1.json").unwrap();
            let other = PackageRef::parse("example.com/a/tag.1.json/c").unwrap();
            write_pin(&store, &other, &PinKey::Tag("2".into()), &pin_for(&other, "2")).unwrap();
            write_pin(&store, &nested, &PinKey::Tag("2".into()), &pin_for(&nested, "2")).unwrap();
            // The outer repository's tag pin has the file name of the nested repository's directory.
            let outer_pin = pin_for(&outer, "1");
            write_pin(&store, &outer, &PinKey::Tag("1".into()), &outer_pin).unwrap();
            assert_eq!(
                read_pin(&store, &other, &PinKey::Tag("2".into())).unwrap(),
                Some(pin_for(&other, "2"))
            );
            assert_eq!(
                read_pin(&store, &outer, &PinKey::Tag("1".into())).unwrap(),
                Some(outer_pin)
            );
            assert_eq!(all_pins(&store).unwrap().len(), 3);
        }

        #[test]
        fn a_tag_outside_the_oci_grammar_names_no_pin_file() {
            let dir = tempfile::tempdir().unwrap();
            let store = FileStructure::with_root(dir.path().to_path_buf());
            for tag in ["..\\..\\x", "a:b", "../x", "-x", ""] {
                let key = PinKey::Tag(tag.to_string());
                let error = write_pin(&store, &repo(), &key, &pin_for(&repo(), tag)).unwrap_err();
                assert!(matches!(error, PinError::InvalidTag { .. }), "{tag}: {error}");
                assert_eq!(read_pin(&store, &repo(), &key).unwrap(), None, "{tag}");
            }
            assert!(all_pins(&store).unwrap().is_empty());
        }

        #[test]
        fn pin_without_verified_by_does_not_count_where_signatures_required() {
            let pin = Pin {
                reference: format!("{REPO}:1"),
                digest: digest('a'),
                version: None,
                verified_by: Vec::new(),
            };
            assert!(pin.counts(false));
            assert!(!pin.counts(true));
            let signed = Pin {
                verified_by: vec!["ci@corp.example".into()],
                ..pin
            };
            assert!(signed.counts(true));
        }

        #[tokio::test]
        async fn chain_raised_required_stops_an_unverified_pin() {
            let data = StubTransportData::new();
            seed(&data, &repo().clone_with_tag("1"), RULES);
            let (_dir, manager) = manager_over(&data);
            let pin = admit(&manager, false).await.unwrap();
            // The chain now raises `required` for the registry: the stored pin stops counting at once.
            let delegations = crate::tasks::document_trust::Delegations {
                required: true,
                ..Default::default()
            };
            assert!(!pin.counts(delegations.required));
        }

        #[tokio::test]
        async fn restore_pinned_fetches_by_digest_without_tag_resolve_or_verification() {
            let data = StubTransportData::new();
            let tag = repo().clone_with_tag("1");
            let digest = seed(&data, &tag, RULES);
            let (_dir, manager) = manager_over(&data);
            let pin = admit(&manager, false).await.unwrap();
            let before = std::fs::read(&pin_files(manager.file_structure())[0]).unwrap();
            let blobs = &manager.file_structure().blobs;
            blobs.remove_blob("example.com", &digest).await.unwrap();
            let tag_reads = data
                .read()
                .manifest_reads
                .iter()
                .filter(|r| **r == key_of(&tag))
                .count();

            manager.restore_pinned(&pin).await.unwrap();

            assert!(blobs.data("example.com", &digest).exists());
            let after = data
                .read()
                .manifest_reads
                .iter()
                .filter(|r| **r == key_of(&tag))
                .count();
            assert_eq!(after, tag_reads, "restore resolved the tag");
            assert_eq!(std::fs::read(&pin_files(manager.file_structure())[0]).unwrap(), before);
        }

        /// Source text with comments and every `#[cfg(test)]` item removed. An item ends at the first later line
        /// that closes it at the attribute's own indent (`}` or `};`), or at a `;` line for a braceless item.
        fn production_text(text: &str) -> String {
            let mut kept = String::new();
            let mut closing: Option<(String, bool)> = None;
            for line in text.lines() {
                let trimmed = line.trim_start();
                let indent = &line[..line.len() - trimmed.len()];
                if let Some((attr_indent, opened)) = closing.as_mut() {
                    *opened |= trimmed.ends_with('{');
                    let closes = indent == attr_indent.as_str() && (trimmed == "}" || trimmed == "};");
                    if closes || (!*opened && trimmed.ends_with(';')) {
                        closing = None;
                    }
                } else if trimmed.starts_with("#[cfg(test)]") {
                    closing = Some((indent.to_owned(), false));
                } else if !trimmed.starts_with("//") {
                    kept.push_str(line);
                    kept.push('\n');
                }
            }
            kept
        }

        /// The pin directory accessors and the path literal that name where pins live.
        const SEAM: [&str; 3] = ["patch_rule_set_pins(", "patch_rule_set_pins_root(", "patch-rule-sets"];

        fn seam_sites(text: &str) -> usize {
            SEAM.iter().map(|needle| text.matches(needle).count()).sum()
        }

        #[test]
        fn admit_module_is_the_only_pin_writer() {
            // Every workspace crate but `ocx_store`, which defines the accessors, so a new crate cannot write pins unseen.
            let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            let mut scanned = 0usize;
            let mut offenders = Vec::new();
            let mut admit_sites = 0usize;
            let mut stack: Vec<_> = std::fs::read_dir(&crates)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.is_dir() && !path.ends_with("ocx_store"))
                .map(|path| path.join("src"))
                .filter(|path| path.is_dir())
                .collect();
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(dir).unwrap() {
                    let path = entry.unwrap().path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.extension().is_some_and(|ext| ext == "rs") {
                        scanned += 1;
                        let sites = seam_sites(&production_text(&std::fs::read_to_string(&path).unwrap()));
                        if path.ends_with("ocx_package_manager/src/patch/admit.rs") {
                            admit_sites = sites;
                        } else if sites > 0 {
                            offenders.push(path);
                        }
                    }
                }
            }
            assert!(scanned > 300, "the walk read only {scanned} files");
            assert!(
                admit_sites >= 1,
                "admit.rs shows no pin directory access outside its tests; the needles stopped matching"
            );
            assert!(
                offenders.is_empty(),
                "pin directory touched outside admit.rs: {offenders:?}"
            );
        }

        #[test]
        fn the_pin_writer_guard_sees_a_stray_write_and_ignores_comments_and_tests() {
            let stray = "fn f(s: &FileStructure) { std::fs::write(s.patch_rule_set_pins_root().join(\"x\"), b\"\"); }";
            assert_eq!(seam_sites(&production_text(stray)), 1);
            let quiet = "// patch_rule_set_pins(\n#[cfg(test)]\nmod tests {\n    fn g() { patch_rule_set_pins_root(); }\n}\nfn h() {}\n";
            assert_eq!(seam_sites(&production_text(quiet)), 0);
        }
    }
}
