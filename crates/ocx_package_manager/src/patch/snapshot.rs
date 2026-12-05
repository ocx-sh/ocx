// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Patch-tier snapshot — the site-patch tier's equivalent of `ocx.lock`, written
//! by `ocx patch freeze` and preferred by compose over live tag lookups.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

use ocx_oci::PackageRef;
use ocx_store::file_structure::FileStructure;

use crate::SitePatchRoots;
use crate::patch::admit::{PinKey, pin_admitted_digest, read_pin};

/// File name of the patch snapshot, sibling to `ocx.lock`.
pub const PATCH_SNAPSHOT_FILE: &str = "patches.snapshot.json";

/// On-disk version tag for the patch snapshot format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize_repr, Deserialize_repr)]
#[repr(u8)]
pub enum SnapshotVersion {
    /// Companion keys carry the tag (`registry/repository:tag`); the v1 (descriptor) world. Every 0.6.x binary reads it.
    V2 = 2,
    /// `companions` and the ordered `rule_sets`; the v2 (rule-set) world. Written only when a rule set is pinned
    /// (§ 7.12.5); a 0.6.x binary refuses it.
    V3 = 3,
}

impl SnapshotVersion {
    /// The version a v1-world freeze writes. [`PatchSnapshot`] is this version's shape; version selection is
    /// `ocx patch freeze`'s (§ 7.12.5).
    pub const CURRENT: Self = Self::V2;
}

/// The [`PatchSnapshot::companions`] key for a companion identifier:
/// `registry/repository:tag`; write and read both go through here.
// `tag_or_latest()`, or the key misses the patch-companion record keyed by the same value.
pub fn companion_key(companion_id: &ocx_oci::PackageRef) -> String {
    format!(
        "{}/{}:{}",
        companion_id.registry(),
        companion_id.repository(),
        companion_id.tag_or_latest()
    )
}

/// Inverse of [`companion_key`]: the tagged identifier a key names, or `None`
/// when the key is not in that grammar.
// A registry (even with a port) ends at the first `/`; a repository has no `:`, so the tag starts at the last.
pub fn companion_key_identifier(key: &str) -> Option<ocx_oci::PackageRef> {
    let (registry, rest) = key.split_once('/')?;
    let (repository, tag) = rest.rsplit_once(':')?;
    Some(ocx_oci::PackageRef::new_registry(repository, registry).clone_with_tag(tag))
}

/// Frozen view of the active site-patch tier for reproducible builds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchSnapshot {
    /// Format version. Unknown versions are rejected on deserialise.
    pub version: SnapshotVersion,
    /// Companion packages pinned by the snapshot: [`companion_key`] → digest at freeze time.
    // Keyed by tag, not repository: one repository at two tags is two companions, and a
    // repository-only key makes a freeze drop one.
    pub companions: BTreeMap<String, ocx_oci::Digest>,
    /// Descriptor sources pinned by the snapshot: canonical `registry/repository`
    /// → manifest digest at freeze time. Compose loads each by digest, so a
    /// post-freeze `ocx patch sync` cannot change a frozen build; an absent source
    /// is not composed.
    pub descriptors: BTreeMap<String, ocx_oci::Digest>,
}

/// One rule set a version 3 snapshot freezes (§ 7.12.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRuleSet {
    /// The source as written in the configuration; kept whole so the folded sources stay representable.
    pub source: String,
    /// The manifest digest frozen.
    pub digest: ocx_oci::Digest,
}

/// The version 3 snapshot: the frozen companions and the rule sets in compose order, one per repository key.
/// No `descriptors`: version 3 is the rule-set world only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchSnapshotV3 {
    /// Always [`SnapshotVersion::V3`]; a document with another value fails to parse here.
    pub version: SnapshotVersion,
    /// As in [`PatchSnapshot::companions`].
    pub companions: BTreeMap<String, ocx_oci::Digest>,
    /// The listed rule sets, in compose order.
    pub rule_sets: Vec<SnapshotRuleSet>,
}

impl PatchSnapshotV3 {
    /// A version 3 snapshot of `companions` and `rule_sets`.
    pub fn new(companions: BTreeMap<String, ocx_oci::Digest>, rule_sets: Vec<SnapshotRuleSet>) -> Self {
        Self {
            version: SnapshotVersion::V3,
            companions,
            rule_sets,
        }
    }

    /// Write this snapshot as pretty-printed JSON, creating the parent directory if absent.
    ///
    /// # Errors
    ///
    /// The path cannot be created or the JSON cannot be serialised.
    pub async fn write(&self, path: &Path) -> crate::Result<()> {
        use ocx_util::prelude::SerdeExt;
        self.write_json(path).await.map_err(Into::into)
    }
}

/// A snapshot of either readable version; the version decides the patch world while it is active (§ 7.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotDocument {
    /// Version 2: the descriptor world.
    V2(PatchSnapshot),
    /// Version 3: the rule-set world.
    V3(PatchSnapshotV3),
}

impl SnapshotDocument {
    /// Parses snapshot bytes of version 2 or 3; `path` only names the file in an error.
    ///
    /// # Errors
    ///
    /// Not JSON of the version's shape, or a `version` other than 2 and 3 (`UnsupportedSnapshotVersion`).
    pub fn parse(bytes: &[u8], path: &Path) -> crate::Result<Self> {
        let malformed = |error: serde_json::Error| crate::patch::PatchError::SnapshotMalformed {
            path: path.display().to_string(),
            detail: error.to_string(),
        };
        let raw: serde_json::Value = serde_json::from_slice(bytes).map_err(malformed)?;
        match raw.get("version").and_then(serde_json::Value::as_u64) {
            Some(3) => Ok(Self::V3(serde_json::from_slice(bytes).map_err(malformed)?)),
            Some(2) | None => Ok(Self::V2(serde_json::from_slice(bytes).map_err(malformed)?)),
            Some(found) => Err(crate::patch::PatchError::UnsupportedSnapshotVersion {
                path: path.display().to_string(),
                found,
                expected: "2 or 3",
            }
            .into()),
        }
    }

    /// Reads a snapshot of version 2 or 3, with the digest of the bytes it was parsed from.
    ///
    /// `Ok(None)` when the file is absent.
    ///
    /// # Errors
    ///
    /// As [`SnapshotDocument::parse`], or the file cannot be read.
    pub async fn read(path: &Path) -> crate::Result<Option<(Self, ocx_oci::Digest)>> {
        let Some(bytes) = read_bytes(path).await? else {
            return Ok(None);
        };
        let document = Self::parse(&bytes, path)?;
        Ok(Some((document, ocx_oci::Algorithm::Sha256.hash(&bytes))))
    }

    /// The version this document carries.
    pub fn version(&self) -> SnapshotVersion {
        match self {
            Self::V2(_) => SnapshotVersion::V2,
            Self::V3(_) => SnapshotVersion::V3,
        }
    }
}

impl SnapshotDocument {
    /// Write this snapshot as pretty-printed JSON, creating the parent directory if absent.
    ///
    /// # Errors
    ///
    /// The path cannot be created or the JSON cannot be serialised.
    pub async fn write(&self, path: &Path) -> crate::Result<()> {
        match self {
            Self::V2(snapshot) => snapshot.write(path).await,
            Self::V3(snapshot) => snapshot.write(path).await,
        }
    }
}

/// The pin a rule-set source is admitted under: the digest pin of a source written with a digest, else its tag
/// pin. Mirrors `admit_rule_set`'s key choice.
fn source_pin_key(source: &PackageRef) -> PinKey {
    match source.digest() {
        Some(digest) => PinKey::Digest(digest),
        None => PinKey::Tag(source.tag_or_latest().to_string()),
    }
}

pub(crate) fn parse_source(source: &str, default_registry: &str) -> crate::Result<PackageRef> {
    PackageRef::parse_with_default_registry(source, default_registry)
        .map_err(|error| crate::patch::PatchError::unsynced(source, error).into())
}

impl crate::PackageManager {
    /// The rule sets of the active version 3 snapshot, empty while none is active.
    pub(crate) fn snapshot_rule_sets(&self) -> &[SnapshotRuleSet] {
        self.patch_v2()
            .and_then(|v2| v2.snapshot.as_ref())
            .map_or(&[], |snapshot| &snapshot.rule_sets)
    }

    /// The companions the active version 3 snapshot pins, as `(identifier, top digest)`; the version 2 map is
    /// [`PatchSnapshot::companions`].
    pub(crate) fn snapshot_v3_companions(&self) -> Vec<(PackageRef, ocx_oci::Digest)> {
        self.patch_v2()
            .and_then(|v2| v2.snapshot.as_ref())
            .into_iter()
            .flat_map(|snapshot| &snapshot.companions)
            .filter_map(|(key, digest)| Some((companion_key_identifier(key)?, digest.clone())))
            .collect()
    }

    /// The receiving host's rule-set trust inputs and the live chain's delegations; `None` outside the rule-set
    /// world, where the manager carries neither.
    pub(crate) fn rule_set_admission(
        &self,
    ) -> Option<(
        crate::tasks::document_trust::TrustInputs,
        crate::tasks::patch_discovery::ChainDelegations,
    )> {
        let v2 = self.patch_v2()?;
        Some((v2.trust.clone(), v2.delegations.clone()))
    }
}

/// What `ocx patch freeze` writes (§ 7.12.5): version 3 when `rule_sources` names rule sets, else version 2.
///
/// Every source must have a pin that counts; otherwise nothing is written and the first offender is
/// `patch_source_unsynced`. Each listed rule set is also recorded under a `digest.*` pin, so a later sync that
/// moves a tag pin leaves the frozen set admitted.
///
/// # Errors
///
/// A source with no pin that counts, an unparsable source, or an unreadable or unwritable pin.
pub fn freeze_snapshot(
    store: &FileStructure,
    roots: &SitePatchRoots,
    rule_sources: &[String],
    default_registry: &str,
    signatures_required: &dyn Fn(&PackageRef) -> bool,
) -> crate::Result<SnapshotDocument> {
    if rule_sources.is_empty() {
        return Ok(SnapshotDocument::V2(PatchSnapshot::from_roots(roots)));
    }
    let mut frozen = Vec::with_capacity(rule_sources.len());
    for source in rule_sources {
        let parsed = parse_source(source, default_registry)?;
        let repository = parsed.without_specifiers();
        let unsynced = |detail: &str| crate::patch::PatchError::unsynced(source.clone(), detail);
        let pin = read_pin(store, &repository, &source_pin_key(&parsed))?.ok_or_else(|| unsynced("no pin"))?;
        if !pin.counts(signatures_required(&repository)) {
            return Err(unsynced("its pin is unverified and signatures are required").into());
        }
        frozen.push((repository, pin, source));
    }
    let mut rule_sets = Vec::with_capacity(frozen.len());
    for (repository, pin, source) in frozen {
        pin_admitted_digest(store, &repository, &pin)?;
        rule_sets.push(SnapshotRuleSet {
            source: source.clone(),
            digest: pin.digest,
        });
    }
    let companions = PatchSnapshot::from_roots(roots).companions;
    Ok(SnapshotDocument::V3(PatchSnapshotV3::new(companions, rule_sets)))
}

/// Whether a version 3 entry is admitted (§ 7.12.5): a pin of its repository names the entry's digest, either its
/// `digest.*` pin or the `tag.*` pin of its source, and that pin counts. Blob presence is not admission.
///
/// # Errors
///
/// An unparsable source or an unreadable pin.
pub fn rule_set_entry_admitted(
    store: &FileStructure,
    entry: &SnapshotRuleSet,
    default_registry: &str,
    signatures_required: bool,
) -> crate::Result<bool> {
    let source = parse_source(&entry.source, default_registry)?;
    let repository = source.without_specifiers();
    let mut keys = vec![PinKey::Digest(entry.digest.clone())];
    if source.digest().is_none() {
        keys.push(source_pin_key(&source));
    }
    for key in keys {
        if let Some(pin) = read_pin(store, &repository, &key)?
            && pin.digest == entry.digest
            && pin.counts(signatures_required)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The file's bytes, `None` when it is absent.
async fn read_bytes(path: &Path) -> crate::Result<Option<Vec<u8>>> {
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(crate::error::file_error(path, error)),
    }
}

impl PatchSnapshot {
    /// Build a snapshot from live [`SitePatchRoots`]; equal roots yield byte-identical output.
    pub fn from_roots(roots: &SitePatchRoots) -> Self {
        let mut companions = BTreeMap::new();
        for pinned in &roots.companions {
            companions.insert(companion_key(pinned.as_identifier()), pinned.digest());
        }

        let mut descriptors = BTreeMap::new();
        for (source_key, digest) in &roots.descriptor_pins {
            descriptors.insert(source_key.clone(), digest.clone());
        }

        Self {
            version: SnapshotVersion::CURRENT,
            companions,
            descriptors,
        }
    }

    /// Write this snapshot to the given path as pretty-printed JSON, creating
    /// the parent directory if absent.
    ///
    /// # Errors
    ///
    /// The path cannot be created or the JSON cannot be serialised.
    pub async fn write(&self, path: &Path) -> crate::Result<()> {
        use ocx_util::prelude::SerdeExt;
        self.write_json(path).await.map_err(Into::into)
    }

    /// Read a version 2 snapshot from the given path, with the digest of the bytes it was
    /// parsed from. A version 3 file is refused here; callers that must read both use
    /// [`SnapshotDocument::read`].
    ///
    /// Returns `Ok(None)` when the file is absent. The digest is of *this* parse's
    /// bytes, or an execution record could name a file the invocation never composed against.
    ///
    /// # Errors
    ///
    /// The file exists but cannot be parsed, or carries a `version` other than
    /// [`SnapshotVersion::CURRENT`].
    pub async fn read(path: &Path) -> crate::Result<Option<(Self, ocx_oci::Digest)>> {
        let Some(bytes) = read_bytes(path).await? else {
            return Ok(None);
        };

        // Peek at `version` first, or `serde_repr` rejects an older file as an opaque error with no remedy.
        let malformed = |error: serde_json::Error| crate::patch::PatchError::SnapshotMalformed {
            path: path.display().to_string(),
            detail: error.to_string(),
        };
        let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(malformed)?;
        if let Some(found) = raw.get("version").and_then(serde_json::Value::as_u64)
            && found != SnapshotVersion::CURRENT as u64
        {
            return Err(crate::patch::PatchError::UnsupportedSnapshotVersion {
                path: path.display().to_string(),
                found,
                expected: "2",
            }
            .into());
        }

        let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
        Ok(Some((serde_json::from_slice(&bytes).map_err(malformed)?, digest)))
    }
}

// ── PatchSnapshot + SnapshotVersion tests ───────────────────────────────────

#[cfg(test)]
mod spec_tests {
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    use crate::{
        SitePatchRoots,
        patch::snapshot::{PatchSnapshot, SnapshotVersion, companion_key, companion_key_identifier},
    };
    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};

    // ── Test helpers ──────────────────────────────────────────────────────────

    fn sha256(hex_char: char) -> Digest {
        Digest::Sha256(hex_char.to_string().repeat(64))
    }

    fn pinned_id(registry: &str, repo: &str, hex_char: char) -> PinnedPackageRef {
        let id = PackageRef::new_registry(repo, registry).clone_with_digest(sha256(hex_char));
        PinnedPackageRef::try_from(id).unwrap()
    }

    fn pinned_id_tagged(registry: &str, repo: &str, tag: &str, hex_char: char) -> PinnedPackageRef {
        let id = PackageRef::new_registry(repo, registry)
            .clone_with_tag(tag)
            .clone_with_digest(sha256(hex_char));
        PinnedPackageRef::try_from(id).unwrap()
    }

    /// Build a minimal `PatchSnapshot` with one companion and one descriptor.
    fn minimal_snapshot() -> PatchSnapshot {
        let mut companions = BTreeMap::new();
        companions.insert("example.com/ca-bundle:latest".to_string(), sha256('c'));

        let mut descriptors = BTreeMap::new();
        descriptors.insert("patches.example.com".to_string(), sha256('d'));

        PatchSnapshot {
            version: SnapshotVersion::CURRENT,
            companions,
            descriptors,
        }
    }

    // ── Test 1 — JSON round-trip + BTreeMap determinism + unknown version ─────

    /// A `PatchSnapshot` serialised to JSON and deserialised back must produce
    /// byte-identical output on repeated serialisation (BTreeMap key order is
    /// deterministic).
    ///
    /// Traceability: Phase 5B spec test 1 — round-trip + BTreeMap determinism.
    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_round_trips_json_deterministically() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");

        let original = minimal_snapshot();
        // write() delegates to SerdeExt::write_json — already implemented.
        original.write(&path).await.expect("write must succeed");

        let (restored, digest) = PatchSnapshot::read(&path)
            .await
            .expect("read must not error")
            .expect("file exists; must return Some");

        assert_eq!(
            digest,
            Digest::Sha256(hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
                std::fs::read(&path).expect("the file just written")
            ))),
            "the reported digest must be of the snapshot file's own bytes"
        );
        assert_eq!(original.version, restored.version, "version must round-trip");
        assert_eq!(
            original.companions, restored.companions,
            "companions BTreeMap must round-trip"
        );
        assert_eq!(
            original.descriptors, restored.descriptors,
            "descriptors BTreeMap must round-trip"
        );

        // Determinism: serialise twice and compare bytes (BTreeMap guarantees order).
        let bytes1 = serde_json::to_string_pretty(&original).unwrap();
        let bytes2 = serde_json::to_string_pretty(&restored).unwrap();
        assert_eq!(
            bytes1, bytes2,
            "repeated serialisation must produce byte-identical output"
        );
    }

    /// A JSON blob with `"version": 99` (unknown) must be rejected on
    /// deserialise. `serde_repr` rejects unknown integer values automatically.
    ///
    /// Traceability: Phase 5B spec test 1 — unknown version rejected.
    #[test]
    fn unknown_snapshot_version_is_rejected_on_deserialise() {
        let json = r#"{"version":99,"companions":{},"descriptors":{}}"#;
        let result = serde_json::from_str::<PatchSnapshot>(json);
        assert!(
            result.is_err(),
            "unknown version 99 must be rejected on deserialise; got: {result:?}"
        );
    }

    /// A missing snapshot file must return `Ok(None)` — absent file is not an error.
    ///
    /// Traceability: Phase 5B spec test 1 — absent file returns Ok(None).
    #[tokio::test(flavor = "multi_thread")]
    async fn absent_snapshot_file_returns_ok_none() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nonexistent.json");
        let result = PatchSnapshot::read(&path).await.expect("absent file must not error");
        assert!(result.is_none(), "absent file must return None; got: {result:?}");
    }

    // ── Test 2 — PatchSnapshot::from_roots ───────────────────────────────────

    /// `PatchSnapshot::from_roots` must map each `SitePatchRoots::companions`
    /// entry (a `PinnedPackageRef`) to the key `"registry/repository:tag"`
    /// ([`companion_key`], no `@digest` suffix) and the value = the pinned
    /// digest. A tagless pinned identifier keys under `latest`, mirroring the
    /// record's own `tag_or_latest()` slot.
    ///
    /// It must also map each `SitePatchRoots::descriptors` entry
    /// `(registry_string, digest)` to the key = registry_string, value = digest.
    ///
    /// Traceability: Phase 5B spec test 2 — from_roots key/value mapping.
    #[test]
    fn from_roots_maps_companions_and_descriptors_correctly() {
        let companion_digest = sha256('c');
        let descriptor_digest = sha256('d');

        let companion = pinned_id("example.com", "ca-bundle", 'c');
        let roots = SitePatchRoots {
            companions: vec![companion.clone()],
            // GC blob list — not consulted by from_roots.
            descriptors: vec![],
            // Per-source descriptor pin: key = the source's "registry/repository".
            descriptor_pins: vec![("patches.example.com/acme/cli".to_string(), descriptor_digest.clone())],
        };

        let snapshot = PatchSnapshot::from_roots(&roots);

        assert_eq!(
            snapshot.version,
            SnapshotVersion::CURRENT,
            "snapshot version must be the current one"
        );

        // Companion key: "registry/repository:tag" — no digest suffix.
        let expected_companion_key = companion_key(companion.as_identifier());
        assert_eq!(
            expected_companion_key, "example.com/ca-bundle:latest",
            "a tagless companion must key under the record's `latest` slot"
        );
        assert!(
            snapshot.companions.contains_key(&expected_companion_key),
            "companion key '{expected_companion_key}' must be present; got keys: {:?}",
            snapshot.companions.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            snapshot.companions[&expected_companion_key], companion_digest,
            "companion digest must equal the pinned identifier's digest"
        );

        // Descriptor key: the source's canonical "registry/repository" (drives
        // frozen descriptor selection at compose time).
        let expected_descriptor_key = "patches.example.com/acme/cli";
        assert!(
            snapshot.descriptors.contains_key(expected_descriptor_key),
            "descriptor key '{expected_descriptor_key}' must be present; got keys: {:?}",
            snapshot.descriptors.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            snapshot.descriptors[expected_descriptor_key], descriptor_digest,
            "descriptor digest must equal the pinned manifest digest"
        );
    }

    /// One companion repository pinned at TWO tags is two companions, and a
    /// freeze must record both.
    ///
    /// Two tags of one repository coexist in the overlay by design — the
    /// descriptor names each tag separately and each composes its own package.
    /// A repository-keyed `companions` map collapses them: the second tag
    /// overwrites the first at freeze time, so the frozen build silently
    /// composes one version twice. The key therefore carries the tag.
    #[test]
    fn from_roots_keeps_both_tags_of_one_companion_repository() {
        let first = pinned_id_tagged("example.com", "ca-bundle", "1.0.0", 'a');
        let second = pinned_id_tagged("example.com", "ca-bundle", "2.0.0", 'b');

        let roots = SitePatchRoots {
            companions: vec![first, second],
            descriptors: vec![],
            descriptor_pins: vec![],
        };

        let snapshot = PatchSnapshot::from_roots(&roots);

        assert_eq!(
            snapshot.companions.len(),
            2,
            "both tags of one repository must survive the freeze; got: {:?}",
            snapshot.companions
        );
        assert_eq!(
            snapshot.companions.get("example.com/ca-bundle:1.0.0"),
            Some(&sha256('a')),
            "the first tag must keep its own digest; got: {:?}",
            snapshot.companions
        );
        assert_eq!(
            snapshot.companions.get("example.com/ca-bundle:2.0.0"),
            Some(&sha256('b')),
            "the second tag must keep its own digest; got: {:?}",
            snapshot.companions
        );
    }

    /// Multiple companions in the same `SitePatchRoots` produce multiple
    /// `companions` map entries in deterministic (BTreeMap-sorted) order.
    ///
    /// Traceability: Phase 5B spec test 2 — multiple companions in BTreeMap.
    #[test]
    fn from_roots_multiple_companions_are_in_btreemap_order() {
        // Two companions whose keys sort differently.
        let c1 = pinned_id("alpha.example.com", "tool-a", 'a');
        let c2 = pinned_id("beta.example.com", "tool-b", 'b');

        let roots = SitePatchRoots {
            companions: vec![c2.clone(), c1.clone()], // deliberately reversed order
            descriptors: vec![],
            descriptor_pins: vec![],
        };

        let snapshot = PatchSnapshot::from_roots(&roots);

        let keys: Vec<_> = snapshot.companions.keys().cloned().collect();
        let mut expected_keys = vec![companion_key(c1.as_identifier()), companion_key(c2.as_identifier())];
        expected_keys.sort();
        assert_eq!(
            keys, expected_keys,
            "BTreeMap must produce alphabetically sorted companion keys regardless of input order"
        );
    }

    // ── Key scheme — write and read are inverses ─────────────────────────────

    /// `companion_key` and `companion_key_identifier` must round-trip, including
    /// a port-bearing registry (the `:` in `localhost:5000` must not be read as
    /// a tag separator) and a multi-segment repository.
    #[test]
    fn companion_key_round_trips() {
        for (registry, repository, tag) in [
            ("example.com", "ca-bundle", "1.0.0"),
            ("localhost:5000", "acme/certs", "2026-01"),
            ("registry.example.com", "a/b/c", "latest"),
        ] {
            let identifier = PackageRef::new_registry(repository, registry).clone_with_tag(tag);
            let key = companion_key(&identifier);
            assert_eq!(key, format!("{registry}/{repository}:{tag}"));

            let decoded = companion_key_identifier(&key).expect("a key this helper wrote must decode");
            assert_eq!(decoded.registry(), registry, "registry must round-trip from '{key}'");
            assert_eq!(
                decoded.repository(),
                repository,
                "repository must round-trip from '{key}'"
            );
            assert_eq!(decoded.tag(), Some(tag), "tag must round-trip from '{key}'");
        }
    }

    /// A key outside the grammar decodes to `None` rather than a wrong
    /// identifier — GC skips it instead of seeding a bogus root.
    #[test]
    fn companion_key_identifier_rejects_a_foreign_key() {
        for key in ["example.com/ca-bundle", "no-slash:1.0.0", ""] {
            assert!(
                companion_key_identifier(key).is_none(),
                "'{key}' is not in the key grammar and must not decode"
            );
        }
    }

    // ── Version gate — an older snapshot is refused with its remedy ───────────

    /// A snapshot file carrying a superseded `version` is refused with an error
    /// naming `ocx patch freeze`. There is no reader for the older shape: a
    /// snapshot is derived state, re-resolved offline in seconds.
    #[tokio::test(flavor = "multi_thread")]
    async fn superseded_snapshot_version_is_refused_with_a_freeze_remedy() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");
        std::fs::write(
            &path,
            r#"{"version":1,"companions":{"example.com/ca-bundle":"sha256:cc"},"descriptors":{}}"#,
        )
        .unwrap();

        let error = PatchSnapshot::read(&path)
            .await
            .expect_err("a superseded snapshot version must not be read");

        let message = format!("{error}");
        assert!(
            message.contains("ocx patch freeze"),
            "the refusal must name the command that rewrites the snapshot; got: {message}"
        );
        assert!(
            message.contains("version 1"),
            "the refusal must name the version it found; got: {message}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn torn_snapshot_names_the_file_and_the_freeze_remedy() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");
        std::fs::write(&path, "{\"version\": 2,\n\"compan").unwrap();

        let error = super::SnapshotDocument::read(&path)
            .await
            .expect_err("a torn snapshot must not parse");

        let message = format!("{error}");
        assert!(
            message.contains("patches.snapshot.json"),
            "names the file; got: {message}"
        );
        assert!(message.contains("ocx patch freeze"), "names the remedy; got: {message}");
        assert!(matches!(
            error,
            crate::Error::Patch(ref inner) if matches!(**inner, crate::patch::PatchError::SnapshotMalformed { .. })
        ));
    }

    // ── Version 3 and the two-version reader (DP-17) ──────────────────────────

    const V3_EXAMPLE: &str = r#"{ "version": 3,
  "companions": { "registry.corp/ocx/companions/temurin-cacerts:2": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" },
  "rule_sets": [ { "source": "registry.corp/ocx/patches/org:1", "digest": "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" },
                 { "source": "registry.corp/ocx/patches/payments:1", "digest": "sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc" } ] }"#;

    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_v3_example_round_trips() {
        use crate::patch::snapshot::{PatchSnapshotV3, SnapshotDocument};

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");
        std::fs::write(&path, V3_EXAMPLE).unwrap();

        let (document, digest) = SnapshotDocument::read(&path).await.unwrap().unwrap();
        let SnapshotDocument::V3(v3) = &document else {
            panic!("a version 3 file must read as V3; got {document:?}");
        };
        assert_eq!(v3.version, SnapshotVersion::V3);
        assert_eq!(v3.companions.len(), 1);
        let sources: Vec<_> = v3.rule_sets.iter().map(|r| r.source.as_str()).collect();
        assert_eq!(
            sources,
            [
                "registry.corp/ocx/patches/org:1",
                "registry.corp/ocx/patches/payments:1"
            ],
            "compose order must survive the read"
        );
        assert_eq!(v3.rule_sets[0].digest, sha256('b'));
        assert_eq!(
            digest,
            Digest::Sha256(hex::encode(<sha2::Sha256 as sha2::Digest>::digest(
                V3_EXAMPLE.as_bytes()
            )))
        );

        let rewritten = dir.path().join("again.json");
        v3.write(&rewritten).await.unwrap();
        let (again, _) = SnapshotDocument::read(&rewritten).await.unwrap().unwrap();
        assert_eq!(again, document);
        let text = std::fs::read_to_string(&rewritten).unwrap();
        assert!(
            !text.contains("descriptors"),
            "version 3 carries no `descriptors`; got: {text}"
        );
        let _ = PatchSnapshotV3::new(BTreeMap::new(), Vec::new());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_reader_accepts_2_and_3_refuses_others() {
        use crate::patch::snapshot::SnapshotDocument;

        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");

        std::fs::write(&path, r#"{"version":2,"companions":{},"descriptors":{}}"#).unwrap();
        let (v2, _) = SnapshotDocument::read(&path).await.unwrap().unwrap();
        assert_eq!(v2.version(), SnapshotVersion::V2, "version 2 with both keys is read");

        std::fs::write(&path, V3_EXAMPLE).unwrap();
        let (v3, _) = SnapshotDocument::read(&path).await.unwrap().unwrap();
        assert_eq!(v3.version(), SnapshotVersion::V3);

        for refused in [0u64, 1, 4, 99] {
            std::fs::write(&path, format!(r#"{{"version":{refused},"companions":{{}}}}"#)).unwrap();
            let message = format!(
                "{}",
                SnapshotDocument::read(&path).await.expect_err("only 2 and 3 are read")
            );
            assert!(
                message.contains(&format!("version {refused}")) && message.contains("ocx patch freeze"),
                "the refusal must name the version and the remedy; got: {message}"
            );
        }

        // A version 3 file is not a version 2 snapshot: the v2-only reader must refuse it, not misread it.
        std::fs::write(&path, V3_EXAMPLE).unwrap();
        assert!(PatchSnapshot::read(&path).await.is_err());

        // The absent file stays Ok(None).
        let absent = dir.path().join("none.json");
        assert!(SnapshotDocument::read(&absent).await.unwrap().is_none());
    }

    #[test]
    fn snapshot_v2_keeps_both_keys_when_empty() {
        let snapshot = PatchSnapshot {
            version: SnapshotVersion::V2,
            companions: BTreeMap::new(),
            descriptors: BTreeMap::new(),
        };
        let text = serde_json::to_string(&snapshot).unwrap();
        assert!(
            text.contains("\"companions\"") && text.contains("\"descriptors\""),
            "0.6.x requires both keys; got: {text}"
        );
    }

    // ── Version 3: freeze, version selection, admission (§ 7.12.5) ────────────

    mod freeze {
        use super::*;
        use crate::patch::admit::{Pin, PinKey, pin_admitted_digest, read_pin};
        use crate::patch::snapshot::{SnapshotDocument, SnapshotRuleSet, freeze_snapshot, rule_set_entry_admitted};
        use ocx_store::file_structure::FileStructure;

        const REG: &str = "registry.corp";

        fn store() -> (TempDir, FileStructure) {
            let dir = TempDir::new().unwrap();
            let fs = FileStructure::with_root(dir.path().to_path_buf());
            (dir, fs)
        }

        fn repo(path: &str) -> PackageRef {
            PackageRef::new_registry(path, REG)
        }

        fn pin_of(reference: &str, digest: Digest, verified: bool) -> Pin {
            Pin {
                reference: reference.to_string(),
                digest,
                version: None,
                verified_by: if verified { vec!["ci@corp".into()] } else { Vec::new() },
            }
        }

        /// A tag pin, made by renaming a digest pin's file: only `admit` writes pins by name.
        fn write_tag_pin(fs: &FileStructure, repository: &str, tag: &str, digest: Digest, verified: bool) {
            let source = format!("{REG}/{repository}:{tag}");
            let pin = pin_of(&source, digest.clone(), verified);
            pin_admitted_digest(fs, &repo(repository), &pin).unwrap();
            let mut stack = vec![fs.patch_rule_set_pins_root()];
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(dir).unwrap() {
                    let path = entry.unwrap().path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(&format!("digest.{}", digest.to_string().replacen(':', "-", 1)))
                        && path.parent().unwrap().parent().unwrap().ends_with(repository)
                    {
                        #[allow(clippy::disallowed_methods, reason = "the fixture renames a pin file to a tag key")]
                        std::fs::rename(&path, path.with_file_name(format!("tag.{tag}.json"))).unwrap();
                        return;
                    }
                }
            }
            panic!("digest pin file not found");
        }

        fn roots() -> SitePatchRoots {
            SitePatchRoots {
                companions: vec![pinned_id_tagged(REG, "companions/cacerts", "2", 'e')],
                descriptors: vec![],
                descriptor_pins: vec![],
            }
        }

        fn never(_: &PackageRef) -> bool {
            false
        }

        #[test]
        fn freeze_with_unpinned_named_source_fails_unsynced() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            let sources = vec![format!("{REG}/patches/org:1"), format!("{REG}/patches/payments:1")];
            let error = freeze_snapshot(&fs, &roots(), &sources, REG, &never).expect_err("payments has no pin");
            let message = format!("{error}");
            assert!(
                message.contains("patches/payments:1") && message.contains("ocx patch sync"),
                "got: {message}"
            );
            // Nothing written: the org digest copy must not exist.
            assert!(
                read_pin(&fs, &repo("patches/org"), &PinKey::Digest(sha256('b')))
                    .unwrap()
                    .is_none()
            );
        }

        #[test]
        fn freeze_records_digest_pins_for_listed_rule_sets() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), true);
            write_tag_pin(&fs, "patches/payments", "1", sha256('c'), false);
            let sources = vec![format!("{REG}/patches/org:1"), format!("{REG}/patches/payments:1")];
            let document = freeze_snapshot(&fs, &roots(), &sources, REG, &never).unwrap();
            let SnapshotDocument::V3(v3) = document else {
                panic!("pinned rule sets must freeze as version 3");
            };
            assert_eq!(v3.version, SnapshotVersion::V3);
            let listed: Vec<_> = v3
                .rule_sets
                .iter()
                .map(|r| (r.source.as_str(), r.digest.clone()))
                .collect();
            assert_eq!(
                listed,
                [
                    ("registry.corp/patches/org:1", sha256('b')),
                    ("registry.corp/patches/payments:1", sha256('c'))
                ],
                "compose order and the full written source survive"
            );
            assert_eq!(
                v3.companions.get("registry.corp/companions/cacerts:2"),
                Some(&sha256('e'))
            );
            for (path, digest) in [("patches/org", sha256('b')), ("patches/payments", sha256('c'))] {
                let pin = read_pin(&fs, &repo(path), &PinKey::Digest(digest.clone())).unwrap();
                assert_eq!(
                    pin.map(|p| p.digest),
                    Some(digest),
                    "{path} must have a digest pin after freeze"
                );
            }
        }

        #[test]
        fn freeze_refuses_unverified_pin_where_signatures_required() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            let sources = vec![format!("{REG}/patches/org:1")];
            assert!(freeze_snapshot(&fs, &roots(), &sources, REG, &|_| true).is_err());
            assert!(freeze_snapshot(&fs, &roots(), &sources, REG, &never).is_ok());
        }

        #[test]
        fn freeze_asks_the_signature_requirement_per_source_not_per_registry() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            let sources = vec![format!("{REG}/patches/org:1")];
            let only_payments = |repository: &PackageRef| repository.repository() == "patches/payments";
            assert!(freeze_snapshot(&fs, &roots(), &sources, REG, &only_payments).is_ok());
        }

        #[test]
        fn snapshot_v2_written_with_both_keys() {
            let (_dir, fs) = store();
            let document = freeze_snapshot(&fs, &roots(), &[], REG, &never).unwrap();
            assert_eq!(
                document.version(),
                SnapshotVersion::V2,
                "no rule source stays version 2"
            );
            let SnapshotDocument::V2(v2) = &document else { panic!() };
            assert!(v2.descriptors.is_empty() && !v2.companions.is_empty());
            let text = serde_json::to_string(v2).unwrap();
            assert!(
                text.contains("\"companions\"") && text.contains("\"descriptors\""),
                "got: {text}"
            );
        }

        #[test]
        fn snapshot_entry_admitted_by_digest_pin_or_source_tag_pin() {
            let (_dir, fs) = store();
            let entry = SnapshotRuleSet {
                source: format!("{REG}/patches/org:1"),
                digest: sha256('b'),
            };
            assert!(
                !rule_set_entry_admitted(&fs, &entry, REG, false).unwrap(),
                "no pin, not admitted"
            );

            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            assert!(
                rule_set_entry_admitted(&fs, &entry, REG, false).unwrap(),
                "the source's tag pin admits"
            );

            let (_dir2, fs2) = store();
            pin_admitted_digest(
                &fs2,
                &repo("patches/org"),
                &pin_of("registry.corp/patches/org@sha256:x", sha256('b'), false),
            )
            .unwrap();
            assert!(
                rule_set_entry_admitted(&fs2, &entry, REG, false).unwrap(),
                "a digest pin admits"
            );
        }

        #[test]
        fn frozen_rule_set_stays_admitted_after_tag_pin_moves() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            let sources = vec![format!("{REG}/patches/org:1")];
            let SnapshotDocument::V3(v3) = freeze_snapshot(&fs, &roots(), &sources, REG, &never).unwrap() else {
                panic!()
            };
            // A later sync moves the tag pin to another digest.
            write_tag_pin(&fs, "patches/org", "1", sha256('d'), false);
            assert!(
                rule_set_entry_admitted(&fs, &v3.rule_sets[0], REG, false).unwrap(),
                "the freeze's digest pin keeps the frozen digest admitted"
            );
        }

        #[test]
        fn snapshot_v3_needs_admission_not_blob_presence() {
            let (dir, fs) = store();
            // The blob is on disk, the pin is not.
            let entry = SnapshotRuleSet {
                source: format!("{REG}/patches/org:1"),
                digest: sha256('b'),
            };
            let blob = dir.path().join("blobs").join(REG);
            std::fs::create_dir_all(&blob).unwrap();
            std::fs::write(blob.join("sha256-bbbb"), b"{}").unwrap();
            assert!(!rule_set_entry_admitted(&fs, &entry, REG, false).unwrap());
        }

        #[test]
        fn pin_for_another_digest_does_not_admit_the_entry() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('d'), false);
            let entry = SnapshotRuleSet {
                source: format!("{REG}/patches/org:1"),
                digest: sha256('b'),
            };
            assert!(!rule_set_entry_admitted(&fs, &entry, REG, false).unwrap());
        }

        #[test]
        fn unverified_pin_does_not_admit_where_signatures_required() {
            let (_dir, fs) = store();
            write_tag_pin(&fs, "patches/org", "1", sha256('b'), false);
            let entry = SnapshotRuleSet {
                source: format!("{REG}/patches/org:1"),
                digest: sha256('b'),
            };
            assert!(!rule_set_entry_admitted(&fs, &entry, REG, true).unwrap());
        }
    }
}
