// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `state/config-chain/current.toml` and its documents directory (ADR § 7.12.2, § 7.9).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ocx_oci::Digest;
use serde::{Deserialize, Serialize};

use crate::Config;
use crate::document::GateRefusal;

/// The pointer file: the one file that says which chain is live.
// Host state is derived, not kept backward compatible: an unknown `schema_version` reads as "no chain".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChainState {
    #[serde(rename = "schema_version")]
    pub format: u32,
    /// OCX version that wrote it (diagnostics only).
    #[serde(rename = "ocx_version")]
    pub written_by: String,
    pub resolved_at: String,
    /// The effective seed this chain is bound to.
    pub seed: String,
    /// Only when the seed reference is digest-pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_digest: Option<Digest>,
    /// The seed itself, or the accepted successor.
    pub root: String,
    /// Only when `ocx config update VERSION` chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_version: Option<String>,
    pub moved: bool,
    /// Moved, directly seeded host only: the `config.v2` seed document kept in `documents/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_config_digest: Option<Digest>,
    /// Load order: bases first, root last.
    #[serde(default, rename = "config_layer", skip_serializing_if = "Vec::is_empty")]
    pub config_layers: Vec<ChainLayerState>,
}

impl ChainState {
    pub const FORMAT: u32 = 1;
}

/// One `[[config_layer]]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChainLayerState {
    pub reference: String,
    /// Signature subject and source identity.
    pub manifest_digest: Digest,
    /// Names the file in `documents/`.
    pub config_digest: Digest,
    /// The manifest version annotation, absent when the manifest has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Signer identities (`signer_identities`) that satisfied the covering policies; absent for an unverified layer.
    #[serde(rename = "signer_identities", default, skip_serializing_if = "Option::is_none")]
    pub verified_by: Option<Vec<String>>,
    pub first_path: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_by: Option<String>,
    /// The `extends` entry text of the pin that overrode this layer's version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_entry: Option<String>,
    /// The digest a pin replaced, and the document whose entry named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_digest: Option<Digest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_in: Option<String>,
    /// Every non-first path that reached this layer (deduplicated diamond arms).
    #[serde(rename = "other_paths", default, skip_serializing_if = "Vec::is_empty")]
    pub also_via: Vec<Vec<String>>,
}

/// The one definition of the layout, shared with the refresh in `ocx_package_manager`.
// `ocx_config` cannot depend on `ocx_store`, so the path is owned here like `state/managed-config/`.
#[derive(Debug, Clone)]
pub struct ChainPaths {
    root: PathBuf,
}

impl ChainPaths {
    #[must_use]
    pub fn for_home(ocx_home: &Path) -> Self {
        Self {
            root: ocx_home.join("state").join("config-chain"),
        }
    }

    /// The directory the refresh lock is keyed on.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn pointer(&self) -> PathBuf {
        self.root.join("current.toml")
    }

    #[must_use]
    pub fn document(&self, config_digest: &Digest) -> PathBuf {
        self.root
            .join("documents")
            .join(format!("{}-{}.toml", config_digest.algorithm(), config_digest.hex()))
    }
}

/// The pointer and the documents it names, each hashed on read, in load order.
#[derive(Debug, Clone)]
pub struct StoredChain {
    pub state: ChainState,
    pub documents: Vec<(Digest, Vec<u8>)>,
}

/// Why a stored chain does not apply (ADR § 7.8.4). `SeedMismatch` reads as `ManagedSnapshotState::Unmatched`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ChainUnusable {
    #[error("the chain pointer cannot be read")]
    PointerUnreadable,
    /// A prefix, empty or non-UTF-8 pointer: what a crash or a bad copy leaves behind.
    #[error("the chain pointer is truncated or malformed")]
    PointerTorn,
    /// A required tier with no stored chain and no matching legacy snapshot: deleted, or of a format this binary
    /// does not read.
    #[error("no stored configuration chain or snapshot applies to this required tier")]
    StateAbsent,
    #[error("the chain was resolved for a different seed")]
    SeedMismatch,
    #[error("the stored document {config_digest} is missing or does not match its digest")]
    DocumentUnreadable { config_digest: Digest },
    #[error("`{reference}` is not applicable: {refusal}")]
    RequiresUnmet { reference: String, refusal: GateRefusal },
    /// A layer without `signer_identities` where signatures are `required` (ADR § 7.11.5).
    #[error("`{reference}` is not verified and signatures are required")]
    SignatureRequired { reference: String },
    /// A layer's `[mirrors]` entry would fail the host's transport checks, so loading the chain would brick the
    /// host and the fix could never arrive through it.
    #[error("config layer `{reference}` sets `mirrors.{key}`, which this host refuses: {detail}")]
    MirrorRefused {
        reference: String,
        key: String,
        detail: String,
    },
}

/// Failure of the refresh-side writes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ChainStateError {
    #[error("cannot write {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot encode the chain pointer")]
    Encode(#[source] toml::ser::Error),
    /// The reader refuses a pointer this large, so writing it would publish a chain nothing can read.
    #[error("the chain pointer is {len} bytes, over the {limit}-byte limit")]
    PointerTooLarge { len: usize, limit: u64 },
}

/// Pointer cap: a handful of layers, each a few hundred bytes.
const POINTER_CAP: u64 = 256 * 1024;
/// Document cap (ADR § 13.2); a larger file cannot be a document this crate accepted.
const DOCUMENT_CAP: u64 = 64 * 1024;
/// Last line of every pointer. The pointer is a prefix-parsable TOML file, so a copy cut at a line boundary
/// would parse as a shorter chain; the reader refuses any pointer without this line.
const POINTER_END: &str = "# ocx-chain-end\n";

fn io_error(path: PathBuf) -> impl FnOnce(std::io::Error) -> ChainStateError {
    move |source| ChainStateError::Io { path, source }
}

/// Lock-free read with the one retry of ADR § 7.9. `Ok(None)` when no pointer exists or its `schema_version` is
/// unknown (a newer file never applies).
///
/// # Errors
///
/// [`ChainUnusable`] when the pointer is torn or cannot be read, or a named document cannot be trusted;
/// readers say so and point at `ocx config update`, which repairs it.
pub fn read_chain(paths: &ChainPaths) -> Result<Option<StoredChain>, ChainUnusable> {
    read_chain_with_retry_hook(paths, || {})
}

/// Re-reads allowed while the pointer keeps moving under the reader (back-to-back refreshes).
const MAX_READ_ATTEMPTS: usize = 8;

/// [`read_chain`], running `before_retry` between a failed attempt and the pointer re-read. A reader that lost
/// a race with a refresh's commit and prune retries while the pointer it read has changed; it gives up only
/// when the same pointer names an unreadable document again, or after [`MAX_READ_ATTEMPTS`].
fn read_chain_with_retry_hook(
    paths: &ChainPaths,
    before_retry: impl FnMut(),
) -> Result<Option<StoredChain>, ChainUnusable> {
    read_chain_with_hooks(paths, before_retry, |_| {})
}

/// The retry loop with a second seam, `after_pointer(attempt)`, between a pointer read and its document reads:
/// the window a refresh's commit and prune lands in.
fn read_chain_with_hooks(
    paths: &ChainPaths,
    mut before_retry: impl FnMut(),
    mut after_pointer: impl FnMut(usize),
) -> Result<Option<StoredChain>, ChainUnusable> {
    let mut attempt = 1;
    loop {
        let Some(state) = read_pointer(paths)? else {
            return Ok(None);
        };
        after_pointer(attempt);
        match read_documents(paths, state.clone()) {
            Err(ChainUnusable::DocumentUnreadable { config_digest }) if attempt < MAX_READ_ATTEMPTS => {
                before_retry();
                attempt += 1;
                if read_pointer(paths)?.as_ref() == Some(&state) {
                    return Err(ChainUnusable::DocumentUnreadable { config_digest });
                }
            }
            other => return other,
        }
    }
}

/// The pointer alone, without its documents: `Ok(None)` when absent or of an unknown format.
///
/// # Errors
///
/// [`ChainUnusable::PointerTorn`] or [`ChainUnusable::PointerUnreadable`].
pub fn read_pointer(paths: &ChainPaths) -> Result<Option<ChainState>, ChainUnusable> {
    let bytes = match ocx_util::fs::read_bounded(&paths.pointer(), POINTER_CAP) {
        Ok(bytes) => bytes,
        Err(ocx_util::fs::BoundedReadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(None);
        }
        // Oversize or not a regular file is not something a refresh wrote.
        Err(
            ocx_util::fs::BoundedReadError::TooLarge { .. } | ocx_util::fs::BoundedReadError::NotRegularFile { .. },
        ) => {
            return Ok(None);
        }
        Err(_) => return Err(ChainUnusable::PointerUnreadable),
    };
    parse_pointer(&bytes)
}

fn read_documents(paths: &ChainPaths, state: ChainState) -> Result<Option<StoredChain>, ChainUnusable> {
    let named = state
        .config_layers
        .iter()
        .map(|layer| &layer.config_digest)
        .chain(state.seed_config_digest.as_ref());
    let mut documents = Vec::new();
    for digest in named {
        let unreadable = || ChainUnusable::DocumentUnreadable {
            config_digest: digest.clone(),
        };
        let document = ocx_util::fs::read_bounded(&paths.document(digest), DOCUMENT_CAP).map_err(|_| unreadable())?;
        if digest.algorithm().hash(&document) != *digest {
            return Err(unreadable());
        }
        documents.push((digest.clone(), document));
    }
    Ok(Some(StoredChain { state, documents }))
}

/// `Ok(None)` for an unknown-format pointer, `PointerTorn` for a torn or unparsable one.
fn parse_pointer(bytes: &[u8]) -> Result<Option<ChainState>, ChainUnusable> {
    let torn = || ChainUnusable::PointerTorn;
    let text = std::str::from_utf8(bytes).map_err(|_| torn())?;
    // `schema_version` first: a newer pointer need not fit this struct, nor end the way this binary's pointers do.
    let header: toml::Table = toml::from_str(text).map_err(|_| torn())?;
    match header.get("schema_version").and_then(toml::Value::as_integer) {
        Some(format) if format != i64::from(ChainState::FORMAT) => return Ok(None),
        _ => {}
    }
    if !text.ends_with(POINTER_END) {
        return Err(torn());
    }
    toml::from_str(text).map(Some).map_err(|_| torn())
}

/// Publishes one document by temporary file and rename (blocking; callers use `spawn_blocking`).
///
/// # Errors
///
/// [`ChainStateError::Io`] when the bytes do not hash to `config_digest`, or the write or rename fails.
pub fn write_document(paths: &ChainPaths, config_digest: &Digest, bytes: &[u8]) -> Result<(), ChainStateError> {
    let target = paths.document(config_digest);
    // A document filed under a digest it does not have would only be found out by the next reader.
    if config_digest.algorithm().hash(bytes) != *config_digest {
        return Err(ChainStateError::Io {
            path: target,
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, "bytes do not hash to the digest"),
        });
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(io_error(dir.to_path_buf()))?;
    }
    ocx_util::fs::write_private_file_atomic(&target, bytes).map_err(io_error(target))
}

/// Replaces `current.toml` atomically: the commit point of a refresh.
///
/// # Errors
///
/// [`ChainStateError`] when encoding or the rename fails.
pub fn write_pointer(paths: &ChainPaths, state: &ChainState) -> Result<(), ChainStateError> {
    let mut text = toml::to_string(state).map_err(ChainStateError::Encode)?;
    text.push_str(POINTER_END);
    if text.len() as u64 > POINTER_CAP {
        return Err(ChainStateError::PointerTooLarge {
            len: text.len(),
            limit: POINTER_CAP,
        });
    }
    std::fs::create_dir_all(paths.root()).map_err(io_error(paths.root().to_path_buf()))?;
    let target = paths.pointer();
    ocx_util::fs::write_private_file_atomic(&target, text.as_bytes()).map_err(io_error(target))
}

/// Removes every document no kept digest names; best effort.
pub fn prune_documents(paths: &ChainPaths, keep: &BTreeSet<Digest>) {
    let kept: BTreeSet<PathBuf> = keep.iter().map(|digest| paths.document(digest)).collect();
    let Ok(entries) = std::fs::read_dir(paths.root().join("documents")) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !kept.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `ocx config history undo`: pointer first, then documents.
///
/// # Errors
///
/// [`ChainStateError::Io`] when the pointer cannot be removed.
pub fn remove_chain(paths: &ChainPaths) -> Result<(), ChainStateError> {
    let pointer = paths.pointer();
    match std::fs::remove_file(&pointer) {
        Ok(()) => {}
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(ChainStateError::Io { path: pointer, source }),
    }
    // Best effort: with the pointer gone the documents are unreferenced, and a later prune removes them.
    let _ = std::fs::remove_dir_all(paths.root().join("documents"));
    Ok(())
}

/// A layer of a stored chain as the loader hands it to `config why`.
#[derive(Debug, Clone)]
pub struct LoadedChain {
    pub state: ChainState,
    /// Load order, parallel to `state.config_layers`.
    pub layers: Vec<LoadedLayer>,
}

#[derive(Debug, Clone)]
pub struct LoadedLayer {
    pub entry: ChainLayerState,
    pub config: Config,
    /// The document's own TOML table, so `ocx config why` reads the keys the layer wrote, not the typed fold.
    pub raw: toml::Table,
    /// Keys of this layer that a host-local tier overrode.
    pub dropped: Vec<crate::trust_filter::DroppedKey>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ADR § 7.12.2 verbatim, the `sha256:…` placeholders replaced by well-formed digests.
    const EXAMPLE: &str = r#"
schema_version = 1
ocx_version = "0.7.0"
resolved_at = "2026-12-04T10:00:00Z"
seed = "registry.corp/ocx/config:1"                  # effective seed this chain is bound to
seed_digest = "sha256:1111111111111111111111111111111111111111111111111111111111111111"
root = "registry.corp/ocx/config-v2/leaf-ber:2"      # seed itself, or the accepted successor
root_version = "2.1.0"                               # omitted unless `ocx config update VERSION` chose it
moved = true
seed_config_digest = "sha256:2222222222222222222222222222222222222222222222222222222222222222"

[[config_layer]]                                     # load order: bases first, root last
reference = "registry.corp/ocx/config-v2/org:1"
manifest_digest = "sha256:3333333333333333333333333333333333333333333333333333333333333333"
config_digest = "sha256:4444444444444444444444444444444444444444444444444444444444444444"
version = "1.4.0"                                    # manifest version annotation, omitted when absent
signer_identities = ["org-ci@corp.example"]                # omitted when the layer was accepted unverified (§ 7.11.3)
first_path = ["registry.corp/ocx/config-v2/leaf-ber:2", "registry.corp/ocx/config-v2/org:1"]
pinned_by = "registry.corp/ocx/config-v2/leaf-ber:2" # omitted unless an override acted
"#;

    #[test]
    fn chain_state_current_toml_example_round_trips() {
        let state: ChainState = toml::from_str(EXAMPLE).expect("the ADR example parses");
        assert_eq!(state.format, ChainState::FORMAT);
        assert_eq!(state.config_layers.len(), 1);
        assert_eq!(
            state.config_layers[0].verified_by.as_deref(),
            Some(&["org-ci@corp.example".to_owned()][..])
        );

        let written = toml::to_string(&state).expect("state serializes");
        let original: toml::Value = toml::from_str(EXAMPLE).expect("example is TOML");
        let rewritten: toml::Value = toml::from_str(&written).expect("output is TOML");
        assert_eq!(
            original, rewritten,
            "writing the state must reproduce the example's every key"
        );
        assert_eq!(toml::from_str::<ChainState>(&written).expect("reparse"), state);
    }

    #[test]
    fn optional_keys_are_omitted_when_absent() {
        let minimal = r#"
schema_version = 1
ocx_version = "0.7.0"
resolved_at = "2026-12-04T10:00:00Z"
seed = "registry.corp/ocx/config:1"
root = "registry.corp/ocx/config:1"
moved = false
"#;
        let state: ChainState = toml::from_str(minimal).expect("minimal state parses");
        assert!(state.config_layers.is_empty());
        let written = toml::to_string(&state).expect("serializes");
        for omitted in ["seed_digest", "root_version", "seed_config_digest", "config_layer"] {
            assert!(!written.contains(omitted), "{omitted} must be omitted:\n{written}");
        }
    }

    fn digest_of(bytes: &[u8]) -> Digest {
        ocx_oci::digest::Algorithm::Sha256.hash(bytes)
    }

    fn layer(reference: &str, config_digest: &Digest) -> ChainLayerState {
        ChainLayerState {
            reference: reference.to_owned(),
            manifest_digest: digest_of(reference.as_bytes()),
            config_digest: config_digest.clone(),
            version: None,
            verified_by: None,
            first_path: vec![reference.to_owned()],
            pinned_by: None,
            pin_entry: None,
            replaced_digest: None,
            replaced_in: None,
            also_via: Vec::new(),
        }
    }

    fn state_naming(layers: Vec<ChainLayerState>) -> ChainState {
        ChainState {
            format: ChainState::FORMAT,
            written_by: "0.7.0".to_owned(),
            resolved_at: "2026-12-04T10:00:00Z".to_owned(),
            seed: "registry.corp/ocx/config:1".to_owned(),
            seed_digest: None,
            root: "registry.corp/ocx/config:1".to_owned(),
            root_version: None,
            moved: false,
            seed_config_digest: None,
            config_layers: layers,
        }
    }

    /// Two documents and a pointer naming both, published the way a refresh does.
    fn publish_chain(paths: &ChainPaths) -> (ChainState, Vec<(Digest, Vec<u8>)>) {
        let documents: Vec<(Digest, Vec<u8>)> = [&b"[patches]\n"[..], &b"[facts]\nkind = \"x\"\n"[..]]
            .into_iter()
            .map(|bytes| (digest_of(bytes), bytes.to_vec()))
            .collect();
        for (digest, bytes) in &documents {
            write_document(paths, digest, bytes).expect("document writes");
        }
        let state = state_naming(vec![
            layer("registry.corp/ocx/config-v2/org:1", &documents[0].0),
            layer("registry.corp/ocx/config-v2/leaf:1", &documents[1].0),
        ]);
        write_pointer(paths, &state).expect("pointer writes");
        (state, documents)
    }

    fn paths_in(dir: &tempfile::TempDir) -> ChainPaths {
        ChainPaths::for_home(dir.path())
    }

    #[test]
    fn write_pointer_is_the_commit_point() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let bytes = b"[patches]\n";
        let digest = digest_of(bytes);
        write_document(&paths, &digest, bytes).unwrap();
        assert!(
            read_chain(&paths).unwrap().is_none(),
            "a document alone is not a chain: nothing is live before the pointer"
        );

        let first = state_naming(vec![layer("registry.corp/a:1", &digest)]);
        write_pointer(&paths, &first).unwrap();
        let stored = read_chain(&paths).unwrap().expect("pointer makes the chain live");
        assert_eq!(stored.state, first);
        assert_eq!(stored.documents, vec![(digest.clone(), bytes.to_vec())]);

        // A new document alone leaves the old chain live; the second pointer replaces the first.
        let newer = b"[facts]\nk = \"v\"\n";
        let newer_digest = digest_of(newer);
        write_document(&paths, &newer_digest, newer).unwrap();
        assert_eq!(read_chain(&paths).unwrap().unwrap().state, first);
        let second = state_naming(vec![layer("registry.corp/a:2", &newer_digest)]);
        write_pointer(&paths, &second).unwrap();
        assert_eq!(read_chain(&paths).unwrap().unwrap().state, second);

        let strays: Vec<_> = std::fs::read_dir(paths.root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "current.toml" && name != "documents")
            .collect();
        assert!(strays.is_empty(), "no temporary file stays behind: {strays:?}");
    }

    #[test]
    fn read_chain_returns_documents_in_layer_order_then_the_seed_document() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (mut state, documents) = publish_chain(&paths);
        let seed = b"[registry]\n";
        let seed_digest = digest_of(seed);
        write_document(&paths, &seed_digest, seed).unwrap();
        state.moved = true;
        state.seed_config_digest = Some(seed_digest.clone());
        write_pointer(&paths, &state).unwrap();

        let stored = read_chain(&paths).unwrap().unwrap();
        let mut expected = documents;
        expected.push((seed_digest, seed.to_vec()));
        assert_eq!(stored.documents, expected);
    }

    #[test]
    fn read_chain_without_a_pointer_is_no_chain() {
        let home = tempfile::tempdir().unwrap();
        assert!(read_chain(&paths_in(&home)).unwrap().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_pointer_is_unusable_not_absent() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        publish_chain(&paths);
        let pointer = paths.pointer();
        std::fs::set_permissions(&pointer, std::fs::Permissions::from_mode(0o000)).unwrap();

        let readable = std::fs::File::open(&pointer).is_ok();
        let pointer_result = read_pointer(&paths);
        let chain_result = read_chain(&paths);
        // Restore before any assertion can panic, so the tempdir can be removed.
        std::fs::set_permissions(&pointer, std::fs::Permissions::from_mode(0o644)).unwrap();

        if readable {
            return; // root reads a mode 000 file: the failure cannot be produced here
        }
        assert!(matches!(pointer_result, Err(ChainUnusable::PointerUnreadable)));
        assert!(matches!(chain_result, Err(ChainUnusable::PointerUnreadable)));
    }

    #[test]
    fn read_chain_unknown_schema_version_is_no_chain() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        std::fs::create_dir_all(paths.root()).unwrap();
        // A future format may not even fit today's struct: only `schema_version` is looked at first.
        std::fs::write(
            paths.pointer(),
            "schema_version = 99\nsomething_new = [1, 2]\n# ocx-chain-end\n",
        )
        .unwrap();
        assert!(read_chain(&paths).unwrap().is_none());
    }

    #[test]
    fn read_chain_unknown_schema_version_without_end_marker_is_no_chain() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        std::fs::create_dir_all(paths.root()).unwrap();
        std::fs::write(paths.pointer(), "schema_version = 99\nsomething_new = [1, 2]\n").unwrap();
        assert!(
            read_chain(&paths).unwrap().is_none(),
            "a newer ocx's pointer is not a torn one"
        );
    }

    #[test]
    fn write_pointer_refuses_what_the_reader_would_refuse() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let mut state = state_naming(vec![]);
        state.written_by = "x".repeat(POINTER_CAP as usize);
        let error = write_pointer(&paths, &state).expect_err("over the cap");
        assert!(matches!(error, ChainStateError::PointerTooLarge { .. }), "{error:?}");
        assert!(!paths.pointer().exists(), "nothing was written");
    }

    #[test]
    fn read_chain_document_hash_mismatch_is_unusable() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (state, documents) = publish_chain(&paths);
        std::fs::write(paths.document(&documents[1].0), b"[facts]\nkind = \"tampered\"\n").unwrap();

        let error = read_chain(&paths).expect_err("a document that does not hash to its name never applies");
        assert_eq!(
            error,
            ChainUnusable::DocumentUnreadable {
                config_digest: state.config_layers[1].config_digest.clone()
            }
        );
    }

    #[test]
    fn read_chain_missing_document_is_unusable() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, documents) = publish_chain(&paths);
        std::fs::remove_file(paths.document(&documents[0].0)).unwrap();
        assert!(matches!(
            read_chain(&paths),
            Err(ChainUnusable::DocumentUnreadable { .. })
        ));
    }

    #[test]
    fn read_chain_retries_once_when_document_pruned_between_reads() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, old_documents) = publish_chain(&paths);

        // A healthy read never reaches the retry.
        let mut ran = 0;
        read_chain_with_retry_hook(&paths, || ran += 1).unwrap().unwrap();
        assert_eq!(ran, 0);

        // A refresh commits and prunes after the reader took the old pointer but before it read the documents:
        // the first attempt finds a document gone, the re-read pointer names the new chain.
        std::fs::remove_file(paths.document(&old_documents[0].0)).unwrap();
        let newer = b"[facts]\ngeneration = \"2\"\n";
        let newer_digest = digest_of(newer);
        let second = state_naming(vec![layer("registry.corp/a:2", &newer_digest)]);
        let stored = read_chain_with_retry_hook(&paths, || {
            ran += 1;
            write_document(&paths, &newer_digest, newer).unwrap();
            write_pointer(&paths, &second).unwrap();
        })
        .unwrap()
        .expect("the retry reads the new chain");
        assert_eq!(ran, 1, "the pointer is re-read once");
        assert_eq!(stored.state, second);
    }

    #[test]
    fn read_chain_retries_through_two_consecutive_refreshes() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (first, first_documents) = publish_chain(&paths);
        let generation = |n: u8| {
            let bytes = format!("[facts]\ngeneration = \"{n}\"\n").into_bytes();
            let digest = digest_of(&bytes);
            let state = state_naming(vec![layer(&format!("registry.corp/a:{n}"), &digest)]);
            (state, digest, bytes)
        };
        let (second, second_digest, second_bytes) = generation(2);
        let (third, third_digest, third_bytes) = generation(3);
        let _ = first;

        // Each of the first two attempts loses to a refresh that commits and prunes the chain it just read.
        let stored = read_chain_with_hooks(
            &paths,
            || {},
            |attempt| match attempt {
                1 => {
                    write_document(&paths, &second_digest, &second_bytes).unwrap();
                    write_pointer(&paths, &second).unwrap();
                    std::fs::remove_file(paths.document(&first_documents[0].0)).unwrap();
                }
                2 => {
                    write_document(&paths, &third_digest, &third_bytes).unwrap();
                    write_pointer(&paths, &third).unwrap();
                    std::fs::remove_file(paths.document(&second_digest)).unwrap();
                }
                _ => {}
            },
        )
        .unwrap()
        .expect("the reader follows the pointer to the newest chain");
        assert_eq!(stored.state, third);
    }

    #[test]
    fn read_chain_second_failure_after_the_retry_is_unusable() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, documents) = publish_chain(&paths);
        std::fs::remove_file(paths.document(&documents[0].0)).unwrap();
        let mut ran = 0;
        let result = read_chain_with_retry_hook(&paths, || ran += 1);
        assert_eq!(ran, 1, "exactly one retry");
        assert!(matches!(result, Err(ChainUnusable::DocumentUnreadable { .. })));
    }

    #[test]
    fn prune_keeps_listed_and_previous_generation() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, documents) = publish_chain(&paths);
        let stale = b"[facts]\nold = \"1\"\n";
        let stale_digest = digest_of(stale);
        write_document(&paths, &stale_digest, stale).unwrap();
        std::fs::write(paths.document(&stale_digest).with_extension("tmp"), b"crash leftover").unwrap();

        // The caller passes the new and the previous pointer's digests: both generations stay.
        let keep: BTreeSet<Digest> = documents.iter().map(|(digest, _)| digest.clone()).collect();
        prune_documents(&paths, &keep);

        for (digest, _) in &documents {
            assert!(paths.document(digest).is_file(), "{digest} is listed and must stay");
        }
        assert!(!paths.document(&stale_digest).exists());
        let left = std::fs::read_dir(paths.root().join("documents")).unwrap().count();
        assert_eq!(left, documents.len(), "unlisted files, leftovers included, are removed");
    }

    #[test]
    fn prune_without_a_documents_directory_is_a_no_op() {
        let home = tempfile::tempdir().unwrap();
        prune_documents(&paths_in(&home), &BTreeSet::new());
    }

    #[test]
    fn remove_chain_removes_pointer_first() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, documents) = publish_chain(&paths);
        remove_chain(&paths).unwrap();
        assert!(!paths.pointer().exists());
        assert!(!paths.root().join("documents").exists());
        assert!(read_chain(&paths).unwrap().is_none());
        for (digest, _) in &documents {
            assert!(!paths.document(digest).exists());
        }
        // Removing what is not there is fine.
        remove_chain(&paths).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn remove_chain_leaves_no_live_pointer_even_when_documents_cannot_go() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        publish_chain(&paths);
        let documents_dir = paths.root().join("documents");
        std::fs::set_permissions(&documents_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let probe_blocked = std::fs::File::create(documents_dir.join("probe")).is_err();

        let outcome = remove_chain(&paths);
        std::fs::set_permissions(&documents_dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        outcome.expect("documents are removed best effort");
        assert!(!paths.pointer().exists(), "the pointer goes first and is gone");
        if probe_blocked {
            assert!(
                documents_dir.exists(),
                "the unremovable documents stay for a later prune"
            );
        }
    }

    #[test]
    fn torn_pointer_every_truncation_point_is_unusable() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        publish_chain(&paths);
        let whole = std::fs::read(paths.pointer()).unwrap();
        assert!(read_chain(&paths).unwrap().is_some());

        for cut in 0..whole.len() {
            std::fs::write(paths.pointer(), &whole[..cut]).unwrap();
            assert!(
                matches!(read_chain(&paths), Err(ChainUnusable::PointerTorn)),
                "a pointer cut at byte {cut} of {} must be unusable, never a partial chain or silently no chain",
                whole.len()
            );
        }
    }

    #[test]
    fn torn_document_every_truncation_point_is_unusable() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let (_, documents) = publish_chain(&paths);
        let target = paths.document(&documents[0].0);
        for cut in 0..documents[0].1.len() {
            std::fs::write(&target, &documents[0].1[..cut]).unwrap();
            assert!(
                matches!(read_chain(&paths), Err(ChainUnusable::DocumentUnreadable { .. })),
                "a document cut at byte {cut} must not hash to its name"
            );
        }
    }

    #[test]
    fn write_document_refuses_bytes_that_do_not_hash_to_the_digest() {
        let home = tempfile::tempdir().unwrap();
        let paths = paths_in(&home);
        let wrong = digest_of(b"other");
        let error = write_document(&paths, &wrong, b"[patches]\n").unwrap_err();
        assert!(matches!(error, ChainStateError::Io { .. }));
        assert!(!paths.document(&wrong).exists());
    }

    #[test]
    fn state_paths_built_from_parsed_digest_only() {
        for hostile in [
            "sha256:../../etc/passwd",
            "sha256:../x",
            "../sha256:ab",
            "sha256:ab/../../x",
            "sha256:",
        ] {
            assert!(
                Digest::try_from(hostile).is_err(),
                "{hostile} must not parse into a digest"
            );
        }
        // The only name a document gets is `<algorithm>-<hex>.toml` inside `documents/`.
        let paths = ChainPaths::for_home(Path::new("/h"));
        let digest = digest_of(b"x");
        let file = paths.document(&digest);
        assert_eq!(file.parent(), Some(Path::new("/h/state/config-chain/documents")));
        assert!(
            file.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        );
    }

    #[test]
    fn chain_paths_are_built_under_state_config_chain() {
        let paths = ChainPaths::for_home(Path::new("/home/ocx"));
        assert_eq!(paths.root(), Path::new("/home/ocx/state/config-chain"));
        assert_eq!(paths.pointer(), Path::new("/home/ocx/state/config-chain/current.toml"));
        let digest = Digest::try_from(format!("sha256:{}", "ab".repeat(32))).expect("valid digest");
        assert_eq!(
            paths.document(&digest),
            Path::new("/home/ocx/state/config-chain/documents").join(format!("sha256-{}.toml", "ab".repeat(32)))
        );
    }
}
