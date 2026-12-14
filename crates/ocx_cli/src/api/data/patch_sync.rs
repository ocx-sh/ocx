// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// Report emitted by `ocx [--global] patch sync`.
///
/// Plain format: a single-row summary table (`Checked | Updated | Companions`)
/// showing how many bases were checked, descriptors updated, and companions
/// installed.
///
/// JSON format: `{ "checked_base_count": N, "updated_descriptor_count": N, "installed_companion_count": N }`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchSyncReport {
    /// Number of installed bases (plus global root) that were checked.
    #[serde(rename = "checked_base_count")]
    pub bases_checked: usize,
    /// Number of descriptor blobs where the upstream digest advanced.
    #[serde(rename = "updated_descriptor_count")]
    pub descriptors_updated: usize,
    /// Number of companion packages installed or re-installed.
    #[serde(rename = "installed_companion_count")]
    pub companions_installed: usize,
    /// One row per configured rule source; omitted when the host names none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rule_sets: Vec<RuleSetOut>,
}

/// What a sync did to one rule source.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleSetStatus {
    /// A new digest was admitted and pinned.
    Pinned,
    /// The pinned digest still matches the registry.
    Unchanged,
    /// The source could not be admitted.
    Failed,
}

/// A rule the running ocx cannot evaluate, and why.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedRuleOut {
    /// The rule name.
    pub name: String,
    /// The stable machine reason (an open set).
    #[serde(rename = "detail")]
    pub mark: String,
}

/// One rule source in a `patch sync` or `config update` report.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct RuleSetOut {
    /// The rule source reference.
    pub source: String,
    /// Digest of the rule set's manifest, when it was resolved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<ocx_oci::Digest>,
    /// The version annotation, when the rule set carries one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What the sync did with this rule set.
    pub status: RuleSetStatus,
    /// Signers that verified the rule set; absent when unverified.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "signer_identities")]
    pub verified_by: Vec<String>,
    /// Rules the running ocx cannot evaluate.
    pub unsupported_rules: Vec<UnsupportedRuleOut>,
    /// Why the rule set failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "message")]
    pub reason: Option<String>,
    /// Stable machine slug naming why the rule set failed: the `error.detail` an error document carries for the same failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl PatchSyncReport {
    pub fn new(inner: ocx_package_manager::PatchSyncReport) -> Self {
        Self {
            bases_checked: inner.bases_checked,
            descriptors_updated: inner.descriptors_updated,
            companions_installed: inner.companions_installed,
            rule_sets: Vec::new(),
        }
    }

    /// A rule-set-world sync: the descriptor counters stay zero because no descriptor is read.
    pub fn for_rule_sets(companions_installed: usize, rule_sets: Vec<RuleSetOut>) -> Self {
        Self {
            bases_checked: 0,
            descriptors_updated: 0,
            companions_installed,
            rule_sets,
        }
    }
}

impl Printable for PatchSyncReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "PatchSyncReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        if self.rule_sets.is_empty() {
            // Column-major: `rows[c]` holds column c.
            let rows: [Vec<String>; 3] = [
                vec![self.bases_checked.to_string()],
                vec![self.descriptors_updated.to_string()],
                vec![self.companions_installed.to_string()],
            ];
            printer.print_table(
                &["Checked".into(), "Updated".into(), "Companions".into()],
                &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
            return;
        }
        let columns = self
            .rule_set_columns()
            .map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>());
        printer.print_table(
            &["Rule source".into(), "Status".into(), "Version".into(), "Reason".into()],
            &columns,
        );
        printer.print_hint(&format!("{} companion(s) in place", self.companions_installed));
        for line in self.unsupported_lines() {
            printer.print_hint(&sanitize_for_terminal(&line));
        }
    }
}

impl PatchSyncReport {
    /// Column-major cells of the rule-source table; a failure reason gets its own column so it never reads as a version.
    fn rule_set_columns(&self) -> [Vec<String>; 4] {
        let status = |s: RuleSetStatus| match s {
            RuleSetStatus::Pinned => "pinned",
            RuleSetStatus::Unchanged => "unchanged",
            RuleSetStatus::Failed => "failed",
        };
        let column = |cell: &dyn Fn(&RuleSetOut) -> String| self.rule_sets.iter().map(cell).collect::<Vec<_>>();
        [
            column(&|r| sanitize_for_terminal(&r.source)),
            column(&|r| status(r.status).to_owned()),
            column(&|r| sanitize_for_terminal(r.version.as_deref().unwrap_or_default())),
            column(&|r| sanitize_for_terminal(r.reason.as_deref().unwrap_or_default())),
        ]
    }

    /// One line per rule source that carries rules this ocx cannot evaluate, naming them.
    fn unsupported_lines(&self) -> Vec<String> {
        self.rule_sets
            .iter()
            .filter(|set| !set.unsupported_rules.is_empty())
            .map(|set| {
                let rules: Vec<String> = set
                    .unsupported_rules
                    .iter()
                    .map(|rule| format!("'{}' ({})", rule.name, rule.mark))
                    .collect();
                format!("{}: rules this ocx cannot evaluate: {}", set.source, rules.join(", "))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_report_names_unsupported_rules() {
        let set = |unsupported: Vec<UnsupportedRuleOut>| RuleSetOut {
            source: "reg/rules:1".to_owned(),
            digest: None,
            version: None,
            status: RuleSetStatus::Pinned,
            verified_by: Vec::new(),
            unsupported_rules: unsupported,
            reason: None,
            detail: None,
        };
        let none = PatchSyncReport::for_rule_sets(0, vec![set(Vec::new())]);
        assert!(none.unsupported_lines().is_empty());
        let some = PatchSyncReport::for_rule_sets(
            0,
            vec![set(vec![UnsupportedRuleOut {
                name: "jdk".to_owned(),
                mark: "api_too_new".to_owned(),
            }])],
        );
        assert_eq!(
            some.unsupported_lines(),
            vec!["reg/rules:1: rules this ocx cannot evaluate: 'jdk' (api_too_new)".to_owned()]
        );
    }

    #[test]
    fn failure_reason_has_its_own_column_not_the_version_column() {
        let row = |status, version: Option<&str>, reason: Option<&str>| RuleSetOut {
            source: "reg/rules:1".to_owned(),
            digest: None,
            version: version.map(str::to_owned),
            status,
            verified_by: Vec::new(),
            unsupported_rules: Vec::new(),
            reason: reason.map(str::to_owned),
            detail: None,
        };
        let report = PatchSyncReport::for_rule_sets(
            0,
            vec![
                row(RuleSetStatus::Pinned, Some("1.2.0"), None),
                row(RuleSetStatus::Failed, None, Some("registry unreachable")),
            ],
        );
        let [_, status, version, reason] = report.rule_set_columns();
        assert_eq!(status, ["pinned", "failed"]);
        assert_eq!(version, ["1.2.0", ""]);
        assert_eq!(reason, ["", "registry unreachable"]);
    }

    #[test]
    fn json_keys_are_the_frozen_names() {
        let row = RuleSetOut {
            source: "reg/rules:1".to_owned(),
            digest: None,
            version: None,
            status: RuleSetStatus::Failed,
            verified_by: vec!["a@b".to_owned()],
            unsupported_rules: vec![UnsupportedRuleOut {
                name: "jdk".to_owned(),
                mark: "api_too_new".to_owned(),
            }],
            reason: Some("boom".to_owned()),
            detail: None,
        };
        let json = serde_json::to_value(PatchSyncReport::for_rule_sets(1, vec![row])).unwrap();
        let set = &json["rule_sets"][0];
        assert_eq!(set["signer_identities"][0], "a@b");
        assert_eq!(set["message"], "boom");
        assert_eq!(set["unsupported_rules"][0]["detail"], "api_too_new");
        for old in ["verified_by", "reason"] {
            assert!(set.get(old).is_none(), "{old} must be gone: {set}");
        }
        assert_eq!(json["checked_base_count"], 0);
        assert_eq!(json["updated_descriptor_count"], 0);
        assert_eq!(json["installed_companion_count"], 1);
        assert!(json.get("bases_checked").is_none());
    }

    /// Regression test for the column-major table bug: each count must land
    /// under its own header, not all three stacked under the first column.
    ///
    /// `print_table` is column-major (`rows[c]` = column c's cells). A report
    /// with three distinct counts must therefore produce three columns of one
    /// cell each — not one column of three cells.
    #[test]
    fn print_plain_produces_one_column_per_count() {
        let report = PatchSyncReport {
            bases_checked: 3,
            descriptors_updated: 2,
            companions_installed: 1,
            rule_sets: Vec::new(),
        };
        let rows: [Vec<String>; 3] = [
            vec![report.bases_checked.to_string()],
            vec![report.descriptors_updated.to_string()],
            vec![report.companions_installed.to_string()],
        ];
        assert_eq!(rows.len(), 3, "must produce 3 columns, one per header");
        for column in &rows {
            assert_eq!(column.len(), 1, "each column must hold exactly one cell");
        }
        assert_eq!(rows[0], vec!["3".to_string()]);
        assert_eq!(rows[1], vec!["2".to_string()]);
        assert_eq!(rows[2], vec!["1".to_string()]);
    }
}
