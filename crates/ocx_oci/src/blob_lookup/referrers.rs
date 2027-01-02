// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `referrers.json`: the referrers and cosign tags of one manifest, as an OCI image index beside its `data`.
//!
//! The only code that spells the file name and its annotations, and that reads, merges or writes the file. An entry
//! is a claim: it names a manifest, and only that manifest's bytes, its `subject` and its signature prove anything.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::client::decode_fallback_index;
use crate::{Digest, ImageIndex, ImageIndexEntry};

use super::LookupError;
use super::writer::{refuse_symlinks, umask_temp_in};

const FILE: &str = "referrers.json";

/// The cosign tag a manifest was found behind; the annotation an OCI image layout uses for a tag.
const TAG: &str = "org.opencontainers.image.ref.name";
/// Set to [`TRUE`] on an entry of the home whose signature a check accepted.
const ACCEPTED: &str = "sh.ocx.referrers.accepted";
/// Set to [`TRUE`] on the file of an export from which nothing was left out.
const COMPLETE: &str = "sh.ocx.referrers.complete";
const TRUE: &str = "true";

/// Ceiling on the file, and on the entries of one file.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 4096;
/// Ceiling on a type copied from a manifest, which is untrusted: [`MAX_ENTRIES`] entries then stay below [`MAX_BYTES`].
const MAX_TYPE_BYTES: usize = 128;

/// How long a writer waits for another one of the same home.
const LOCK_TIMEOUT: Duration = Duration::from_secs(30);

/// One manifest that a list names, with everything all its descriptors say about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Referrer {
    pub digest: Digest,
    /// The cosign tags of the subject this manifest was found behind; any other tag is ignored.
    pub tags: BTreeSet<String>,
    /// A claim of the place that holds the list; only the home's own is worth anything, and only for an order.
    pub accepted: bool,
    size: i64,
    media_type: String,
    artifact_type: Option<String>,
}

impl Referrer {
    /// An entry for the manifest `bytes`, which hash to `digest`; its own annotations are not taken over, or a
    /// manifest could call itself accepted.
    pub fn of_manifest(digest: &Digest, bytes: &[u8]) -> Self {
        let facts = ManifestFacts::parse(bytes);
        Self {
            digest: digest.clone(),
            tags: BTreeSet::new(),
            accepted: false,
            size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
            // A reader goes by the manifest, so a type left out here hides nothing.
            artifact_type: facts
                .as_ref()
                .and_then(ManifestFacts::artifact_type)
                .filter(|artifact_type| is_short_type(artifact_type)),
            media_type: facts
                .map(|facts| facts.media_type())
                .filter(|media_type| is_short_type(media_type))
                .unwrap_or_else(|| crate::media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_owned()),
        }
    }

    #[must_use]
    pub fn with_tags(mut self, tags: impl IntoIterator<Item = String>) -> Self {
        self.tags.extend(tags);
        self
    }

    #[must_use]
    pub fn accepted(mut self, accepted: bool) -> Self {
        self.accepted = accepted;
        self
    }

    /// One descriptor, plus one for each tag after the first: an annotation holds one value.
    fn descriptors(&self) -> Vec<ImageIndexEntry> {
        let tags = self.tags.iter().map(Some).chain(self.tags.is_empty().then_some(None));
        tags.enumerate()
            .map(|(position, tag)| self.descriptor(tag, self.accepted && position == 0))
            .collect()
    }

    fn descriptor(&self, tag: Option<&String>, accepted: bool) -> ImageIndexEntry {
        let mut annotations = BTreeMap::new();
        if let Some(tag) = tag {
            annotations.insert(TAG.to_owned(), tag.clone());
        }
        if accepted {
            annotations.insert(ACCEPTED.to_owned(), TRUE.to_owned());
        }
        ImageIndexEntry {
            media_type: self.media_type.clone(),
            digest: self.digest.to_string(),
            size: self.size,
            platform: None,
            annotations: (!annotations.is_empty()).then_some(annotations),
            artifact_type: self.artifact_type.clone(),
        }
    }
}

/// The list of one subject in one place; empty when the place has none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferrerList {
    /// In digest order, one per digest.
    pub entries: Vec<Referrer>,
    /// An export's claim that nothing was left out.
    pub complete: bool,
}

/// What a merge does with the entries it adds.
#[derive(Debug, Clone, Copy)]
pub struct MergeRules<'a> {
    /// Where the lock lives.
    pub locks: Option<&'a Path>,
    /// True for the home, the one place that keeps `accepted`.
    pub keep_accepted: bool,
    /// A full list gives up its last entry that no check accepted for a new one, instead of leaving the new one out.
    pub replace_when_full: bool,
}

impl ReferrerList {
    /// Reads the list of `subject` below `root`. Blocking.
    ///
    /// A file that is no index, too long, or no regular file counts as no list, with one warning.
    ///
    /// # Errors
    ///
    /// The file exists and cannot be read.
    pub fn read(root: &Path, registry: &str, subject: &Digest) -> Result<Self, LookupError> {
        if !super::registry_slug_is_safe(registry) {
            return Ok(Self::default());
        }
        let path = super::blob_dir_path(root, registry, subject).join(FILE);
        Ok(match read_index(&path)? {
            Some(index) => Self::of_index(&index, subject, &path),
            None => Self::default(),
        })
    }

    /// [`Self::read`] for a cache, where a read is a use of the subject's entry. Blocking.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    pub fn read_cached(root: &Path, registry: &str, subject: &Digest) -> Result<Self, LookupError> {
        if !super::registry_slug_is_safe(registry) {
            return Ok(Self::default());
        }
        let dir = super::blob_dir_path(root, registry, subject);
        // A cache may be shared, and a planted link would pass the use on to whatever it points at.
        refuse_symlinks(root, &dir)?;
        let list = Self::read(root, registry, subject)?;
        if !list.entries.is_empty() {
            let data = dir.join("data");
            // A prune goes by `data`, and by the newest file of an entry that has none.
            let used = if data.exists() { data } else { dir.join(FILE) };
            super::stream::record_use_at(&used);
        }
        Ok(list)
    }

    /// [`Self::read`], or [`Self::read_cached`] with `record_use`; a list that cannot be read is a warning and counts
    /// as empty. Blocking.
    pub fn read_or_warn(root: &Path, registry: &str, subject: &Digest, record_use: bool) -> Self {
        let read = if record_use { Self::read_cached } else { Self::read };
        read(root, registry, subject).unwrap_or_else(|error| {
            let path = super::blob_dir_path(root, registry, subject).join(FILE);
            warn_once(
                &path,
                &format_args!("could not be read: {}", ocx_util::error::render_chain(&error)),
            );
            Self::default()
        })
    }

    /// Takes over the entries and tags of `other`, and nothing it says of itself.
    pub fn join(&mut self, other: impl IntoIterator<Item = Referrer>) {
        for entry in other {
            match self.entries.binary_search_by(|held| held.digest.cmp(&entry.digest)) {
                Ok(position) => self.entries[position].tags.extend(entry.tags),
                Err(position) => self.entries.insert(position, entry.accepted(false)),
            }
        }
    }

    fn of_index(index: &ImageIndex, subject: &Digest, path: &Path) -> Self {
        let known_tags = crate::tag::cosign_tags(subject);
        let mut entries: BTreeMap<Digest, Referrer> = BTreeMap::new();
        for entry in &index.manifests {
            let Ok(digest) = Digest::try_from(entry.digest.as_str()) else {
                warn_once(
                    path,
                    &format_args!("skipping the entry {:?}: not a digest", entry.digest),
                );
                continue;
            };
            let listed = entries.entry(digest.clone()).or_insert_with(|| Referrer {
                digest,
                tags: BTreeSet::new(),
                accepted: false,
                size: entry.size,
                media_type: entry.media_type.clone(),
                artifact_type: entry.artifact_type.clone(),
            });
            listed.accepted |= annotation(entry, ACCEPTED) == Some(TRUE);
            listed.tags.extend(
                annotation(entry, TAG)
                    .filter(|tag| known_tags.iter().any(|known| known == tag))
                    .map(str::to_owned),
            );
        }
        Self {
            entries: entries.into_values().collect(),
            complete: index
                .annotations
                .as_ref()
                .and_then(|annotations| annotations.get(COMPLETE))
                .is_some_and(|value| value == TRUE),
        }
    }

    /// Adds `new` to the list of `subject` below `root`: a union by digest that removes no entry and moves no tag.
    /// The file is left alone when nothing changes, and everything in it that this version does not know is kept.
    /// Blocking.
    ///
    /// # Errors
    ///
    /// Disk failure, a link below `root`, or a lock that stays taken.
    pub fn merge(
        root: &Path,
        registry: &str,
        subject: &Digest,
        new: &[Referrer],
        rules: MergeRules<'_>,
    ) -> Result<(), LookupError> {
        if new.is_empty() || !super::registry_slug_is_safe(registry) {
            return Ok(());
        }
        let path = super::blob_dir_path(root, registry, subject).join(FILE);
        // The lock is keyed by the root's identity, which a missing directory does not have yet.
        std::fs::create_dir_all(root).map_err(io_error(root))?;
        let _lock = match rules.locks {
            Some(locks) => match ocx_util::fs::lock_scoped_blocking(locks, "referrers", root, "", LOCK_TIMEOUT) {
                Ok(lock) => Some(lock),
                // A read-only home can hold no lock, and its cache is still filled.
                Err(error) if !rules.keep_accepted && is_denied(&error.cause) => None,
                Err(error) => return Err(io_error(&path)(error.cause)),
            },
            None => None,
        };
        refuse_symlinks(root, &path)?;
        let mut index = read_index(&path)?.unwrap_or_else(empty_index);
        let mut changed = false;
        for referrer in new {
            changed |= merge_one(&mut index, referrer, rules, &path);
        }
        if !changed {
            return Ok(());
        }
        if !rules.keep_accepted {
            for entry in &mut index.manifests {
                remove_annotation(entry, ACCEPTED);
            }
        }
        publish(root, &path, index)
    }

    /// Writes this list as the whole list of `subject` below `root`, for an export. Blocking.
    ///
    /// # Errors
    ///
    /// Disk failure, or a link below `root`.
    pub fn write(&self, root: &Path, registry: &str, subject: &Digest) -> Result<(), LookupError> {
        if !super::registry_slug_is_safe(registry) {
            return Ok(());
        }
        let path = super::blob_dir_path(root, registry, subject).join(FILE);
        refuse_symlinks(root, &path)?;
        let mut index = empty_index();
        index.manifests = self.entries.iter().flat_map(Referrer::descriptors).collect();
        index.annotations = self
            .complete
            .then(|| BTreeMap::from([(COMPLETE.to_owned(), TRUE.to_owned())]));
        publish(root, &path, index)
    }

    /// The manifests the list in the blob directory `dir` names, whatever its subject is: for `ocx clean`. Blocking.
    ///
    /// # Errors
    ///
    /// The file exists and cannot be read.
    pub fn named_in(dir: &Path) -> Result<Vec<Digest>, LookupError> {
        let path = dir.join(FILE);
        let Some(index) = read_index(&path)? else {
            return Ok(Vec::new());
        };
        Ok(index
            .manifests
            .iter()
            .filter_map(|entry| {
                let digest = Digest::try_from(entry.digest.as_str());
                if digest.is_err() {
                    warn_once(
                        &path,
                        &format_args!("skipping the entry {:?}: not a digest", entry.digest),
                    );
                }
                digest.ok()
            })
            .collect())
    }
}

/// True when adding `new` changed `index`.
fn merge_one(index: &mut ImageIndex, new: &Referrer, rules: MergeRules<'_>, path: &Path) -> bool {
    let digest = new.digest.to_string();
    let accepted = new.accepted && rules.keep_accepted;
    let held: Vec<usize> = (0..index.manifests.len())
        .filter(|&position| index.manifests[position].digest == digest)
        .collect();
    let Some(&first) = held.first() else {
        let mut added = false;
        for entry in new.clone().accepted(accepted).descriptors() {
            added |= push(index, entry, rules, path);
        }
        return added;
    };
    let mut changed = false;
    if accepted
        && !held
            .iter()
            .any(|&position| annotation(&index.manifests[position], ACCEPTED) == Some(TRUE))
    {
        set_annotation(&mut index.manifests[first], ACCEPTED, TRUE);
        changed = true;
    }
    for tag in &new.tags {
        let tagged = |entry: &ImageIndexEntry| entry.digest == digest && annotation(entry, TAG) == Some(tag);
        if index.manifests.iter().any(tagged) {
            continue;
        }
        let untagged = index
            .manifests
            .iter_mut()
            .find(|entry| entry.digest == digest && annotation(entry, TAG).is_none());
        changed |= match untagged {
            Some(entry) => {
                set_annotation(entry, TAG, tag);
                true
            }
            None => push(index, new.descriptor(Some(tag), false), rules, path),
        };
    }
    changed
}

/// Adds `entry`, unless the list is full and the rules or its content leave no room.
fn push(index: &mut ImageIndex, entry: ImageIndexEntry, rules: MergeRules<'_>, path: &Path) -> bool {
    if index.manifests.len() >= MAX_ENTRIES {
        let accepted: HashSet<String> = index
            .manifests
            .iter()
            .filter(|held| annotation(held, ACCEPTED) == Some(TRUE))
            .map(|held| held.digest.clone())
            .collect();
        let given_up = index
            .manifests
            .iter()
            .rposition(|held| !accepted.contains(&held.digest) && held.digest != entry.digest);
        match given_up.filter(|_| rules.replace_when_full) {
            Some(position) => {
                let removed = index.manifests.remove(position);
                log::warn!(
                    "'{}' is full at {MAX_ENTRIES} entries: {} gives way to {}",
                    path.display(),
                    removed.digest,
                    entry.digest
                );
            }
            None => {
                log::warn!(
                    "'{}' is full at {MAX_ENTRIES} entries: {} is not added",
                    path.display(),
                    entry.digest
                );
                return false;
            }
        }
    }
    index.manifests.push(entry);
    true
}

/// Replaces the file at `path` by `index`, sorted, so the same entries give the same bytes in any order of arrival.
fn publish(root: &Path, path: &Path, mut index: ImageIndex) -> Result<(), LookupError> {
    let key = |entry: &ImageIndexEntry| (entry.digest.clone(), annotation(entry, TAG).map(str::to_owned));
    index.manifests.sort_by_cached_key(key);
    let io = io_error(path);
    let mut bytes = serde_json::to_vec_pretty(&index).map_err(|error| io(std::io::Error::other(error)))?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io(std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            format!("the list would be longer than {MAX_BYTES} bytes"),
        )));
    }
    let dir = path.parent().unwrap_or(root);
    std::fs::create_dir_all(dir).map_err(io_error(dir))?;
    let mut temp = umask_temp_in(dir).map_err(&io)?;
    std::io::Write::write_all(&mut temp, &bytes).map_err(&io)?;
    // Before the rename, or a power cut leaves an empty list, and `ocx clean` then deletes what it named.
    temp.as_file().sync_data().map_err(&io)?;
    ocx_util::fs::persist_temp_file(temp, path).map_err(&io)
}

/// The index in the file at `path`; `None` when there is none, or none that can be used.
fn read_index(path: &Path) -> Result<Option<ImageIndex>, LookupError> {
    use std::io::Read as _;

    let Some((file, _)) = ocx_util::fs::open_regular_no_follow(path).map_err(io_error(path))? else {
        if std::fs::symlink_metadata(path).is_ok() {
            warn_once(path, &"ignored: not a regular file");
        }
        return Ok(None);
    };
    let mut bytes = Vec::new();
    // One byte past the limit, so the decoder refuses a longer file.
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error(path))?;
    match decode_fallback_index(&bytes, FILE) {
        Ok(index) => Ok(Some(index)),
        Err(error) => {
            warn_once(path, &format_args!("ignored: {error}"));
            Ok(None)
        }
    }
}

/// One warning per file and process: one command reads a list more than once.
fn warn_once(path: &Path, problem: &dyn std::fmt::Display) {
    static WARNED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let first = WARNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_default()
        .insert(path.to_path_buf());
    if first {
        log::warn!("referrer list '{}' {problem}", path.display());
    }
}

fn is_short_type(value: &str) -> bool {
    value.len() <= MAX_TYPE_BYTES && value.bytes().all(|byte| byte.is_ascii_graphic())
}

fn empty_index() -> ImageIndex {
    ImageIndex {
        schema_version: crate::INDEX_SCHEMA_VERSION,
        media_type: Some(crate::media_type::MEDIA_TYPE_OCI_IMAGE_INDEX.to_owned()),
        manifests: Vec::new(),
        artifact_type: None,
        annotations: None,
    }
}

fn annotation<'a>(entry: &'a ImageIndexEntry, name: &str) -> Option<&'a str> {
    entry.annotations.as_ref()?.get(name).map(String::as_str)
}

fn set_annotation(entry: &mut ImageIndexEntry, name: &str, value: &str) {
    entry
        .annotations
        .get_or_insert_default()
        .insert(name.to_owned(), value.to_owned());
}

fn remove_annotation(entry: &mut ImageIndexEntry, name: &str) {
    if let Some(annotations) = &mut entry.annotations {
        annotations.remove(name);
        if annotations.is_empty() {
            entry.annotations = None;
        }
    }
}

fn is_denied(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    matches!(error.kind(), PermissionDenied | ReadOnlyFilesystem)
}

fn io_error(path: &Path) -> impl Fn(std::io::Error) -> LookupError + '_ {
    |source| LookupError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// What a manifest says about itself; worth reading only from bytes that hash to its digest.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFacts {
    media_type: Option<String>,
    artifact_type: Option<String>,
    subject: Option<Named>,
    config: Option<Named>,
    #[serde(default)]
    layers: Vec<Named>,
    pub(super) annotations: Option<BTreeMap<String, String>>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Named {
    media_type: Option<String>,
    digest: Option<String>,
}

impl ManifestFacts {
    /// `None` for bytes that are no manifest.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }

    pub fn names_subject(&self, subject: &Digest) -> bool {
        self.subject
            .as_ref()
            .and_then(|named| named.digest.as_deref())
            .is_some_and(|digest| digest == subject.to_string())
    }

    /// The OCI rule: an absent `artifactType` is the config's media type.
    pub fn artifact_type(&self) -> Option<String> {
        self.artifact_type
            .clone()
            .filter(|value| !value.is_empty())
            .or_else(|| self.config.as_ref()?.media_type.clone())
            .filter(|value| !value.is_empty())
    }

    pub fn media_type(&self) -> String {
        self.media_type
            .clone()
            .unwrap_or_else(|| crate::media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_owned())
    }

    /// The layers, which hold the document or the signature.
    pub fn layers(&self) -> impl Iterator<Item = Digest> + '_ {
        self.layers.iter().filter_map(Named::digest)
    }

    /// The config and the layers: what keeping the manifest keeps.
    pub fn content(&self) -> impl Iterator<Item = Digest> + '_ {
        self.config.iter().filter_map(Named::digest).chain(self.layers())
    }
}

impl Named {
    fn digest(&self) -> Option<Digest> {
        Digest::try_from(self.digest.as_deref()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_lookup::blob_dir_path;
    use crate::blob_lookup::test_support::{put_blob, sha256};

    const REG: &str = "registry.test";
    const HOME: MergeRules<'static> = MergeRules {
        locks: None,
        keep_accepted: true,
        replace_when_full: true,
    };
    const IMPORT: MergeRules<'static> = MergeRules {
        replace_when_full: false,
        ..HOME
    };
    const CACHE: MergeRules<'static> = MergeRules {
        keep_accepted: false,
        ..HOME
    };

    struct Rig {
        root: tempfile::TempDir,
        subject: Digest,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                root: tempfile::tempdir().unwrap(),
                subject: sha256(b"subject"),
            }
        }

        fn file(&self) -> PathBuf {
            blob_dir_path(self.root.path(), REG, &self.subject).join("referrers.json")
        }

        fn write(&self, text: &str) {
            std::fs::create_dir_all(self.file().parent().unwrap()).unwrap();
            std::fs::write(self.file(), text).unwrap();
        }

        fn merge(&self, new: &[Referrer], rules: MergeRules<'_>) {
            ReferrerList::merge(self.root.path(), REG, &self.subject, new, rules).unwrap();
        }

        fn read(&self) -> ReferrerList {
            ReferrerList::read(self.root.path(), REG, &self.subject).unwrap()
        }

        fn json(&self) -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(self.file()).unwrap()).unwrap()
        }

        fn sig(&self) -> String {
            crate::tag::sidecar_tag(&self.subject, ".sig")
        }
    }

    fn entry(name: &str) -> Referrer {
        let bytes = format!(
            r#"{{"schemaVersion":2,"artifactType":"test/{name}","annotations":{{"sh.ocx.referrers.accepted":"true"}}}}"#
        );
        Referrer::of_manifest(&sha256(bytes.as_bytes()), bytes.as_bytes())
    }

    /// An index whose entries are `(digest, annotations)`.
    fn index_of(entries: &[(String, serde_json::Value)], annotations: serde_json::Value) -> String {
        let manifests: Vec<_> = entries
            .iter()
            .map(|(digest, annotations)| {
                serde_json::json!({"mediaType": "m", "digest": digest, "size": 1, "annotations": annotations})
            })
            .collect();
        serde_json::json!({"schemaVersion": 2, "manifests": manifests, "annotations": annotations}).to_string()
    }

    #[test]
    fn the_file_is_an_image_index_beside_the_subject() {
        let rig = Rig::new();
        let signature = entry("signature");
        rig.merge(&[signature.clone().with_tags([rig.sig()]).accepted(true)], HOME);

        assert_eq!(
            rig.json(),
            serde_json::json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.index.v1+json",
                "manifests": [{
                    "mediaType": "application/vnd.oci.image.manifest.v1+json",
                    "digest": signature.digest.to_string(),
                    "size": signature.size,
                    "artifactType": "test/signature",
                    "annotations": {
                        "org.opencontainers.image.ref.name": rig.sig(),
                        "sh.ocx.referrers.accepted": "true",
                    },
                }],
            })
        );
        let listed = rig.read();
        assert_eq!(listed.entries.len(), 1);
        assert!(listed.entries[0].accepted && !listed.complete);
        assert_eq!(listed.entries[0].tags, BTreeSet::from([rig.sig()]));
    }

    #[test]
    fn a_manifest_cannot_call_itself_accepted() {
        let rig = Rig::new();
        rig.merge(&[entry("signature")], HOME);
        assert!(!rig.read().entries[0].accepted);
    }

    #[test]
    fn a_second_merge_of_the_same_entry_writes_nothing() {
        let rig = Rig::new();
        let signature = entry("signature").with_tags([rig.sig()]).accepted(true);
        rig.merge(std::slice::from_ref(&signature), HOME);
        // Any rewrite would undo this.
        let text = format!("{} ", std::fs::read_to_string(rig.file()).unwrap());
        rig.write(&text);

        rig.merge(&[signature, entry("signature")], HOME);
        assert_eq!(std::fs::read_to_string(rig.file()).unwrap(), text);
    }

    #[test]
    fn a_merge_removes_no_entry_and_moves_no_tag() {
        let rig = Rig::new();
        let (old, new) = (entry("old"), entry("new"));
        rig.merge(&[old.clone().with_tags([rig.sig()]).accepted(true)], HOME);
        rig.merge(&[new.clone().with_tags([rig.sig()])], HOME);

        let listed = rig.read().entries;
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|entry| entry.tags == BTreeSet::from([rig.sig()])));
        for entry in listed {
            assert_eq!(entry.accepted, entry.digest == old.digest);
        }
    }

    #[test]
    fn a_later_tag_and_acceptance_join_the_same_entry() {
        let rig = Rig::new();
        let both = [rig.sig(), crate::tag::sbom_sidecar_tag(&rig.subject)];
        rig.merge(&[entry("x")], HOME);
        rig.merge(&[entry("x").accepted(true)], HOME);
        rig.merge(&[entry("x").with_tags([rig.sig()])], HOME);
        assert_eq!(rig.json()["manifests"].as_array().unwrap().len(), 1);

        // An annotation holds one value, so only a second tag needs a second descriptor.
        rig.merge(&[entry("x").with_tags(both.clone())], HOME);
        assert_eq!(rig.json()["manifests"].as_array().unwrap().len(), 2);
        let listed = rig.read().entries;
        assert_eq!(listed.len(), 1);
        assert!(listed[0].accepted);
        assert_eq!(listed[0].tags, BTreeSet::from(both));
    }

    #[test]
    fn the_order_of_arrival_does_not_show_in_the_file() {
        let (one, two) = (Rig::new(), Rig::new());
        let entries = [entry("a"), entry("b").with_tags([one.sig()]), entry("c")];
        for entry in &entries {
            one.merge(std::slice::from_ref(entry), HOME);
        }
        for entry in entries.iter().rev() {
            two.merge(std::slice::from_ref(entry), HOME);
        }
        assert_eq!(one.json(), two.json());
    }

    #[test]
    fn only_the_home_keeps_accepted() {
        let rig = Rig::new();
        let planted = entry("planted").digest.to_string();
        rig.write(&index_of(
            &[(planted, serde_json::json!({"sh.ocx.referrers.accepted": "true"}))],
            serde_json::json!({}),
        ));
        rig.merge(&[entry("x").accepted(true)], CACHE);
        assert!(rig.read().entries.iter().all(|entry| !entry.accepted));
    }

    #[test]
    fn what_this_version_does_not_know_is_kept() {
        let rig = Rig::new();
        let known = entry("x").digest.to_string();
        rig.write(&index_of(
            &[
                (known.clone(), serde_json::json!({"later": "1"})),
                ("sha999:abc".to_owned(), serde_json::json!({"later": "2"})),
            ],
            serde_json::json!({"later": "3"}),
        ));
        rig.merge(&[entry("x").accepted(true), entry("y")], HOME);

        let json = rig.json();
        let manifests = json["manifests"].as_array().unwrap();
        assert_eq!(manifests.len(), 3);
        assert_eq!(json["annotations"]["later"], "3");
        for entry in manifests {
            if entry["digest"] == known.as_str() {
                assert_eq!(entry["annotations"]["later"], "1");
                assert_eq!(entry["annotations"]["sh.ocx.referrers.accepted"], "true");
            }
        }
        assert_eq!(rig.read().entries.len(), 2, "an entry that is no digest names nothing");
    }

    #[test]
    fn a_tag_of_another_subject_and_a_plain_tag_are_ignored() {
        let rig = Rig::new();
        let other = crate::tag::sidecar_tag(&sha256(b"other"), ".sig");
        let name = |tag: &str| serde_json::json!({"org.opencontainers.image.ref.name": tag});
        rig.write(&index_of(
            &[
                (entry("a").digest.to_string(), name(&other)),
                (entry("b").digest.to_string(), name("1.0.0")),
                (entry("c").digest.to_string(), name(&rig.sig())),
            ],
            serde_json::json!({}),
        ));
        let tagged: Vec<_> = rig
            .read()
            .entries
            .into_iter()
            .filter(|entry| !entry.tags.is_empty())
            .collect();
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].digest, entry("c").digest);
    }

    #[test]
    fn a_file_that_is_no_index_lists_nothing_and_is_replaced() {
        let too_long = format!(
            "{{\"schemaVersion\":2,\"manifests\":[]}}{}",
            " ".repeat(MAX_BYTES as usize)
        );
        for text in ["", "not json", r#"{"schemaVersion":2,"config":{}}"#, &too_long] {
            let rig = Rig::new();
            rig.write(text);
            assert_eq!(rig.read(), ReferrerList::default());
            rig.merge(&[entry("x")], HOME);
            assert_eq!(rig.read().entries.len(), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_list_that_cannot_be_read_is_an_error_and_stays() {
        use std::os::unix::fs::PermissionsExt as _;

        let rig = Rig::new();
        rig.merge(&[entry("x")], HOME);
        std::fs::set_permissions(rig.file(), std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(rig.file()).is_ok() {
            return; // root reads it anyway
        }
        let dir = rig.file().parent().unwrap().to_path_buf();
        assert!(ReferrerList::read(rig.root.path(), REG, &rig.subject).is_err());
        assert!(ReferrerList::named_in(&dir).is_err());
        assert!(ReferrerList::merge(rig.root.path(), REG, &rig.subject, &[entry("y")], HOME).is_err());
        std::fs::set_permissions(rig.file(), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(rig.read().entries.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_read_and_not_written_through() {
        let rig = Rig::new();
        let outside = Rig::new();
        outside.merge(&[entry("x")], HOME);
        let before = std::fs::read(outside.file()).unwrap();
        std::fs::create_dir_all(rig.file().parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(outside.file(), rig.file()).unwrap();

        assert_eq!(rig.read(), ReferrerList::default());
        assert!(ReferrerList::merge(rig.root.path(), REG, &rig.subject, &[entry("y")], HOME).is_err());
        assert_eq!(std::fs::read(outside.file()).unwrap(), before);
    }

    #[test]
    fn a_full_list_gives_up_an_unaccepted_entry_for_a_check_and_none_for_an_import() {
        let rig = Rig::new();
        let filler: Vec<_> = (0..MAX_ENTRIES)
            .map(|n| {
                let accepted = if n == MAX_ENTRIES - 1 { "true" } else { "no" };
                let digest = sha256(&n.to_le_bytes()).to_string();
                (digest, serde_json::json!({"sh.ocx.referrers.accepted": accepted}))
            })
            .collect();
        rig.write(&index_of(&filler, serde_json::json!({})));

        rig.merge(&[entry("x")], IMPORT);
        assert!(!rig.read().entries.iter().any(|held| held.digest == entry("x").digest));

        rig.merge(&[entry("x").accepted(true)], HOME);
        let listed = rig.read().entries;
        assert_eq!(listed.len(), MAX_ENTRIES);
        assert_eq!(listed.iter().filter(|held| held.accepted).count(), 2);
    }

    #[test]
    fn an_export_writes_a_list_without_entries_too() {
        let rig = Rig::new();
        let list = ReferrerList {
            entries: Vec::new(),
            complete: true,
        };
        list.write(rig.root.path(), REG, &rig.subject).unwrap();
        assert_eq!(rig.read(), list);
    }

    #[test]
    fn concurrent_writers_of_one_home_lose_no_entry() {
        let rig = Rig::new();
        let locks = tempfile::tempdir().unwrap();
        let root = rig.root.path().join("blobs");
        std::thread::scope(|scope| {
            for n in 0..16 {
                let (root, subject, locks) = (&root, &rig.subject, locks.path());
                scope.spawn(move || {
                    let rules = MergeRules {
                        locks: Some(locks),
                        ..HOME
                    };
                    ReferrerList::merge(root, REG, subject, &[entry(&n.to_string())], rules).unwrap();
                });
            }
        });
        let listed = ReferrerList::read(&root, REG, &rig.subject).unwrap();
        assert_eq!(listed.entries.len(), 16);
    }

    #[test]
    fn a_read_of_a_cached_list_is_a_use_of_the_entry() {
        let old = std::time::SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
        let age = |path: &Path| {
            std::fs::File::options()
                .append(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap()
        };
        let fresh = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap() > old + Duration::from_secs(60);
        for with_data in [true, false] {
            let mut rig = Rig::new();
            if with_data {
                rig.subject = put_blob(rig.root.path(), REG, b"subject");
            }
            rig.merge(&[entry("x")], CACHE);
            let data = rig.file().with_file_name("data");
            age(&rig.file());
            if with_data {
                age(&data);
            }
            ReferrerList::read_cached(rig.root.path(), REG, &rig.subject).unwrap();
            assert_eq!(fresh(&rig.file()), !with_data);
            assert!(!with_data || fresh(&data));
        }
    }

    /// The use of an entry must not reach what a link planted in a shared cache points at.
    #[cfg(unix)]
    #[test]
    fn a_linked_entry_of_a_cache_is_neither_read_nor_used() {
        let (rig, other) = (Rig::new(), Rig::new());
        other.merge(&[entry("x")], CACHE);
        let (file, target) = (rig.file(), other.file());
        let (dir, target) = (file.parent().unwrap(), target.parent().unwrap());
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, dir).unwrap();
        let list = std::fs::File::options().write(true).open(target.join(FILE)).unwrap();
        list.set_modified(std::time::UNIX_EPOCH).unwrap();

        assert!(ReferrerList::read_cached(rig.root.path(), REG, &rig.subject).is_err());

        assert_eq!(list.metadata().unwrap().modified().unwrap(), std::time::UNIX_EPOCH);
    }

    /// A manifest is untrusted, and one list holds thousands: neither may make the file too long to write.
    #[test]
    fn a_full_list_of_the_longest_entries_fits_in_the_file() {
        let root = tempfile::tempdir().unwrap();
        let subject = Digest::Sha512("a".repeat(128));
        let typed = |length: usize| {
            let text = "x".repeat(length);
            format!(r#"{{"mediaType":"{text}","artifactType":"{text}"}}"#).into_bytes()
        };
        let tag = crate::tag::cosign_tags(&subject)
            .into_iter()
            .max_by_key(String::len)
            .unwrap();
        let entries = (0..MAX_ENTRIES)
            .map(|index| {
                let digest = Digest::Sha512(format!("{index:0128x}"));
                Referrer::of_manifest(&digest, &typed(MAX_TYPE_BYTES))
                    .with_tags([tag.clone()])
                    .accepted(true)
            })
            .collect();
        let list = ReferrerList {
            entries,
            complete: true,
        };

        list.write(root.path(), REG, &subject).unwrap();
        assert_eq!(ReferrerList::read(root.path(), REG, &subject).unwrap(), list);

        let longer = Referrer::of_manifest(&sha256(b"x"), &typed(MAX_TYPE_BYTES + 1));
        assert_eq!(longer.artifact_type, None);
        assert_eq!(longer.media_type, crate::media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST);
    }

    #[test]
    fn the_longest_path_below_the_root_is_56_characters_after_the_registry() {
        let root = Path::new("");
        for subject in [sha256(b"x"), Digest::Sha512("a".repeat(128))] {
            let path = blob_dir_path(root, REG, &subject).join(FILE);
            assert_eq!(
                path.to_str().unwrap().len(),
                REG.len() + 1 + 6 + 1 + 2 + 1 + 30 + 1 + 14
            );
        }
    }
}
