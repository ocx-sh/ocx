// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Applying resolved [`Entry`] vectors to a process [`Env`].

use std::collections::HashMap;
use std::ffi::OsStr;

use super::entry::Entry;
use super::list;
use super::modifier::ModifierKind;
use ocx_config::env::{Env, EnvKey};
use ocx_config::exec_state::{ComposedValue, ValueKind};
use ocx_launch::{KeyFold, settle_defaults};

/// Folding resolved [`Entry`] vectors onto an [`Env`].
pub trait EnvEntriesExt {
    /// Applies resolved environment entries to this environment.
    fn apply_entries(&mut self, entries: &[Entry]);
}

impl EnvEntriesExt for Env {
    /// Applies resolved environment entries, noting each composed `PATH`
    /// directory via [`Env::note_package_path`].
    ///
    /// `default` rows are settled against this env first, so a key it already holds is left alone.
    ///
    /// Reserved `OCX_*` keys are filtered upstream at `resolve_env*`, not here,
    /// because `emit_lines` feeds an eval'd shell stream from the same vector.
    fn apply_entries(&mut self, entries: &[Entry]) {
        if entries.iter().any(|entry| entry.kind == ModifierKind::Default) {
            let settled = settle_entries(entries.to_vec(), |key| self.get(key).is_some());
            fold_entries(self, &settled);
        } else {
            fold_entries(self, entries);
        }
    }
}

fn fold_entries(env: &mut Env, entries: &[Entry]) {
    let path_key = EnvKey::new("PATH");
    for entry in entries {
        match entry.kind {
            ModifierKind::Path => {
                // Before the note, which derives from the value already on `PATH`.
                env.add_path(&entry.key, &entry.value);
                if EnvKey::new(entry.key.as_str()) == path_key {
                    env.note_package_path(OsStr::new(entry.value.as_str()));
                }
            }
            ModifierKind::Constant | ModifierKind::Default => env.set(&entry.key, &entry.value),
            ModifierKind::List => {
                let separator = entry.separator.as_deref().unwrap_or(list::DEFAULT_SEPARATOR);
                env.add_list(&entry.key, &entry.value, separator);
            }
        }
    }
}

/// A `list` key's separator agreement could not be settled.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, ocx_exit::Classify)]
#[non_exhaustive]
#[exit(
    DataError,
    slug = "list_separator_invalid",
    summary = "A list-valued environment entry conflicts with or edges on its separator"
)]
pub enum ListSeparatorError {
    /// Two entries for one key declare different separators.
    #[error(
        "env var '{key}' is contributed as a list with conflicting separators {first:?} and {second:?}; every contributor to one key must agree"
    )]
    Conflict {
        key: String,
        /// The separator established first, in composition order.
        first: String,
        second: String,
    },

    /// A value is edged by the separator settled on it.
    #[error("env var '{key}' has a list value starting or ending with its separator {separator:?}: {value:?}")]
    EdgedValue {
        key: String,
        separator: String,
        value: String,
    },
}

/// Settles the separator each `list` key folds with: the first explicit one is
/// inherited by later `None` entries, and a key nobody set keeps `None` (the default).
///
/// Call once, after the last contributor.
///
/// # Errors
///
/// [`ListSeparatorError::Conflict`] when one key has two explicit separators;
/// [`ListSeparatorError::EdgedValue`] when the settled separator edges a value.
pub fn reconcile_list_separators<'a>(
    entries: impl IntoIterator<Item = &'a mut Entry>,
) -> Result<(), ListSeparatorError> {
    let mut entries: Vec<&mut Entry> = entries.into_iter().collect();

    let mut established: HashMap<EnvKey, String> = HashMap::new();
    for entry in entries.iter() {
        if entry.kind != ModifierKind::List {
            continue;
        }
        let Some(separator) = entry.separator.as_deref() else {
            continue;
        };
        match established.get(&EnvKey::new(entry.key.as_str())) {
            Some(first) if first != separator => {
                return Err(ListSeparatorError::Conflict {
                    key: entry.key.clone(),
                    first: first.clone(),
                    second: separator.to_string(),
                });
            }
            Some(_) => {}
            None => {
                established.insert(EnvKey::new(entry.key.as_str()), separator.to_string());
            }
        }
    }

    for entry in entries.iter_mut() {
        if entry.kind != ModifierKind::List || entry.separator.is_some() {
            continue;
        }
        if let Some(separator) = established.get(&EnvKey::new(entry.key.as_str())) {
            entry.separator = Some(separator.clone());
        }
    }

    // Edge-checked here: an inherited or defaulted separator first exists at this point.
    for entry in entries.iter() {
        if entry.kind != ModifierKind::List {
            continue;
        }
        let separator = entry.separator.as_deref().unwrap_or(list::DEFAULT_SEPARATOR);
        if list::is_separator_edged(&entry.value, separator) {
            return Err(ListSeparatorError::EdgedValue {
                key: entry.key.clone(),
                separator: separator.to_string(),
                value: entry.value.clone(),
            });
        }
    }

    Ok(())
}

/// Settles the `default` rows of a composed entry list: a default the caller already sets, or a `constant`
/// overrides, is dropped; the last survivor per key becomes a `constant`. Each dropped row is logged at
/// `debug` with its key and declaring package. The result holds no `default` entry.
#[must_use]
pub fn settle_entries(entries: Vec<Entry>, caller_has: impl Fn(&str) -> bool) -> Vec<Entry> {
    let tagged = entries.into_iter().map(|entry| (entry, ())).collect();
    settle_tagged(tagged, caller_has)
        .into_iter()
        .map(|(entry, ())| entry)
        .collect()
}

/// [`settle_entries`] over rows that carry a tag, which travels with its row when settling drops or moves rows.
#[must_use]
pub fn settle_tagged<T>(rows: Vec<(Entry, T)>, caller_has: impl Fn(&str) -> bool) -> Vec<(Entry, T)> {
    let fold = if cfg!(windows) {
        KeyFold::AsciiCaseInsensitive
    } else {
        KeyFold::Exact
    };
    let settled = settle_defaults(rows.into_iter().map(TaggedEntry).collect(), fold, caller_has);
    for TaggedEntry((entry, _)) in &settled.blocked {
        match &entry.package {
            Some(package) => log::debug!(
                "default for '{}' from {package} not applied: the variable is already set",
                entry.key
            ),
            None => log::debug!("default for '{}' not applied: the variable is already set", entry.key),
        }
    }
    settled.rows.into_iter().map(|TaggedEntry(row)| row).collect()
}

/// A tuple cannot implement the foreign [`ocx_launch::EnvRow`].
struct TaggedEntry<T>((Entry, T));

impl<T> ocx_launch::EnvRow for TaggedEntry<T> {
    fn key(&self) -> &str {
        &self.0.0.key
    }

    fn kind(&self) -> ModifierKind {
        self.0.0.kind
    }

    fn set_kind(&mut self, kind: ModifierKind) {
        self.0.0.kind = kind;
    }
}

/// The execution-state kind of a modifier kind; a free function because both types are foreign to this crate.
#[must_use]
pub fn value_kind(kind: ModifierKind) -> ValueKind {
    match kind {
        ModifierKind::Path => ValueKind::Path,
        ModifierKind::List => ValueKind::List,
        ModifierKind::Constant | ModifierKind::Default => ValueKind::Constant,
    }
}

impl From<&Entry> for ComposedValue {
    fn from(entry: &Entry) -> Self {
        Self {
            key: entry.key.clone(),
            value: entry.value.clone(),
            kind: value_kind(entry.kind),
            separator: entry.separator.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    // Both are reached only from `#[cfg(unix)]` helpers and tests; the one
    // `#[cfg(windows)]` test below uses neither.
    #[cfg(unix)]
    use std::path::PathBuf;

    use super::*;
    #[cfg(unix)]
    use ocx_config::env::CommandResolutionError;

    /// Writes `name` into `dir` with the given mode, returning its path.
    #[cfg(unix)]
    fn write_binary(dir: &std::path::Path, name: &str, mode: u32) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, b"#!/bin/sh\ntrue\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    /// An executable POSIX body carrying `TRAMPOLINE_MARKER` on its second
    /// line, exactly where C-028's generated trampoline puts it.
    #[cfg(unix)]
    fn write_trampoline(dir: &std::path::Path, name: &str) -> PathBuf {
        use ocx_config::env::TRAMPOLINE_MARKER;
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\n{TRAMPOLINE_MARKER}\nunset OCX_GLOBAL OCX_PROJECT\n\
                 __ocx_binary='/home/ocx/bin/ocx'\n\
                 exec \"${{OCX_BINARY_PIN:-$__ocx_binary}}\" --project '/p' exec -- \"${{0##*/}}\" \"$@\"\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// macOS puts `TempDir` under the `/tmp` -> `/private/tmp` symlink, so a
    /// raw tempdir path never equals a resolved one. Compare canonical forms.
    ///
    /// Gated like every one of its callers: they are all `#[cfg(unix)]`, so on
    /// Windows this is uncallable and `dead_code` refuses the build.
    #[cfg(unix)]
    fn same_file(left: &std::path::Path, right: &std::path::Path) -> bool {
        match (dunce::canonicalize(left), dunce::canonicalize(right)) {
            (Ok(l), Ok(r)) => l == r,
            _ => left == right,
        }
    }

    /// A list entry carrying its separator.
    fn list_entry(key: &str, value: &str, separator: &str) -> crate::metadata::env::entry::Entry {
        crate::metadata::env::entry::Entry {
            key: key.to_string(),
            value: value.to_string(),
            kind: crate::metadata::env::modifier::ModifierKind::List,
            separator: Some(separator.to_string()),
            package: None,
        }
    }

    #[test]
    fn apply_entries_constant() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut env = Env::clean();
        let entries = vec![Entry {
            key: "JAVA_HOME".to_string(),
            value: "/opt/java".to_string(),
            kind: ModifierKind::Constant,
            separator: None,
            package: None,
        }];
        env.apply_entries(&entries);
        assert_eq!(env.get("JAVA_HOME").unwrap(), "/opt/java");
    }

    #[test]
    fn apply_entries_path_prepends() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut env = Env::clean();
        env.set("PATH", "/usr/bin");
        let entries = vec![Entry {
            key: "PATH".to_string(),
            value: "/opt/bin".to_string(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }];
        env.apply_entries(&entries);
        let path = env.get("PATH").unwrap().to_str().unwrap();
        assert!(path.starts_with("/opt/bin"));
        assert!(path.ends_with("/usr/bin"));
    }

    #[test]
    fn apply_entries_mixed() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut env = Env::clean();
        let entries = vec![
            Entry {
                key: "HOME".to_string(),
                value: "/home/user".to_string(),
                kind: ModifierKind::Constant,
                separator: None,
                package: None,
            },
            Entry {
                key: "PATH".to_string(),
                value: "/opt/bin".to_string(),
                kind: ModifierKind::Path,
                separator: None,
                package: None,
            },
        ];
        env.apply_entries(&entries);
        assert_eq!(env.get("HOME").unwrap(), "/home/user");
        assert_eq!(env.get("PATH").unwrap(), "/opt/bin");
    }

    // ── W-3: `apply_entries` on list entries ──────────────────────────────

    #[test]
    fn apply_entries_list_folds_with_the_entry_separator() {
        let mut env = Env::clean();
        env.set("GODEBUG", "madvdontneed=1");
        env.apply_entries(&[list_entry("GODEBUG", "gctrace=1", ",")]);
        assert_eq!(env.get("GODEBUG").unwrap(), "madvdontneed=1,gctrace=1");
    }

    /// A separator that survived reconciliation as `None` means nobody
    /// established one, which reads as the human-surface default.
    #[test]
    fn apply_entries_list_without_a_separator_folds_with_a_space() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut env = Env::clean();
        env.set("JDK_JAVA_OPTIONS", "-Xmx2g");
        env.apply_entries(&[Entry {
            key: "JDK_JAVA_OPTIONS".to_string(),
            value: "-ea".to_string(),
            kind: ModifierKind::List,
            separator: None,
            package: None,
        }]);
        assert_eq!(env.get("JDK_JAVA_OPTIONS").unwrap(), "-Xmx2g -ea");
    }

    /// Mixed kinds on one key resolve in vector order, which is composition
    /// order: a constant lands, then a later list appends to what it set. The
    /// rendered value is the sandwich, not a merge.
    #[test]
    fn apply_entries_mixed_kinds_on_one_key_follow_vector_order() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut env = Env::clean();
        env.apply_entries(&[
            list_entry("OPTS", "-first", " "),
            Entry {
                key: "OPTS".to_string(),
                value: "-replaced".to_string(),
                kind: ModifierKind::Constant,
                separator: None,
                package: None,
            },
            list_entry("OPTS", "-last", " "),
        ]);
        assert_eq!(
            env.get("OPTS").unwrap(),
            "-replaced -last",
            "the constant clears what came before it; the later list appends to it"
        );
    }

    // ── W-11: per-key separator agreement ─────────────────────────────────

    /// The first explicit separator establishes the key's; a later entry that
    /// omits one inherits it. Without this a package's comma list plus a
    /// project entry with no separator would render space-joined and the
    /// consumer would silently ignore the contribution.
    #[test]
    fn reconcile_lets_a_later_entry_inherit_the_established_separator() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1", ","),
            Entry {
                key: "GODEBUG".to_string(),
                value: "madvdontneed=1".to_string(),
                kind: ModifierKind::List,
                separator: None,
                package: None,
            },
        ];
        reconcile_list_separators(&mut entries).expect("one explicit separator is agreement");
        assert_eq!(entries[1].separator.as_deref(), Some(","));

        let mut env = Env::clean();
        env.apply_entries(&entries);
        assert_eq!(env.get("GODEBUG").unwrap(), "gctrace=1,madvdontneed=1");
    }

    /// An entry that omits the separator can also come *first*: the explicit
    /// one still establishes the key, wherever it sits.
    #[test]
    fn reconcile_establishes_from_a_later_explicit_separator() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![
            Entry {
                key: "GODEBUG".to_string(),
                value: "madvdontneed=1".to_string(),
                kind: ModifierKind::List,
                separator: None,
                package: None,
            },
            list_entry("GODEBUG", "gctrace=1", ","),
        ];
        reconcile_list_separators(&mut entries).expect("one explicit separator is agreement");
        assert_eq!(entries[0].separator.as_deref(), Some(","));
    }

    /// Nobody established one → the entries keep `None`, and the fold applies
    /// the default. Filling in a space here would erase that distinction from
    /// everything downstream, including the forwarding envelope.
    #[test]
    fn reconcile_leaves_none_when_no_contributor_declared_one() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![Entry {
            key: "JDK_JAVA_OPTIONS".to_string(),
            value: "-ea".to_string(),
            kind: ModifierKind::List,
            separator: None,
            package: None,
        }];
        reconcile_list_separators(&mut entries).expect("no declaration is not a conflict");
        assert_eq!(entries[0].separator, None);
    }

    /// Two explicit separators that disagree fail closed, naming the key and
    /// both spellings. First-wins would silently corrupt the loser's
    /// contribution for the consuming tool.
    #[test]
    fn reconcile_rejects_conflicting_explicit_separators() {
        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1", ","),
            list_entry("GODEBUG", "madvdontneed=1", ";"),
        ];
        let error = reconcile_list_separators(&mut entries).expect_err("two separators cannot both apply");
        let ListSeparatorError::Conflict { key, first, second } = &error else {
            panic!("expected a conflict; got {error:?}");
        };
        assert_eq!(key, "GODEBUG");
        assert_eq!(first, ",");
        assert_eq!(second, ";");
        let message = error.to_string();
        assert!(message.contains("GODEBUG") && message.contains(',') && message.contains(';'));
    }

    /// Agreement is per key: two keys with different separators is the normal
    /// case, not a conflict. A `Path` entry sharing a key with a list is
    /// likewise none of this function's business.
    #[test]
    fn reconcile_is_scoped_to_one_key() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1", ","),
            list_entry("JDK_JAVA_OPTIONS", "-ea", " "),
            Entry {
                key: "GODEBUG".to_string(),
                value: "/opt/bin".to_string(),
                kind: ModifierKind::Path,
                separator: None,
                package: None,
            },
        ];
        reconcile_list_separators(&mut entries).expect("different keys never conflict");
        assert_eq!(entries[0].separator.as_deref(), Some(","));
        assert_eq!(entries[1].separator.as_deref(), Some(" "));
        assert_eq!(entries[2].separator, None, "a non-list entry inherits nothing");
    }

    /// Agreement has to span the caller's *whole* composition, which is not
    /// one vector: `ocx exec` composes the package entries and keeps the
    /// project entries separate so it can forward only the latter. Chaining
    /// two `iter_mut()`s is the shape that has to work.
    #[test]
    fn reconcile_spans_two_disjoint_vectors() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut composed = [list_entry("GODEBUG", "gctrace=1", ",")];
        let mut project = [Entry {
            key: "GODEBUG".to_string(),
            value: "madvdontneed=1".to_string(),
            kind: ModifierKind::List,
            separator: None,
            package: None,
        }];

        reconcile_list_separators(composed.iter_mut().chain(project.iter_mut()))
            .expect("one explicit separator across both vectors is agreement");
        assert_eq!(project[0].separator.as_deref(), Some(","));

        let mut conflicting = [list_entry("GODEBUG", "asyncpreemptoff=1", ";")];
        let error = reconcile_list_separators(composed.iter_mut().chain(conflicting.iter_mut()))
            .expect_err("a conflict across two vectors is still a conflict");
        assert!(matches!(&error, ListSeparatorError::Conflict { key, .. } if key == "GODEBUG"));
    }

    /// A value the author never edged becomes edged once it inherits a
    /// separator. `--env "GODEBUG:list=,a"` is legal at parse — the effective
    /// separator is not known there — so this is the only place it can be
    /// caught, and an edged value fuses with the fold's wrapper.
    #[test]
    fn reconcile_rejects_a_value_edged_by_its_inherited_separator() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1", ","),
            Entry {
                key: "GODEBUG".to_string(),
                value: ",madvdontneed=1".to_string(),
                kind: ModifierKind::List,
                separator: None,
                package: None,
            },
        ];
        let error = reconcile_list_separators(&mut entries).expect_err("an inherited separator must still be checked");
        assert!(
            matches!(&error, ListSeparatorError::EdgedValue { key, separator, value }
                if key == "GODEBUG" && separator == "," && value == ",madvdontneed=1"),
            "expected EdgedValue naming key, separator and value; got: {error}"
        );
    }

    /// Nobody declared a separator, so the key folds with the default — and a
    /// value edged by *that* is just as ambiguous.
    #[test]
    fn reconcile_rejects_a_value_edged_by_the_default_separator() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        for value in [" -ea", "-ea "] {
            let mut entries = vec![Entry {
                key: "JDK_JAVA_OPTIONS".to_string(),
                value: value.to_string(),
                kind: ModifierKind::List,
                separator: None,
                package: None,
            }];
            let error =
                reconcile_list_separators(&mut entries).expect_err("the default separator is an effective separator");
            assert!(
                matches!(&error, ListSeparatorError::EdgedValue { separator, .. } if separator == " "),
                "expected EdgedValue naming the default separator; got: {error}"
            );
        }
    }

    /// A value carrying the separator in its interior is one opaque
    /// contribution, not an edged one — the check must not reject it.
    #[test]
    fn reconcile_accepts_values_that_merely_contain_their_separator() {
        use crate::metadata::env::{entry::Entry, modifier::ModifierKind};

        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1,madvdontneed=1", ","),
            Entry {
                key: "GODEBUG".to_string(),
                value: "asyncpreemptoff=1".to_string(),
                kind: ModifierKind::List,
                separator: None,
                package: None,
            },
        ];
        reconcile_list_separators(&mut entries).expect("an interior separator is not an edge");
        assert_eq!(entries[1].separator.as_deref(), Some(","));
    }

    /// Repeating the same separator is agreement, not a conflict.
    #[test]
    fn reconcile_accepts_repeated_agreement() {
        let mut entries = vec![
            list_entry("GODEBUG", "gctrace=1", ","),
            list_entry("GODEBUG", "madvdontneed=1", ","),
        ];
        reconcile_list_separators(&mut entries).expect("agreeing entries are not a conflict");
    }

    // ── `resolve_test_command` — the #268 shadow rule ──────────────────────

    /// Builds a `PATH`-kind entry for `dir`, as the composer would.
    fn path_entry(key: &str, dir: &std::path::Path) -> crate::metadata::env::entry::Entry {
        crate::metadata::env::entry::Entry {
            separator: None,
            key: key.to_string(),
            value: dir.to_str().unwrap().to_string(),
            kind: crate::metadata::env::modifier::ModifierKind::Path,
            package: None,
        }
    }

    /// The #268 regression: a package that ships `tool` without the executable
    /// bit must fail loudly, never fall through to the host's copy.
    ///
    /// The composition mirrors the real one — the package entry prepends onto
    /// an inherited PATH — so `resolve_command`'s answer here is exactly what
    /// `ocx package test` used to execute.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_errors_when_package_copy_not_executable() {
        let package_dir = tempfile::tempdir().unwrap();
        let ambient_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(package_dir.path(), "tool", 0o644);
        let decoy = write_binary(ambient_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", ambient_dir.path());
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        // Anchor: the old resolver silently picked the host copy. If this ever
        // stops holding, the test below no longer discriminates.
        assert!(
            same_file(&env.resolve_command("tool").unwrap(), &decoy),
            "precondition: resolve_command must still return the host decoy"
        );

        let error = env
            .resolve_test_command("tool")
            .expect_err("a non-executable package copy must not fall through to the host");
        let message = error.to_string();
        assert!(
            message.contains(shipped.to_str().unwrap()),
            "error must name the package path, got: {message}"
        );
        assert!(message.contains("0644"), "error must name the mode, got: {message}");
    }

    /// Happy path is unchanged: an executable the package ships wins, and the
    /// answer is the one `resolve_command` already gave.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_prefers_package_dir_over_ambient() {
        let package_dir = tempfile::tempdir().unwrap();
        let ambient_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(package_dir.path(), "tool", 0o755);
        write_binary(ambient_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", ambient_dir.path());
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let resolved = env.resolve_test_command("tool").unwrap();
        assert!(
            same_file(&resolved, &shipped),
            "package copy must win; got {}",
            resolved.display()
        );
        assert!(same_file(&resolved, &env.resolve_command("tool").unwrap()));
    }

    /// A name the package does not ship still resolves on the host PATH — the
    /// `sh` / `grep` case every test script relies on.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_falls_back_when_package_ships_nothing() {
        let package_dir = tempfile::tempdir().unwrap();
        let ambient_dir = tempfile::tempdir().unwrap();
        write_binary(package_dir.path(), "other", 0o755);
        let host_tool = write_binary(ambient_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", ambient_dir.path());
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let resolved = env.resolve_test_command("tool").unwrap();
        assert!(
            same_file(&resolved, &host_tool),
            "an unshipped name must resolve on the host PATH; got {}",
            resolved.display()
        );
    }

    /// A dependency's `bin/` is a package directory too — the scan covers every
    /// composed PATH entry, not just the root package's.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_searches_dependency_dirs() {
        let root_dir = tempfile::tempdir().unwrap();
        let dependency_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(dependency_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.apply_entries(&[
            path_entry("PATH", dependency_dir.path()),
            path_entry("PATH", root_dir.path()),
        ]);

        let resolved = env.resolve_test_command("tool").unwrap();
        assert!(
            same_file(&resolved, &shipped),
            "a dependency's bin dir must be searched; got {}",
            resolved.display()
        );
    }

    /// A blocked hit does not veto an executable copy a *later* package
    /// directory ships. The scan remembers the block and keeps going; the
    /// error is only reported when the whole scan turned up nothing runnable.
    ///
    /// This is the case that makes `blocked` a remembered `Option` rather than
    /// an early return — a dependency shipping a stray 0644 `tool` must not
    /// fail a package that ships a working one.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_later_executable_beats_an_earlier_blocked_copy() {
        let first_dir = tempfile::tempdir().unwrap();
        let second_dir = tempfile::tempdir().unwrap();
        write_binary(first_dir.path(), "tool", 0o644);
        let executable = write_binary(second_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        // `apply_entries` prepends each PATH value, so applying second then
        // first leaves `first_dir` ahead of `second_dir` in the scan order.
        env.apply_entries(&[
            path_entry("PATH", second_dir.path()),
            path_entry("PATH", first_dir.path()),
        ]);

        let resolved = env
            .resolve_test_command("tool")
            .expect("an executable copy in a later dir must win over an earlier blocked one");
        assert!(
            same_file(&resolved, &executable),
            "expected the executable copy in the second dir; got {}",
            resolved.display()
        );
    }

    /// Two executable copies: scan order decides, and scan order is PATH
    /// order — the same answer `resolve_command` gives.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_first_executable_in_path_order_wins() {
        let first_dir = tempfile::tempdir().unwrap();
        let second_dir = tempfile::tempdir().unwrap();
        let first = write_binary(first_dir.path(), "tool", 0o755);
        write_binary(second_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.apply_entries(&[
            path_entry("PATH", second_dir.path()),
            path_entry("PATH", first_dir.path()),
        ]);

        let resolved = env.resolve_test_command("tool").unwrap();
        assert!(
            same_file(&resolved, &first),
            "the first package dir in PATH order must win; got {}",
            resolved.display()
        );
        assert!(
            same_file(&resolved, &env.resolve_command("tool").unwrap()),
            "package-scan order must agree with what the OS would run"
        );
    }

    /// Only `PATH` contributes executables. A `LD_LIBRARY_PATH` entry pointing
    /// at a directory that happens to hold a same-named non-executable file
    /// must not turn a legitimate host lookup into an error.
    #[cfg(unix)]
    #[test]
    fn apply_entries_records_only_path_dirs() {
        let library_dir = tempfile::tempdir().unwrap();
        let ambient_dir = tempfile::tempdir().unwrap();
        write_binary(library_dir.path(), "tool", 0o644);
        let host_tool = write_binary(ambient_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", ambient_dir.path());
        env.apply_entries(&[path_entry("LD_LIBRARY_PATH", library_dir.path())]);

        let resolved = env
            .resolve_test_command("tool")
            .expect("a LD_LIBRARY_PATH dir contributes no executables");
        assert!(same_file(&resolved, &host_tool));
    }

    /// A path-bearing name addresses a file directly — no package-versus-host
    /// question — so it must behave exactly as `resolve_command` does.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_delegates_path_bearing_names() {
        let package_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(package_dir.path(), "tool", 0o644);

        let mut env = Env::clean();
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        for name in [shipped.to_str().unwrap(), "./tool", "..", "a/b"] {
            // A path naming no file is a `resolve_command` miss; the test fall-through hands it back as given.
            let expected = env.resolve_command(name).unwrap_or_else(|_| PathBuf::from(name));
            assert_eq!(
                env.resolve_test_command(name).unwrap(),
                expected,
                "path-bearing '{name}' must delegate unchanged"
            );
        }
    }

    /// On Windows a package-shipped `<name>.exe` is found through the child
    /// env's PATHEXT, and a name that already carries the extension resolves
    /// through the bare-name candidate appended after them.
    #[cfg(windows)]
    #[test]
    fn resolve_test_command_finds_package_exe_via_pathext() {
        let package_dir = tempfile::tempdir().unwrap();
        let shipped = package_dir.path().join("tool.exe");
        std::fs::write(&shipped, b"MZ").unwrap();

        let mut env = Env::clean();
        env.set("PATHEXT", ".EXE;.CMD");
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        // `tool` matches via the `.EXE` candidate; `tool.exe` only matches
        // because the bare name is probed too — without it a `-- tool.exe`
        // invocation would miss the package scan entirely and fall to the host.
        for invoked in ["tool", "tool.exe"] {
            let resolved = env
                .resolve_test_command(invoked)
                .unwrap_or_else(|e| panic!("'{invoked}' must resolve inside the package: {e}"));
            assert_eq!(
                resolved.file_name().unwrap().to_str().unwrap().to_ascii_lowercase(),
                "tool.exe",
                "'{invoked}' must resolve to the package's tool.exe"
            );
        }
    }

    // ── C-011: `resolve_test_command`, one case per named caller ───────────
    //
    // Four production callers depend on this method's error semantics, and
    // C-009 must not change any of them. Each test below is named for the
    // caller whose dependency it pins.

    /// C-011, `crates/ocx_cli/src/command/launcher/exec.rs` — every installed
    /// launcher's re-entry. The package's own executable copy wins, and the
    /// signature still returns that path.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_answers_the_launcher_re_entry_with_the_package_copy() {
        let package_dir = tempfile::tempdir().unwrap();
        let ambient_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(package_dir.path(), "tool", 0o755);
        write_binary(ambient_dir.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", ambient_dir.path());
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let resolved = env.resolve_test_command("tool").expect("the package ships the name");
        assert!(same_file(&resolved, &shipped), "got {}", resolved.display());
    }

    /// C-011, `crates/ocx_cli/src/command/package_test.rs` — a package that
    /// ships the name without the executable bit is still a hard
    /// `NotExecutable`, never a silent fall-through to a host copy.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_keeps_not_executable_terminal_for_package_test() {
        let package_dir = tempfile::tempdir().unwrap();
        let shipped = write_binary(package_dir.path(), "tool", 0o600);

        let mut env = Env::clean();
        env.set("PATH", "");
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let error = env
            .resolve_test_command("tool")
            .expect_err("a non-executable package copy is terminal");
        let CommandResolutionError::NotExecutable { path, mode, .. } = &error else {
            panic!("expected NotExecutable, got {error:?}");
        };
        assert_eq!(path, &shipped);
        assert_eq!(*mode, 0o600, "the error names the permission bits it found");
    }

    /// C-011, `crates/ocx_cli/src/command/patch_test.rs` — a path-bearing
    /// command still delegates to [`Env::resolve_command`] unchanged, so the
    /// package-versus-host question is never asked of a value that names a file.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_delegates_a_path_bearing_name_for_patch_test() {
        let package_dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        write_binary(package_dir.path(), "tool", 0o755);
        let direct = write_binary(elsewhere.path(), "tool", 0o755);

        let mut env = Env::clean();
        env.set("PATH", "");
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let resolved = env
            .resolve_test_command(direct.as_os_str())
            .expect("an absolute path names a file directly");
        assert!(
            same_file(&resolved, &direct),
            "a path-bearing value must not be redirected to the package copy; got {}",
            resolved.display()
        );
    }

    /// C-011, `crates/ocx_script/src/ocx_module.rs` — the Starlark host
    /// behind `ocx package test --script`, and the canary for this contract.
    ///
    /// A **total miss** — the package ships nothing and the host provides
    /// nothing — falls through to the bare name, never an `Err`. That
    /// fall-through is deliberately retained across C-009, and
    /// `ocx_module.rs`'s shipped `bare_name_does_not_anchor_on_cwd` panics the
    /// moment it becomes an error.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_falls_through_to_the_bare_name_for_the_starlark_host() {
        let package_dir = tempfile::tempdir().unwrap();
        write_binary(package_dir.path(), "other", 0o755);

        let mut env = Env::clean();
        env.set("PATH", "");
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let resolved = env
            .resolve_test_command("__ocx_wp2_absent_tool__")
            .expect("a total miss falls through to the bare name, never an error");
        assert_eq!(
            resolved,
            PathBuf::from("__ocx_wp2_absent_tool__"),
            "the bare name is handed back for the OS to answer"
        );
    }

    /// A launcher re-entry never falls back to the operating-system lookup: a bare name no directory provides is
    /// `NotFound` (exit 65), as the vendored launcher answers it.
    #[cfg(unix)]
    #[test]
    fn resolve_launcher_command_refuses_a_total_miss_instead_of_falling_back() {
        let package_dir = tempfile::tempdir().unwrap();
        write_binary(package_dir.path(), "other", 0o755);

        let mut env = Env::clean();
        env.set("PATH", "");
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let error = env
            .resolve_launcher_command("__ocx_absent_tool__")
            .expect_err("a total miss is an error, never the bare name");
        assert!(matches!(error, CommandResolutionError::NotFound { .. }), "{error:?}");
    }

    /// A path-bearing command naming no file is `NotFound` too (exit 65), while an existing file is returned as
    /// given so the start names an exec-bit failure.
    #[cfg(unix)]
    #[test]
    fn resolve_launcher_command_refuses_a_path_naming_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::clean();

        let missing = dir.path().join("no/such/cmd");
        let error = env
            .resolve_launcher_command(&missing)
            .expect_err("a missing path is an error, never the path back");
        assert!(matches!(error, CommandResolutionError::NotFound { .. }), "{error:?}");

        let plain = dir.path().join("plain");
        std::fs::write(&plain, "x").unwrap();
        assert_eq!(env.resolve_launcher_command(&plain).unwrap(), plain);
    }

    /// C-011 ∧ C-069, Block A: the fall-through is scoped to the **total
    /// miss**, so a trampoline refusal propagates as itself instead of becoming
    /// a bare name.
    ///
    /// The bare name is the whole defect: `execvp` performs its own lookup
    /// against the **ambient** `PATH` and finds the same trampoline, so the
    /// A → B → A re-entry C-069 exists to stop is restored one level up, with
    /// no error and no depth counter. Reachable from
    /// `crates/ocx_cli/src/command/launcher/exec.rs`'s `run_with_env`, which
    /// builds `Env::new()` — the ambient `PATH`, carrying a `bin`-mode
    /// toolchain's trampolines — prunes nothing, and calls this method for
    /// every installed launcher's re-entry.
    #[cfg(unix)]
    #[test]
    fn resolve_test_command_propagates_a_trampoline_refusal_instead_of_the_bare_name() {
        let package_dir = tempfile::tempdir().unwrap();
        let foreign_home = tempfile::tempdir().unwrap();
        // The package ships something, just not the name under test — so the
        // scan misses and the host lookup is reached.
        write_binary(package_dir.path(), "other", 0o755);
        let trampoline = write_trampoline(foreign_home.path(), "cmake");

        let mut env = Env::clean();
        env.set("PATH", foreign_home.path());
        env.apply_entries(&[path_entry("PATH", package_dir.path())]);

        let error = env
            .resolve_test_command("cmake")
            .expect_err("a refused trampoline is not a total miss and must not fall through");
        let CommandResolutionError::TrampolineRefused { command, path } = &error else {
            panic!("expected TrampolineRefused — a bare name here re-arms the loop, got {error:?}");
        };
        assert_eq!(command, "cmake");
        assert!(
            same_file(path, &trampoline),
            "the refusal must name the trampoline it found; got {}",
            path.display()
        );
    }

    fn sample_entry(kind: ModifierKind, separator: Option<&str>) -> Entry {
        Entry {
            key: "KEY".to_owned(),
            value: "value".to_owned(),
            kind,
            separator: separator.map(str::to_owned),
            package: None,
        }
    }

    fn row(key: &str, value: &str, kind: ModifierKind) -> Entry {
        Entry {
            key: key.to_owned(),
            value: value.to_owned(),
            kind,
            separator: None,
            package: None,
        }
    }

    #[test]
    fn apply_entries_settles_defaults() {
        let mut env = Env::clean();
        env.set("K", "caller");
        env.apply_entries(&[
            row("K", "default", ModifierKind::Default),
            row("FREE", "default", ModifierKind::Default),
        ]);
        assert_eq!(env.get("K").unwrap(), "caller");
        assert_eq!(env.get("FREE").unwrap(), "default");
    }

    #[test]
    fn apply_entries_default_with_empty_caller_value_is_blocked() {
        let mut env = Env::clean();
        env.set("K", "");
        env.apply_entries(&[row("K", "default", ModifierKind::Default)]);
        assert_eq!(env.get("K").unwrap(), "");
    }

    #[test]
    fn apply_entries_default_plus_path() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let entries = [
            row("P", "default", ModifierKind::Default),
            row("P", "pkg", ModifierKind::Path),
        ];
        let mut unset = Env::clean();
        unset.apply_entries(&entries);
        assert_eq!(unset.get("P").unwrap(), format!("pkg{sep}default").as_str());

        let mut set = Env::clean();
        set.set("P", "caller");
        set.apply_entries(&entries);
        assert_eq!(set.get("P").unwrap(), format!("pkg{sep}caller").as_str());
    }

    #[cfg(windows)]
    #[test]
    fn apply_entries_default_is_blocked_by_a_differently_cased_key_on_windows() {
        let mut env = Env::clean();
        env.set("KEY", "caller");
        env.apply_entries(&[row("Key", "default", ModifierKind::Default)]);
        assert_eq!(env.get("KEY").unwrap(), "caller");
    }

    #[test]
    fn apply_entries_constant_beats_default_in_either_order() {
        for entries in [
            [
                row("K", "default", ModifierKind::Default),
                row("K", "const", ModifierKind::Constant),
            ],
            [
                row("K", "const", ModifierKind::Constant),
                row("K", "default", ModifierKind::Default),
            ],
        ] {
            let mut env = Env::clean();
            env.apply_entries(&entries);
            assert_eq!(env.get("K").unwrap(), "const");
        }
    }

    #[test]
    fn settle_entries_drops_blocked_default_and_lowers_winner() {
        let entries = vec![
            row("BLOCKED", "d1", ModifierKind::Default),
            row("FREE", "d2", ModifierKind::Default),
        ];
        let settled = settle_entries(entries, |key| key == "BLOCKED");
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].key, "FREE");
        assert_eq!(settled[0].kind, ModifierKind::Constant);
    }

    #[test]
    fn settle_tagged_keeps_each_tag_on_its_row() {
        let rows = vec![
            (row("K", "d", ModifierKind::Default), "blocked"),
            (row("A", "a", ModifierKind::Constant), "base"),
            (row("W", "w", ModifierKind::Default), "winner"),
            (row("B", "b", ModifierKind::Path), "companion"),
        ];
        let settled = settle_tagged(rows, |key| key == "K");
        let pairs: Vec<_> = settled.iter().map(|(e, t)| (e.key.as_str(), *t)).collect();
        assert_eq!(pairs, [("A", "base"), ("W", "winner"), ("B", "companion")]);
        assert_eq!(settled[1].0.kind, ModifierKind::Constant);
    }

    #[test]
    fn modifier_kind_maps_to_value_kind() {
        assert_eq!(value_kind(ModifierKind::Path), ValueKind::Path);
        assert_eq!(value_kind(ModifierKind::List), ValueKind::List);
        assert_eq!(value_kind(ModifierKind::Constant), ValueKind::Constant);
    }

    #[test]
    fn entry_converts_to_composed_value_for_each_kind() {
        for (kind, separator, expected) in [
            (ModifierKind::Path, None, ValueKind::Path),
            (ModifierKind::List, Some(","), ValueKind::List),
            (ModifierKind::Constant, None, ValueKind::Constant),
        ] {
            let composed = ComposedValue::from(&sample_entry(kind, separator));
            assert_eq!(
                composed,
                ComposedValue {
                    key: "KEY".to_owned(),
                    value: "value".to_owned(),
                    kind: expected,
                    separator: separator.map(str::to_owned),
                }
            );
        }
    }
}
