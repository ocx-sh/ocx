// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::fmt;
use std::path::PathBuf;

use serde::Serialize;

use ocx_console::Cell;
use ocx_package_manager::CleanedObject;

use crate::api::Printable;

/// The kind of resource cleaned up.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum CleanKind {
    /// An unreferenced package in the object store.
    Object,
    /// A leftover temporary directory.
    Temp,
    /// A `state/projects/<key>/` directory whose consent stamp was swept.
    // Reported like the other two: revoking a project's activation consent is the
    // most consequential thing `ocx clean` does (the project goes inert at the
    // next prompt), and a `--dry-run` that did not name it would preview
    // everything except the part a user would want to stop.
    Consent,
    /// A superseded launcher generation directory.
    Launcher,
}

impl fmt::Display for CleanKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CleanKind::Object => write!(f, "object"),
            CleanKind::Temp => write!(f, "temp"),
            CleanKind::Consent => write!(f, "consent"),
            CleanKind::Launcher => write!(f, "launcher"),
        }
    }
}

/// What a clean did, or on a dry run would do, with one resource.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum CleanStatus {
    /// The resource was removed.
    Deleted,
    /// A dry run: the resource would be removed.
    WouldDelete,
    /// A dry run: a registered project holds the resource, so a clean keeps it.
    SkippedHeld,
}

/// A single cleaned-up resource entry.
///
/// The `held_by` field lists the absolute paths of every registered project's
/// `ocx.lock` that pins this package. Non-empty only for `object` kind entries
/// in dry-run mode when the package would have been collected without the
/// project registry. Empty in non-dry-run output (held entries are never
/// collected) and always empty for `temp` and `consent` entries.
// Column layout and JSON shape: adr_clean_project_backlinks.md § `ocx clean` UX.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CleanEntry {
    /// What kind of resource this is.
    pub kind: CleanKind,
    /// Whether the resource was removed, would be removed, or is held and kept.
    pub status: CleanStatus,
    /// Where the resource is, or was.
    pub path: PathBuf,
    /// Project `ocx.lock` paths holding this entry. Empty when the entry is not
    /// protected by any registered project, or when `--force` was specified.
    pub held_by: Vec<PathBuf>,
}

/// Objects, temp directories, consent stamps and launcher directories a clean removed, or would remove in a dry run.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Clean {
    /// One entry per resource: objects, then temp directories, then consent stamps, then launcher directories.
    pub items: Vec<CleanEntry>,
}

impl Clean {
    /// Builds the report from every [`CleanResult`](ocx_package_manager::CleanResult) field; a
    /// dropped `consent` list would make the stamp sweep silent, which its contract forbids.
    pub fn new(
        objects: Vec<CleanedObject>,
        temp: Vec<PathBuf>,
        consent: Vec<PathBuf>,
        launchers: Vec<PathBuf>,
        dry_run: bool,
    ) -> Self {
        let status = if dry_run {
            CleanStatus::WouldDelete
        } else {
            CleanStatus::Deleted
        };
        let mut entries = Vec::with_capacity(objects.len() + temp.len() + consent.len() + launchers.len());
        for obj in objects {
            entries.push(CleanEntry {
                kind: CleanKind::Object,
                status: if !dry_run {
                    CleanStatus::Deleted
                } else if obj.held_by.is_empty() {
                    CleanStatus::WouldDelete
                } else {
                    CleanStatus::SkippedHeld
                },
                path: obj.path,
                held_by: obj.held_by,
            });
        }
        for path in temp {
            entries.push(CleanEntry {
                kind: CleanKind::Temp,
                status,
                path,
                held_by: Vec::new(),
            });
        }
        for path in consent {
            entries.push(CleanEntry {
                kind: CleanKind::Consent,
                status,
                path,
                held_by: Vec::new(),
            });
        }
        for path in launchers {
            entries.push(CleanEntry {
                kind: CleanKind::Launcher,
                status,
                path,
                held_by: Vec::new(),
            });
        }
        Self { items: entries }
    }
}

impl Printable for Clean {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Clean";

    /// `Type | Held By | Path` when any entry carries `held_by`, else `Type | Path`
    /// (`adr_clean_project_backlinks.md` "Dry-run preview shape (plain)").
    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let has_attribution = self.items.iter().any(|e| !e.held_by.is_empty());

        if has_attribution {
            let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
            for entry in &self.items {
                rows[0].push(entry.kind.to_string());
                rows[1].push(
                    entry
                        .held_by
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                rows[2].push(entry.path.display().to_string());
            }
            printer.print_table(
                &["Type".into(), "Held By".into(), "Path".into()],
                &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
        } else {
            let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
            for entry in &self.items {
                rows[0].push(entry.kind.to_string());
                rows[1].push(entry.path.display().to_string());
            }
            printer.print_table(
                &["Type".into(), "Path".into()],
                &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_kind_launchers_displays_and_serializes_as_launchers() {
        assert_eq!(CleanKind::Launcher.to_string(), "launcher");
        assert_eq!(serde_json::to_string(&CleanKind::Launcher).unwrap(), "\"launcher\"");
    }

    fn status_of(clean: &Clean) -> Vec<serde_json::Value> {
        clean
            .items
            .iter()
            .map(|e| {
                let v = serde_json::to_value(e).unwrap();
                assert!(v.get("dry_run").is_none(), "dry_run key must be gone: {v}");
                v["status"].clone()
            })
            .collect()
    }

    #[test]
    fn a_dry_run_entry_reports_would_delete_and_no_dry_run_key() {
        let dry = Clean::new(vec![], vec![PathBuf::from("/t")], vec![], vec![], true);
        assert_eq!(status_of(&dry), ["would_delete"]);
        let live = Clean::new(vec![], vec![PathBuf::from("/t")], vec![], vec![], false);
        assert_eq!(status_of(&live), ["deleted"]);
    }

    #[test]
    fn a_held_entry_on_a_dry_run_reports_skipped_held_and_keeps_held_by() {
        let held = CleanedObject {
            path: PathBuf::from("/o"),
            held_by: vec![PathBuf::from("/p/ocx.lock")],
        };
        let clean = Clean::new(vec![held], vec![], vec![], vec![], true);
        assert_eq!(status_of(&clean), ["skipped_held"]);
        assert_eq!(clean.items[0].held_by, [PathBuf::from("/p/ocx.lock")]);
    }

    #[test]
    fn new_emits_a_launchers_entry_after_the_consent_entries() {
        let clean = Clean::new(
            Vec::new(),
            Vec::new(),
            vec![PathBuf::from("/state/a")],
            vec![PathBuf::from("/l/b")],
            false,
        );
        let kinds: Vec<_> = clean.items.iter().map(|e| e.kind.to_string()).collect();
        assert_eq!(kinds, ["consent", "launcher"]);
        assert_eq!(clean.items[1].path, PathBuf::from("/l/b"));
    }
}
