// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Every report row that names a package writes the same identity keys: `identifier` never
//! carries a digest and `pinned_identifier == identifier + "@" + digest`.

use std::path::PathBuf;

use ocx_announce::announce::{AnnounceOutcome, AnnounceStatus};
use ocx_announce::claim::{ClaimOutcome, ClaimStatus, OwnerIdentitySource};
use ocx_announce::forge::{ForgeCredentials, ForgeKind, ForgeToken, PushAccess, WriteTransport};
use ocx_oci::{Digest, PackageIdentity, PackageRef, PinnedIdentity, PinnedPackageRef};
use ocx_package::cascade::graph::CascadeReport;
use ocx_package::metadata::visibility::Visibility;
use ocx_package::publisher::PushOutcome;
use ocx_package::report::{Body, ClosureDepOut, PackageInspect};
use ocx_package::vendor::VendorPackage;
use ocx_util::fs::path::RelativePath;
use serde::Serialize;
use serde_json::Value;

use super::announce::AnnounceReport;
use super::attestation::AttestationReport;
use super::claim::ClaimReport;
use super::deps::{Dependency, FlatDependency};
use super::export::ExportedPackageRow;
use super::import::ImportedItem;
use super::install::InstallEntry;
use super::package_description::PackageDescription;
use super::path_kind::PathKind;
use super::paths::{LocatedPath, PathEntry};
use super::pull_dry_run::{DryRunEntry, PullStatus};
use super::push::PushReport;
use super::removed::{RemovedEntry, RemovedStatus};
use super::sbom::{RefusedEntry, SbomEntry};
use super::signature::SignatureReport;
use super::tag::Tags;
use super::vendor::VendoredPackageRow;
use super::verification::{SignatureEntry, VerificationReport};
use super::warmed_paths::WarmedPath;

/// What a row's schema promises about the pin keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pin {
    /// `identifier`, `pinned_identifier` and `digest` on every row.
    Always,
    /// All three, or `identifier` alone, by what the producer knew.
    Maybe,
    /// A row the schema leaves optional, built here from an input that names its artifact: all three keys.
    PinnedInput,
    /// `identifier` alone.
    Never,
}

fn digest(fill: char) -> Digest {
    Digest::Sha256(fill.to_string().repeat(64))
}

fn tagged() -> PackageRef {
    PackageRef::parse_with_default_registry("ocx.sh/tool:1", "ocx.sh").expect("identifier")
}

/// A request that names a digest other than the one the row ends up pinned to.
fn tagged_with_stale_digest() -> PackageRef {
    tagged().clone_with_digest(digest('f'))
}

fn pinned() -> PinnedPackageRef {
    PinnedPackageRef::pin(&tagged(), digest('a'))
}

fn row<T: Serialize>(name: &'static str, pin: Pin, value: T) -> (&'static str, Pin, Value) {
    (name, pin, serde_json::to_value(value).expect("a report row serialises"))
}

fn rows() -> Vec<(&'static str, Pin, Value)> {
    let metadata = || serde_json::from_str(r#"{"type":"bundle","version":1}"#).expect("metadata parses");
    let signature = SignatureEntry {
        signature_format: ocx_sign::sign::SignatureFormat::Bundle,
        discovery_method: ocx_sign::verify::DiscoveryMethod::ReferrersApi,
        key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
        referrer_digest: digest('b'),
        certificate_identity: None,
        certificate_oidc_issuer: None,
        signed_at: None,
        rekor_log_index: None,
    };
    let attest = ocx_sign::attest::pipeline::AttestResult {
        key_backend: None,
        public_key_hint: None,
        transparency_log_index: None,
        subject_digest: digest('a'),
        predicate_type: "https://cyclonedx.org/bom".into(),
        referrer: None,
        cosign_tag: None,
        signed: false,
        certificate_identity: None,
        certificate_oidc_issuer: None,
    };
    let outcome = PushOutcome::new(
        "1".to_string(),
        digest('a'),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        ocx_oci::LayerCounts::default(),
    );
    let tags = Tags::from_tags(vec![("tool:1".to_string(), tagged(), vec!["1".to_string()])]);
    let tags_by_digest = Tags::from_tags(vec![(
        "tool".to_string(),
        tagged_with_stale_digest(),
        vec!["1".to_string()],
    )]);
    vec![
        row(
            "PushReport",
            Pin::Always,
            PushReport::from_outcome(tagged_with_stale_digest(), outcome),
        ),
        row(
            "SignatureReport",
            Pin::Always,
            SignatureReport::new(
                tagged_with_stale_digest(),
                digest('a'),
                Vec::new(),
                None,
                String::new(),
                String::new(),
            ),
        ),
        row(
            "AttestationReport",
            Pin::Always,
            AttestationReport::new(tagged_with_stale_digest(), None, attest),
        ),
        row(
            "VerificationReport",
            Pin::Always,
            VerificationReport::new(tagged_with_stale_digest(), digest('a'), signature, Vec::new()),
        ),
        row(
            "SbomEntry",
            Pin::Always,
            SbomEntry {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                predicate_type: "https://cyclonedx.org/bom".into(),
                verified: false,
                shadowed: false,
                referrer_digest: digest('b'),
                certificate_identity: None,
                certificate_oidc_issuer: None,
                signed_at: None,
                summary: None,
            },
        ),
        row(
            "InstallEntry",
            Pin::Always,
            InstallEntry {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                metadata: metadata(),
                path: None,
                requested: "tool:1".into(),
                resolved: tagged(),
            },
        ),
        row(
            "DryRunEntry",
            Pin::Always,
            DryRunEntry::new(pinned(), PullStatus::Unchanged, None),
        ),
        row(
            "WarmedPath",
            Pin::Always,
            WarmedPath {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                path: PathBuf::from("/p"),
                kind: PathKind::Package,
                package: "tool:1".into(),
            },
        ),
        row(
            "VendoredPackageRow",
            Pin::Always,
            VendoredPackageRow {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
            },
        ),
        row(
            "PathEntry",
            Pin::Always,
            PathEntry {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                path: PathBuf::from("/p"),
                package: "tool:1".into(),
            },
        ),
        row(
            "DependencyNode",
            Pin::Always,
            Dependency::new(pinned(), false, None, Vec::new()),
        ),
        row(
            "FlatDependency",
            Pin::Always,
            FlatDependency::new(pinned(), Visibility::PUBLIC),
        ),
        row("TagsEntry (tag)", Pin::Maybe, &tags.items[0]),
        row("TagsEntry (digest)", Pin::Maybe, &tags_by_digest.items[0]),
        row(
            "RemovedEntry (tag)",
            Pin::Maybe,
            RemovedEntry::new(&tagged(), RemovedStatus::Unchanged, None),
        ),
        row(
            "RemovedEntry (pinned)",
            Pin::PinnedInput,
            RemovedEntry::pinned(
                &PinnedPackageRef::pin(&tagged(), digest('a')),
                RemovedStatus::Removed,
                Some(PathBuf::from("/c")),
            ),
        ),
        row(
            "ExportedPackageRow (tag)",
            Pin::Maybe,
            ExportedPackageRow {
                identity: PackageIdentity::from_request(&tagged()),
                tags: None,
                manifests: Vec::new(),
                referrer_count: 0,
            },
        ),
        row(
            "ExportedPackageRow (digest)",
            Pin::Maybe,
            ExportedPackageRow {
                identity: PackageIdentity::from_request(&tagged_with_stale_digest()),
                tags: None,
                manifests: Vec::new(),
                referrer_count: 0,
            },
        ),
        row(
            "ImportedItem (digest)",
            Pin::Maybe,
            ImportedItem {
                identity: PackageIdentity::from_request(&tagged_with_stale_digest()),
                tags: None,
                manifests: Vec::new(),
            },
        ),
        row(
            "LocatedPath (linked)",
            Pin::Always,
            LocatedPath {
                identity: PinnedIdentity::from_pinned(&pinned()),
                path: PathBuf::from("/p"),
                kind: PathKind::Package,
                package: "tool:1".into(),
            },
        ),
        row(
            "LocatedPath (resolved)",
            Pin::Always,
            LocatedPath {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                path: PathBuf::from("/p"),
                kind: PathKind::Package,
                package: "tool:1".into(),
            },
        ),
        row(
            "ClosureDepOut",
            Pin::Always,
            ClosureDepOut {
                name: "tool".into(),
                identifier: tagged(),
                pinned_identifier: pinned(),
                digest: digest('a'),
                effective_visibility: None,
                binaries: None,
                entrypoints: Vec::new(),
                integrations: Vec::new(),
                dependencies: Vec::new(),
            },
        ),
        row(
            "PinnedIdentity",
            Pin::Always,
            PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
        ),
        row(
            "VendorPackage",
            Pin::Always,
            VendorPackage {
                identity: PinnedIdentity::new(tagged_with_stale_digest(), digest('a')),
                package_dir: RelativePath::parse("p/0123456789abcdef").expect("relative path"),
                content_dir: RelativePath::parse("p/0123456789abcdef/c").expect("relative path"),
                entrypoints_dir: None,
                symlinks: Vec::new(),
                hardlinks: Vec::new(),
                patches: vec![PinnedIdentity::new(tagged_with_stale_digest(), digest('b'))],
            },
        ),
        row(
            "PackageInspect (pinned)",
            Pin::PinnedInput,
            PackageInspect {
                name: "tool".into(),
                identifier: tagged_with_stale_digest(),
                body: Body::Candidates {
                    pinned: pinned(),
                    candidates: Vec::new(),
                    annotations: Default::default(),
                },
            },
        ),
        row(
            "PackageInspect (locked)",
            Pin::Maybe,
            PackageInspect {
                name: "tool".into(),
                identifier: tagged_with_stale_digest(),
                body: Body::Locked { candidates: Vec::new() },
            },
        ),
        row(
            "AnnounceReport",
            Pin::Never,
            AnnounceReport::from_outcome(
                AnnounceOutcome {
                    package: "tool".into(),
                    status: AnnounceStatus::Updated,
                    pull_request: None,
                    fork: None,
                    written_paths: Vec::new(),
                    reserved_tags_dropped: Vec::new(),
                    removed: Vec::new(),
                    durable_missing: Vec::new(),
                    desc_status: AnnounceStatus::Unchanged,
                    branch: String::new(),
                    capability_checks: PushAccess::skipped_all(),
                    branch_state: None,
                    base_sha: None,
                    ref_update: None,
                    carried: Vec::new(),
                },
                tagged_with_stale_digest(),
                ForgeKind::GitHub,
                WriteTransport::Api,
                &ForgeCredentials::new(ForgeToken::new("token".to_string())),
            ),
        ),
        row(
            "ClaimReport",
            Pin::Never,
            ClaimReport::from_outcome(
                ClaimOutcome {
                    package: "tool".into(),
                    name: "tool".into(),
                    status: ClaimStatus::Updated,
                    owners: Vec::new(),
                    owner_identity_source: OwnerIdentitySource::Resolved,
                    author: None,
                    author_identity_source: None,
                    branch: String::new(),
                    pull_request: None,
                    fork: None,
                    written_paths: Vec::new(),
                    push_access: PushAccess::skipped_all(),
                },
                tagged_with_stale_digest(),
                ForgeKind::GitHub,
                WriteTransport::Api,
                &ForgeCredentials::new(ForgeToken::new("token".to_string())),
            ),
        ),
        row(
            "CascadeReport",
            Pin::Never,
            CascadeReport {
                identifier: ocx_oci::OciIdentifier::parse_target("registry.test/acme/cmake", ocx_oci::DEFAULT_REGISTRY)
                    .expect("identifier"),
                logical: None,
                aliases: Default::default(),
                rows: Vec::new(),
                index_findings: Vec::new(),
                ignored_tags: Vec::new(),
                unrepairable: Vec::new(),
            },
        ),
        row(
            "PackageDescription",
            Pin::Never,
            PackageDescription::absent("tool:1".into(), tagged_with_stale_digest()),
        ),
        row(
            "RefusedEntry",
            Pin::Never,
            RefusedEntry {
                identifier: tagged_with_stale_digest().without_digest(),
                referrer_digest: None,
                reason: "refused".into(),
                reason_kind: "payload_type_unsupported",
            },
        ),
    ]
}

/// One row per report type that flattens an identity; a new type is one more row above.
#[test]
fn every_identity_row_holds_the_pin_invariant() {
    let rows = rows();
    assert!(rows.len() >= 30, "the table lost rows: {}", rows.len());
    for (name, pin, value) in rows {
        let identifier = value["identifier"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: no identifier: {value}"));
        assert!(
            !identifier.contains('@'),
            "{name}: identifier carries a digest: {identifier}"
        );
        let pinned_identifier = value.get("pinned_identifier").and_then(Value::as_str);
        let digest = value.get("digest").and_then(Value::as_str);
        match (pin, pinned_identifier, digest) {
            (Pin::Always | Pin::PinnedInput | Pin::Maybe, Some(pinned_identifier), Some(digest)) => {
                assert_eq!(pinned_identifier, format!("{identifier}@{digest}"), "{name}: {value}");
                // The request carried digest('f'); a row built from a pinned input names the artifact it resolved to.
                if matches!(pin, Pin::Always | Pin::PinnedInput) {
                    assert_eq!(
                        digest,
                        self::digest('a').to_string(),
                        "{name}: pins the wrong digest: {value}"
                    );
                }
            }
            (Pin::Maybe | Pin::Never, None, None) => {}
            // A producer that drops the pin of a pinned input falls to the panic below.
            _ => panic!("{name}: {pin:?} row has pinned_identifier {pinned_identifier:?} and digest {digest:?}"),
        }
    }
}

/// Defs that carry `identifier` and are not report rows: a metadata dependency, the build receipt, the update probe.
const NOT_ROWS: &[&str] = &["Dependency", "PackageReceipt", "UpdateCheckData"];

/// A report type that gains an `identifier` property must join the table, or the exemption list above.
#[test]
fn the_table_covers_every_schema_def_that_carries_an_identifier() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ocx_schema/tests/golden");
    let covered: std::collections::BTreeSet<String> = rows()
        .into_iter()
        .map(|(name, ..)| name.split(" (").next().unwrap_or(name).to_owned())
        .collect();
    let mut missing = Vec::new();
    for (file, floor) in [("reports", 25), ("vendor-manifest", 5)] {
        let path = root.join(format!("{file}.json"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let golden: Value = serde_json::from_str(&text).expect("a golden parses");
        let defs = golden["$defs"].as_object().expect("the golden has $defs");
        let mut seen = 0;
        for (name, def) in defs {
            if name.ends_with("Root")
                || !def["properties"]
                    .as_object()
                    .is_some_and(|p| p.contains_key("identifier"))
            {
                continue;
            }
            seen += 1;
            if !covered.contains(name) && !NOT_ROWS.contains(&name.as_str()) {
                missing.push(format!("{file}: {name}"));
            }
        }
        assert!(seen >= floor, "{file}: the reader found only {seen} identity defs");
    }
    assert!(
        missing.is_empty(),
        "identity defs with no row in the pin table: {missing:?}"
    );
}
