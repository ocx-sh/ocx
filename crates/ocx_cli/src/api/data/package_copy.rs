// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::fmt;

use ocx_console::Cell;
use ocx_package::publisher::{CopyOutcome, Disposition};
use ocx_util::wire_words;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

wire_words! {
    /// Whether this run copied or only would copy.
    #[derive(Serialize, schemars::JsonSchema, Clone, Copy, PartialEq, Eq)]
    pub enum CopyStatus {
        /// The copy was written to the target.
        Copied = "copied",
        /// `--dry-run`: the copy was planned and nothing was written.
        WouldCopy = "would_copy",
    }
}

impl CopyStatus {
    /// The cargo-style verb that opens the stderr status line.
    fn action(self) -> &'static str {
        match self {
            Self::Copied => "Copied",
            Self::WouldCopy => "Planned",
        }
    }
}

impl fmt::Display for CopyStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What became of the repository description.
///
/// Reported as a field so a CI job reading `--format json` finds out whether
/// the catalog page travelled; a stderr warning is not a field.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DescriptionOutcome {
    /// Pulled from the source and pushed to the target.
    Copied,
    /// The source publishes none, so there was nothing to copy. Not a failure:
    /// a description is repository-level prose and legitimately absent.
    Absent,
    /// `--dry-run` was in force, so the description was not read or written.
    WouldCopy,
}

impl fmt::Display for DescriptionOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Copied => "copied",
            Self::Absent => "none at the source",
            Self::WouldCopy => "skipped under --dry-run",
        })
    }
}

// Plain stdout is the per-platform rows only: they tell a one-platform promotion from a mistake.
/// Result of `ocx package copy`.
///
/// `status` distinguishes a plan (`would_copy`, under `--dry-run`) from a
/// promotion; each row's `status` keeps its stable slug either way.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CopyReport {
    /// The source reference as given.
    pub source: String,
    /// The resolved target reference.
    pub target: String,
    /// `copied`, or `would_copy` under `--dry-run`.
    pub status: CopyStatus,
    /// One row per platform manifest the target offers after this copy,
    /// including any it already had that the source does not ship.
    pub manifests: Vec<CopiedPlatformRow>,
    /// Rolling tags written in addition to the target's own tag.
    pub rolling_tags_written: Vec<String>,
    /// Digest-named `__ocx.keep.<algorithm>-<hex>` tags written, one per distinct
    /// manifest.
    pub keep_tags_written: Vec<String>,
    /// Referrer manifests carried over — signatures, SBOMs, attestations.
    pub copied_referrer_count: usize,
    /// `<algorithm>-<hex>.{sig,att,sbom}` cosign tags carried over.
    pub copied_cosign_tag_count: usize,
    /// Cosign tags the target already held under a different manifest, and
    /// this copy therefore refused to overwrite. Non-empty means exit 65.
    pub cosign_tag_conflicts: Vec<String>,
    /// Blob traffic, summed over every platform.
    pub blob_counts: BlobCounts,
    /// What became of the repository description; absent when
    /// `--with-description` was not passed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description_status: Option<DescriptionOutcome>,
}

/// What became of one platform.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CopiedPlatformRow {
    /// The platform this manifest serves.
    pub platform: ocx_oci::Platform,
    /// The leaf digest the target serves for this platform. For a
    /// `kept_not_in_source` row this is the digest it already had.
    pub digest: ocx_oci::Digest,
    /// What became of this platform at the target: `added`, `unchanged`,
    /// `replaced` or `kept_not_in_source`. Typed, so the table renders prose.
    pub status: Disposition,
}

/// Blob traffic, summed over every platform.
#[derive(Serialize, schemars::JsonSchema)]
pub struct BlobCounts {
    /// Already at the target — nothing transferred.
    pub present_count: usize,
    /// Mounted from another repository in the same registry.
    pub mounted_count: usize,
    /// Downloaded from the source and uploaded to the target.
    pub uploaded_count: usize,
}

impl CopyReport {
    pub fn from_outcome(outcome: CopyOutcome, description: Option<DescriptionOutcome>) -> Self {
        Self {
            source: outcome.source.to_string(),
            target: outcome.target.to_string(),
            status: if outcome.dry_run {
                CopyStatus::WouldCopy
            } else {
                CopyStatus::Copied
            },
            manifests: outcome
                .platforms
                .iter()
                .map(|row| CopiedPlatformRow {
                    platform: row.platform.clone(),
                    digest: row.digest.clone(),
                    status: row.disposition,
                })
                .collect(),
            rolling_tags_written: outcome.cascade_tags,
            keep_tags_written: outcome.keep_tags,
            copied_referrer_count: outcome.referrers,
            copied_cosign_tag_count: outcome.cosign_tags,
            cosign_tag_conflicts: outcome.cosign_tag_conflicts,
            blob_counts: BlobCounts {
                present_count: outcome.blobs.present,
                mounted_count: outcome.blobs.mounted,
                uploaded_count: outcome.blobs.uploaded,
            },
            description_status: description,
        }
    }

    /// The cargo-style verb for the stderr status line.
    pub fn action(&self) -> &'static str {
        self.status.action()
    }

    /// The stderr receipt: what this copy wrote and moved, neutralized since its tags come off the wire.
    pub fn summary(&self) -> String {
        let cascade = if self.rolling_tags_written.is_empty() {
            "no cascade tags".to_string()
        } else {
            format!(
                "cascade tags {}",
                self.rolling_tags_written
                    .iter()
                    .map(|tag| sanitize_for_terminal(tag))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let mut line = format!(
            "{}: {} platform(s), {cascade}, {} keep tag(s), {} referrer(s); \
             blobs {} present, {} mounted, {} uploaded",
            sanitize_for_terminal(&self.target),
            self.manifests.len(),
            self.keep_tags_written.len(),
            self.copied_referrer_count,
            self.blob_counts.present_count,
            self.blob_counts.mounted_count,
            self.blob_counts.uploaded_count,
        );
        if let Some(description) = self.description_status {
            line.push_str(&format!("; description {description}"));
        }
        // Named, not counted: the operator has to know which tag to act on.
        if !self.cosign_tag_conflicts.is_empty() {
            line.push_str(&format!(
                "; REFUSED {} cosign tag(s) already at the target under a different manifest: {}",
                self.cosign_tag_conflicts.len(),
                self.cosign_tag_conflicts
                    .iter()
                    .map(|tag| sanitize_for_terminal(tag))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        line
    }

    /// One row's plain `Result` cell: `would add`/`would replace` under `Planned`; JSON's slug never changes.
    fn result_cell(&self, disposition: Disposition) -> String {
        match (self.status, disposition) {
            (CopyStatus::WouldCopy, Disposition::Added) => "would add".to_string(),
            (CopyStatus::WouldCopy, Disposition::Replaced) => "would replace".to_string(),
            (_, other) => other.to_string(),
        }
    }

    /// The three plain columns as `print_table` writes them, assertable without a terminal.
    fn plain_rows(&self) -> [Vec<String>; 3] {
        [
            self.manifests
                .iter()
                .map(|row| sanitize_for_terminal(&row.platform.to_string()))
                .collect(),
            self.manifests
                .iter()
                .map(|row| sanitize_for_terminal(&row.digest.to_string()))
                .collect(),
            self.manifests.iter().map(|row| self.result_cell(row.status)).collect(),
        ]
    }
}

impl Printable for CopyReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "CopyReport";

    fn print_plain(&self, data: &ocx_console::DataInterface) {
        data.print_table(
            &["Platform".into(), "Digest".into(), "Result".into()],
            &self
                .plain_rows()
                .map(|column| column.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::data::is_bidi_control;

    /// Every shape the CWE-150 finding measured: a raw ESC opening a CSI
    /// sequence, a newline, a NUL, and a right-to-left override.
    const HOSTILE: &str = "\u{1b}[31mam\nd64\u{0}\u{202e}";

    fn row(platform: &str, disposition: Disposition) -> CopiedPlatformRow {
        platform_row(platform.parse().expect("platform"), disposition)
    }

    fn platform_row(platform: ocx_oci::Platform, disposition: Disposition) -> CopiedPlatformRow {
        CopiedPlatformRow {
            platform,
            digest: ocx_oci::Digest::Sha256("a".repeat(64)),
            status: disposition,
        }
    }

    fn report(status: CopyStatus, manifests: Vec<CopiedPlatformRow>) -> CopyReport {
        CopyReport {
            source: "dev.example.com/acme/tool:1.4.2".to_string(),
            target: "prod.example.com/acme/tool:1.4.2".to_string(),
            status,
            manifests,
            rolling_tags_written: Vec::new(),
            keep_tags_written: Vec::new(),
            copied_referrer_count: 0,
            copied_cosign_tag_count: 0,
            cosign_tag_conflicts: Vec::new(),
            blob_counts: BlobCounts {
                present_count: 0,
                mounted_count: 0,
                uploaded_count: 0,
            },
            description_status: None,
        }
    }

    /// The frozen wire vocabulary. `test/tests/test_package_copy.py` matches on
    /// these exact strings, so a rename here is a wire break, not a tidy-up.
    #[test]
    fn the_serialized_vocabulary_is_the_one_scripts_match_on() {
        assert_eq!(serde_json::to_string(&CopyStatus::Copied).unwrap(), r#""copied""#);
        assert_eq!(
            serde_json::to_string(&CopyStatus::WouldCopy).unwrap(),
            r#""would_copy""#
        );

        assert_eq!(serde_json::to_string(&Disposition::Added).unwrap(), r#""added""#);
        assert_eq!(
            serde_json::to_string(&Disposition::Unchanged).unwrap(),
            r#""unchanged""#
        );
        assert_eq!(serde_json::to_string(&Disposition::Replaced).unwrap(), r#""replaced""#);
        assert_eq!(
            serde_json::to_string(&Disposition::KeptNotInSource).unwrap(),
            r#""kept_not_in_source""#
        );

        assert_eq!(
            serde_json::to_string(&DescriptionOutcome::Copied).unwrap(),
            r#""copied""#
        );
        assert_eq!(
            serde_json::to_string(&DescriptionOutcome::Absent).unwrap(),
            r#""absent""#
        );
        assert_eq!(
            serde_json::to_string(&DescriptionOutcome::WouldCopy).unwrap(),
            r#""would_copy""#
        );
    }

    /// A plan has not added anything, so plain output says `would add`. The
    /// slug a consumer matches on must not move with it — that is the whole
    /// reason the row holds a typed `Disposition` rather than rendered prose.
    #[test]
    fn a_dry_run_says_would_in_prose_and_keeps_the_slug_in_json() {
        let planned = report(
            CopyStatus::WouldCopy,
            vec![
                row("linux/amd64", Disposition::Added),
                row("linux/arm64", Disposition::Replaced),
                row("darwin/arm64", Disposition::Unchanged),
                row("windows/amd64", Disposition::KeptNotInSource),
            ],
        );
        assert_eq!(
            planned.plain_rows()[2],
            vec!["would add", "would replace", "unchanged", "kept (not in source)"],
            "a plan must not report writes in the past tense"
        );
        let json = serde_json::to_string(&planned).unwrap();
        assert!(json.contains(r#""status":"added""#), "{json}");
        assert!(json.contains(r#""status":"replaced""#), "{json}");
        assert!(json.contains(r#""status":"would_copy""#), "{json}");
        assert!(!json.contains("disposition"), "{json}");

        // Control: the identical rows under `Copied` render the plain
        // vocabulary unchanged, so the rewrite above is conditional on the
        // status and not on the disposition.
        let copied = report(
            CopyStatus::Copied,
            vec![
                row("linux/amd64", Disposition::Added),
                row("linux/arm64", Disposition::Replaced),
            ],
        );
        assert_eq!(copied.plain_rows()[2], vec!["added", "replaced"]);
    }

    /// Two `status` properties, two defs, two descriptions: the report's and the row's.
    #[test]
    fn the_two_status_properties_name_two_defs() {
        let schema = serde_json::to_value(schemars::schema_for!(CopyReport)).unwrap();
        let report = &schema["properties"]["status"];
        let row = &schema["$defs"]["CopiedPlatformRow"]["properties"]["status"];
        assert_eq!(report["$ref"], "#/$defs/CopyStatus", "{report}");
        assert_eq!(row["$ref"], "#/$defs/Disposition", "{row}");
        assert_ne!(report["description"], row["description"]);
    }

    /// Every platform string is read off a source index — a wire document — and
    /// every cascade tag off the target's own tag list. CWE-150 / SEC-34.
    #[test]
    fn registry_text_is_neutralized_before_it_reaches_the_terminal() {
        // A variant is free text read off the source index.
        let platform = ocx_oci::Platform::Specific {
            os: ocx_oci::OperatingSystem::Linux,
            arch: ocx_oci::Architecture::Arm64,
            variant: Some(HOSTILE.to_string()),
            os_features: Vec::new(),
        };
        let mut hostile = report(CopyStatus::Copied, vec![platform_row(platform, Disposition::Added)]);
        hostile.rolling_tags_written = vec![HOSTILE.to_string()];
        hostile.cosign_tag_conflicts = vec![HOSTILE.to_string()];
        hostile.target = format!("prod.example.com/acme/{HOSTILE}");

        for column in hostile.plain_rows() {
            for cell in column {
                assert!(
                    !cell.chars().any(|c| c.is_control() || is_bidi_control(c)),
                    "a table cell reached the terminal with an active character: {cell:?}"
                );
            }
        }
        let summary = hostile.summary();
        assert!(
            !summary.chars().any(|c| c.is_control() || is_bidi_control(c)),
            "the status line reached the terminal with an active character: {summary:?}"
        );

        // Control: the same render leaves an ordinary platform and tag verbatim,
        // so the assertions above cannot pass by emptying the output.
        let mut ordinary = report(CopyStatus::Copied, vec![row("linux/amd64", Disposition::Added)]);
        ordinary.rolling_tags_written = vec!["1.4".to_string()];
        assert_eq!(ordinary.plain_rows()[0], vec!["linux/amd64"]);
        assert!(
            ordinary.summary().contains("cascade tags 1.4"),
            "{}",
            ordinary.summary()
        );
    }

    /// The receipt names what was written; stdout keeps the one table.
    #[test]
    fn the_summary_carries_the_receipt_the_second_table_used_to() {
        let mut full = report(
            CopyStatus::Copied,
            vec![
                row("linux/amd64", Disposition::Added),
                row("linux/arm64", Disposition::Added),
            ],
        );
        full.rolling_tags_written = vec!["1.4".to_string(), "latest".to_string()];
        full.keep_tags_written = vec!["__ocx.keep.sha256-aaaa".to_string()];
        full.copied_referrer_count = 3;
        full.blob_counts = BlobCounts {
            present_count: 5,
            mounted_count: 2,
            uploaded_count: 1,
        };
        full.description_status = Some(DescriptionOutcome::Copied);

        let summary = full.summary();
        for needle in [
            "prod.example.com/acme/tool:1.4.2",
            "2 platform(s)",
            "cascade tags 1.4, latest",
            "1 keep tag(s)",
            "3 referrer(s)",
            "5 present",
            "2 mounted",
            "1 uploaded",
            "description copied",
        ] {
            assert!(summary.contains(needle), "summary lost {needle:?}: {summary}");
        }
        assert_eq!(full.action(), "Copied");
        assert_eq!(report(CopyStatus::WouldCopy, Vec::new()).action(), "Planned");
    }
}
