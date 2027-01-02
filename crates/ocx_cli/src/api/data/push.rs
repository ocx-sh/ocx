// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::BTreeMap;

use ocx_console::Cell;
use ocx_oci::LayerCounts;
use ocx_package::publisher::PushOutcome;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::signature::SignatureReport;
use crate::api::data::sweep::SweptStatus;

/// Outcome of a push.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PushStatus {
    /// The push landed; the registry merge is idempotent, so a repeat push lands too.
    Pushed,
}

/// Result of a successful `ocx package push`.
///
/// `ocx-mirror pipeline push` keys its go/no-go off `status` and records
/// `rolling_tags_written`. `platform_digests`, `annotations`,
/// `default_tags_written`, `signatures` and `attestation` are omitted when empty,
/// so an unsigned push that annotates nothing emits the first six keys alone.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PushReport {
    /// The pushed package: `identifier` carries the tag actually written — the `--build-timestamp`
    /// suffix included — not the tag the caller passed, and `digest` is the pushed multi-platform
    /// image index, `pinned_identifier` the two together.
    #[serde(flatten)]
    pub identity: ocx_oci::PinnedIdentity,
    /// Outcome of the push.
    pub status: PushStatus,
    /// Rolling cascade tags written in addition to the primary version tag
    /// (e.g. `3.28`, `3`, `latest`). Empty for a non-cascade push.
    #[serde(rename = "rolling_tags_written")]
    pub cascade_tags_written: Vec<String>,
    /// Digest-named `__ocx.keep.<algorithm>-<hex>` tags this push wrote, in
    /// push order, one
    /// per distinct platform manifest — platforms whose manifest is identical
    /// share a single tag, so this does not zip against the pushed platform
    /// list. Empty under `--no-keep-tag`. Reports what reached the
    /// registry, not what was requested.
    pub keep_tags_written: Vec<String>,
    /// Counts of layer-push outcomes (mounted/uploaded/verified), summed over
    /// every platform this push fanned out to. Layer blobs only — the config
    /// blob and manifest are not layers.
    #[serde(rename = "layer_counts")]
    pub layers: LayerCounts,
    /// Platform manifest digests this push produced, keyed by the canonical
    /// platform string (`os/arch[/variant][+feature,…]`), sorted.
    ///
    /// The signing input for a later `push --sign`, fully populated even under
    /// `--no-keep-tag`. Two platforms sharing one manifest appear as two keys
    /// with one value. Distinct from `digest`, the tag's image index,
    /// which every platform merge rewrites, so a signature cannot cover it.
    /// JSON only.
    // The plain table is at its five-column budget.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub platform_digests: BTreeMap<String, String>,
    /// Every OCI annotation this push wrote onto the index of each tag it
    /// touched — the `--ci-annotations` set with the explicit `--annotation`
    /// pairs laid over it. Empty (and omitted) for a push that annotates
    /// nothing.
    ///
    /// What landed, not what was asked for: a `--ci-annotations` key whose
    /// variable was unset is absent here, which is how a pipeline finds out
    /// that its runner did not export what it assumed. JSON only.
    #[serde(rename = "annotations", skip_serializing_if = "Vec::is_empty")]
    pub annotations_written: Vec<AnnotationRow>,
    /// The un-prefixed track tags `--default` aliased onto this push, bare
    /// version first (`1.2.3`, then `1.2`, `1`, `latest` under `--cascade`).
    /// Empty (and omitted) without the flag, and for a push whose tag carries
    /// no variant. JSON only. Each alias is an index write onto manifests this
    /// push already uploaded, never a second upload.
    // `rolling_tags_written`/`keep_tags_written` stay unconditional: `ocx-mirror pipeline push` parses them, and follows this rename.
    #[serde(rename = "default_tags_written", skip_serializing_if = "Vec::is_empty")]
    pub aliases_written: Vec<String>,
    /// One row per platform manifest `--sign` signed inline, in push order.
    ///
    /// Empty (and omitted) without `--sign`. JSON only; a signing failure also
    /// reaches a plain caller on stderr. The image index is never listed:
    /// platform manifest digests are final once pushed, but the index digest is
    /// rewritten on every platform merge, so `ocx package sign --tags-file`
    /// signs it later.
    // Omitted when empty, keeping the key set an unsigned-push consumer parses unchanged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signatures: Vec<SignedPlatformReport>,
    /// Absent unless `--sbom` was passed.
    ///
    /// Reported separately from `status`, which reports the push alone. A failed
    /// attestation emits the error document instead of this report, so a printed
    /// report carries `succeeded` today; `failed` stays so the schema covers it.
    // Never fold this into `status`: `ocx-mirror pipeline push` keys its go/no-go off it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attestation: Option<AttestationOutcome>,
    /// What was pushed; absent for a package push. JSON only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<PushKind>,
    /// Every tag this push wrote, the primary tag included; omitted for a package push. JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags_written: Vec<String>,
    /// Bases of the chain that name a successor, found while resolving a document push. JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub superseded_bases: Vec<SupersededBase>,
    /// The `requires` value this push changed relative to the tag it replaced. JSON only.
    #[serde(rename = "requires_change", skip_serializing_if = "Option::is_none")]
    pub requires_changed: Option<RequiresChanged>,
    /// Authoring lints of a `patch push`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lints: Vec<LintOut>,
    /// The signature a `--sign` document push wrote; absent without `--sign`. JSON only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<SignatureReport>,
}

/// One OCI annotation a push wrote.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct AnnotationRow {
    /// The annotation key.
    pub key: String,
    /// The annotation value.
    pub value: String,
}

/// What a push published (an open set).
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PushKind {
    /// An ordinary package.
    Package,
    /// A `config.v2` document.
    ConfigV2,
    /// A `patch.v2` rule set.
    PatchV2,
    /// A version 1 patch descriptor.
    PatchDescriptor,
}

/// A base document and the successor it names.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct SupersededBase {
    /// The base document reference.
    pub base: String,
    /// The successor the base names.
    pub successor: String,
}

/// A change of the `requires` header between the replaced tag and this push.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct RequiresChanged {
    /// The `requires` header of the replaced tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The `requires` header of this push.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// One authoring lint of a rule document.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct LintOut {
    /// The lint rule identifier.
    pub rule: String,
    /// What the lint found.
    pub message: String,
}

// Mirrors `sweep::SweptTagReport`, keyed by `platform` since `linux/amd64` names no OCI tag.
/// One platform manifest's inline-signing row.
///
/// Shaped like an `ocx package sign` sweep row with `tag` replaced by
/// `platform`: `status` shares its vocabulary and `report` is a sign report
/// verbatim, so code parsing an `ocx package sign` document parses this one
/// level down. `status` is never `skipped` here: a platform the merged index
/// did not carry is omitted from `platform_digests` and never becomes a row.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SignedPlatformReport {
    /// The platform whose manifest was signed; its canonical spelling keys
    /// `platform_digests`.
    pub platform: ocx_oci::Platform,
    /// What the inline signing did to this platform.
    pub status: SweptStatus,
    /// That platform's own sign report, verbatim. Present for every platform
    /// whose run produced one, `failed` rows included: a
    /// `--signature-format both` platform where one leg landed and one did not
    /// is a failure that still carries the leg that landed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<SignatureReport>,
    /// The error's category: the `error.kind` its error document would carry.
    /// Present exactly when `status` is `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The error's slug: the `error.detail` its error document would carry.
    /// Present on a `failed` row whose error has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Human-readable cause, sanitized for the terminal (CWE-150). Present
    /// exactly when `status` is `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl SignedPlatformReport {
    /// A platform whose manifest was signed.
    pub fn completed(platform: ocx_oci::Platform, report: SignatureReport) -> Self {
        Self {
            platform,
            status: SweptStatus::Completed,
            report: Some(report),
            kind: None,
            detail: None,
            message: None,
        }
    }

    /// A platform whose signing failed, described as the error envelope would.
    pub fn failed(
        platform: ocx_oci::Platform,
        report: Option<SignatureReport>,
        kind: String,
        detail: Option<String>,
        message: String,
    ) -> Self {
        Self {
            platform,
            status: SweptStatus::Failed,
            report,
            kind: Some(kind),
            detail,
            message: Some(crate::api::data::sanitize_for_terminal(&message)),
        }
    }
}

/// Whether the `--sbom` attestation was published.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttestationStatus {
    /// The attestation was published on the pushed manifest.
    Succeeded,
}

/// What `--sbom` did after the push landed. A failed attestation emits the
/// error document instead of this report.
#[derive(Serialize, schemars::JsonSchema)]
pub struct AttestationOutcome {
    /// Whether the attestation was published.
    pub status: AttestationStatus,
    /// Digest of the published OCI referrer manifest. Absent under `--signature-format simplesigning`, which publishes the
    /// `sha256-<hex>.att` cosign tag alone and no referrer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referrer_digest: Option<ocx_oci::Digest>,
    /// Digest of the `sha256-<hex>.att` cosign tag manifest, when
    /// `--signature-format` asked for one. Spelled as in the
    /// `ocx package attest` report, so one vocabulary names both addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cosign_tag_digest: Option<ocx_oci::Digest>,
    /// The resolved `predicateType` URI written into the Statement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predicate_type: Option<String>,
    /// Whether the referrer carries a signature. `false` means the SBOM was
    /// attached raw because the run had no signing identity available — the
    /// push still succeeded, and nothing vouches for the document.
    pub signed: bool,
}

impl AttestationOutcome {
    /// A published attestation; `simplesigning` writes only the `.att` cosign tag, so neither digest is required.
    pub fn succeeded(
        referrer_digest: Option<ocx_oci::Digest>,
        cosign_tag_digest: Option<ocx_oci::Digest>,
        predicate_type: String,
        signed: bool,
    ) -> Self {
        Self {
            status: AttestationStatus::Succeeded,
            referrer_digest,
            cosign_tag_digest,
            predicate_type: Some(predicate_type),
            signed,
        }
    }
}

impl PushReport {
    /// Builds a `pushed` report from the publisher's outcome, taken whole: cascade and keep tags are
    /// both `Vec<String>`, so swapped positionals would type-check and publish keep tags as cascade tags.
    pub fn from_outcome(identifier: ocx_oci::PackageRef, outcome: PushOutcome) -> Self {
        Self {
            identity: ocx_oci::PinnedIdentity::new(identifier, outcome.manifest_digest),
            status: PushStatus::Pushed,
            cascade_tags_written: outcome.cascade_tags,
            keep_tags_written: outcome.keep_tags,
            layers: outcome.layer_counts,
            platform_digests: outcome
                .platform_digests
                .into_iter()
                .map(|(platform, digest)| (platform.to_string(), digest.to_string()))
                .collect(),
            annotations_written: Vec::new(),
            aliases_written: outcome.aliases_written,
            signatures: Vec::new(),
            attestation: None,
            kind: None,
            tags_written: Vec::new(),
            superseded_bases: Vec::new(),
            requires_changed: None,
            lints: Vec::new(),
            signature: None,
        }
    }

    /// Attaches the annotations the push wrote, which the push outcome does not carry back.
    #[must_use]
    pub fn with_annotations(mut self, annotations: BTreeMap<String, String>) -> Self {
        self.annotations_written = annotations
            .into_iter()
            .map(|(key, value)| AnnotationRow { key, value })
            .collect();
        self
    }

    /// Attaches the inline-signing rows; separate because the push result is owed whatever signing does.
    #[must_use]
    pub fn with_signatures(mut self, signatures: Vec<SignedPlatformReport>) -> Self {
        self.signatures = signatures;
        self
    }

    /// Attaches the `--sbom` outcome; separate because the push result is owed whatever happens next.
    #[must_use]
    pub fn with_attestation(mut self, attestation: AttestationOutcome) -> Self {
        self.attestation = Some(attestation);
        self
    }
}

impl Printable for PushReport {
    const SCHEMA_VERSION: u32 = 3;
    const ROOT: &'static str = "PushReport";

    /// One-row table; keep tags are a count, since each is 82 columns, and `status` is always `pushed`.
    fn print_plain(&self, data: &ocx_console::DataInterface) {
        data.print_table(
            &[
                "Identifier".into(),
                "Digest".into(),
                "Tags".into(),
                "Keep Tags".into(),
                "Layers".into(),
            ],
            &[
                vec![Cell::from(self.identity.identifier().to_string())],
                vec![Cell::from(self.identity.digest().to_string())],
                vec![Cell::from(self.cascade_tags_written.join(","))],
                vec![Cell::from(self.keep_tags_written.len().to_string())],
                vec![Cell::from(format!(
                    "mounted={},uploaded={},verified={}",
                    self.layers.mounted, self.layers.uploaded, self.layers.verified
                ))],
            ],
        );
        // Lints are advice for the author; every other additive field is JSON only.
        if !self.lints.is_empty() {
            data.print_table(
                &["Lint".into(), "Message".into()],
                &[
                    self.lints.iter().map(|l| Cell::from(l.rule.clone())).collect(),
                    self.lints.iter().map(|l| Cell::from(l.message.clone())).collect(),
                ],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use ocx_console::{DataInterface, Printer};
    use ocx_oci::{self, LayerCounts};
    use ocx_package::publisher::PushOutcome;

    use super::{PushKind, PushReport};
    use crate::api::Printable as _;

    /// A `sha256:` digest whose hex is one repeated character, so a test can
    /// name distinct digests by a single letter and still read them back.
    fn digest(hex_char: &str) -> ocx_oci::Digest {
        ocx_oci::Digest::try_from(format!("sha256:{}", hex_char.repeat(64)).as_str()).expect("digest parses")
    }

    pub(super) fn pkg(identifier: &str) -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry(identifier, "ocx.sh").expect("identifier parses")
    }

    fn outcome(digest_hex: &str, cascade_tags: Vec<String>, keep_tags: Vec<String>) -> PushOutcome {
        outcome_with_layers(digest_hex, cascade_tags, keep_tags, LayerCounts::default())
    }

    /// `PushOutcome` is `#[non_exhaustive]`, so this crate can reach it through
    /// neither a struct literal nor functional-update syntax.
    fn outcome_with_layers(
        digest_hex: &str,
        cascade_tags: Vec<String>,
        keep_tags: Vec<String>,
        layer_counts: LayerCounts,
    ) -> PushOutcome {
        PushOutcome::new(
            "1.0.0".to_string(),
            digest(digest_hex),
            cascade_tags,
            keep_tags,
            Vec::new(),
            Vec::new(),
            layer_counts,
        )
    }

    /// A two-platform push: the index digest and each platform's manifest
    /// digest are three distinct values, which is what makes the assertions
    /// below able to tell them apart.
    fn multi_platform_outcome(keep_tags: Vec<String>) -> PushOutcome {
        PushOutcome::new(
            "1.0.0".to_string(),
            digest("e"),
            Vec::new(),
            keep_tags,
            vec![
                ("linux/amd64".parse().expect("platform parses"), digest("1")),
                ("linux/arm64/v8".parse().expect("platform parses"), digest("2")),
            ],
            Vec::new(),
            LayerCounts::default(),
        )
    }

    /// Pins the JSON wire format consumed by `ocx-mirror pipeline push`: the
    /// six keys (`identifier`, `pinned_identifier`, `digest`, `status`,
    /// `rolling_tags_written`, `keep_tags_written`) and the constant
    /// `"pushed"` status. The mirror parser keys its go/no-go bookkeeping off
    /// these names.
    #[test]
    fn cascade_report_json_shape() {
        let report = PushReport::from_outcome(
            pkg("registry.example/tool:3.28.1"),
            outcome(
                "c",
                vec!["3.28".to_string(), "3".to_string(), "latest".to_string()],
                vec![format!("__ocx.keep.sha256-{}", "a".repeat(64))],
            ),
        );
        let value = serde_json::to_value(&report).unwrap();

        assert_eq!(
            value.get("identifier").and_then(|v| v.as_str()),
            Some("registry.example/tool:3.28.1")
        );
        assert_eq!(value.get("status").and_then(|v| v.as_str()), Some("pushed"));
        assert_eq!(
            value.get("digest").and_then(|v| v.as_str()),
            Some(format!("sha256:{}", "c".repeat(64)).as_str())
        );
        assert_eq!(
            value.get("pinned_identifier").and_then(|v| v.as_str()),
            Some(format!("registry.example/tool:3.28.1@sha256:{}", "c".repeat(64)).as_str())
        );
        assert!(
            value.get("manifest_digest").is_none(),
            "the released key is the shared `digest`"
        );
        assert!(value.get("cascade_tags_written").is_none());
        assert_eq!(
            value.get("rolling_tags_written").and_then(|v| v.as_array()),
            Some(&vec!["3.28".into(), "3".into(), "latest".into()])
        );
        assert_eq!(
            value.get("keep_tags_written").and_then(|v| v.as_array()),
            Some(&vec![format!("__ocx.keep.sha256-{}", "a".repeat(64)).into()])
        );
    }

    /// A non-cascade push with `--no-keep-tag` writes neither tag family:
    /// both arrays must serialize as empty, never absent or null.
    #[test]
    fn non_cascade_report_has_empty_tags() {
        let report = PushReport::from_outcome(pkg("tool:1.0.0"), outcome("d", Vec::new(), Vec::new()));
        let value = serde_json::to_value(&report).unwrap();

        assert!(value.get("cascade_tags_written").is_none());
        assert_eq!(
            value.get("rolling_tags_written").and_then(|v| v.as_array()),
            Some(&Vec::new())
        );
        assert_eq!(
            value.get("keep_tags_written").and_then(|v| v.as_array()),
            Some(&Vec::new())
        );
    }

    /// `layer_counts` serializes as an additive keyed object with the three
    /// mount/upload/verify counts.
    #[test]
    fn layers_json_shape() {
        let report = PushReport::from_outcome(
            pkg("tool:1.0.0"),
            outcome_with_layers(
                "d",
                Vec::new(),
                Vec::new(),
                LayerCounts {
                    mounted: 2,
                    uploaded: 1,
                    verified: 3,
                },
            ),
        );
        let value = serde_json::to_value(&report).unwrap();

        assert!(value.get("layers").is_none(), "old key must be gone: {value}");
        let layers = value.get("layer_counts").expect("layer_counts key present");
        assert_eq!(layers.get("mounted_count").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(layers.get("uploaded_count").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(layers.get("verified_count").and_then(|v| v.as_u64()), Some(3));
    }

    /// T-18. `platform_digests` carries the **platform manifest** digest for
    /// every pushed platform, keyed by the canonical platform string — never
    /// the index digest, which `digest` already reports and which is
    /// rewritten by the next platform merge.
    ///
    /// The fixture is deliberately multi-platform with three distinct digests:
    /// a single-platform fixture cannot tell "the platform manifest" from
    /// "the index", so this assertion would pass on the wrong value.
    #[test]
    fn push_report_json_shape_carries_per_platform_manifest_digests() {
        let report = PushReport::from_outcome(pkg("tool:1.0.0"), multi_platform_outcome(Vec::new()));
        let value = serde_json::to_value(&report).expect("serialize");

        let digests = value
            .get("platform_digests")
            .and_then(|v| v.as_object())
            .expect("platform_digests key present");
        assert_eq!(digests.len(), 2, "one entry per pushed platform: {digests:?}");
        assert_eq!(
            digests.get("linux/amd64").and_then(|v| v.as_str()),
            Some(format!("sha256:{}", "1".repeat(64)).as_str())
        );
        assert_eq!(
            digests.get("linux/arm64/v8").and_then(|v| v.as_str()),
            Some(format!("sha256:{}", "2".repeat(64)).as_str())
        );
        let index_digest = value.get("digest").and_then(|v| v.as_str()).expect("digest present");
        for (platform, digest) in digests {
            assert_ne!(
                digest.as_str(),
                Some(index_digest),
                "{platform} must report its own manifest digest, not the index digest"
            );
        }
    }

    /// A push that produced no platform manifest omits the key rather than
    /// emitting `{}` — an empty object would claim the push looked and found
    /// nothing, which is a different statement.
    #[test]
    fn push_report_omits_platform_digests_when_none_were_produced() {
        let report = PushReport::from_outcome(pkg("tool:1.0.0"), outcome("d", Vec::new(), Vec::new()));
        let value = serde_json::to_value(&report).expect("serialize");

        assert!(
            value.get("platform_digests").is_none(),
            "platform_digests must be omitted, not an empty object: {value}"
        );
    }

    /// `platform_digests` is independent of keep tagging. A `--no-keep-tag`
    /// push writes no keep tag and must still report every platform digest —
    /// deriving the field from `keep_tags_written` would empty it here.
    #[test]
    fn platform_digests_survive_no_keep_tag() {
        let report = PushReport::from_outcome(pkg("tool:1.0.0"), multi_platform_outcome(Vec::new()));
        let value = serde_json::to_value(&report).expect("serialize");

        assert_eq!(
            value.get("keep_tags_written").and_then(|v| v.as_array()),
            Some(&Vec::new()),
            "the fixture is a --no-keep-tag push"
        );
        assert_eq!(
            value
                .get("platform_digests")
                .and_then(|v| v.as_object())
                .map(serde_json::Map::len),
            Some(2),
            "keep tagging off must not cost the platform digests: {value}"
        );
    }

    /// `print_plain` emits the one-row table without panicking when colour is
    /// disabled — keeps a plain push from being silent.
    #[test]
    fn print_plain_smoke() {
        let report = PushReport::from_outcome(
            pkg("tool:1.0.0"),
            outcome_with_layers(
                "d",
                vec!["1".to_string(), "latest".to_string()],
                vec![format!("__ocx.keep.sha256-{}", "b".repeat(64))],
                LayerCounts {
                    mounted: 1,
                    uploaded: 0,
                    verified: 0,
                },
            ),
        );
        let data = DataInterface::new(Printer::new(false, false));
        report.print_plain(&data);
    }

    #[test]
    fn push_report_omits_unset_keys_and_serializes_kind() {
        let pushed = PushReport::from_outcome(
            ocx_oci::PackageRef::parse_with_default_registry("corp/cfg:1.0", "ocx.sh").unwrap(),
            ocx_package::publisher::PushOutcome::new(
                "1.0".to_string(),
                ocx_oci::Digest::Sha256("a".repeat(64)),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                ocx_oci::LayerCounts::default(),
            ),
        );
        let value = serde_json::to_value(&pushed).unwrap();
        for key in ["kind", "tags_written", "superseded_bases", "requires_change", "lints"] {
            assert!(value.get(key).is_none(), "{key} must be omitted when unset");
        }
        let mut with_kind = pushed;
        with_kind.kind = Some(PushKind::ConfigV2);
        assert_eq!(serde_json::to_value(&with_kind).unwrap()["kind"], "config_v2");
    }
}

#[cfg(test)]
mod attestation_tests {
    use ocx_package::publisher::PushOutcome;

    use super::{AttestationOutcome, PushReport};

    fn report() -> PushReport {
        PushReport {
            identity: ocx_oci::PinnedIdentity::new(
                crate::api::data::push::tests::pkg("registry.example/pkg:1.0"),
                ocx_oci::Digest::Sha256("a".repeat(64)),
            ),
            status: super::PushStatus::Pushed,
            cascade_tags_written: Vec::new(),
            keep_tags_written: Vec::new(),
            layers: ocx_oci::LayerCounts::default(),
            platform_digests: std::collections::BTreeMap::new(),
            annotations_written: Vec::new(),
            aliases_written: Vec::new(),
            signatures: Vec::new(),
            attestation: None,
            kind: None,
            tags_written: Vec::new(),
            superseded_bases: Vec::new(),
            requires_changed: None,
            lints: Vec::new(),
            signature: None,
        }
    }

    /// A push without `--sbom` emits exactly the keys `ocx-mirror pipeline
    /// push` already parses. The field is additive, so it must be absent
    /// rather than `null`.
    #[test]
    fn a_push_without_sbom_omits_the_attestation_key() {
        let json = serde_json::to_value(report()).expect("serialize");
        assert!(
            json.get("attestation").is_none(),
            "attestation must be omitted, not null: {json}"
        );
        assert_eq!(json["status"], "pushed");
    }

    /// The same additive-optional contract for the annotation set: a push that
    /// annotates nothing must leave the parsed key set exactly as it was.
    #[test]
    fn a_push_that_annotates_nothing_omits_the_annotations_key() {
        let json = serde_json::to_value(report()).expect("serialize");
        assert!(
            json.get("annotations").is_none() && json.get("annotations_written").is_none(),
            "annotations must be omitted, not an empty list: {json}"
        );
    }

    /// And for the alias set: a push without `--default`, or one whose tag
    /// carries no variant, must leave the parsed key set exactly as it was.
    #[test]
    fn a_push_that_aliases_nothing_omits_the_aliases_key() {
        let json = serde_json::to_value(report()).expect("serialize");
        assert!(
            json.get("default_tags_written").is_none() && json.get("aliases_written").is_none(),
            "default_tags_written must be omitted, not an empty array: {json}"
        );
    }

    /// The bare track, in write order — a consumer feeding these to
    /// `ocx package announce` gets the version before the rolling tags.
    #[test]
    fn the_bare_track_a_push_aliased_is_reported_in_write_order() {
        let outcome = PushOutcome::new(
            "full-1.2.3".to_string(),
            ocx_oci::Digest::try_from(format!("sha256:{}", "b".repeat(64)).as_str()).expect("digest parses"),
            vec!["full-1.2".to_string(), "full-1".to_string()],
            Vec::new(),
            Vec::new(),
            vec!["1.2.3".to_string(), "1.2".to_string(), "1".to_string()],
            ocx_oci::LayerCounts::default(),
        );

        let json = serde_json::to_value(PushReport::from_outcome(
            crate::api::data::push::tests::pkg("registry.example/pkg:full-1.2.3"),
            outcome,
        ))
        .expect("serialize");

        assert_eq!(
            json["default_tags_written"].as_array(),
            Some(&vec!["1.2.3".into(), "1.2".into(), "1".into()])
        );
        // Two tag sets, kept apart: the variant's own rolling tags stay where
        // `ocx-mirror pipeline push` already reads them.
        assert_eq!(
            json["rolling_tags_written"].as_array(),
            Some(&vec!["full-1.2".into(), "full-1".into()])
        );
    }

    #[test]
    fn the_annotations_a_push_wrote_are_reported_verbatim() {
        let written =
            std::collections::BTreeMap::from([("org.opencontainers.image.version".to_string(), "1.2.3".to_string())]);

        let json = serde_json::to_value(report().with_annotations(written)).expect("serialize");

        assert!(json.get("annotations_written").is_none());
        assert_eq!(
            json["annotations"],
            serde_json::json!([{"key": "org.opencontainers.image.version", "value": "1.2.3"}])
        );
    }

    #[test]
    fn a_successful_attestation_reports_the_referrer_and_resolved_type() {
        let json = serde_json::to_value(report().with_attestation(AttestationOutcome::succeeded(
            Some(ocx_oci::Digest::Sha256("c".repeat(64))),
            None,
            "https://cyclonedx.org/bom".into(),
            true,
        )))
        .expect("serialize");

        assert_eq!(json["attestation"]["status"], "succeeded");
        assert_eq!(
            json["attestation"]["referrer_digest"],
            format!("sha256:{}", "c".repeat(64))
        );
        assert_eq!(json["attestation"]["predicate_type"], "https://cyclonedx.org/bom");
        assert_eq!(json["attestation"]["signed"], true);
        assert!(
            json["attestation"].get("cosign_tag_digest").is_none(),
            "a bundle-only attach must omit the cosign tag key, not emit it null: {json}"
        );
    }

    /// `--signature-format simplesigning` writes the `sha256-<hex>.att`
    /// cosign tag and no referrer. That is a published attestation, so the row
    /// says `succeeded` and names the address that was actually written —
    /// before this pair, `push` reported the same run as `failed` and folded a
    /// non-zero code into its exit status.
    ///
    /// Asserted together with its bundle twin above so neither shape can pass
    /// by the other key having been dropped for everyone.
    #[test]
    fn a_cosign_tag_only_attestation_reports_the_cosign_tag_and_omits_the_referrer() {
        let json = serde_json::to_value(report().with_attestation(AttestationOutcome::succeeded(
            None,
            Some(ocx_oci::Digest::Sha256("d".repeat(64))),
            "https://cyclonedx.org/bom".into(),
            true,
        )))
        .expect("serialize");

        assert_eq!(json["attestation"]["status"], "succeeded");
        assert_eq!(
            json["attestation"]["cosign_tag_digest"],
            format!("sha256:{}", "d".repeat(64))
        );
        assert!(
            json["attestation"].get("referrer_digest").is_none(),
            "a cosign-tag-only attach must omit the referrer key: {json}"
        );
    }

    /// A push that attached an SBOM with no identity behind it still reports
    /// `succeeded`, and says so in the one field that distinguishes the two.
    /// Without it a CI job whose OIDC configuration silently broke would read
    /// as having published a signed SBOM.
    #[test]
    fn an_unsigned_attachment_succeeds_and_says_it_is_unsigned() {
        let json = serde_json::to_value(report().with_attestation(AttestationOutcome::succeeded(
            Some(ocx_oci::Digest::Sha256("c".repeat(64))),
            None,
            "https://cyclonedx.org/bom".into(),
            false,
        )))
        .expect("serialize");

        assert_eq!(json["attestation"]["status"], "succeeded");
        assert_eq!(json["attestation"]["signed"], false);
    }
}

#[cfg(test)]
mod signature_row_tests {
    //! The `signatures` array: additive, keyed by platform, and reusing
    //! `SignatureReport` verbatim so a consumer parsing an `ocx package sign`
    //! document parses one of these rows with the same code, one level down.

    use super::{PushReport, SignedPlatformReport};
    use crate::api::data::signature::{SignatureLegReport, SignatureReport};

    fn digest(hex_char: &str) -> ocx_oci::Digest {
        ocx_oci::Digest::try_from(format!("sha256:{}", hex_char.repeat(64)).as_str()).expect("digest parses")
    }

    fn linux(arch: &str) -> ocx_oci::Platform {
        format!("linux/{arch}").parse().expect("platform parses")
    }

    fn report() -> PushReport {
        PushReport {
            identity: ocx_oci::PinnedIdentity::new(
                crate::api::data::push::tests::pkg("registry.example/pkg:1.0"),
                ocx_oci::Digest::Sha256("a".repeat(64)),
            ),
            status: super::PushStatus::Pushed,
            cascade_tags_written: Vec::new(),
            keep_tags_written: Vec::new(),
            layers: ocx_oci::LayerCounts::default(),
            platform_digests: std::collections::BTreeMap::new(),
            annotations_written: Vec::new(),
            aliases_written: Vec::new(),
            signatures: Vec::new(),
            attestation: None,
            kind: None,
            tags_written: Vec::new(),
            superseded_bases: Vec::new(),
            requires_changed: None,
            lints: Vec::new(),
            signature: None,
        }
    }

    fn signature(subject: ocx_oci::Digest) -> SignatureReport {
        SignatureReport::new(
            crate::api::data::push::tests::pkg("registry.example/pkg:1.0"),
            subject,
            vec![SignatureLegReport {
                format: ocx_sign::sign::SignatureFormat::Bundle,
                payload_digest: Some(digest("b")),
                manifest_digest: Some(digest("c")),
                error: None,
            }],
            Some(&"linux/amd64".parse::<ocx_oci::Platform>().expect("platform parses")),
            String::new(),
            String::new(),
        )
    }

    /// A push without `--sign` carries the key set `ocx-mirror pipeline push`
    /// already parses. Additive means absent, never an empty array.
    #[test]
    fn a_push_without_sign_omits_the_signatures_key() {
        let json = serde_json::to_value(report()).expect("serialize");
        assert!(
            json.get("signatures").is_none(),
            "signatures must be omitted, not empty: {json}"
        );
    }

    /// A document push carries one `signature`; an unsigned push has no such key.
    #[test]
    fn a_document_push_reports_its_signature_only_when_signed() {
        let json = serde_json::to_value(report()).expect("serialize");
        assert!(json.get("signature").is_none(), "{json}");
        let signed = PushReport {
            signature: Some(signature(digest("d"))),
            ..report()
        };
        let json = serde_json::to_value(signed).expect("serialize");
        assert_eq!(json["signature"]["digest"], digest("d").to_string());
    }

    /// A document push reports the signature it wrote; an unsigned one omits the key.
    #[test]
    fn a_signed_document_push_reports_its_signature_and_an_unsigned_one_omits_it() {
        let unsigned = serde_json::to_value(report()).expect("serialize");
        assert!(unsigned.get("signature").is_none(), "{unsigned}");
        let mut signed = report();
        signed.signature = Some(signature(digest("d")));
        let json = serde_json::to_value(signed).expect("serialize");
        assert_eq!(json["signature"]["digest"], format!("sha256:{}", "d".repeat(64)));
    }

    /// The signed subject is the platform manifest's digest, never the index's
    /// — the whole reason `push` signs inline and `sign --tags-file` sweeps the
    /// index later.
    #[test]
    fn a_signed_row_names_the_platform_and_carries_that_platforms_subject_digest() {
        let push = report().with_signatures(vec![SignedPlatformReport::completed(
            linux("amd64"),
            signature(digest("1")),
        )]);
        let json = serde_json::to_value(push).expect("serialize");

        assert_eq!(
            json["signatures"][0]["platform"],
            serde_json::json!({"architecture": "amd64", "os": "linux"})
        );
        assert_eq!(json["signatures"][0]["status"], "succeeded");
        assert_eq!(
            json["signatures"][0]["report"]["digest"],
            format!("sha256:{}", "1".repeat(64)),
            "the subject must be the platform manifest, not the index digest {}",
            json["digest"]
        );
        assert_ne!(
            json["signatures"][0]["report"]["digest"], json["digest"],
            "signing the index inline would leave a dead signature on every later merge"
        );
        assert!(
            json["signatures"][0].get("kind").is_none(),
            "a completed row carries no failure slug"
        );
    }

    /// A landed push with a failed signature is a real state: `status` still
    /// reports the push alone, and the row carries the envelope's own slug.
    #[test]
    fn a_failed_signature_does_not_change_the_push_status() {
        let push = report().with_signatures(vec![SignedPlatformReport::failed(
            linux("arm64"),
            None,
            "unsupported".into(),
            Some("referrers_unsupported".into()),
            "the registry serves no referrers API".into(),
        )]);
        let json = serde_json::to_value(push).expect("serialize");

        assert_eq!(json["status"], "pushed", "the push landed and is not undoable");
        assert_eq!(json["signatures"][0]["status"], "failed");
        assert_eq!(json["signatures"][0]["kind"], "unsupported");
        assert_eq!(json["signatures"][0]["detail"], "referrers_unsupported");
        assert_eq!(json["signatures"][0]["message"], "the registry serves no referrers API");
        assert!(
            json["signatures"][0].get("report").is_none(),
            "a run that produced no report carries none"
        );
    }

    /// A `--signature-format both` platform that lost one leg is `failed` and
    /// still carries the leg that landed — hiding it would leave the operator
    /// re-signing what is already published.
    #[test]
    fn a_partially_failed_platform_keeps_the_leg_that_landed() {
        let push = report().with_signatures(vec![SignedPlatformReport::failed(
            linux("amd64"),
            Some(signature(digest("1"))),
            "internal".into(),
            None,
            "the simplesigning cosign tag was refused".into(),
        )]);
        let json = serde_json::to_value(push).expect("serialize");

        assert_eq!(json["signatures"][0]["status"], "failed");
        assert_eq!(json["signatures"][0]["report"]["legs"][0]["signature_format"], "bundle");
    }

    /// Registry-sourced text reaches an error chain verbatim (CWE-150) and this
    /// string is rendered to a terminal.
    #[test]
    fn a_failure_message_is_sanitized_for_the_terminal() {
        let push = report().with_signatures(vec![SignedPlatformReport::failed(
            linux("amd64"),
            None,
            "internal".into(),
            None,
            "boom\u{1b}[31m".into(),
        )]);
        let json = serde_json::to_value(push).expect("serialize");
        let message = json["signatures"][0]["message"].as_str().expect("a message");
        assert!(!message.contains('\u{1b}'), "escape sequence survived: {message:?}");
    }
}
