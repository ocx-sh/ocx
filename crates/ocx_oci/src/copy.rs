// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Registry-to-registry transfer of an already-published package (`adr_package_copy.md`).
//!
//! A leaf platform manifest and its blobs and referrers are copied verbatim, never rebuilt: a re-serialised
//! manifest orphans every signature and `ocx.lock` pin on its digest.

use std::collections::BTreeSet;
use std::path::Path;

use futures::StreamExt as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::blob_lookup::referrers::ReferrerList;
use super::blob_lookup::{BlobLookup, LookupOrigin, MAX_REFERRERS_PER_SUBJECT};
use super::client::error::{ClientError, TraversalLimit, client_error_from_lookup, descriptor_size};
use super::client::hashing_reader::HashingAsyncReader;
use super::client::{MAX_INDEX_DOCUMENT_BYTES, ReadAddressing, no_progress};
use super::{Client, Digest, OciIdentifier};

/// Concurrent blob transfers per leaf; each holds a spooled file, not the blob's bytes.
pub const MAX_CONCURRENT_BLOB_TRANSFERS: usize = 4;

/// How far a referrer chain is followed; a signature over an SBOM is depth 2.
const MAX_REFERRER_DEPTH: usize = 8;

/// Distinct blobs one manifest may name, or a hostile source buys a target HEAD per descriptor.
const MAX_BLOBS_PER_MANIFEST: usize = 512;

/// Largest declared blob size a copy accepts, refusing an upward lie before any byte is fetched.
pub(crate) const MAX_COPIED_BLOB_BYTES: u64 = 8 << 30;

/// One blob to move, with its declared size already clamped by [`blob_set`].
#[derive(Debug, Clone)]
struct BlobRef {
    digest: Digest,
    size: u64,
}

/// What happened to one blob.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BlobTransfers {
    /// Already present at the target — nothing transferred.
    pub present: usize,
    /// Mounted from another repository in the same registry.
    pub mounted: usize,
    /// Downloaded from the source and uploaded to the target.
    pub uploaded: usize,
}

impl BlobTransfers {
    fn record(&mut self, outcome: BlobOutcome) {
        match outcome {
            BlobOutcome::Present => self.present += 1,
            BlobOutcome::Mounted => self.mounted += 1,
            BlobOutcome::Uploaded => self.uploaded += 1,
        }
    }
}

impl std::ops::AddAssign for BlobTransfers {
    fn add_assign(&mut self, other: Self) {
        self.present += other.present;
        self.mounted += other.mounted;
        self.uploaded += other.uploaded;
    }
}

#[derive(Debug, Clone, Copy)]
enum BlobOutcome {
    Present,
    Mounted,
    Uploaded,
}

/// The result of copying one leaf.
#[derive(Debug)]
pub struct LeafCopy {
    /// The leaf's digest, unchanged by construction.
    pub digest: Digest,
    /// The leaf manifest's size in bytes, for the index entry's descriptor.
    pub size: i64,
    pub blobs: BlobTransfers,
    /// Referrer manifests copied, across the whole chain.
    pub referrers: usize,
    /// What became of the leaf's cosign tags.
    pub cosign_tags: CosignTagCopy,
}

/// What became of the three cosign `<algorithm>-<hex>.{sig,att,sbom}` tags.
///
/// `conflicts` is data, not an error, or re-promoting onto a target holding more signatures fails the whole
/// copy; the caller turns a non-empty list into a non-zero exit.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CosignTagCopy {
    /// Cosign tag manifests written to the target, or already there under the same digest.
    pub copied: usize,
    /// Tags left untouched because the target holds a different manifest under them.
    pub conflicts: Vec<String>,
}

/// Copies one leaf platform manifest, its blobs and its referrers, addressed by digest on both ends.
///
/// Every source read is [`ReadAddressing::Canonical`]: the read becomes the bytes written, so a poisoned
/// mirror would choose what lands under a promoted tag (CWE-345/367). The leaf manifest and its blobs are read from
/// the client's blob lookup first, keyed by the source's registry as written. The source is always asked for
/// referrers and cosign tags, because a stored list may be old; a copy from an export needs no answer. `scratch_root` is required because
/// `$TMPDIR` is often memory-backed, which defeats the spool's bound.
///
/// # Errors
///
/// [`ClientError::DigestMismatch`] when the source serves bytes that do not hash to the digest asked for;
/// [`ClientError::ManifestNotFound`] when the leaf is absent at the source; [`ClientError::ReferrersUnsupported`]
/// when referrers were requested and the target lacks the Referrers API; [`ClientError::TraversalLimitExceeded`]
/// when the source's blob set or referrer graph exceeds the limits; and any transport error.
pub async fn copy_leaf(
    client: &Client,
    source: &OciIdentifier,
    target: &OciIdentifier,
    leaf_digest: &Digest,
    include_referrers: bool,
    scratch_root: &Path,
) -> Result<LeafCopy, ClientError> {
    let scratch = tempfile::tempdir_in(scratch_root).map_err(|e| ClientError::Io {
        path: scratch_root.to_path_buf(),
        source: e,
    })?;
    let transfer = Transfer {
        client,
        source,
        target,
        scratch: scratch.path(),
        lookup: client.blob_lookup().filter(|lookup| !lookup.is_empty()),
        source_gone: std::sync::Once::new(),
    };

    let source_leaf = source.without_tag().clone_with_digest(leaf_digest.clone());
    let from_lookup = transfer.manifest_from_lookup(&source_leaf).await?;
    let (leaf_bytes, digest, manifest) = match from_lookup {
        Some(found) => found,
        None => client
            .fetch_manifest_raw_bytes_addressed(&source_leaf, ReadAddressing::Canonical)
            .await?
            .ok_or_else(|| ClientError::ManifestNotFound(source_leaf.to_string()))?,
    };
    // Backstop against a source answering request A with a coherent manifest for B (CWE-345); the fetch
    // already refuses this, so its green state is not coverage.
    if &digest != leaf_digest {
        return Err(ClientError::DigestMismatch {
            expected: leaf_digest.to_string(),
            actual: digest.to_string(),
        });
    }

    // Refused: byte-copying an index would delete every target platform the source lacks.
    let super::Manifest::Image(image) = &manifest else {
        return Err(ClientError::InvalidManifest(format!(
            "{source_leaf} is an image index, not a platform manifest"
        )));
    };

    let blobs = transfer.copy_blobs(&blob_set(image, &source_leaf)?).await?;

    // Digest-addressed PUT: the registry stores these exact bytes under this digest or refuses.
    let target_leaf = client.transport_write_reference(&target.without_tag().clone_with_digest(digest.clone()));
    client
        .transport()
        .ensure_auth(&target_leaf, super::RegistryOperation::Push)
        .await?;
    client
        .transport()
        .push_manifest_raw(&target_leaf, leaf_bytes.clone(), manifest.content_type())
        .await?;
    log::debug!("Copied leaf manifest {digest} to {target_leaf}");

    // Before the Referrers gate, which refuses registries lacking the API, the ones cosign tags exist for.
    let cosign_tags = if include_referrers {
        transfer.copy_cosign_tags(&digest).await?
    } else {
        CosignTagCopy::default()
    };

    let referrers = if include_referrers {
        // Probed after the leaf lands (an untagged addition, so refusal moves no tag), and even with nothing to
        // copy: without Referrers support a PUT is accepted and never listed.
        transfer.ensure_target_serves_referrers(&digest).await?;
        let mut seen = BTreeSet::new();
        transfer.copy_referrers(&digest, 0, &mut seen).await?
    } else {
        0
    };

    let size = descriptor_size(leaf_bytes.len(), "manifest")?;

    Ok(LeafCopy {
        digest,
        size,
        blobs,
        referrers,
        cosign_tags,
    })
}

/// The two endpoints and the scratch directory one leaf copy works between.
///
/// Five functions threaded `(client, source, target, …, scratch)` in that order.
/// `source` and `target` are the same type, so transposing them is a
/// one-token edit with no compiler objection behind it — a copy that reads from
/// the target and writes to the source. Binding them once, in the one function
/// that knows which is which, makes the transposition unrepresentable.
struct Transfer<'a> {
    client: &'a Client,
    source: &'a OciIdentifier,
    target: &'a OciIdentifier,
    scratch: &'a Path,
    /// Non-empty blob lookup, read before the source registry.
    lookup: Option<&'a BlobLookup>,
    /// One warning per leaf that the source did not answer.
    source_gone: std::sync::Once,
}

impl Transfer<'_> {
    /// A manifest the lookup holds under the digest `id` pins, verified; `None` when it holds none.
    async fn manifest_from_lookup(
        &self,
        id: &OciIdentifier,
    ) -> Result<Option<(Vec<u8>, Digest, super::Manifest)>, ClientError> {
        let (Some(lookup), Some(digest)) = (self.lookup, id.digest()) else {
            return Ok(None);
        };
        let Some(bytes) = lookup
            .read_metadata(self.source.registry(), &digest, MAX_INDEX_DOCUMENT_BYTES as u64)
            .await
            .map_err(client_error_from_lookup)?
        else {
            return Ok(None);
        };
        let manifest = super::client::parse_registry_manifest(&bytes)?;
        Ok(Some((bytes, digest, manifest)))
    }

    /// The manifest `id` pins: the lookup first, then the source registry.
    async fn fetch_manifest(
        &self,
        id: &OciIdentifier,
    ) -> Result<Option<(Vec<u8>, Digest, super::Manifest)>, ClientError> {
        if let Some(found) = self.manifest_from_lookup(id).await? {
            return Ok(Some(found));
        }
        self.client
            .fetch_manifest_raw_bytes_addressed(id, ReadAddressing::Canonical)
            .await
    }

    /// The manifest of an entry only a blob directory lists, with everything it names on this machine; `None`, with a
    /// warning, for any other. A list proves nothing, so a bad entry neither ends the copy nor asks the source.
    async fn stored_manifest(&self, listed: &Digest) -> Option<(Vec<u8>, Digest, super::Manifest)> {
        let id = self.source.without_tag().clone_with_digest(listed.clone());
        match self.whole_manifest_from_lookup(&id).await {
            Ok(Some(found)) => Some(found),
            Ok(None) => {
                log::warn!("ignoring the stored referrer {listed}: its manifest or its data is not stored");
                None
            }
            Err(error) => {
                log::warn!("ignoring the stored referrer {listed}: {error}");
                None
            }
        }
    }

    /// [`Self::manifest_from_lookup`], and `None` too when a blob the manifest names is not there at its size.
    async fn whole_manifest_from_lookup(
        &self,
        id: &OciIdentifier,
    ) -> Result<Option<(Vec<u8>, Digest, super::Manifest)>, ClientError> {
        let (Some(lookup), Some(found)) = (self.lookup, self.manifest_from_lookup(id).await?) else {
            return Ok(None);
        };
        let super::Manifest::Image(image) = &found.2 else {
            return Err(ClientError::InvalidManifest(
                "it is an image index; its children are not copied".to_owned(),
            ));
        };
        for blob in blob_set(image, id)? {
            let stored = lookup.open_stream(self.source.registry(), &blob.digest).await;
            let stored = stored.map_err(client_error_from_lookup)?;
            if stored.is_none_or(|stream| stream.size != blob.size) {
                return Ok(None);
            }
        }
        Ok(Some(found))
    }

    /// Refuses a target that cannot serve the OCI 1.1 Referrers API.
    async fn ensure_target_serves_referrers(&self, subject: &Digest) -> Result<(), ClientError> {
        use super::referrer::{ReferrersApiCapability, ReferrersSupport};

        let image = self.client.transport_write_reference(self.target);
        match ReferrersApiCapability::probe(self.client.transport(), &image, subject)
            .await?
            .supported
        {
            ReferrersSupport::Supported => Ok(()),
            ReferrersSupport::Unsupported => Err(ClientError::ReferrersUnsupported {
                registry: image.resolve_registry().to_string(),
            }),
        }
    }

    /// Copies the `<algorithm>-<hex>.{sig,att,sbom}` cosign tags verbatim, under the same tag: re-homing
    /// reconstructs the manifest, which corrupts signatures
    /// ([cosign#4207](https://github.com/sigstore/cosign/issues/4207)).
    ///
    /// HEADed unconditionally, not only when Referrers came back empty, or a mid-migration `.sig` is dropped.
    /// A manifest stored behind the tag in a blob directory is sent when the source names none.
    /// A different manifest at the destination is data ([`CosignTagCopy`]), not an error.
    async fn copy_cosign_tags(&self, subject: &Digest) -> Result<CosignTagCopy, ClientError> {
        let transport = self.client.transport();
        let source_image = self.client.read_reference(self.source, ReadAddressing::Canonical);
        let target_image = self.client.transport_write_reference(self.target);
        let stored = self.stored_referrers(subject).await;
        let mut source_answers = true;
        let mut outcome = CosignTagCopy::default();

        for tag in crate::tag::cosign_tags(subject) {
            let source_tag = super::client::sibling_tag_reference(&source_image, tag.clone());
            let mut named = None;
            if source_answers {
                match transport.fetch_manifest_digest(&source_tag).await {
                    Ok(digest) => named = Some(parse_descriptor_digest(&digest)?),
                    Err(ClientError::ManifestNotFound(_)) => {}
                    Err(error) => {
                        self.go_on_without_source(&stored, error)?;
                        source_answers = false;
                    }
                }
            }
            let from_store = named.is_none();
            let Some(served) = (match named {
                Some(served) => Some(served),
                None => self.stored_behind(&stored, &tag).await,
            }) else {
                continue;
            };

            let target_tag = super::client::sibling_tag_reference(&target_image, tag.clone());
            match transport.fetch_manifest_digest(&target_tag).await {
                Ok(existing) if existing == served.to_string() => {
                    outcome.copied = outcome.copied.saturating_add(1);
                    continue;
                }
                // A verbatim PUT over a different `.sig`/`.att` destroys the target's own signatures, and merging is
                // reconstruction (cosign#4207): refuse this tag.
                Ok(_) => {
                    outcome.conflicts.push(tag);
                    continue;
                }
                Err(ClientError::ManifestNotFound(_)) => {}
                Err(other) => return Err(other),
            }

            // By the HEAD's digest, never the tag, or a tag moved in between substitutes an unchecked manifest.
            let cosign_tag_id = self.source.without_tag().clone_with_digest(served.clone());
            let Some((bytes, digest, manifest)) = self.fetch_manifest(&cosign_tag_id).await? else {
                return Err(ClientError::InvalidManifest(format!(
                    "cosign tag {tag} of {subject} resolves to {served} but the source cannot serve it; \
                     re-run the copy, and if it persists the source registry is inconsistent"
                )));
            };

            let super::Manifest::Image(image) = &manifest else {
                return Err(ClientError::InvalidManifest(format!(
                    "cosign tag {tag} of {subject} is an image index; its children are not copied"
                )));
            };
            // The signed payload is a layer blob; pushing the manifest alone names a blob nobody transferred.
            match self.copy_blobs(&blob_set(image, &cosign_tag_id)?).await {
                Err(error) if from_store && is_bad_copy(&error) => {
                    log::warn!("ignoring the stored manifest {served} behind {tag}: {error}");
                    continue;
                }
                copied => copied?,
            };

            transport
                .ensure_auth(&target_tag, super::RegistryOperation::Push)
                .await?;
            transport
                .push_manifest_raw(&target_tag, bytes, manifest.content_type())
                .await?;

            // No conditional PUT exists: the read-back turns a concurrent copy's overwrite into a reported conflict.
            match transport.fetch_manifest_digest(&target_tag).await {
                Ok(landed) if landed == digest.to_string() => {
                    outcome.copied = outcome.copied.saturating_add(1);
                }
                Ok(_) | Err(ClientError::ManifestNotFound(_)) => outcome.conflicts.push(tag),
                Err(other) => return Err(other),
            }
        }
        Ok(outcome)
    }

    /// Transfers every blob not already at the target, bounded.
    ///
    /// Admitted transfers run to completion even after an error, since cancelling abandons an open upload session.
    async fn copy_blobs(&self, blobs: &[BlobRef]) -> Result<BlobTransfers, ClientError> {
        let outcomes: Vec<Result<BlobOutcome, ClientError>> = futures::stream::iter(blobs)
            .map(|blob| self.copy_blob(blob))
            .buffer_unordered(MAX_CONCURRENT_BLOB_TRANSFERS)
            .collect()
            .await;

        let mut transfers = BlobTransfers::default();
        for outcome in outcomes {
            transfers.record(outcome?);
        }
        Ok(transfers)
    }

    async fn copy_blob(&self, blob: &BlobRef) -> Result<BlobOutcome, ClientError> {
        let transport = self.client.transport();
        let target_image = self.client.transport_write_reference(self.target);
        let digest = &blob.digest;

        transport
            .ensure_auth(&target_image, super::RegistryOperation::Push)
            .await?;
        if transport.head_blob(&target_image, digest).await.is_ok() {
            log::debug!("Blob {digest} already present at {target_image}");
            return Ok(BlobOutcome::Present);
        }

        // Mount is same-registry only.
        if self.source.registry() == self.target.registry()
            && matches!(
                transport
                    .mount_blob(&target_image, self.source.repository(), digest)
                    .await?,
                super::client::MountOutcome::Mounted
            )
        {
            log::debug!(
                "Mounted blob {digest} from {} into {target_image}",
                self.source.repository()
            );
            return Ok(BlobOutcome::Mounted);
        }

        let spooled = self.spool(blob).await?;
        transport
            .push_blob_from_path(&target_image, &spooled, digest, no_progress())
            .await?;
        let _ = tokio::fs::remove_file(&spooled).await; // best-effort; the TempDir sweeps it regardless
        Ok(BlobOutcome::Uploaded)
    }

    /// Streams one blob to `scratch/<hex>`, bounded by its declared size and hashed in the same pass.
    ///
    /// A file, not a buffer, since several 100-200 MB layers are in flight; verified here so a mismatch names the
    /// source registry (CWE-345).
    async fn spool(&self, blob: &BlobRef) -> Result<std::path::PathBuf, ClientError> {
        let declared = blob.size;
        let (_, hex) = blob.digest.parts();
        let path = self.scratch.join(hex);
        if self.spool_from_lookup(blob, &path).await? {
            return Ok(path);
        }

        let source_image = self.client.read_reference(self.source, ReadAddressing::Canonical);
        let transport = self.client.transport();
        transport
            .ensure_auth(&source_image, super::RegistryOperation::Pull)
            .await?;

        let mut file = tokio::fs::File::create(&path).await.map_err(|e| ClientError::Io {
            path: path.clone(),
            source: e,
        })?;

        let stream = transport.pull_blob_streaming(&source_image, &blob.digest).await?;
        // One byte past the declaration, or an over-long body is truncated and hashed as if whole.
        let mut hashing = HashingAsyncReader::new(stream.take(declared.saturating_add(1)), blob.digest.algorithm());
        tokio::io::copy(&mut hashing, &mut file)
            .await
            .map_err(|e| ClientError::Io {
                path: path.clone(),
                source: e,
            })?;
        file.flush().await.map_err(|e| ClientError::Io {
            path: path.clone(),
            source: e,
        })?;
        drop(file);

        let (actual, read) = hashing.finalize();
        // Completeness before content, or a truncated transfer misattributes as wrong bytes served.
        if read < declared {
            return Err(ClientError::ShortBlobRead {
                expected: declared,
                actual: read,
            });
        }
        if actual != blob.digest {
            return Err(ClientError::DigestMismatch {
                expected: blob.digest.to_string(),
                actual: actual.to_string(),
            });
        }
        Ok(path)
    }

    /// Spools the blob from the first lookup source whose bytes verify; false when none holds it.
    async fn spool_from_lookup(&self, blob: &BlobRef, path: &Path) -> Result<bool, ClientError> {
        let Some(lookup) = self.lookup else {
            return Ok(false);
        };
        let io = |source| ClientError::Io {
            path: path.to_path_buf(),
            source,
        };
        let mut walk = lookup.walk(self.source.registry(), &blob.digest).at_most(blob.size);
        while let Some(stream) = walk.next_source().await.map_err(client_error_from_lookup)? {
            let mut file = tokio::fs::File::create(path).await.map_err(io)?;
            let mut hashing =
                HashingAsyncReader::new(stream.reader.take(blob.size.saturating_add(1)), blob.digest.algorithm());
            // A failed write to the scratch file also lands here for a cache source; the download then reports it.
            if let Err(error) = tokio::io::copy(&mut hashing, &mut file).await {
                match lookup.cache().filter(|_| stream.origin == LookupOrigin::Cache) {
                    Some(cache) => cache.warn_entry(
                        &blob.digest,
                        &format_args!("skipping cached blob {}: {error}", blob.digest),
                    ),
                    None => return Err(io(error)),
                }
                continue;
            }
            file.flush().await.map_err(io)?;
            let (actual, read) = hashing.finalize();
            if read == blob.size && actual == blob.digest {
                return Ok(true);
            }
            // The bytes are right and the stated size is not: no reason to remove a good entry.
            if actual == blob.digest && stream.origin == LookupOrigin::Cache {
                log::warn!("skipping cached blob {}: {read} bytes, not {}", blob.digest, blob.size);
                continue;
            }
            walk.reject(stream.origin).await;
        }
        walk.exhausted().map_err(client_error_from_lookup)?;
        Ok(false)
    }

    /// What the blob directories list for `subject`.
    async fn stored_referrers(&self, subject: &Digest) -> ReferrerList {
        match self.lookup {
            Some(lookup) => lookup.referrers(self.source.registry(), subject).await,
            None => ReferrerList::default(),
        }
    }

    /// Decides what an unanswered request for referrers or tags means: the stored ones are sent alone, with a warning
    /// unless an export calls them complete.
    ///
    /// # Errors
    ///
    /// `error` itself when nothing is stored either.
    fn go_on_without_source(&self, stored: &ReferrerList, error: ClientError) -> Result<(), ClientError> {
        if stored.complete {
            log::debug!("source registry unreachable ({error}); the stored referrers are complete");
            return Ok(());
        }
        if stored.entries.is_empty() {
            return Err(error);
        }
        self.source_gone.call_once(|| {
            log::warn!("source registry unreachable ({error}); using the referrers found in blob directories");
        });
        Ok(())
    }

    /// The one manifest stored behind `tag`; `None` when there is none, or several and nobody to say which is meant.
    async fn stored_behind(&self, stored: &ReferrerList, tag: &str) -> Option<Digest> {
        let mut found = None;
        for entry in stored.entries.iter().filter(|entry| entry.tags.contains(tag)) {
            if self.stored_manifest(&entry.digest).await.is_none() {
                continue;
            }
            if found.replace(entry.digest.clone()).is_some() {
                log::warn!("the tag {tag} is not copied: blob directories hold several manifests for it");
                return None;
            }
        }
        found
    }

    /// The digests of `subject`'s referrers: what the source lists, then what only blob directories list.
    ///
    /// The second value is the ones only a blob directory named: no registry listing vouched for them.
    async fn list_referrer_digests(&self, subject: &Digest) -> Result<(Vec<String>, ReferrerList), ClientError> {
        let mut stored = self.stored_referrers(subject).await;
        let source_image = self.client.read_reference(self.source, ReadAddressing::Canonical);
        // `_with_fallback`: the source's referrers may live on the fallback tag, and a verdict here would
        // misattribute exit 82 to the source.
        let listed = match self
            .client
            .transport()
            .list_referrers_with_fallback(&source_image, subject, None)
            .await
        {
            Ok(listing) => listing.descriptors,
            Err(error) => {
                self.go_on_without_source(&stored, error)?;
                Vec::new()
            }
        };
        let mut digests: Vec<String> = Vec::new();
        for descriptor in listed {
            if !digests.contains(&descriptor.digest) {
                digests.push(descriptor.digest);
            }
        }
        stored
            .entries
            .retain(|entry| !digests.contains(&entry.digest.to_string()));
        digests.extend(stored.entries.iter().map(|entry| entry.digest.to_string()));
        Ok((digests, stored))
    }

    /// Copies every referrer anchored to `subject`, then recurses into each one; `seen` stops cycles.
    ///
    /// Caps and unservable referrers are errors: skipping one reports success for a target whose signature
    /// stayed behind. Nothing here may `continue` past a referrer it failed to copy.
    async fn copy_referrers(
        &self,
        subject: &Digest,
        depth: usize,
        seen: &mut BTreeSet<String>,
    ) -> Result<usize, ClientError> {
        if depth >= MAX_REFERRER_DEPTH {
            return Err(ClientError::TraversalLimitExceeded {
                limit_kind: TraversalLimit::ReferrerDepth,
                limit: MAX_REFERRER_DEPTH,
                actual: depth.saturating_add(1),
                subject: subject.to_string(),
            });
        }
        let transport = self.client.transport();
        let target_image = self.client.transport_write_reference(self.target);

        let (descriptors, stored_only) = self.list_referrer_digests(subject).await?;
        let mut copied = 0usize;
        for referrer in descriptors {
            if seen.contains(&referrer) {
                continue;
            }
            let referrer_digest = parse_descriptor_digest(&referrer)?;
            let referrer_id = self.source.without_tag().clone_with_digest(referrer_digest.clone());
            let stored = stored_only.entries.iter().find(|entry| entry.digest == referrer_digest);
            let found = match stored {
                Some(_) => match self.stored_manifest(&referrer_digest).await {
                    Some(found) => Some(found),
                    None => continue,
                },
                None => self.fetch_manifest(&referrer_id).await?,
            };
            let Some((bytes, digest, manifest)) = found else {
                return Err(ClientError::InvalidManifest(format!(
                    "referrer {} is listed for {subject} but the source cannot serve it; \
                     re-run the copy, and if it persists the source registry's referrers \
                     index is stale",
                    referrer
                )));
            };
            // A stored list is a claim, not proof: a planted or stale entry must not republish a manifest that is not
            // anchored to `subject`. Dropped before the cap, so noise cannot exhaust it.
            let anchored = stored.is_none()
                || match &manifest {
                    super::Manifest::Image(image) => {
                        // The OCI rule: an absent `artifactType` is the config media type.
                        let artifact_type = image
                            .artifact_type
                            .as_deref()
                            .unwrap_or(image.config.media_type.as_str());
                        image
                            .subject
                            .as_ref()
                            .is_some_and(|anchor| anchor.digest == subject.to_string())
                            && !artifact_type.is_empty()
                    }
                    super::Manifest::ImageIndex(_) => false,
                };
            if !anchored {
                // A cosign tag's manifest need not name its subject; it travels under its tag.
                if stored.is_some_and(|entry| !entry.tags.is_empty()) {
                    continue;
                }
                log::warn!("ignoring listed referrer {referrer}: it names no subject {subject} or no artifact type");
                continue;
            }
            // The stored ones come last, so they use up no limit of the ones the source lists for this subject.
            let too_deep = depth.saturating_add(1) >= MAX_REFERRER_DEPTH;
            if stored.is_some() && (too_deep || seen.len() >= MAX_REFERRERS_PER_SUBJECT) {
                log::warn!("ignoring the stored referrer {referrer} of {subject}: too many, or nested too deep");
                continue;
            }
            if seen.len() >= MAX_REFERRERS_PER_SUBJECT {
                return Err(ClientError::TraversalLimitExceeded {
                    limit_kind: TraversalLimit::ReferrersPerLeaf,
                    limit: MAX_REFERRERS_PER_SUBJECT,
                    actual: seen.len().saturating_add(1),
                    subject: subject.to_string(),
                });
            }
            seen.insert(referrer.clone());
            // Backstop like the leaf's: the fetch already refuses a digest other than `referrer_id` pins.
            if digest != referrer_digest {
                return Err(ClientError::DigestMismatch {
                    expected: referrer_digest.to_string(),
                    actual: digest.to_string(),
                });
            }

            match &manifest {
                super::Manifest::Image(image) => match self.copy_blobs(&blob_set(image, &referrer_id)?).await {
                    Err(error) if stored.is_some() && is_bad_copy(&error) => {
                        log::warn!("ignoring the stored referrer {referrer} of {subject}: {error}");
                        continue;
                    }
                    copied => {
                        copied?;
                    }
                },
                // Refused: this copy never walks an index's children, so the target would list an unfetchable referrer.
                super::Manifest::ImageIndex(_) => {
                    return Err(ClientError::InvalidManifest(format!(
                        "referrer {digest} of {subject} is an image index; its children are not copied"
                    )));
                }
            }

            transport
                .push_referrer_manifest(&target_image, subject, &bytes, manifest.content_type())
                .await?;
            copied = copied.saturating_add(1);
            log::debug!("Copied referrer {digest} of {subject} to {target_image}");

            copied =
                copied.saturating_add(Box::pin(self.copy_referrers(&digest, depth.saturating_add(1), seen)).await?);
        }
        Ok(copied)
    }
}

/// True for a blob that is absent, or whose stored copy is damaged: no reason to end a copy when only a list on this
/// machine asked for it.
fn is_bad_copy(error: &ClientError) -> bool {
    matches!(error, ClientError::BlobNotFound(_) | ClientError::DigestMismatch { .. })
}

fn parse_descriptor_digest(digest: &str) -> Result<Digest, ClientError> {
    Digest::try_from(digest).map_err(|e| ClientError::InvalidManifest(format!("{e}")))
}

/// The distinct blobs one image manifest names, its config plus its layers.
///
/// Deduplicated, or two tasks spool the same `scratch/<hex>` and one truncates the other's upload.
fn blob_set(image: &super::ImageManifest, subject: &OciIdentifier) -> Result<Vec<BlobRef>, ClientError> {
    let declared = image.layers.len().saturating_add(1);
    if declared > MAX_BLOBS_PER_MANIFEST {
        return Err(ClientError::TraversalLimitExceeded {
            limit_kind: TraversalLimit::BlobsPerManifest,
            limit: MAX_BLOBS_PER_MANIFEST,
            actual: declared,
            subject: subject.to_string(),
        });
    }

    let mut blobs = Vec::with_capacity(declared);
    let mut seen = BTreeSet::new();
    for descriptor in std::iter::once(&image.config).chain(image.layers.iter()) {
        let digest = parse_descriptor_digest(&descriptor.digest)?;
        // Clamped here, so one absurd declaration refuses the whole set before any sibling transfers.
        let size = u64::try_from(descriptor.size)
            .ok()
            .filter(|size| *size <= MAX_COPIED_BLOB_BYTES)
            .ok_or(ClientError::LayerSizeExceeded {
                declared: descriptor.size,
                maximum: MAX_COPIED_BLOB_BYTES,
            })?;
        if seen.insert(digest.to_string()) {
            blobs.push(BlobRef { digest, size });
        }
    }
    Ok(blobs)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::Algorithm;
    use crate::blob_lookup::referrers::Referrer;
    use crate::client::test_transport::{StubTransport, StubTransportData};
    use crate::media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST;

    const CONFIG_BLOB: &[u8] = b"{\"package\":\"demo\"}";
    const LAYER_BLOB: &[u8] = b"a tar layer, pretend";
    const EMPTY_CONFIG: &[u8] = b"{}";
    const SBOM_PAYLOAD: &[u8] = b"an SPDX document, pretend";
    const SIGNATURE_PAYLOAD: &[u8] = b"a sigstore bundle, pretend";
    const COSIGN_TAG_PAYLOAD: &[u8] = b"a simplesigning payload, pretend";
    const OTHER_COSIGN_TAG_PAYLOAD: &[u8] = b"a second simplesigning payload, pretend";

    fn client_for(data: &StubTransportData) -> Client {
        Client::with_transport(Box::new(StubTransport::new(data.clone())))
    }

    fn identifier(registry: &str, repository: &str) -> OciIdentifier {
        OciIdentifier::from_parts(repository, registry)
    }

    /// The same seam production reads and writes through. Building the reference
    /// off `OciIdentifier` directly is allow-listed away from this file (T-arch-A1),
    /// and going through the client is also what keeps these keys equal to the
    /// ones the engine builds.
    fn canonical(identifier: &OciIdentifier) -> crate::native::Reference {
        Client::with_transport(Box::new(StubTransport::new(StubTransportData::new())))
            .read_reference(identifier, ReadAddressing::Canonical)
    }

    fn descriptor(media_type: &str, bytes: &[u8]) -> super::super::Descriptor {
        super::super::Descriptor {
            media_type: media_type.to_string(),
            digest: Algorithm::Sha256.hash(bytes).to_string(),
            size: bytes.len() as i64,
            urls: None,
            artifact_type: None,
            annotations: None,
        }
    }

    fn leaf_manifest() -> super::super::Manifest {
        super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            config: descriptor("application/vnd.ocx.package.metadata.v1+json", CONFIG_BLOB),
            layers: vec![descriptor(crate::media_type::MEDIA_TYPE_TAR_GZ, LAYER_BLOB)],
            ..Default::default()
        })
    }

    /// A referrer manifest in the shape `ocx package sign` pushes: an empty
    /// config and the artifact as the single layer.
    fn referrer_manifest(artifact_type: &str, payload: &'static [u8]) -> super::super::Manifest {
        super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(artifact_type.to_string()),
            config: descriptor("application/vnd.oci.empty.v1+json", EMPTY_CONFIG),
            layers: vec![descriptor(artifact_type, payload)],
            ..Default::default()
        })
    }

    /// Files `manifest` and every blob it names in `repository`, returning its
    /// digest. The blob presence map lists that repository only, so a target
    /// elsewhere genuinely starts without the content — which is the difference
    /// this whole module exists to move.
    fn seed(
        data: &StubTransportData,
        repository: &OciIdentifier,
        manifest: &super::super::Manifest,
        blobs: &[&'static [u8]],
    ) -> Digest {
        seed_raw(
            data,
            repository,
            &serde_json::to_vec(manifest).expect("serialize"),
            blobs,
        )
    }

    /// [`seed`] with the manifest bytes chosen by the caller.
    ///
    /// Exists because a fixture serde produced is exactly the fixture a
    /// re-serialising copy reproduces byte for byte — so seeding through
    /// [`seed`] leaves the verbatim-copy assertion unable to fail.
    fn seed_raw(data: &StubTransportData, repository: &OciIdentifier, bytes: &[u8], blobs: &[&'static [u8]]) -> Digest {
        let digest = Algorithm::Sha256.hash(bytes);
        let key = canonical(&repository.without_tag().clone_with_digest(digest.clone())).to_string();
        let location = crate::client::test_transport::blob_location_key(&canonical(repository));

        let mut inner = data.write();
        inner.capture_pushes = true;
        inner.manifests.insert(key, (bytes.to_vec(), digest.to_string()));
        let present = inner
            .blob_locations
            .get_or_insert_with(HashMap::new)
            .entry(location)
            .or_default();
        let mut seeded = Vec::new();
        for blob in blobs {
            let blob_digest = Algorithm::Sha256.hash(blob).to_string();
            present.insert(blob_digest.clone());
            seeded.push((blob_digest, blob.to_vec()));
        }
        for (blob_digest, bytes) in seeded {
            inner.blobs.insert(blob_digest, bytes);
        }
        digest
    }

    fn seed_source(data: &StubTransportData, source: &OciIdentifier, manifest: &super::super::Manifest) -> Digest {
        seed(data, source, manifest, &[CONFIG_BLOB, LAYER_BLOB])
    }

    fn pushed_manifest(data: &StubTransportData, identifier: &OciIdentifier, digest: &Digest) -> Option<Vec<u8>> {
        let key = canonical(&identifier.without_tag().clone_with_digest(digest.clone())).to_string();
        data.read().manifests.get(&key).map(|(bytes, _)| bytes.clone())
    }

    /// The load-bearing property: the target's manifest is byte-identical to the
    /// source's, so its digest is unchanged and every signature subject and lock
    /// pin naming it still resolves.
    ///
    /// The source is seeded **pretty-printed**, and that is what gives the
    /// assertion something to catch. Seeded through serde's compact writer, the
    /// fixture is exactly what a re-serialising copy would produce, so the
    /// comparison holds however the engine behaves — a green with no reachable
    /// red. Indented bytes are a shape serde's writer never emits, so a copy
    /// that parsed and re-encoded fails here on the first byte of whitespace.
    /// A scratch root for the blob spool, bound by the caller.
    ///
    /// Returned as a `TempDir` and not a bare path on purpose: the guard has to
    /// outlive the `copy_leaf` call, and `scratch_dir().path()` inline would
    /// drop it first (TEST-06).
    fn scratch_dir() -> tempfile::TempDir {
        tempfile::tempdir().expect("a scratch root for the blob spool")
    }

    // ── cosign tags ──────────────────────────────────────────────

    /// A cosign `sha256-<hex>.sig` manifest: empty config, the signed payload as
    /// the single layer, and **no** `subject` or `artifactType`.
    ///
    /// Those two absences are the whole reason this mechanism needs its own
    /// sweep: nothing lists a cosign tag, so the tag name is the only way in — and
    /// they are why it cannot be re-homed as a referrer without reconstructing
    /// the manifest, which is what corrupts signatures (cosign#4207).
    fn cosign_tag_manifest(payload: &'static [u8]) -> super::super::Manifest {
        super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            config: descriptor("application/vnd.oci.empty.v1+json", EMPTY_CONFIG),
            layers: vec![descriptor("application/vnd.dev.cosign.simplesigning.v1+json", payload)],
            ..Default::default()
        })
    }

    fn cosign_tag_reference(identifier: &OciIdentifier, subject: &Digest, suffix: &str) -> crate::native::Reference {
        crate::client::sibling_tag_reference(&canonical(identifier), crate::tag::cosign_tag(subject, suffix))
    }

    /// Files `bytes` under BOTH keys a registry answers a tagged manifest on —
    /// the tag and its digest — plus the blobs it names.
    ///
    /// Two keys and not one because the sweep uses both: it HEADs the *tag* and
    /// then fetches by the *digest* that answered. Seeding only the tag is
    /// exactly the listed-but-unservable state, which one test below wants
    /// deliberately.
    fn seed_cosign_tag_raw(
        data: &StubTransportData,
        repository: &OciIdentifier,
        subject: &Digest,
        suffix: &str,
        bytes: &[u8],
        blobs: &[&'static [u8]],
    ) -> Digest {
        let digest = seed_raw(data, repository, bytes, blobs);
        data.write().manifests.insert(
            cosign_tag_reference(repository, subject, suffix).to_string(),
            (bytes.to_vec(), digest.to_string()),
        );
        digest
    }

    /// [`seed_cosign_tag_raw`] with the manifest serialised **pretty-printed**.
    ///
    /// Indented bytes are a shape serde's writer never emits, so a copy that
    /// parsed and re-encoded the cosign tag fails the byte comparison on the first
    /// byte of whitespace. Seeded compactly the assertion could not fail — the
    /// same reason `leaf_manifest_bytes_survive_the_copy_verbatim` seeds pretty.
    fn seed_cosign_tag(
        data: &StubTransportData,
        repository: &OciIdentifier,
        subject: &Digest,
        suffix: &str,
        payload: &'static [u8],
    ) -> (Digest, Vec<u8>) {
        let bytes = serde_json::to_vec_pretty(&cosign_tag_manifest(payload)).expect("serialize");
        let digest = seed_cosign_tag_raw(data, repository, subject, suffix, &bytes, &[EMPTY_CONFIG, payload]);
        (digest, bytes)
    }

    fn cosign_tag_at(
        data: &StubTransportData,
        identifier: &OciIdentifier,
        subject: &Digest,
        suffix: &str,
    ) -> Option<Vec<u8>> {
        data.read()
            .manifests
            .get(&cosign_tag_reference(identifier, subject, suffix).to_string())
            .map(|(bytes, _)| bytes.clone())
    }

    fn probe_count(data: &StubTransportData) -> usize {
        data.read()
            .calls
            .iter()
            .filter(|c| *c == "fetch_manifest_digest")
            .count()
    }

    /// The cosign tag's bytes, its tag name and its payload blob all have to reach
    /// the target — and the bytes have to arrive unchanged, because a
    /// simplesigning signature is over the payload the manifest names and the
    /// verification material rides in the layer's annotations.
    ///
    /// The payload blob is the half an earlier reading of this feature missed:
    /// "cosign tag payloads are annotation-embedded" is half true, and pushing the
    /// manifest alone publishes a cosign tag at the target naming a blob nobody
    /// transferred.
    #[tokio::test]
    async fn a_cosign_tag_and_its_payload_blob_are_carried_verbatim() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let (_, cosign_tag_bytes) = seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.cosign_tags.copied, 1, "one cosign tag carried");
        assert!(copied.cosign_tags.conflicts.is_empty());
        assert_eq!(
            cosign_tag_at(&data, &target, &leaf, ".sig").as_deref(),
            Some(cosign_tag_bytes.as_slice()),
            "the cosign tag must land under the same tag, byte for byte"
        );
        assert_ne!(
            cosign_tag_bytes,
            serde_json::to_vec(&cosign_tag_manifest(COSIGN_TAG_PAYLOAD)).expect("serialize"),
            "the fixture must differ from what a re-serialising copy would emit, \
             or the assertion above cannot fail"
        );
        let payload = Algorithm::Sha256.hash(COSIGN_TAG_PAYLOAD).to_string();
        let target_key = crate::client::test_transport::blob_location_key(&canonical(&target));
        assert!(
            data.read()
                .blob_locations
                .as_ref()
                .and_then(|locations| locations.get(&target_key))
                .is_some_and(|digests| digests.contains(&payload)),
            "the signed payload blob must be at the target, or the cosign tag names bytes nobody transferred"
        );
    }

    /// The ordering is the contract (C-091). `ensure_target_serves_referrers`
    /// refuses a target without the OCI 1.1 Referrers API — which is backwards
    /// for a mechanism that exists *for* registries lacking it — and it returns
    /// before `copy_referrers`. A cosign tag sweep placed after it could never run
    /// against such a target, and the scenario asserting cosign tags still land
    /// there would pass only because it never executed.
    ///
    /// So the assertion is deliberately "the copy fails AND the cosign tag is at
    /// the target": the error proves the gate still fires, the tag proves the
    /// sweep ran first.
    #[tokio::test]
    async fn the_cosign_tag_sweep_runs_before_the_referrers_gate() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let (_, cosign_tag_bytes) = seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);
        data.write().referrers_unsupported = true;

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect_err("the referrers gate must still refuse the target");

        assert!(
            matches!(error, ClientError::ReferrersUnsupported { .. }),
            "unexpected error: {error}"
        );
        assert_eq!(
            cosign_tag_at(&data, &target, &leaf, ".sig").as_deref(),
            Some(cosign_tag_bytes.as_slice()),
            "the cosign tag must already have landed when the gate refused, or it runs after it"
        );
    }

    /// All three tags are probed whether or not primary discovery found
    /// anything (C-094).
    ///
    /// The fixture is the mid-migration state that makes this matter: an OCX
    /// referrer the Referrers API *does* list, alongside a cosign tag. Under
    /// a probe-only-when-empty rule the referrer satisfies discovery, the probe
    /// never runs, and the signature is dropped at exit 0.
    ///
    /// Three probes, not four and not one: the count is what separates
    /// "unconditional" from "incidental", and `fetch_manifest_digest` is the
    /// HEAD-shaped call — the whole point of using it is that three absent tags
    /// cost three sets of headers rather than three manifest bodies.
    #[tokio::test]
    async fn all_three_cosign_tags_are_probed_even_when_the_referrers_api_answers() {
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let sbom = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
        let sbom_bytes = serde_json::to_vec(&sbom).expect("serialize");

        // Run 1 — nothing under any cosign tag, so every `fetch_manifest_digest`
        // in the log is a source probe and the count is exact.
        let data = StubTransportData::new();
        let scratch = scratch_dir();
        let leaf = seed_source(&data, &source, &leaf_manifest());
        seed(&data, &source, &sbom, &[EMPTY_CONFIG, SBOM_PAYLOAD]);
        data.write().referrers.insert(
            format!("{}@{leaf}", source.repository()),
            vec![descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &sbom_bytes)],
        );

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("copy");

        assert_eq!(
            copied.referrers, 1,
            "primary discovery must be non-empty for this fixture to bite"
        );
        assert_eq!(probe_count(&data), 3, "one HEAD per suffix, unconditionally");
        assert_eq!(
            copied.cosign_tags,
            CosignTagCopy::default(),
            "and nothing was there to copy"
        );

        // Run 2 — the same non-empty discovery, plus a cosign tag under `.att`,
        // deliberately not the first suffix: a sweep that stopped at the first
        // 404 would still be green on `.sig`.
        let data = StubTransportData::new();
        let scratch = scratch_dir();
        let leaf = seed_source(&data, &source, &leaf_manifest());
        seed(&data, &source, &sbom, &[EMPTY_CONFIG, SBOM_PAYLOAD]);
        data.write().referrers.insert(
            format!("{}@{leaf}", source.repository()),
            vec![descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &sbom_bytes)],
        );
        let (_, att_bytes) = seed_cosign_tag(&data, &source, &leaf, ".att", COSIGN_TAG_PAYLOAD);

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.cosign_tags.copied, 1);
        assert_eq!(
            cosign_tag_at(&data, &target, &leaf, ".att").as_deref(),
            Some(att_bytes.as_slice()),
            "the cosign tag must travel even though the Referrers API answered"
        );
    }

    /// `--no-referrers` governs everything anchored to the leaf, cosign tags
    /// included (C-096) — and it must cost no probe at all, not merely no write.
    #[tokio::test]
    async fn no_referrers_skips_the_cosign_tags_entirely() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.cosign_tags, CosignTagCopy::default(), "nothing swept");
        assert_eq!(probe_count(&data), 0, "not even probed");
        assert!(cosign_tag_at(&data, &target, &leaf, ".sig").is_none());
    }

    /// A tag that HEADs and then cannot be fetched fails the whole copy (C-095).
    ///
    /// Same rule as a listed-but-unservable referrer, and for the same reason:
    /// the *source* view is incoherent, so nothing this run writes is
    /// trustworthy. Skipping it would leave the target holding an artifact whose
    /// signature stayed behind, reported as a complete promotion.
    ///
    /// The control is the identical fixture with the digest key also seeded,
    /// which copies — so the failure below is the absence being caught, not the
    /// fixture being unable to carry a cosign tag at all.
    #[tokio::test]
    async fn a_cosign_tag_that_heads_but_cannot_be_fetched_fails_the_copy() {
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let bytes = serde_json::to_vec_pretty(&cosign_tag_manifest(COSIGN_TAG_PAYLOAD)).expect("serialize");

        let control = StubTransportData::new();
        let control_scratch = scratch_dir();
        let control_leaf = seed_source(&control, &source, &leaf_manifest());
        seed_cosign_tag_raw(
            &control,
            &source,
            &control_leaf,
            ".sig",
            &bytes,
            &[EMPTY_CONFIG, COSIGN_TAG_PAYLOAD],
        );
        let copied = copy_leaf(
            &client_for(&control),
            &source,
            &target,
            &control_leaf,
            true,
            control_scratch.path(),
        )
        .await
        .expect("control: a servable cosign tag copies");
        assert_eq!(
            copied.cosign_tags.copied, 1,
            "control must actually carry the cosign tag"
        );

        // The real case: the TAG answers, the digest behind it does not.
        let data = StubTransportData::new();
        let scratch = scratch_dir();
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let orphan = Algorithm::Sha256.hash(&bytes);
        data.write().manifests.insert(
            cosign_tag_reference(&source, &leaf, ".sig").to_string(),
            (bytes.clone(), orphan.to_string()),
        );

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect_err("a cosign tag the source cannot serve must fail the copy");

        let rendered = error.to_string();
        assert!(
            matches!(error, ClientError::InvalidManifest(_)),
            "unexpected error: {error}"
        );
        assert!(
            rendered.contains("cannot serve it") && rendered.contains(&orphan.to_string()),
            "the failure must name the disagreement and the manifest: {rendered}"
        );
        assert!(cosign_tag_at(&data, &target, &leaf, ".sig").is_none());
    }

    /// An image-index-shaped cosign tag is refused before any push (C-097a).
    ///
    /// `blob_set` takes an `&ImageManifest` and cannot see an index's children,
    /// so a hostile source serving an index under `sha256-<hex>.sig` would
    /// otherwise land at the target naming children that were never
    /// transferred — the same defect the referrer path already refuses.
    #[tokio::test]
    async fn an_index_shaped_cosign_tag_is_refused_before_any_push() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let index = super::super::Manifest::ImageIndex(super::super::ImageIndex {
            schema_version: super::super::INDEX_SCHEMA_VERSION,
            media_type: Some(crate::media_type::MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
            manifests: Vec::new(),
            artifact_type: None,
            annotations: None,
        });
        let bytes = serde_json::to_vec(&index).expect("serialize");
        seed_cosign_tag_raw(&data, &source, &leaf, ".sig", &bytes, &[]);

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect_err("an index-shaped cosign tag must be refused");

        assert!(
            matches!(error, ClientError::InvalidManifest(ref message) if message.contains("image index")),
            "unexpected error: {error}"
        );
        assert!(
            cosign_tag_at(&data, &target, &leaf, ".sig").is_none(),
            "nothing may be pushed"
        );
    }

    /// The three destination states of one cosign tag (C-098): absent → write,
    /// identical → no-op, different → refuse *that tag* and carry on.
    ///
    /// The refusal is per-tag rather than whole-copy on purpose. A
    /// `.sig`/`.att` manifest accumulates signatures as layers within itself, so
    /// a verbatim PUT over a different manifest silently destroys every
    /// signature the target holds and the source does not — but the source view
    /// is perfectly coherent, and failing the whole copy would block the
    /// legitimate case: re-promoting onto a destination that merely holds
    /// *more* signatures than the source. So the leaf lands, `.att` lands, and
    /// `.sig` is named.
    #[tokio::test]
    async fn a_destination_cosign_tag_holding_a_different_manifest_is_refused_and_named() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let (_, sig_bytes) = seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);
        let (_, att_bytes) = seed_cosign_tag(&data, &source, &leaf, ".att", COSIGN_TAG_PAYLOAD);

        // The target already holds a DIFFERENT `.sig` — the shape of a
        // destination carrying a signature the source never had.
        let occupier = serde_json::to_vec(&cosign_tag_manifest(OTHER_COSIGN_TAG_PAYLOAD)).expect("serialize");
        let occupier_digest = Algorithm::Sha256.hash(&occupier);
        data.write().manifests.insert(
            cosign_tag_reference(&target, &leaf, ".sig").to_string(),
            (occupier.clone(), occupier_digest.to_string()),
        );

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("a cosign tag conflict must not fail the copy");

        assert_eq!(
            copied.cosign_tags.conflicts,
            vec![crate::tag::cosign_tag(&leaf, ".sig")],
            "the refusal must name the tag it refused"
        );
        assert_eq!(
            cosign_tag_at(&data, &target, &leaf, ".sig").as_deref(),
            Some(occupier.as_slice()),
            "the target's own signature must survive untouched"
        );
        assert_ne!(
            occupier, sig_bytes,
            "the fixture must be a genuinely different manifest"
        );
        assert_eq!(copied.cosign_tags.copied, 1, "the other cosign tag still lands");
        assert_eq!(
            cosign_tag_at(&data, &target, &leaf, ".att").as_deref(),
            Some(att_bytes.as_slice())
        );
        assert!(
            pushed_manifest(&data, &target, &leaf).is_some(),
            "and so does the leaf: the conflict is local to one tag"
        );
    }

    /// A destination already serving the identical cosign tag is a no-op, not a
    /// conflict and not a re-push (C-098, "same digest → the copy proceeds").
    #[tokio::test]
    async fn a_destination_cosign_tag_holding_the_same_manifest_is_a_no_op() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let (cosign_tag_digest, cosign_tag_bytes) = seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);
        data.write().manifests.insert(
            cosign_tag_reference(&target, &leaf, ".sig").to_string(),
            (cosign_tag_bytes.clone(), cosign_tag_digest.to_string()),
        );
        data.write().calls.clear();

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.cosign_tags.copied, 1, "counted: the target does serve it");
        assert!(copied.cosign_tags.conflicts.is_empty());
        assert!(
            !data
                .read()
                .calls
                .iter()
                .any(|c| c.starts_with("push_blob:")
                    && c.contains(&Algorithm::Sha256.hash(COSIGN_TAG_PAYLOAD).to_string())),
            "an identical cosign tag must cost no transfer, calls: {:?}",
            data.read().calls
        );
    }

    /// The read-back after the PUT (`transport.rs`'s
    /// `append_referrer_fallback_index` documents the same pattern and the same
    /// limit): there is **no conditional manifest PUT anywhere in the OCI
    /// distribution spec**, so the pre-push absence check is optimistic, not
    /// atomic. Two concurrent copies can both see the tag absent, and the later
    /// PUT clobbers the earlier one — recreating the accumulation loss C-098
    /// exists to prevent. Reading the tag back and demanding *our own* digest is
    /// what turns that into a reported conflict.
    ///
    /// The fixture models the clobber as "the target does not serve back what it
    /// accepted", which is the other half of the same match arm — the stub
    /// cannot express a third party writing between our PUT and our read. What
    /// is proven here is that the read-back exists and that its failure becomes
    /// a conflict rather than a counted success; what is *not* proven is the
    /// interleaving itself. Two writers converge, three need not: that limit is
    /// inherited from the pattern, not fixed here.
    #[tokio::test]
    async fn a_cosign_tag_the_target_does_not_serve_back_is_reported_as_a_conflict() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        seed_cosign_tag(&data, &source, &leaf, ".sig", COSIGN_TAG_PAYLOAD);
        // Accepts every PUT and stores none of it.
        data.write().capture_pushes = false;

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect("the copy continues; the cosign tag is reported");

        assert_eq!(
            copied.cosign_tags.conflicts,
            vec![crate::tag::cosign_tag(&leaf, ".sig")],
            "a PUT whose read-back does not answer our digest is a conflict, not a success"
        );
        assert_eq!(copied.cosign_tags.copied, 0);
    }

    #[tokio::test]
    async fn leaf_manifest_bytes_survive_the_copy_verbatim() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let non_canonical = serde_json::to_vec_pretty(&leaf_manifest()).expect("serialize");
        let leaf = seed_raw(&data, &source, &non_canonical, &[CONFIG_BLOB, LAYER_BLOB]);

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.digest, leaf, "the digest must not move");
        let target_bytes = pushed_manifest(&data, &target, &leaf).expect("target manifest");
        assert_eq!(target_bytes, non_canonical, "the bytes must survive verbatim");
        assert_ne!(
            non_canonical,
            serde_json::to_vec(&leaf_manifest()).expect("serialize"),
            "the fixture must differ from what a re-serialising copy would emit, \
             or the assertion above cannot fail"
        );
        assert_eq!(copied.size, non_canonical.len() as i64);
    }

    /// Both blobs have to move, and each has to move exactly once.
    #[tokio::test]
    async fn every_referenced_blob_is_uploaded_once() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.blobs.uploaded, 2, "config plus one layer");
        assert_eq!(copied.blobs.present, 0);
        assert_eq!(copied.blobs.mounted, 0);
        let calls = data.read().calls.clone();
        for blob in [CONFIG_BLOB, LAYER_BLOB] {
            let digest = Algorithm::Sha256.hash(blob).to_string();
            assert_eq!(
                calls.iter().filter(|c| *c == &format!("push_blob:{digest}")).count(),
                1,
                "blob {digest} pushed exactly once, calls: {calls:?}"
            );
        }
    }

    /// A second copy must cost nothing: the blobs are already there, and the
    /// engine has to notice rather than re-uploading them.
    #[tokio::test]
    async fn a_second_copy_uploads_nothing() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let client = client_for(&data);

        copy_leaf(&client, &source, &target, &leaf, false, scratch.path())
            .await
            .expect("first");
        data.write().calls.clear();
        let second = copy_leaf(&client, &source, &target, &leaf, false, scratch.path())
            .await
            .expect("second");

        assert_eq!(second.blobs.present, 2);
        assert_eq!(second.blobs.uploaded, 0);
        assert!(
            !data.read().calls.iter().any(|c| c.starts_with("push_blob:")),
            "no blob re-uploaded, calls: {:?}",
            data.read().calls
        );
    }

    /// Cross-repository mount is a same-registry facility. Asking for it across
    /// registries is not merely useless — the mount source names a repository on
    /// the target's host, so a registry that answered would serve the wrong blob.
    #[tokio::test]
    async fn mount_is_attempted_within_a_registry_and_never_across_one() {
        let scratch = scratch_dir();
        for (source_registry, target_registry, expect_mount) in [
            ("registry.example.com", "registry.example.com", true),
            ("dev.example.com", "prod.example.com", false),
        ] {
            let data = StubTransportData::new();
            let source = identifier(source_registry, "team/demo");
            let target = identifier(target_registry, "team/promoted");
            let leaf = seed_source(&data, &source, &leaf_manifest());

            copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
                .await
                .expect("copy");

            assert_eq!(
                !data.read().mount_calls.is_empty(),
                expect_mount,
                "{source_registry} -> {target_registry}"
            );
        }
    }

    /// An accepted mount must replace the transfer, not precede it.
    #[tokio::test]
    async fn an_accepted_mount_skips_the_upload() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("registry.example.com", "team/demo");
        let target = identifier("registry.example.com", "team/promoted");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        data.write().mount_results = vec![
            Ok(crate::client::MountOutcome::Mounted),
            Ok(crate::client::MountOutcome::Mounted),
        ];

        let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect("copy");

        assert_eq!(copied.blobs.mounted, 2);
        assert_eq!(copied.blobs.uploaded, 0);
        assert!(!data.read().calls.iter().any(|c| c.starts_with("push_blob:")));
    }

    /// An image index is a mutable per-platform set, not content. Byte-copying
    /// one would delete every target platform the source lacks, so the engine
    /// refuses it — and refuses it before writing anything.
    #[tokio::test]
    async fn an_image_index_source_is_refused_before_any_write() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let index = super::super::Manifest::ImageIndex(super::super::ImageIndex {
            schema_version: super::super::INDEX_SCHEMA_VERSION,
            media_type: Some(crate::media_type::MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
            manifests: Vec::new(),
            artifact_type: None,
            annotations: None,
        });
        let digest = seed_source(&data, &source, &index);

        let error = copy_leaf(&client_for(&data), &source, &target, &digest, false, scratch.path())
            .await
            .expect_err("an index must be refused");

        assert!(
            matches!(error, ClientError::InvalidManifest(ref message) if message.contains("image index")),
            "unexpected error: {error}"
        );
        let calls = data.read().calls.clone();
        assert!(
            !calls.iter().any(|c| c.starts_with("push_")),
            "nothing may be written, calls: {calls:?}"
        );
    }

    /// A source serving bytes that do not hash to the digest asked for is the
    /// registry lying about content (CWE-345). The copy must stop there rather
    /// than relaying the bytes onward under a digest they do not have.
    #[tokio::test]
    async fn a_source_digest_mismatch_stops_the_copy() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());

        // Same key, different bytes: the registry now serves content that does not
        // match the digest it is filed under.
        let key = canonical(&source.without_tag().clone_with_digest(leaf.clone())).to_string();
        let tampered = serde_json::to_vec(&leaf_manifest()).map(|mut bytes| {
            bytes.extend_from_slice(b"   ");
            bytes
        });
        data.write()
            .manifests
            .insert(key, (tampered.expect("serialize"), leaf.to_string()));

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect_err("a mismatch must fail");
        assert!(
            matches!(error, ClientError::DigestMismatch { .. }),
            "unexpected error: {error}"
        );
        assert!(
            pushed_manifest(&data, &target, &leaf).is_none(),
            "nothing may reach the target"
        );
    }

    /// A source may answer a request for one digest with a manifest that is
    /// perfectly self-consistent and simply *not the one asked for*. The fetch
    /// cannot catch it — checking bytes against the digest the registry filed
    /// them under proves consistency, not identity — so the copy has to.
    ///
    /// Left unchecked this is not a failed copy but a wrong one: the substituted
    /// manifest reaches the target while the caller merges the requested digest
    /// into the target's index, leaving an index entry that names a manifest
    /// nobody uploaded, reported as a success (CWE-345).
    #[tokio::test]
    async fn a_manifest_served_under_the_wrong_digest_is_refused() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let requested = seed_source(&data, &source, &leaf_manifest());

        // A second, entirely valid manifest filed under the digest-addressed key
        // of the first. It names the *same* blobs deliberately: every one is
        // already at the source, so without the identity check this copy runs to
        // completion and reports success — which is the failure being tested. A
        // substitute naming an unseeded blob would trip a different guard
        // downstream and prove nothing about this one.
        let substitute = super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some("application/vnd.example.substitute".to_string()),
            config: descriptor("application/vnd.ocx.package.metadata.v1+json", CONFIG_BLOB),
            layers: vec![descriptor(crate::media_type::MEDIA_TYPE_TAR_GZ, LAYER_BLOB)],
            ..Default::default()
        });
        let substitute_bytes = serde_json::to_vec(&substitute).expect("serialize");
        let substitute_digest = Algorithm::Sha256.hash(&substitute_bytes);
        assert_ne!(
            substitute_digest, requested,
            "the substitute must be a different manifest"
        );
        let key = canonical(&source.without_tag().clone_with_digest(requested.clone())).to_string();
        data.write()
            .manifests
            .insert(key, (substitute_bytes, substitute_digest.to_string()));

        let error = copy_leaf(&client_for(&data), &source, &target, &requested, false, scratch.path())
            .await
            .expect_err("a substituted manifest must be refused");

        match error {
            ClientError::DigestMismatch { expected, actual } => {
                assert_eq!(expected, requested.to_string(), "the error names what was asked for");
                assert_eq!(actual, substitute_digest.to_string(), "and what arrived instead");
            }
            other => panic!("unexpected error: {other}"),
        }
        let calls = data.read().calls.clone();
        assert!(
            !calls.iter().any(|c| c.starts_with("push_")),
            "nothing may reach the target, calls: {calls:?}"
        );
    }

    /// A blob whose bytes do not hash to the digest its descriptor names must
    /// never reach the target, and the copy must say so *before* the upload.
    ///
    /// The target would reject the mismatch on its own — but only after the whole
    /// blob has crossed the wire, and it would attribute the fault to us rather
    /// than to the source registry that served the wrong bytes (CWE-345). The
    /// content is the same length as the descriptor declares, so the read is
    /// complete: this is a content failure and must not be reported as a
    /// truncated transfer.
    #[tokio::test]
    async fn a_spooled_blob_that_rehashes_wrong_never_reaches_the_target() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());

        let layer_digest = Algorithm::Sha256.hash(LAYER_BLOB).to_string();
        let corrupted: Vec<u8> = LAYER_BLOB.iter().map(|byte| byte ^ 0x20).collect();
        assert_eq!(corrupted.len(), LAYER_BLOB.len(), "same length, different content");
        data.write().blobs.insert(layer_digest.clone(), corrupted);

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect_err("a corrupted blob must be refused");

        match error {
            ClientError::DigestMismatch { expected, .. } => {
                assert_eq!(expected, layer_digest, "the error names the blob that was asked for");
            }
            other => panic!("unexpected error: {other}"),
        }
        let calls = data.read().calls.clone();
        assert!(
            !calls.iter().any(|c| c == &format!("push_blob:{layer_digest}")),
            "the corrupted blob must not be uploaded, calls: {calls:?}"
        );
        assert!(
            pushed_manifest(&data, &target, &leaf).is_none(),
            "and the manifest naming it must not be published"
        );
    }

    /// A descriptor's declared size is a claim by the source, and the spool is
    /// sized from it. An absurd claim is refused before a byte is fetched, so
    /// the ceiling costs one comparison rather than a filled filesystem.
    #[tokio::test]
    async fn a_blob_declaring_an_absurd_size_is_refused_before_it_is_fetched() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let mut oversized = descriptor(crate::media_type::MEDIA_TYPE_TAR_GZ, LAYER_BLOB);
        oversized.size = i64::MAX;
        let manifest = super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            config: descriptor("application/vnd.ocx.package.metadata.v1+json", CONFIG_BLOB),
            layers: vec![oversized],
            ..Default::default()
        });
        let leaf = seed_source(&data, &source, &manifest);

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect_err("an over-declared blob must be refused");

        assert!(
            matches!(error, ClientError::LayerSizeExceeded { declared, .. } if declared == i64::MAX),
            "unexpected error: {error}"
        );
        let calls = data.read().calls.clone();
        assert!(
            !calls.iter().any(|c| c.starts_with("pull_blob")),
            "the refusal must precede the fetch, calls: {calls:?}"
        );
    }

    /// A blob set too large to traverse is an error, not a truncated success.
    ///
    /// The distinction is the whole point of the cap being typed: a copy that
    /// stopped at the ceiling and exited zero would leave the target holding a
    /// manifest naming blobs that were never uploaded.
    #[tokio::test]
    async fn a_manifest_naming_more_blobs_than_the_cap_is_refused() {
        let scratch = scratch_dir();

        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        // One past the ceiling once the config is counted.
        let layers = (0..MAX_BLOBS_PER_MANIFEST)
            .map(|n| descriptor(crate::media_type::MEDIA_TYPE_TAR_GZ, format!("layer {n}").as_bytes()))
            .collect();
        let manifest = super::super::Manifest::Image(super::super::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            config: descriptor("application/vnd.ocx.package.metadata.v1+json", CONFIG_BLOB),
            layers,
            ..Default::default()
        });
        let leaf = seed_source(&data, &source, &manifest);

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, false, scratch.path())
            .await
            .expect_err("an over-cap blob set must be refused");

        match &error {
            ClientError::TraversalLimitExceeded {
                limit_kind,
                limit,
                actual,
                ..
            } => {
                assert_eq!(*limit_kind, TraversalLimit::BlobsPerManifest);
                assert_eq!(*limit, MAX_BLOBS_PER_MANIFEST);
                assert_eq!(*actual, MAX_BLOBS_PER_MANIFEST + 1, "config plus every layer");
            }
            other => panic!("unexpected error: {other}"),
        }
        let calls = data.read().calls.clone();
        assert!(
            !calls
                .iter()
                .any(|c| c.starts_with("push_") || c.starts_with("head_blob")),
            "the refusal must precede every transfer, calls: {calls:?}"
        );
    }

    /// A signature is a referrer of the leaf; a signature over an SBOM is a
    /// referrer of a referrer. Both have to travel, or verification at the
    /// target reports an unsigned artifact.
    #[tokio::test]
    async fn referrers_are_copied_recursively_and_only_when_asked() {
        for include in [false, true] {
            let data = StubTransportData::new();
            let scratch = scratch_dir();
            let source = identifier("dev.example.com", "team/demo");
            let target = identifier("prod.example.com", "team/demo");
            let leaf = seed_source(&data, &source, &leaf_manifest());

            // The SBOM refers to the leaf; the signature refers to the SBOM.
            let sbom = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
            let sbom_digest = seed(&data, &source, &sbom, &[EMPTY_CONFIG, SBOM_PAYLOAD]);
            let signature = referrer_manifest("application/vnd.dev.sigstore.bundle.v0.3+json", SIGNATURE_PAYLOAD);
            let signature_digest = seed(&data, &source, &signature, &[EMPTY_CONFIG, SIGNATURE_PAYLOAD]);
            {
                let repository = source.repository().to_string();
                let mut inner = data.write();
                inner.referrers.insert(
                    format!("{repository}@{leaf}"),
                    vec![descriptor(
                        MEDIA_TYPE_OCI_IMAGE_MANIFEST,
                        &serde_json::to_vec(&sbom).unwrap(),
                    )],
                );
                assert_eq!(
                    inner.referrers.values().flatten().next().map(|d| d.digest.clone()),
                    Some(sbom_digest.to_string()),
                    "the referrer descriptor must name the manifest that was seeded"
                );
                inner.referrers.insert(
                    format!("{repository}@{sbom_digest}"),
                    vec![descriptor(
                        MEDIA_TYPE_OCI_IMAGE_MANIFEST,
                        &serde_json::to_vec(&signature).unwrap(),
                    )],
                );
            }
            let copied = copy_leaf(&client_for(&data), &source, &target, &leaf, include, scratch.path())
                .await
                .expect("copy");

            // Named before counted, and in that order deliberately: a count of
            // two is equally what copying the SBOM twice produces, or the SBOM
            // plus some third manifest, neither of which is the property under
            // test. The signature is the one only a *recursive* walk reaches, so
            // asserting it by digest is what separates depth 2 from depth 1 —
            // and asserting it first is what makes it the assertion that fires.
            for (label, digest) in [("sbom", &sbom_digest), ("signature", &signature_digest)] {
                assert_eq!(
                    pushed_manifest(&data, &target, digest).is_some(),
                    include,
                    "{label} at the target, include_referrers = {include}"
                );
            }
            let expected = if include { 2 } else { 0 };
            assert_eq!(copied.referrers, expected, "include_referrers = {include}");
        }
    }

    /// A registry with no Referrers API cannot be asked to hold a signature, and
    /// the copy has to say so rather than quietly promoting an unsigned artifact.
    #[tokio::test]
    async fn a_registry_without_the_referrers_api_fails_the_copy() {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        data.write().referrers_unsupported = true;

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect_err("referrers must be required once asked for");
        assert!(
            matches!(error, ClientError::ReferrersUnsupported { .. }),
            "unexpected error: {error}"
        );
    }

    /// A referrer the source lists but cannot serve fails the copy.
    ///
    /// The failure mode this rules out is the quiet one: skip it, exit zero, and
    /// the target holds an artifact whose Sigstore bundle stayed behind, reported
    /// as a complete promotion with the loss visible only in a log line `--quiet`
    /// suppresses (PKG-11).
    ///
    /// The positive control is the same fixture with the referrer actually seeded,
    /// which succeeds and copies it — so the failure below is the absence being
    /// caught, not the fixture being unable to copy a referrer at all.
    #[tokio::test]
    async fn a_referrer_listed_but_not_servable_fails_the_copy() {
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let sbom = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
        let sbom_bytes = serde_json::to_vec(&sbom).unwrap();

        // Control: the referrer is listed AND seeded, so the copy carries it.
        let control = StubTransportData::new();
        let control_scratch = scratch_dir();
        let control_leaf = seed_source(&control, &source, &leaf_manifest());
        let control_sbom = seed(&control, &source, &sbom, &[EMPTY_CONFIG, SBOM_PAYLOAD]);
        control.write().referrers.insert(
            format!("{}@{control_leaf}", source.repository()),
            vec![descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &sbom_bytes)],
        );
        let copied = copy_leaf(
            &client_for(&control),
            &source,
            &target,
            &control_leaf,
            true,
            control_scratch.path(),
        )
        .await
        .expect("control: a listed and servable referrer copies");
        assert_eq!(copied.referrers, 1, "control must actually copy the referrer");
        assert!(
            pushed_manifest(&control, &target, &control_sbom).is_some(),
            "control must land the referrer at the target"
        );

        // The real case: listed, never seeded. Same descriptor, same digest.
        let data = StubTransportData::new();
        let scratch = scratch_dir();
        let leaf = seed_source(&data, &source, &leaf_manifest());
        data.write().referrers.insert(
            format!("{}@{leaf}", source.repository()),
            vec![descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &sbom_bytes)],
        );

        let error = copy_leaf(&client_for(&data), &source, &target, &leaf, true, scratch.path())
            .await
            .expect_err("a referrer the source cannot serve must fail the copy");
        let rendered = error.to_string();
        assert!(
            matches!(error, ClientError::InvalidManifest(_)),
            "unexpected error: {error}"
        );
        assert!(
            rendered.contains("cannot serve it"),
            "the failure must name the disagreement, not just the digest: {rendered}"
        );
    }

    /// A source registry with no OCI 1.1 Referrers API keeps its referrers on
    /// the `<algorithm>-<encoded>` fallback tag — which is exactly where OCX's
    /// own `sign` and `attest` write them. Reading the source through the
    /// verdict-shaped `list_referrers` turned that into exit 82 naming the
    /// SOURCE, dropping every fallback-tag signature on the floor. The verdict
    /// belongs to `ensure_target_serves_referrers`, on the target.
    ///
    /// `Transfer` is built directly rather than driving this through
    /// `copy_leaf`: `StubTransportData::referrers_unsupported` is global, so
    /// `copy_leaf` fails first — correctly — on the TARGET probe, a behaviour
    /// `a_registry_without_the_referrers_api_fails_the_copy` already pins.
    ///
    /// The same global flag also refuses the stub's `push_referrer_manifest`,
    /// so a fallback-listed referrer cannot complete a copy through this double
    /// without editing it. The strongest observable that IS reachable is the
    /// listed-but-unservable refusal: it names the descriptor, and the only
    /// place that descriptor exists is the fallback tag. The control below —
    /// the same fixture served through a working Referrers API — is what stops
    /// that reading from being vacuous, by copying a referrer end to end.
    #[tokio::test]
    async fn a_source_without_the_referrers_api_is_read_through_the_fallback_tag() {
        let source = identifier("dev.example.com", "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let sbom = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
        let sbom_bytes = serde_json::to_vec(&sbom).expect("serialize");
        let sbom_descriptor = descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &sbom_bytes);

        // Control: the Referrers API answers and the referrer is servable, so
        // the copy carries it all the way to the target.
        let control = StubTransportData::new();
        let control_scratch = scratch_dir();
        let control_leaf = seed_source(&control, &source, &leaf_manifest());
        let control_sbom = seed(&control, &source, &sbom, &[EMPTY_CONFIG, SBOM_PAYLOAD]);
        control.write().referrers.insert(
            format!("{}@{control_leaf}", source.repository()),
            vec![sbom_descriptor.clone()],
        );
        let control_client = client_for(&control);
        let control_transfer = Transfer {
            client: &control_client,
            source: &source,
            target: &target,
            scratch: control_scratch.path(),
            lookup: None,
            source_gone: std::sync::Once::new(),
        };
        assert_eq!(
            control_transfer
                .copy_referrers(&control_leaf, 0, &mut BTreeSet::new())
                .await
                .expect("control: a listed, servable referrer copies"),
            1,
            "control must actually copy the referrer"
        );
        assert!(
            pushed_manifest(&control, &target, &control_sbom).is_some(),
            "control must land the referrer at the target"
        );

        // The real case: no Referrers API, and the referrer listed ONLY on the
        // fallback tag — never in the stub's referrers map.
        let data = StubTransportData::new();
        let scratch = scratch_dir();
        let leaf = seed_source(&data, &source, &leaf_manifest());
        {
            let index = crate::ImageIndex {
                schema_version: crate::INDEX_SCHEMA_VERSION,
                media_type: Some(crate::media_type::MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
                manifests: vec![crate::ImageIndexEntry {
                    media_type: sbom_descriptor.media_type.clone(),
                    digest: sbom_descriptor.digest.clone(),
                    size: sbom_descriptor.size,
                    platform: None,
                    annotations: None,
                    artifact_type: sbom_descriptor.artifact_type.clone(),
                }],
                artifact_type: None,
                annotations: None,
            };
            let bytes = serde_json::to_vec(&index).expect("serialize the fallback index");
            let key =
                crate::client::sibling_tag_reference(&canonical(&source), crate::tag::referrer_fallback_tag(&leaf))
                    .to_string();
            let digest = Algorithm::Sha256.hash(&bytes).to_string();
            data.write().manifests.insert(key, (bytes, digest));
        }
        data.write().referrers_unsupported = true;

        let client = client_for(&data);
        let transfer = Transfer {
            client: &client,
            source: &source,
            target: &target,
            scratch: scratch.path(),
            lookup: None,
            source_gone: std::sync::Once::new(),
        };
        let error = transfer
            .copy_referrers(&leaf, 0, &mut BTreeSet::new())
            .await
            .expect_err("the fallback-listed referrer is deliberately left unseeded");

        assert!(
            !matches!(error, ClientError::ReferrersUnsupported { .. }),
            "reading the SOURCE must never raise the referrers verdict: {error}"
        );
        let rendered = error.to_string();
        assert!(
            rendered.contains(&sbom_descriptor.digest),
            "the refusal must name the descriptor the fallback tag listed, or the tag was never read: {rendered}"
        );
        assert!(
            rendered.contains("cannot serve it"),
            "the walk must have reached the referrer fetch: {rendered}"
        );
    }

    // ── blob lookup as the source ────────────────────────────────────────

    const LOOKUP_REGISTRY: &str = "dev.example.com";

    /// A blob directory holding the leaf, its blobs and one referrer with its blobs, as an export lays them out.
    /// The stub registry is seeded with none of it.
    fn export_dir(complete_referrers: bool) -> (tempfile::TempDir, Digest, Digest) {
        export_dir_with(complete_referrers, true)
    }

    /// As [`export_dir`]; `anchored` false leaves the referrer manifest without a `subject`, as a planted entry would.
    fn export_dir_with(complete_referrers: bool, anchored: bool) -> (tempfile::TempDir, Digest, Digest) {
        export_dir_referrer(complete_referrers, |leaf_bytes| {
            let mut manifest = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
            if let (true, super::super::Manifest::Image(image)) = (anchored, &mut manifest) {
                image.subject = Some(descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, leaf_bytes));
            }
            manifest
        })
    }

    /// As [`export_dir`], with the one listed referrer built by `build` from the leaf's bytes.
    fn export_dir_referrer(
        complete_referrers: bool,
        build: impl FnOnce(&[u8]) -> super::super::Manifest,
    ) -> (tempfile::TempDir, Digest, Digest) {
        use crate::blob_lookup::test_support::put_blob;

        let dir = tempfile::tempdir().expect("blob dir");
        let leaf_bytes = serde_json::to_vec_pretty(&leaf_manifest()).expect("serialize");
        let leaf = put_blob(dir.path(), LOOKUP_REGISTRY, &leaf_bytes);
        put_blob(dir.path(), LOOKUP_REGISTRY, CONFIG_BLOB);
        put_blob(dir.path(), LOOKUP_REGISTRY, LAYER_BLOB);

        let referrer_bytes = serde_json::to_vec_pretty(&build(&leaf_bytes)).expect("serialize");
        let referrer = put_blob(dir.path(), LOOKUP_REGISTRY, &referrer_bytes);
        put_blob(dir.path(), LOOKUP_REGISTRY, EMPTY_CONFIG);
        put_blob(dir.path(), LOOKUP_REGISTRY, SBOM_PAYLOAD);
        let listed = Referrer::of_manifest(&referrer, &referrer_bytes);
        list_in(dir.path(), &leaf, vec![listed], complete_referrers);
        // An export writes a list for every manifest whose referrers it asked for.
        list_in(dir.path(), &referrer, Vec::new(), complete_referrers);
        (dir, leaf, referrer)
    }

    /// Writes the whole list of `subject`, keeping what it already names.
    fn list_in(root: &Path, subject: &Digest, entries: Vec<Referrer>, complete: bool) {
        let mut list = ReferrerList::read(root, LOOKUP_REGISTRY, subject).expect("list");
        list.join(entries);
        list.complete = complete;
        list.write(root, LOOKUP_REGISTRY, subject).expect("list");
    }

    fn lookup_client(data: &StubTransportData, dir: &Path) -> Client {
        let lookup = crate::blob_lookup::BlobLookup::new(vec![dir.to_path_buf()], None);
        client_for(data).with_blob_lookup(std::sync::Arc::new(lookup))
    }

    /// The source registry holds nothing: every byte the target receives came from the blob directory, and the
    /// stub records no read against the source.
    #[tokio::test]
    async fn digest_source_from_lookup() {
        let scratch = scratch_dir();
        let (dir, leaf, _) = export_dir(true);
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");

        let copied = copy_leaf(
            &lookup_client(&data, dir.path()),
            &source,
            &target,
            &leaf,
            true,
            scratch.path(),
        )
        .await
        .expect("copy from the blob directory");

        assert_eq!(copied.digest, leaf);
        assert_eq!(copied.blobs.uploaded, 2, "the leaf's config and layer");
        assert_eq!(copied.referrers, 1);
        assert!(
            pushed_manifest(&data, &target, &leaf).is_some(),
            "the leaf lands at the target"
        );
        let calls = data.read().calls.clone();
        assert!(
            !calls.iter().any(|call| call == "pull_manifest_raw"),
            "no manifest is read from the source registry: {calls:?}"
        );
        assert!(
            !calls.iter().any(|call| call.starts_with("pull_blob_streaming")),
            "no blob is downloaded from the source: {calls:?}"
        );
    }

    /// A list names a manifest that does not anchor to the leaf: it is not republished.
    #[tokio::test]
    async fn listed_unanchored_referrer_is_skipped() {
        let scratch = scratch_dir();
        let (dir, leaf, _) = export_dir_with(true, false);
        let data = StubTransportData::new();
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");

        let copied = copy_leaf(
            &lookup_client(&data, dir.path()),
            &source,
            &target,
            &leaf,
            true,
            scratch.path(),
        )
        .await
        .expect("copy from the blob directory");
        assert_eq!(copied.referrers, 0, "a referrer with no subject is dropped");
    }

    async fn copy_from_export(dir: &Path, leaf: &Digest) -> Result<LeafCopy, ClientError> {
        let scratch = scratch_dir();
        let data = StubTransportData::new();
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        copy_leaf(&lookup_client(&data, dir), &source, &target, leaf, true, scratch.path()).await
    }

    /// An anchored referrer without `artifactType` is typed by its config media type, as the import side reads it.
    #[tokio::test]
    async fn listed_referrer_typed_by_config_media_type_is_copied() {
        let (dir, leaf, _) = export_dir_referrer(true, |leaf_bytes| {
            let mut manifest = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
            if let super::super::Manifest::Image(image) = &mut manifest {
                image.subject = Some(descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, leaf_bytes));
                image.artifact_type = None;
            }
            manifest
        });
        let copied = copy_from_export(dir.path(), &leaf).await.expect("copy");
        assert_eq!(
            copied.referrers, 1,
            "the config media type stands in for the artifact type"
        );
    }

    /// With neither `artifactType` nor a config media type there is no type at all: dropped.
    #[tokio::test]
    async fn listed_referrer_without_any_type_is_skipped() {
        let (dir, leaf, _) = export_dir_referrer(true, |leaf_bytes| {
            let mut manifest = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
            if let super::super::Manifest::Image(image) = &mut manifest {
                image.subject = Some(descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, leaf_bytes));
                image.artifact_type = None;
                image.config.media_type = String::new();
            }
            manifest
        });
        let copied = copy_from_export(dir.path(), &leaf).await.expect("copy");
        assert_eq!(copied.referrers, 0);
    }

    /// A list may name an image index; it is dropped, never republished.
    #[tokio::test]
    async fn listed_image_index_referrer_is_skipped() {
        let (dir, leaf, _) = export_dir_referrer(true, |_| {
            super::super::Manifest::ImageIndex(super::super::ImageIndex {
                schema_version: super::super::INDEX_SCHEMA_VERSION,
                media_type: Some(crate::media_type::MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
                manifests: Vec::new(),
                artifact_type: Some("application/spdx+json".to_string()),
                annotations: None,
            })
        });
        let copied = copy_from_export(dir.path(), &leaf).await.expect("copy");
        assert_eq!(copied.referrers, 0);
    }

    /// Unanchored entries are dropped before the cap, so enough of them cannot crowd out a real referrer.
    #[tokio::test]
    async fn referrer_cap_counts_only_what_survives_the_filter() {
        use crate::blob_lookup::test_support::put_blob;

        let (dir, leaf, _) = export_dir(true);
        let mut noisy = Vec::new();
        for noise in 0..=crate::blob_lookup::MAX_REFERRERS_PER_SUBJECT {
            let mut manifest = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
            if let super::super::Manifest::Image(image) = &mut manifest {
                image.annotations = Some([("noise".to_string(), noise.to_string())].into());
            }
            let bytes = serde_json::to_vec_pretty(&manifest).expect("serialize");
            let digest = put_blob(dir.path(), LOOKUP_REGISTRY, &bytes);
            noisy.push(Referrer::of_manifest(&digest, &bytes));
        }
        list_in(dir.path(), &leaf, noisy, true);
        let copied = copy_from_export(dir.path(), &leaf).await.expect("copy");
        assert_eq!(copied.referrers, 1, "only the anchored referrer counts against the cap");
    }

    /// A bad entry of an attached directory costs itself: the good one beside it is copied, the copy succeeds, and the
    /// source is not asked for a manifest only that directory names.
    #[tokio::test]
    async fn a_bad_stored_entry_does_not_end_the_copy() {
        use crate::blob_lookup::test_support::{put_blob, put_blob_as};

        let (dir, leaf, good) = export_dir(true);
        let named = |manifest: &str| Referrer::of_manifest(&crate::Algorithm::Sha256.hash(manifest.as_bytes()), b"{}");
        let subject =
            format!(r#""subject":{{"mediaType":"{MEDIA_TYPE_OCI_IMAGE_MANIFEST}","digest":"{leaf}","size":1}}"#);
        let config = |digest: &str| {
            format!(
                r#"{{"schemaVersion":2,"artifactType":"application/x","config":{{"mediaType":"application/x","digest":"{digest}","size":2}},"layers":[],{subject}}}"#
            )
        };
        let stored = [
            format!("{{{subject}}}"),
            config("no digest"),
            config(&crate::Algorithm::Sha256.hash(b"absent").to_string()),
            r#"{"schemaVersion":2,"manifests":[]}"#.to_owned(),
        ];
        let damaged_blob = crate::Algorithm::Sha256.hash(b"ok");
        put_blob_as(dir.path(), LOOKUP_REGISTRY, &damaged_blob, b"no");
        let names_damaged = config(&damaged_blob.to_string());
        for manifest in stored.iter().chain([&names_damaged]) {
            put_blob(dir.path(), LOOKUP_REGISTRY, manifest.as_bytes());
        }
        let damaged = crate::Algorithm::Sha256.hash(b"a referrer");
        put_blob_as(dir.path(), LOOKUP_REGISTRY, &damaged, b"other bytes");
        let mut entries: Vec<Referrer> = stored.iter().map(|manifest| named(manifest)).collect();
        entries.extend([named(&names_damaged), Referrer::of_manifest(&damaged, b"{}")]);
        // The last one of `stored` is an image index, which a cosign tag can name too.
        let index = entries[3].clone().with_tags([crate::tag::cosign_tag(&leaf, ".sig")]);
        entries[3] = index;
        list_in(dir.path(), &leaf, entries, true);
        let data = StubTransportData::new();
        data.write().capture_pushes = true;

        let copied = copy_over(&data, dir.path(), &leaf).await.expect("copy");

        assert_eq!(copied.referrers, 1);
        assert_eq!(copied.cosign_tags, CosignTagCopy::default());
        assert!(pushed_manifest(&data, &release(), &good).is_some());
        let calls = data.read().calls.clone();
        assert!(!calls.iter().any(|call| call == "pull_manifest_raw"), "{calls:?}");
    }

    /// Junk a cache writer can plant under a true subject digest: a servable self-anchored referrer, a name nothing
    /// serves and a name of a cached blob that is no manifest. None is read.
    #[tokio::test]
    async fn referrers_planted_in_the_cache_are_never_copied() {
        use crate::blob_lookup::test_support::put_blob;

        let cache = tempfile::tempdir().expect("cache dir");
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let leaf_bytes = serde_json::to_vec(&leaf_manifest()).expect("serialize");

        let mut manifest = referrer_manifest("application/spdx+json", SBOM_PAYLOAD);
        if let super::super::Manifest::Image(image) = &mut manifest {
            image.subject = Some(descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &leaf_bytes));
        }
        let referrer_bytes = serde_json::to_vec(&manifest).expect("serialize");
        let anchored = put_blob(cache.path(), LOOKUP_REGISTRY, &referrer_bytes);
        put_blob(cache.path(), LOOKUP_REGISTRY, EMPTY_CONFIG);
        put_blob(cache.path(), LOOKUP_REGISTRY, SBOM_PAYLOAD);
        let missing = crate::Algorithm::Sha256.hash(b"nothing serves this");
        let not_a_manifest = put_blob(cache.path(), LOOKUP_REGISTRY, b"not a manifest");
        let planted = [&anchored, &missing, &not_a_manifest].map(|name| Referrer::of_manifest(name, &referrer_bytes));
        list_in(cache.path(), &leaf, planted.to_vec(), true);
        let lookup = crate::blob_lookup::BlobLookup::new(
            Vec::new(),
            Some(crate::blob_lookup::BlobCacheDir::at(cache.path().to_path_buf())),
        );
        let client = client_for(&data).with_blob_lookup(std::sync::Arc::new(lookup));
        let scratch = scratch_dir();

        let copied = copy_leaf(&client, &source, &target, &leaf, true, scratch.path())
            .await
            .expect("planted names never fail a copy");

        assert_eq!(copied.referrers, 0);
        assert!(pushed_manifest(&data, &target, &anchored).is_none());
    }

    /// An over-cap entry planted under the leaf's digest is skipped and the leaf comes from the registry.
    #[tokio::test]
    async fn an_over_cap_cache_entry_falls_back_to_the_registry() {
        let cache = tempfile::tempdir().expect("cache dir");
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let leaf = seed_source(&data, &source, &leaf_manifest());
        let planted = crate::blob_lookup::blob_data_path(cache.path(), LOOKUP_REGISTRY, &leaf);
        std::fs::create_dir_all(planted.parent().expect("blob dir")).expect("mkdir");
        let file = std::fs::File::create(&planted).expect("create");
        file.set_len(MAX_INDEX_DOCUMENT_BYTES as u64 + 1).expect("sparse");
        let lookup = crate::blob_lookup::BlobLookup::new(
            Vec::new(),
            Some(crate::blob_lookup::BlobCacheDir::at(cache.path().to_path_buf())),
        );
        let client = client_for(&data).with_blob_lookup(std::sync::Arc::new(lookup));
        let scratch = scratch_dir();

        let copied = copy_leaf(&client, &source, &target, &leaf, false, scratch.path())
            .await
            .expect("the registry serves the leaf");

        assert_eq!(copied.digest, leaf);
        assert!(planted.is_file(), "the big entry is left in place");
    }

    /// A manifest that states a wrong size is no reason to remove an entry whose bytes match its digest.
    #[tokio::test]
    async fn a_wrong_stated_size_keeps_the_cache_entry() {
        let cache = tempfile::tempdir().expect("cache dir");
        let digest = crate::blob_lookup::test_support::put_blob(cache.path(), LOOKUP_REGISTRY, b"payload");
        let entry = crate::blob_lookup::blob_data_path(cache.path(), LOOKUP_REGISTRY, &digest);
        let lookup = crate::blob_lookup::BlobLookup::new(
            Vec::new(),
            Some(crate::blob_lookup::BlobCacheDir::at(cache.path().to_path_buf())),
        );
        let client = client_for(&StubTransportData::new());
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = identifier("prod.example.com", "team/demo");
        let scratch = scratch_dir();
        let transfer = Transfer {
            client: &client,
            source: &source,
            target: &target,
            scratch: scratch.path(),
            lookup: Some(&lookup),
            source_gone: std::sync::Once::new(),
        };

        for (size, served) in [(6, false), (8, false), (7, true)] {
            let digest = digest.clone();
            let found = transfer
                .spool_from_lookup(&BlobRef { digest, size }, &scratch.path().join("spool"))
                .await
                .expect("a wrong size is a miss, not an error");
            assert_eq!(found, served, "stated size {size}");
            assert!(entry.is_file(), "stated size {size}");
        }
    }

    /// Every request for a referrer list or a cosign tag of `subject` at the source fails.
    fn source_down(data: &StubTransportData, source: &OciIdentifier, subject: &Digest) {
        let mut inner = data.write();
        for suffix in crate::tag::COSIGN_TAG_SUFFIXES {
            let tag = cosign_tag_reference(source, subject, suffix).to_string();
            inner.manifest_errors.insert(tag, "connection refused".to_string());
        }
        inner.referrers_errors.insert(
            crate::client::test_transport::referrers_key(&canonical(source), subject),
            "connection refused".to_string(),
        );
    }

    /// A repository of its own: the stub keys referrer lists by repository, so the source's faults would also hit the
    /// target's referrers probe.
    fn release() -> OciIdentifier {
        identifier("prod.example.com", "team/release")
    }

    /// Stores a signature manifest in `dir` and lists it behind the leaf's `.sig` tag.
    fn store_tagged(dir: &Path, leaf: &Digest, payload: &'static [u8]) -> Digest {
        use crate::blob_lookup::test_support::put_blob;

        let bytes = serde_json::to_vec(&cosign_tag_manifest(payload)).expect("serialize");
        let digest = put_blob(dir, LOOKUP_REGISTRY, &bytes);
        put_blob(dir, LOOKUP_REGISTRY, EMPTY_CONFIG);
        put_blob(dir, LOOKUP_REGISTRY, payload);
        let tag = crate::tag::cosign_tag(leaf, ".sig");
        let entry = Referrer::of_manifest(&digest, &bytes).with_tags([tag]);
        let complete = ReferrerList::read(dir, LOOKUP_REGISTRY, leaf).expect("list").complete;
        list_in(dir, leaf, vec![entry], complete);
        digest
    }

    async fn copy_over(data: &StubTransportData, dir: &Path, leaf: &Digest) -> Result<LeafCopy, ClientError> {
        let scratch = scratch_dir();
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = release();
        copy_leaf(&lookup_client(data, dir), &source, &target, leaf, true, scratch.path()).await
    }

    /// A complete list never skips the question to the source; both answers are joined.
    #[tokio::test]
    async fn a_complete_list_still_asks_the_source_and_joins_the_answers() {
        let (dir, leaf, stored) = export_dir(true);
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let leaf_bytes = serde_json::to_vec_pretty(&leaf_manifest()).expect("serialize");
        let mut newer = referrer_manifest("application/vnd.dev.sigstore.bundle.v0.3+json", SIGNATURE_PAYLOAD);
        if let super::super::Manifest::Image(image) = &mut newer {
            image.subject = Some(descriptor(MEDIA_TYPE_OCI_IMAGE_MANIFEST, &leaf_bytes));
        }
        let newer_digest = seed(&data, &source, &newer, &[EMPTY_CONFIG, SIGNATURE_PAYLOAD]);
        data.write().referrers.insert(
            crate::client::test_transport::referrers_key(&canonical(&source), &leaf),
            vec![descriptor(
                MEDIA_TYPE_OCI_IMAGE_MANIFEST,
                &serde_json::to_vec(&newer).expect("serialize"),
            )],
        );

        let copied = copy_over(&data, dir.path(), &leaf).await.expect("copy");

        assert_eq!(copied.referrers, 2);
        let target = release();
        assert!(pushed_manifest(&data, &target, &stored).is_some());
        assert!(pushed_manifest(&data, &target, &newer_digest).is_some());
    }

    /// With the source gone, what a directory holds is sent, whether or not it calls itself complete.
    #[tokio::test]
    async fn a_source_that_is_gone_sends_the_stored_referrers_and_tags() {
        for complete in [true, false] {
            let (dir, leaf, referrer) = export_dir(complete);
            store_tagged(dir.path(), &leaf, COSIGN_TAG_PAYLOAD);
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let source = identifier(LOOKUP_REGISTRY, "team/demo");
            let target = release();
            source_down(&data, &source, &leaf);
            // The referrer's own empty list is complete here, or the unanswered question about it fails the copy.
            list_in(dir.path(), &referrer, Vec::new(), true);
            source_down(&data, &source, &referrer);

            let copied = copy_over(&data, dir.path(), &leaf).await.expect("copy");

            assert_eq!(copied.referrers, 1, "complete = {complete}");
            assert!(pushed_manifest(&data, &target, &referrer).is_some());
            assert_eq!(copied.cosign_tags.copied, 1, "complete = {complete}");
            assert!(pushed_manifest_at(&data, &cosign_tag_reference(&target, &leaf, ".sig")).is_some());
        }
    }

    /// Nothing stored and no answer: the source's own error, not an empty copy.
    #[tokio::test]
    async fn a_source_that_is_gone_with_nothing_stored_is_the_sources_error() {
        use crate::blob_lookup::test_support::put_blob;

        let dir = tempfile::tempdir().expect("blob dir");
        let leaf_bytes = serde_json::to_vec_pretty(&leaf_manifest()).expect("serialize");
        let leaf = put_blob(dir.path(), LOOKUP_REGISTRY, &leaf_bytes);
        put_blob(dir.path(), LOOKUP_REGISTRY, CONFIG_BLOB);
        put_blob(dir.path(), LOOKUP_REGISTRY, LAYER_BLOB);
        let source = identifier(LOOKUP_REGISTRY, "team/demo");

        // The tags are asked first, the referrer list after: each alone has to fail the copy.
        for tags in [true, false] {
            let data = StubTransportData::new();
            source_down(&data, &source, &leaf);
            if !tags {
                data.write().manifest_errors.clear();
            }
            let error = copy_over(&data, dir.path(), &leaf).await.expect_err("nothing to send");
            assert!(
                error.to_string().contains("connection refused"),
                "tags = {tags}: {error}"
            );
        }
    }

    /// Two stored manifests claim one tag and the source names none: neither is picked.
    #[tokio::test]
    async fn two_stored_manifests_for_one_tag_are_not_pushed() {
        let (dir, leaf, _) = export_dir(true);
        let first = store_tagged(dir.path(), &leaf, COSIGN_TAG_PAYLOAD);
        let second = store_tagged(dir.path(), &leaf, OTHER_COSIGN_TAG_PAYLOAD);
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let target = release();

        let copied = copy_over(&data, dir.path(), &leaf).await.expect("copy");

        assert_eq!(copied.cosign_tags, CosignTagCopy::default());
        assert!(pushed_manifest(&data, &target, &first).is_none());
        assert!(pushed_manifest(&data, &target, &second).is_none());
        assert!(pushed_manifest_at(&data, &cosign_tag_reference(&target, &leaf, ".sig")).is_none());
    }

    #[tokio::test]
    async fn the_manifest_the_source_names_for_a_tag_wins_over_the_stored_one() {
        let (dir, leaf, _) = export_dir(true);
        let stored = store_tagged(dir.path(), &leaf, COSIGN_TAG_PAYLOAD);
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let source = identifier(LOOKUP_REGISTRY, "team/demo");
        let target = release();
        let (_, named) = seed_cosign_tag(&data, &source, &leaf, ".sig", OTHER_COSIGN_TAG_PAYLOAD);

        let copied = copy_over(&data, dir.path(), &leaf).await.expect("copy");

        assert_eq!(copied.cosign_tags.copied, 1);
        let pushed = pushed_manifest_at(&data, &cosign_tag_reference(&target, &leaf, ".sig")).expect("pushed");
        assert_eq!(pushed, named);
        assert!(pushed_manifest(&data, &target, &stored).is_none());
    }

    fn pushed_manifest_at(data: &StubTransportData, reference: &crate::native::Reference) -> Option<Vec<u8>> {
        data.read()
            .manifests
            .get(&reference.to_string())
            .map(|(bytes, _)| bytes.clone())
    }
}

#[cfg(test)]
mod source_guard_tests {
    //! The one guard that reads this file's own source. It lived in
    //! `ocx_lib`'s `oci/verify/candidates/tests.rs` until `copy.rs` left that
    //! crate; a guard that `include_str!`s a file has to travel with it, or it
    //! reads a path that no longer exists (DEC-30 item 1).

    /// **OCX-C-1.** `copy.rs` still refuses a referrers-less target and never
    /// writes a fallback index.
    ///
    /// A source scan, deliberately: the property is the *absence* of a call, and
    /// there is no behaviour to observe when a function is never invoked. The
    /// refusal half already has behavioural cover in `copy.rs`'s own tests
    /// (`the_cosign_tag_sweep_runs_before_the_referrers_gate` and its two siblings
    /// asserting `ClientError::ReferrersUnsupported`); this guard exists for the
    /// half those cannot express, and re-asserts the refusal's presence only so a
    /// gutted `copy.rs` cannot pass by having nothing left to find.
    ///
    /// Comments are stripped before scanning, so a future doc comment mentioning
    /// the forbidden call cannot red this, and the two positive controls are what
    /// stop a scan that matched nothing from reading as a pass.
    #[test]
    fn the_copy_path_never_appends_to_the_fallback_index() {
        const COPY_RS: &str = include_str!("copy.rs");

        // This guard lives in the file it scans, so it would otherwise match its
        // own assertion line — a detector measuring itself, which returns the
        // same answer in every state. Cut the file at the first `#[cfg(test)]`,
        // which is also exactly the production/test boundary the contract is
        // about, and assert the cut landed rather than silently scanning the
        // whole file.
        let split = COPY_RS
            .find("\n#[cfg(test)]")
            .expect("copy.rs must carry a #[cfg(test)] module, or this scan is reading the wrong file");
        let production = &COPY_RS[..split];

        // Line comments only: `copy.rs` carries no block comments, and a `//`
        // inside a string literal (a URL) can only over-strip, which cannot turn a
        // finding into a pass — every needle below is a Rust path, never a URL.
        let code: String = production
            .lines()
            .map(|line| line.split_once("//").map_or(line, |(before, _)| before))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(
            code.contains("ClientError::ReferrersUnsupported"),
            "positive control: the exit-82 refusal must still be constructed in copy.rs, \
             or this scan is reading a file that no longer holds the contract"
        );
        assert!(
            code.contains("list_referrers_with_fallback"),
            "positive control: copy.rs must still READ referrers with the fallback — \
             the read is allowed, only the write is not"
        );
        assert_eq!(
            code.matches("append_referrer_fallback_index").count(),
            0,
            "`ocx package copy` refuses a referrers-less target by ratified decision \
             (ocx#392) and must never write the fallback index instead; the transport \
             factory (OCX-C-1) is how ocx-mirror gets that write, not this path"
        );
    }
}
