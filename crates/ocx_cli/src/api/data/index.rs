// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Report payloads for `ocx index regenerate` and `ocx index sync --dry-run`
//! (`adr_servable_index_snapshot.md`). Both carry names OCX did not author, so the plain path
//! neutralizes them ([`sanitize_for_terminal`]).

use ocx_console::{Cell, DataInterface};
use ocx_index::RegenerateOutcome;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// One registry's drift-repair outcome.
///
/// `root_document_count` is what the `p/` walk found, and it is reported even when the three
/// lists are empty: a `0` there says the walk found an empty tree, which is a
/// different fact from "the catalog already matched".
#[derive(Serialize, schemars::JsonSchema)]
pub struct RegenerateEntry {
    /// The registry whose catalog was rebuilt.
    #[schemars(with = "ocx_oci::RegistryHost")]
    pub registry: String,
    /// The root documents the `p/` walk found.
    pub root_document_count: usize,
    /// Packages the catalog gained.
    pub added: Vec<String>,
    /// Packages whose catalog row was rewritten.
    pub corrected: Vec<String>,
    /// Packages the catalog lost.
    pub removed: Vec<String>,
}

impl From<RegenerateOutcome> for RegenerateEntry {
    fn from(outcome: RegenerateOutcome) -> Self {
        Self {
            registry: outcome.source,
            root_document_count: outcome.roots,
            added: outcome.added,
            corrected: outcome.corrected,
            removed: outcome.removed,
        }
    }
}

impl RegenerateEntry {
    /// Whether this registry's catalog already matched the tree on disk.
    fn is_clean(&self) -> bool {
        self.added.is_empty() && self.corrected.is_empty() && self.removed.is_empty()
    }
}

/// What `ocx index regenerate <REGISTRIES>...` changed, per registry, in argument order.
#[derive(Serialize, schemars::JsonSchema)]
pub struct RegenerateReport {
    /// One entry per registry, in argument order.
    items: Vec<RegenerateEntry>,
}

impl RegenerateReport {
    pub fn new(items: Vec<RegenerateEntry>) -> Self {
        Self { items }
    }

    /// Whether every registry's catalog already matched its tree, which prints one line instead of
    /// a table; named so a test asserts the branch's actual condition.
    fn all_clean(&self) -> bool {
        self.items.iter().all(RegenerateEntry::is_clean)
    }

    /// The plain table's column-major rows, neutralized, so tests can assert what reaches the terminal.
    fn plain_rows(&self) -> [Vec<String>; 4] {
        let mut rows: [Vec<String>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            let mut changes: Vec<(&str, String)> = [
                ("added", &entry.added),
                ("corrected", &entry.corrected),
                ("removed", &entry.removed),
            ]
            .into_iter()
            .flat_map(|(change, names)| names.iter().map(move |name| (change, sanitize_for_terminal(name))))
            .collect();
            // A clean registry still gets a row, or in a mixed run it and its `root_document_count` vanish from the report.
            if changes.is_empty() {
                changes.push(("none", "-".to_string()));
            }
            for (position, (change, package)) in changes.into_iter().enumerate() {
                // Registry and roots label the group's first row only.
                let label = position == 0;
                rows[0].push(if label {
                    sanitize_for_terminal(&entry.registry)
                } else {
                    String::new()
                });
                rows[1].push(if label {
                    entry.root_document_count.to_string()
                } else {
                    String::new()
                });
                rows[2].push(change.to_string());
                rows[3].push(package);
            }
        }
        rows
    }
}

impl Printable for RegenerateReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "RegenerateReport";

    fn print_plain(&self, printer: &DataInterface) {
        if self.all_clean() {
            let roots: usize = self.items.iter().map(|entry| entry.root_document_count).sum();
            printer.print_hint(&format!(
                "{roots} root document(s); every catalog already matched the tree, nothing written."
            ));
            return;
        }
        printer.print_table(
            &["Registry".into(), "Roots".into(), "Change".into(), "Package".into()],
            &self
                .plain_rows()
                .map(|column| column.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

/// One registry's enumerated package set.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CatalogPreviewEntry {
    /// The registry the packages were enumerated from.
    #[schemars(with = "ocx_oci::RegistryHost")]
    pub registry: String,
    /// The packages a sync would refresh, sorted.
    pub packages: Vec<String>,
}

impl CatalogPreviewEntry {
    /// Sorts `packages`: a registry's repository listing arrives unordered.
    pub fn new(registry: String, mut packages: Vec<String>) -> Self {
        packages.sort();
        Self { registry, packages }
    }
}

/// What `ocx index sync --dry-run` would refresh, per registry, in argument order.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CatalogPreview {
    /// One entry per registry, in argument order.
    items: Vec<CatalogPreviewEntry>,
}

impl CatalogPreview {
    pub fn new(items: Vec<CatalogPreviewEntry>) -> Self {
        Self { items }
    }

    /// The plain table's column-major rows, neutralized.
    fn plain_rows(&self) -> [Vec<String>; 2] {
        let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for entry in &self.items {
            for package in &entry.packages {
                rows[0].push(sanitize_for_terminal(&entry.registry));
                rows[1].push(sanitize_for_terminal(package));
            }
        }
        rows
    }
}

impl Printable for CatalogPreview {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "CatalogPreview";

    fn print_plain(&self, printer: &DataInterface) {
        let rows = self.plain_rows();
        if rows[0].is_empty() {
            printer.print_hint("No packages listed; nothing would be refreshed.");
            return;
        }
        printer.print_table(
            &["Registry".into(), "Package".into()],
            &rows.map(|column| column.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    //! Specification tests for the two `ocx index` report payloads, written
    //! from `design_spec_servable_index_snapshot.md` C-010 and C-027 and from
    //! the CWE-150 finding two review panels routed to this work package. Each
    //! test names the clause it pins.

    use super::*;
    use crate::api::data::is_bidi_control;

    /// A name carrying every shape the finding measured: a raw ESC (the start
    /// of a CSI sequence), a newline, a NUL, and a right-to-left override.
    const HOSTILE: &str = "ns/\u{1b}[31mev\nil\u{0}\u{202e}gnp.exe";

    // ── CWE-150 — terminal neutralization at the print site ──────────────────

    #[test]
    fn sanitize_drops_control_and_bidi_characters() {
        let cleaned = sanitize_for_terminal(HOSTILE);
        assert!(
            !cleaned.chars().any(|c| c.is_control() || is_bidi_control(c)),
            "no control or bidi character may survive to the terminal; got {cleaned:?}"
        );
    }

    #[test]
    fn sanitize_leaves_an_ordinary_repository_path_untouched() {
        // The neutralization must be invisible for every name OCX itself
        // produces, or it would be silently rewriting the report's data.
        for name in ["kitware/cmake", "ocx/mirror", "a.b-c_d/e123", "ns/pkg"] {
            assert_eq!(sanitize_for_terminal(name), name, "{name} must pass through verbatim");
        }
    }

    #[test]
    fn regenerate_plain_rows_are_neutralized() {
        // C-010's plain output "names every changed package", and the names come
        // from a foreign tree. Asserted on the rows because they are exactly
        // what `print_table` writes to the terminal.
        let report = RegenerateReport::new(vec![RegenerateEntry {
            registry: HOSTILE.to_string(),
            root_document_count: 1,
            added: vec![HOSTILE.to_string()],
            corrected: Vec::new(),
            removed: vec![HOSTILE.to_string()],
        }]);
        for column in report.plain_rows() {
            for cell in column {
                assert!(
                    !cell.chars().any(|c| c.is_control() || is_bidi_control(c)),
                    "regenerate row {cell:?} reached the terminal unneutralized"
                );
            }
        }
    }

    #[test]
    fn catalog_preview_plain_rows_are_neutralized() {
        // C-027 prints keys straight out of a foreign `c/index.json`, which
        // `CatalogDocument::into_packages` never validates.
        let preview = CatalogPreview::new(vec![CatalogPreviewEntry::new(
            HOSTILE.to_string(),
            vec![HOSTILE.to_string()],
        )]);
        for column in preview.plain_rows() {
            for cell in column {
                assert!(
                    !cell.chars().any(|c| c.is_control() || is_bidi_control(c)),
                    "dry-run row {cell:?} reached the terminal unneutralized"
                );
            }
        }
    }

    #[test]
    fn json_keeps_the_name_verbatim() {
        // The other half of "sanitize at the print site": `--format json` is not
        // a terminal, and a consumer diffing the report against the tree needs
        // the real key. `serde_json` escapes the C0 range by specification, so
        // the raw bytes never reach a terminal through this path either.
        let report = RegenerateReport::new(vec![RegenerateEntry {
            registry: "ocx.sh".to_string(),
            root_document_count: 1,
            added: vec![HOSTILE.to_string()],
            corrected: Vec::new(),
            removed: Vec::new(),
        }]);
        let json = serde_json::to_string(&report).expect("serializes");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("round-trips");
        assert_eq!(
            parsed["items"][0]["added"][0], HOSTILE,
            "JSON must carry the key verbatim, not the display form"
        );
        assert!(
            !json.contains('\u{1b}'),
            "serde_json must have escaped the ESC rather than emitting it raw"
        );
    }

    // ── C-010 — report shape ─────────────────────────────────────────────────

    #[test]
    fn regenerate_report_json_is_an_items_list_of_per_registry_objects() {
        let report = RegenerateReport::new(vec![
            RegenerateEntry {
                registry: "ocx.sh".to_string(),
                root_document_count: 3,
                added: vec!["ns/added".to_string()],
                corrected: vec!["ns/corrected".to_string()],
                removed: vec!["ns/removed".to_string()],
            },
            RegenerateEntry {
                registry: "corp.example".to_string(),
                root_document_count: 0,
                added: Vec::new(),
                corrected: Vec::new(),
                removed: Vec::new(),
            },
        ]);
        let parsed: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&report).expect("serializes")).expect("round-trips");

        assert_eq!(parsed["items"][0]["registry"], "ocx.sh");
        assert_eq!(parsed["items"][0]["root_document_count"], 3);
        assert!(parsed["items"][0].get("roots").is_none(), "the old key is gone");
        assert_eq!(parsed["items"][0]["added"][0], "ns/added");
        assert_eq!(parsed["items"][0]["corrected"][0], "ns/corrected");
        assert_eq!(parsed["items"][0]["removed"][0], "ns/removed");
        // Argument order, not sorted — a per-registry failure is reported by
        // input index, so the report has to be readable against the same order.
        assert_eq!(parsed["items"][1]["registry"], "corp.example");
    }

    #[test]
    fn a_clean_registry_survives_a_mixed_run() {
        // C-010 reports `roots` PER registry. The all-clean hint only fires when
        // EVERY registry is clean, so a clean registry beside a dirty one has
        // only the table to appear in — and a rows-per-changed-package shape
        // dropped it entirely, root count included.
        let report = RegenerateReport::new(vec![
            RegenerateEntry {
                registry: "dirty.example".to_string(),
                root_document_count: 2,
                added: vec!["ns/a".to_string()],
                corrected: Vec::new(),
                removed: Vec::new(),
            },
            RegenerateEntry {
                registry: "clean.example".to_string(),
                root_document_count: 99,
                added: Vec::new(),
                corrected: Vec::new(),
                removed: Vec::new(),
            },
        ]);
        let rows = report.plain_rows();
        assert_eq!(
            rows[0],
            ["dirty.example", "clean.example"],
            "both registries must appear, not just the one that drifted"
        );
        assert_eq!(rows[1], ["2", "99"], "each registry reports its own root count");
        assert_eq!(rows[2], ["added", "none"], "a clean registry says so in its own row");
    }

    #[test]
    fn the_one_line_branch_is_selected_by_cleanliness_in_both_directions() {
        // C-010: "a clean run says so in one line". `all_clean` IS the
        // expression `print_plain` branches on, so asserting it both ways pins
        // the decision itself. Its predecessor asserted
        // `all(is_clean)` over a fixture of empty `Vec`s — true by construction
        // of the fixture, independent of every line of production code, and a
        // round-2 reviewer inverted the selector with the suite still green.
        let clean = RegenerateReport::new(vec![RegenerateEntry {
            registry: "ocx.sh".to_string(),
            root_document_count: 42,
            added: Vec::new(),
            corrected: Vec::new(),
            removed: Vec::new(),
        }]);
        assert!(
            clean.all_clean(),
            "an all-clean run must take print_plain's one-line hint branch, not the table"
        );

        // The mixed case: one drifted registry beside a clean one must take the
        // table, or the drift is reported as "nothing written".
        let mixed = RegenerateReport::new(vec![
            RegenerateEntry {
                registry: "dirty.example".to_string(),
                root_document_count: 2,
                added: vec!["ns/a".to_string()],
                corrected: Vec::new(),
                removed: Vec::new(),
            },
            RegenerateEntry {
                registry: "clean.example".to_string(),
                root_document_count: 99,
                added: Vec::new(),
                corrected: Vec::new(),
                removed: Vec::new(),
            },
        ]);
        assert!(
            !mixed.all_clean(),
            "one drifted registry must force the table, whatever its siblings did"
        );

        // And the direction `print_plain` reads it in. The two assertions above
        // pin `all_clean` itself, but both still hold if the branch is inverted
        // to `if !self.all_clean()` — which is precisely the mutation that beat
        // the predecessor. Structural because selecting a branch is only
        // observable through stdout, and `DataInterface` has no capture seam.
        let body = include_str!("index.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("the module has a non-test half");
        assert!(
            body.contains("if self.all_clean() {"),
            "print_plain must select the one-line hint ON cleanliness, not on its negation"
        );
        // Swapping the two branch BODIES inverts C-010 by the other route, with
        // the condition literal untouched. The hint belongs to the taken branch,
        // so it must come first in the source.
        let branch = body.find("if self.all_clean() {").expect("asserted above");
        let hint = body[branch..]
            .find("print_hint")
            .expect("the one-line branch is a hint");
        let table = body[branch..]
            .find("print_table")
            .expect("the drifted branch is a table");
        assert!(
            hint < table,
            "the one-line hint must be the body of the all_clean branch, not the table"
        );
    }

    #[test]
    fn a_registrys_rows_label_the_group_once() {
        // Registry and roots identify the group; repeating them on every row
        // would bury the package column the report exists for.
        let report = RegenerateReport::new(vec![RegenerateEntry {
            registry: "ocx.sh".to_string(),
            root_document_count: 7,
            added: vec!["ns/a".to_string(), "ns/b".to_string()],
            corrected: Vec::new(),
            removed: vec!["ns/c".to_string()],
        }]);
        let rows = report.plain_rows();
        assert_eq!(rows[3], ["ns/a", "ns/b", "ns/c"], "every changed package is named");
        assert_eq!(rows[0], ["ocx.sh", "", ""], "the registry labels the first row only");
        assert_eq!(rows[1], ["7", "", ""], "roots labels the first row only");
        assert_eq!(
            rows[2],
            ["added", "added", "removed"],
            "each row names which list it came from"
        );
    }

    // ── C-027 — dry-run report shape ─────────────────────────────────────────

    #[test]
    fn catalog_preview_json_is_an_items_list_of_registry_objects() {
        let preview = CatalogPreview::new(vec![CatalogPreviewEntry::new(
            "ocx.sh".to_string(),
            vec!["ns/one".to_string(), "ns/two".to_string()],
        )]);
        let parsed: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&preview).expect("serializes")).expect("round-trips");

        assert_eq!(parsed["items"][0]["registry"], "ocx.sh");
        assert_eq!(parsed["items"][0]["packages"][0], "ns/one");
        assert_eq!(parsed["items"][0]["packages"][1], "ns/two");
    }

    #[test]
    fn catalog_preview_prints_one_package_per_row() {
        let preview = CatalogPreview::new(vec![
            CatalogPreviewEntry::new("ocx.sh".to_string(), vec!["ns/one".to_string(), "ns/two".to_string()]),
            CatalogPreviewEntry::new("corp.example".to_string(), vec!["team/tool".to_string()]),
        ]);
        let rows = preview.plain_rows();
        assert_eq!(rows[0], ["ocx.sh", "ocx.sh", "corp.example"]);
        assert_eq!(rows[1], ["ns/one", "ns/two", "team/tool"]);
    }

    #[test]
    fn catalog_preview_sorts_each_registrys_packages() {
        // C-027's report row says "sorted". Fed pre-sorted input the row test
        // above cannot see the difference, so this feeds it unsorted — a
        // registry's repository listing arrives in whatever order it arrives.
        let preview = CatalogPreview::new(vec![CatalogPreviewEntry::new(
            "ocx.sh".to_string(),
            vec!["ns/zulu".to_string(), "ns/alpha".to_string(), "ns/mike".to_string()],
        )]);
        assert_eq!(preview.plain_rows()[1], ["ns/alpha", "ns/mike", "ns/zulu"]);
    }

    #[test]
    fn an_empty_enumeration_produces_no_rows() {
        // C-027: exit 0 on a clean enumeration "even when the set is empty".
        // The payload's job is to have something printable for that case.
        let preview = CatalogPreview::new(vec![CatalogPreviewEntry::new("ocx.sh".to_string(), Vec::new())]);
        assert!(preview.plain_rows()[0].is_empty());
    }
}
