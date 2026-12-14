// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use ocx_package::metadata::env::var::ModifierKind;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;
use ocx_package::report::EntrySource;

/// A single composed environment variable entry shown by `ocx patch test`.
///
/// The `source` object has the same shape `--show-patches` reports.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchTestEntry {
    /// The variable name.
    pub key: String,
    /// The composed value.
    pub value: String,
    /// How the value folds into the environment.
    pub kind: ModifierKind,
    /// The separator a `list` entry folds with; omitted for every other `kind`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// Provenance for a companion overlay entry; `None` for base-native entries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

/// Report emitted by `ocx patch test` (env-inspection mode, no script/command).
///
/// Shows which companions the descriptor matched for the base identifier and
/// the composed environment that results from overlaying them.
///
/// Plain format: a hint line naming the matched companions, followed by a table
/// of composed env entries (`Key | Type | Value`, plus a `Source` column naming
/// the rule glob + companion when any overlay entry is present).
///
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchTestReport {
    /// The base identifier the descriptor was composed onto.
    pub base: String,
    /// Companion identifiers that matched the base under the descriptor's rules.
    pub companions: Vec<String>,
    /// Composed env entries: the base's interface surface (private under `--self`), then the companion overlay.
    pub items: Vec<PatchTestEntry>,
    /// How each rule of `--rules` applied to the base; JSON only, omitted under `--descriptor`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<super::patch_why::RuleOut>,
    /// Base identities that carry no version annotation; JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "unannotated_bases")]
    pub unannotated: Vec<String>,
}

impl PatchTestReport {
    /// Build a patch-test env-inspection report.
    pub fn new(base: String, companions: Vec<String>, items: Vec<PatchTestEntry>) -> Self {
        Self {
            base,
            companions,
            items,
            rules: Vec::new(),
            unannotated: Vec::new(),
        }
    }
}

/// Whether any entry carries companion overlay provenance. Gates the plain-table
/// `Source` column so a base with no overlay renders the plain three-column form.
fn has_overlay_entry(entries: &[PatchTestEntry]) -> bool {
    entries.iter().any(|e| e.source.is_some())
}

impl Printable for PatchTestReport {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "PatchTestReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        if self.companions.is_empty() {
            printer.print_hint(&sanitize_for_terminal(&format!(
                "no companions matched '{}'",
                self.base
            )));
        } else {
            printer.print_hint(&sanitize_for_terminal(&format!(
                "matched {} companion(s) for '{}': {}",
                self.companions.len(),
                self.base,
                self.companions.join(", ")
            )));
        }
        if has_overlay_entry(&self.items) {
            let mut rows: [Vec<String>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
            for entry in &self.items {
                rows[0].push(sanitize_for_terminal(&entry.key));
                rows[1].push(entry.kind.to_string());
                rows[2].push(sanitize_for_terminal(&entry.value));
                rows[3].push(sanitize_for_terminal(
                    &entry.source.as_ref().map(|s| s.to_string()).unwrap_or_default(),
                ));
            }
            printer.print_table(
                &["Key".into(), "Type".into(), "Value".into(), "Source".into()],
                &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
        } else {
            let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            for entry in &self.items {
                rows[0].push(sanitize_for_terminal(&entry.key));
                rows[1].push(entry.kind.to_string());
                rows[2].push(sanitize_for_terminal(&entry.value));
            }
            printer.print_table(
                &["Key".into(), "Type".into(), "Value".into()],
                &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, source: Option<EntrySource>) -> PatchTestEntry {
        PatchTestEntry {
            key: key.to_owned(),
            value: "value".to_owned(),
            kind: ModifierKind::Constant,
            separator: None,
            source,
        }
    }

    #[test]
    fn overlay_entry_source_names_rule_and_companion() {
        let report = PatchTestReport::new(
            "ocx.sh/java:21".to_owned(),
            vec!["corp/jdk-trust:1.0".to_owned()],
            vec![
                entry("NATIVE_VAR", None),
                entry(
                    "JAVA_TRUST",
                    Some(EntrySource::Patch {
                        rule: "ocx.sh/java:*".to_owned(),
                        companion: "corp/jdk-trust:1.0".to_owned(),
                    }),
                ),
            ],
        );
        let json = serde_json::to_string(&report).expect("serializes");
        // The overlay entry's source names BOTH the rule glob and the companion.
        assert!(
            json.contains(r#""type":"patch""#),
            "overlay source tagged patch: {json}"
        );
        assert!(
            json.contains(r#""rule":"ocx.sh/java:*""#),
            "names the rule glob: {json}"
        );
        assert!(
            json.contains(r#""companion":"corp/jdk-trust:1.0""#),
            "names the companion: {json}"
        );
    }

    #[test]
    fn native_entry_omits_source() {
        let report = PatchTestReport::new("ocx.sh/cmake:3".to_owned(), Vec::new(), vec![entry("PATH", None)]);
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(!json.contains("\"source\""), "native entry omits source: {json}");
        assert!(!has_overlay_entry(&report.items));
    }

    // ── separator field (W-10) ─────────────────────────────────────────────

    #[test]
    fn list_entry_serializes_kind_and_separator() {
        let report = PatchTestReport::new(
            "ocx.sh/java:21".to_owned(),
            Vec::new(),
            vec![PatchTestEntry {
                key: "JAVA_TOOL_OPTIONS".to_owned(),
                value: "-Xmx2g".to_owned(),
                kind: ModifierKind::List,
                separator: Some(" ".to_owned()),
                source: None,
            }],
        );
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(json.contains(r#""kind":"list""#), "kind must serialize as list: {json}");
        assert!(
            json.starts_with(r#"{"base":"#) && json.contains(r#""items":["#),
            "{json}"
        );
        assert!(json.contains(r#""separator":" ""#), "separator must be present: {json}");
    }

    #[test]
    fn path_entry_omits_the_separator_field() {
        let report = PatchTestReport::new("ocx.sh/cmake:3".to_owned(), Vec::new(), vec![entry("PATH", None)]);
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(
            !json.contains("\"separator\""),
            "a non-list entry must omit separator entirely: {json}"
        );
    }
}
