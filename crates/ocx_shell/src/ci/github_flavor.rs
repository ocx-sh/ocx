// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use log::*;

use ocx_package::metadata::env::conflict::ConstantTracker;
use ocx_package::metadata::env::list::DEFAULT_SEPARATOR;
use ocx_package::metadata::env::modifier::ModifierKind;

use super::{error, flavor::Flavor};

/// GitHub Actions: `PATH` entries to `$GITHUB_PATH`, everything else to `$GITHUB_ENV`.
///
/// Buffered until [`flush`](Flavor::flush) so each key gets one line, or several contributors last-writer-win.
pub(super) struct GitHubFlavor {
    path_file: PathBuf,
    env_file: PathBuf,
    path_entries: Vec<String>,
    buffered_paths: IndexMap<String, Vec<String>>,
    /// Separator taken from the first entry; `reconcile_list_separators` already made all entries agree.
    buffered_lists: IndexMap<String, (String, Vec<String>)>,
    buffered_constants: IndexMap<String, String>,
    constants: ConstantTracker,
}

impl GitHubFlavor {
    /// Reads `$GITHUB_PATH` and `$GITHUB_ENV` from the environment.
    pub fn from_env() -> Result<Self, crate::ci::error::Error> {
        let path_file = required_env_path(&ocx_env::GITHUB_PATH)?;
        let env_file = required_env_path(&ocx_env::GITHUB_ENV)?;
        Ok(Self {
            path_file,
            env_file,
            path_entries: Vec::new(),
            buffered_paths: IndexMap::new(),
            buffered_lists: IndexMap::new(),
            buffered_constants: IndexMap::new(),
            constants: ConstantTracker::new(),
        })
    }

    fn has_buffered(&self) -> bool {
        !self.path_entries.is_empty()
            || !self.buffered_paths.is_empty()
            || !self.buffered_lists.is_empty()
            || !self.buffered_constants.is_empty()
    }

    fn flush_inner(&mut self) -> Result<(), crate::ci::error::Error> {
        // Keep the LAST duplicate: the runner prepends each line, so the last one wins, as move-to-front does.
        use ocx_util::vec_ext::VecExt;
        self.path_entries.unique_last();
        for entry in self.path_entries.drain(..) {
            append_line(&self.path_file, &entry)?;
        }
        for (key, values) in self.buffered_paths.drain(..) {
            let full = match self.buffered_constants.shift_remove(&key) {
                Some(seed) => super::prepend_onto(seed, &values),
                None => super::prepend_existing(&key, &values),
            };
            append_env_var(&self.env_file, &key, &full)?;
        }
        for (key, (separator, values)) in self.buffered_lists.drain(..) {
            let full = match self.buffered_constants.shift_remove(&key) {
                Some(seed) => super::append_onto(seed, &values, &separator),
                None => super::append_existing(&key, &values, &separator),
            };
            append_env_var(&self.env_file, &key, &full)?;
        }
        for (key, value) in self.buffered_constants.drain(..) {
            append_env_var(&self.env_file, &key, &value)?;
        }
        Ok(())
    }
}

impl Flavor for GitHubFlavor {
    fn write_entry(
        &mut self,
        key: &str,
        value: &str,
        kind: &ModifierKind,
        separator: Option<&str>,
    ) -> Result<(), crate::ci::error::Error> {
        // A key with a newline injects a second `KEY=value` line into `$GITHUB_ENV` (CWE-77).
        if !ocx_env::is_valid_env_key(key) {
            warn!("skipping invalid env-var key {key:?} for CI export");
            return Ok(());
        }
        match kind {
            ModifierKind::Path if key == "PATH" => {
                // `$GITHUB_PATH` is one raw value per line, so a newline injects extra PATH dirs (CWE-426/77).
                if value.contains('\n') || value.contains('\r') {
                    warn!("skipping PATH value with embedded newline for CI export: {value:?}");
                    return Ok(());
                }
                self.path_entries.push(value.to_string());
            }
            ModifierKind::Path => {
                self.buffered_paths
                    .entry(key.to_string())
                    .or_default()
                    .push(value.to_string());
            }
            ModifierKind::Constant | ModifierKind::Default => {
                if let Some(conflict) = self.constants.track("", key, value) {
                    warn!("{}", conflict);
                }
                // A constant replaces what came before for the key; later path/list rows fold onto it.
                self.buffered_paths.shift_remove(key);
                self.buffered_lists.shift_remove(key);
                self.buffered_constants.insert(key.to_string(), value.to_string());
            }
            ModifierKind::List => {
                let separator = separator.unwrap_or(DEFAULT_SEPARATOR);
                self.buffered_lists
                    .entry(key.to_string())
                    .or_insert_with(|| (separator.to_string(), Vec::new()))
                    .1
                    .push(value.to_string());
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), crate::ci::error::Error> {
        self.flush_inner()
    }
}

impl Drop for GitHubFlavor {
    fn drop(&mut self) {
        if self.has_buffered()
            && let Err(e) = self.flush_inner()
        {
            error!("failed to flush CI env vars on drop: {e}");
        }
    }
}

/// Whether this process runs inside GitHub Actions.
pub(super) fn detect() -> bool {
    ocx_env::GITHUB_ACTIONS.get().as_deref() == Some("true")
}

/// Appends `KEY=value`, heredoc-delimited when the value holds a line break or `"`.
///
/// A lone `\r` must count as a line break: the runner ends a record on it, so `KEY=a\rINJECTED=1`
/// sets two variables (CWE-93).
fn append_env_var(file: &Path, key: &str, value: &str) -> Result<(), error::Error> {
    let needs_delimiter = value.contains(['\n', '\r', '"']);
    if needs_delimiter {
        let delim = unique_delimiter(value);
        let content = format!("{key}<<{delim}\n{value}\n{delim}\n");
        append_line_raw(file, &content)
    } else {
        append_line(file, &format!("{key}={value}"))
    }
}

fn append_line(file: &Path, line: &str) -> Result<(), error::Error> {
    append_line_raw(file, &format!("{line}\n"))
}

fn append_line_raw(file: &Path, content: &str) -> Result<(), error::Error> {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .map_err(|e| error::Error::File {
            path: file.to_path_buf(),
            source: e,
        })?;
    f.write_all(content.as_bytes()).map_err(|e| error::Error::File {
        path: file.to_path_buf(),
        source: e,
    })
}

fn required_env_path(var: &'static ocx_env::EnvVar) -> Result<PathBuf, error::Error> {
    var.get_raw()
        .and_then(|value| value.into_string().ok())
        .map(PathBuf::from)
        .ok_or_else(|| error::Error::MissingEnv(var.name.to_string()))
}

fn unique_delimiter(value: &str) -> String {
    let base = "EOF";
    if !value.contains(base) {
        return base.to_string();
    }
    for i in 0u64.. {
        let candidate = format!("{base}_{i}");
        if !value.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::ci::CiFlavor;
    use crate::ci::flavor::Flavor;
    use ocx_package::metadata::env::modifier::ModifierKind;

    fn setup_github_env(env: &ocx_env::overrides::EnvLock, tmp: &tempfile::TempDir) -> super::GitHubFlavor {
        let path_file = tmp.path().join("github_path");
        let env_file = tmp.path().join("github_env");
        std::fs::write(&path_file, "").unwrap();
        std::fs::write(&env_file, "").unwrap();
        env.set(&ocx_env::GITHUB_ACTIONS, "true");
        env.set(&ocx_env::GITHUB_PATH, path_file.to_str().unwrap());
        env.set(&ocx_env::GITHUB_ENV, env_file.to_str().unwrap());
        super::GitHubFlavor::from_env().unwrap()
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn path_export() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("PATH", "/home/user/.ocx/objects/foo/bin", &ModifierKind::Path, None)
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.path_file), "/home/user/.ocx/objects/foo/bin\n");
    }

    #[test]
    fn non_path_prepend_empty() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("LD_LIBRARY_PATH");

        targets
            .write_entry(
                "LD_LIBRARY_PATH",
                "/home/user/.ocx/objects/foo/lib",
                &ModifierKind::Path,
                None,
            )
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(
            read(&targets.env_file),
            "LD_LIBRARY_PATH=/home/user/.ocx/objects/foo/lib\n"
        );
    }

    #[test]
    fn non_path_prepend_existing() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.set_raw("LD_LIBRARY_PATH", "/existing/lib");

        targets
            .write_entry(
                "LD_LIBRARY_PATH",
                "/home/user/.ocx/objects/foo/lib",
                &ModifierKind::Path,
                None,
            )
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(
            read(&targets.env_file),
            format!(
                "LD_LIBRARY_PATH=/home/user/.ocx/objects/foo/lib{0}/existing/lib\n",
                ocx_launch::PATH_SEPARATOR
            )
        );
    }

    #[test]
    fn constant_export() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry(
                "JAVA_HOME",
                "/home/user/.ocx/objects/foo",
                &ModifierKind::Constant,
                None,
            )
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "JAVA_HOME=/home/user/.ocx/objects/foo\n");
    }

    #[test]
    fn multiline_constant() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("MY_VAR", "line1\nline2", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "MY_VAR<<EOF\nline1\nline2\nEOF\n");
    }

    #[test]
    fn multiline_with_eof_in_value() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("MY_VAR", "contains\nEOF\ninside", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        let content = read(&targets.env_file);
        assert!(content.contains("EOF_0"));
        assert!(content.starts_with("MY_VAR<<EOF_0\n"));
    }

    #[test]
    fn detect_github_actions() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::GITHUB_ACTIONS, "true");
        assert_eq!(CiFlavor::detect(), Some(CiFlavor::GitHubActions));
    }

    #[test]
    fn detect_no_ci() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::GITHUB_ACTIONS);
        assert_eq!(CiFlavor::detect(), None);
    }

    #[test]
    fn missing_github_path_env_errors() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::GITHUB_ACTIONS, "true");
        env.remove(&ocx_env::GITHUB_PATH);
        env.set(&ocx_env::GITHUB_ENV, "/tmp/fake");

        let result = super::GitHubFlavor::from_env();
        assert!(result.is_err());
    }

    #[test]
    fn non_path_accumulates_across_entries() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("LD_LIBRARY_PATH");

        targets
            .write_entry("LD_LIBRARY_PATH", "/pkg1/lib", &ModifierKind::Path, None)
            .unwrap();
        targets
            .write_entry("LD_LIBRARY_PATH", "/pkg2/lib", &ModifierKind::Path, None)
            .unwrap();
        targets.flush().unwrap();

        // C1a: last applied wins and lands at the front, matching
        // `Env::add_path`'s in-process `ocx exec` semantics. `/pkg2/lib` was
        // written second, so it precedes `/pkg1/lib`.
        let content = read(&targets.env_file);
        assert_eq!(
            content,
            format!("LD_LIBRARY_PATH=/pkg2/lib{0}/pkg1/lib\n", ocx_launch::PATH_SEPARATOR)
        );
    }

    #[test]
    fn non_path_accumulates_with_existing_env() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.set_raw("LD_LIBRARY_PATH", "/existing/lib");

        targets
            .write_entry("LD_LIBRARY_PATH", "/pkg1/lib", &ModifierKind::Path, None)
            .unwrap();
        targets
            .write_entry("LD_LIBRARY_PATH", "/pkg2/lib", &ModifierKind::Path, None)
            .unwrap();
        targets.flush().unwrap();

        // C1a: last applied wins. Written order is pkg1 then pkg2, so the
        // resulting order is pkg2, pkg1, then whatever the process already
        // had — a later stage can now override an earlier one under `--ci`,
        // exactly as it can under `ocx exec`.
        let content = read(&targets.env_file);
        assert_eq!(
            content,
            format!(
                "LD_LIBRARY_PATH=/pkg2/lib{0}/pkg1/lib{0}/existing/lib\n",
                ocx_launch::PATH_SEPARATOR
            )
        );
    }

    #[test]
    fn key_with_newline_skipped() {
        // A constant key bearing a newline would inject a second `KEY=value`
        // line into `$GITHUB_ENV` (Finding 2, CWE-77). The entry is dropped,
        // so the env file stays empty — no injected second variable.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("FOO\nINJECTED=evil", "value", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        let content = read(&targets.env_file);
        assert_eq!(content, "", "invalid key must not write any line to $GITHUB_ENV");
        assert!(
            !content.contains("INJECTED"),
            "no injected second variable must appear: got {content:?}"
        );
    }

    #[test]
    fn path_value_with_newline_rejected() {
        // A `$GITHUB_PATH` value with an embedded newline would inject extra
        // PATH directories (Finding 1, CWE-426/77). The value is rejected, so
        // the path file does not contain the injected dir.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("PATH", "/pkg/bin\n/injected/evil", &ModifierKind::Path, None)
            .unwrap();
        targets.flush().unwrap();

        let content = read(&targets.path_file);
        assert_eq!(content, "", "newline-bearing PATH value must not be written");
        assert!(
            !content.contains("/injected/evil"),
            "injected PATH dir must not appear: got {content:?}"
        );
    }

    /// A lone `\r` ends a record for the runner's `$GITHUB_ENV` parser exactly
    /// as `\n` does, so a value carrying one must go out heredoc-framed. Written
    /// as a bare `KEY=value` line it would define a second variable — the same
    /// injection the `$GITHUB_PATH` guard above already refuses.
    #[test]
    fn env_value_with_carriage_return_uses_heredoc() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("OPTS", "-ea\rINJECTED=1", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        let content = read(&targets.env_file);
        assert_eq!(
            content, "OPTS<<EOF\n-ea\rINJECTED=1\nEOF\n",
            "a carriage return must force the heredoc form"
        );
        assert!(
            !content.starts_with("OPTS=-ea"),
            "the bare KEY=value form would let the runner read a second variable: {content:?}"
        );
    }

    #[test]
    fn key_with_invalid_charset_skipped() {
        // Keys containing `=` or spaces are not valid env-var identifiers.
        // They must be rejected before reaching `$GITHUB_ENV` to prevent
        // corrupting the KEY=value line format (parity with GitLab charset test).
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("FOO=BAR", "value", &ModifierKind::Constant, None)
            .unwrap();
        targets
            .write_entry("FOO BAR", "value", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        let content = read(&targets.env_file);
        assert_eq!(
            content, "",
            "invalid-charset keys must not write any line to $GITHUB_ENV"
        );
    }

    #[test]
    fn drop_flushes_buffered_entries() {
        // The Drop impl flushes any buffered entries that were never explicitly
        // flushed. GitHubFlavor writes to files, so we observe the output by
        // reading the env file after the flavor is dropped.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let env_file = tmp.path().join("github_env");
        let path_file = tmp.path().join("github_path");
        std::fs::write(&path_file, "").unwrap();
        std::fs::write(&env_file, "").unwrap();
        env.set(&ocx_env::GITHUB_ACTIONS, "true");
        env.set(&ocx_env::GITHUB_PATH, path_file.to_str().unwrap());
        env.set(&ocx_env::GITHUB_ENV, env_file.to_str().unwrap());

        {
            let mut targets = super::GitHubFlavor::from_env().unwrap();
            targets
                .write_entry("DROP_TEST", "drop-value", &ModifierKind::Constant, None)
                .unwrap();
            // Intentionally NO flush() call — drop must flush instead.
            drop(targets);
        }

        // The Drop impl should have written the buffered constant to disk.
        let content = read(&env_file);
        assert_eq!(
            content, "DROP_TEST=drop-value\n",
            "Drop must flush buffered entries without an explicit flush() call"
        );
    }

    #[test]
    fn duplicate_path_dir_dedups_keeping_last() {
        // Two packages contributing the same PATH dir must collapse to a single
        // `$GITHUB_PATH` line (keep-last order), so re-export does not grow it.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("PATH", "/shared/bin", &ModifierKind::Path, None)
            .unwrap();
        targets
            .write_entry("PATH", "/pkg/bin", &ModifierKind::Path, None)
            .unwrap();
        targets
            .write_entry("PATH", "/shared/bin", &ModifierKind::Path, None)
            .unwrap();
        targets.flush().unwrap();

        // keep-last: the first `/shared/bin` is dropped, leaving `/pkg/bin`
        // then `/shared/bin` — each directory appears exactly once.
        assert_eq!(read(&targets.path_file), "/pkg/bin\n/shared/bin\n");
    }

    #[test]
    fn constant_conflict_warns() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);

        targets
            .write_entry("JAVA_HOME", "/pkg1/java", &ModifierKind::Constant, None)
            .unwrap();
        targets
            .write_entry("JAVA_HOME", "/pkg2/java", &ModifierKind::Constant, None)
            .unwrap();
        targets.flush().unwrap();

        // Only the last value should appear (constants are deduplicated on flush)
        let content = read(&targets.env_file);
        assert_eq!(content, "JAVA_HOME=/pkg2/java\n");
    }

    // ── W-9: `ModifierKind::List` buffering ─────────────────────────────────

    #[test]
    fn list_export_on_an_empty_ambient() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("JDK_JAVA_OPTIONS");

        targets
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, Some(" "))
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "JDK_JAVA_OPTIONS=-ea\n");
    }

    #[test]
    fn list_duplicate_contribution_moves_to_the_back() {
        // A value already present in the ambient process env is removed from
        // its old position and re-appended at the back — re-exporting an
        // already-exported list variable must not grow it.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.set_raw("JDK_JAVA_OPTIONS", "-ea -Xmx1g");

        targets
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, Some(" "))
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "JDK_JAVA_OPTIONS=-Xmx1g -ea\n");
    }

    #[test]
    fn list_entry_with_an_explicit_separator() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("GODEBUG");

        targets
            .write_entry("GODEBUG", "gctrace=1", &ModifierKind::List, Some(","))
            .unwrap();
        targets
            .write_entry("GODEBUG", "madvdontneed=1", &ModifierKind::List, Some(","))
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "GODEBUG=gctrace=1,madvdontneed=1\n");
    }

    #[test]
    fn list_entry_with_no_separator_defaults_to_space() {
        // By the time an entry reaches `write_entry`, `reconcile_list_separators`
        // has already settled every contributor to a key — a bare `None` here
        // legitimately means "nobody declared one", which folds with `" "`.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("JDK_JAVA_OPTIONS");

        targets
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, None)
            .unwrap();
        targets
            .write_entry("JDK_JAVA_OPTIONS", "-Xmx1g", &ModifierKind::List, None)
            .unwrap();
        targets.flush().unwrap();

        assert_eq!(read(&targets.env_file), "JDK_JAVA_OPTIONS=-ea -Xmx1g\n");
    }

    #[test]
    fn a_key_with_path_and_list_rows_is_written_per_kind() {
        // A key with both path and list rows still writes paths before lists, not in call order.
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("K");
        entries(
            &mut targets,
            &[
                ("K", "l", ModifierKind::List, Some(",")),
                ("K", "p", ModifierKind::Path, None),
            ],
        );
        assert_eq!(read(&targets.env_file), "K=p\nK=l\n");
    }

    // ── constant then list/path on one key folds in declaration order ───────

    fn entries(targets: &mut super::GitHubFlavor, rows: &[(&str, &str, ModifierKind, Option<&str>)]) {
        for (key, value, kind, separator) in rows {
            targets.write_entry(key, value, kind, *separator).unwrap();
        }
        targets.flush().unwrap();
    }

    #[test]
    fn constant_then_list_folds_onto_the_constant() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("K");
        entries(
            &mut targets,
            &[
                ("K", "C", ModifierKind::Constant, None),
                ("K", "l", ModifierKind::List, Some(",")),
            ],
        );
        assert_eq!(read(&targets.env_file), "K=C,l\n");
    }

    #[test]
    fn list_then_constant_keeps_only_the_constant() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("K");
        entries(
            &mut targets,
            &[
                ("K", "l", ModifierKind::List, Some(",")),
                ("K", "C", ModifierKind::Constant, None),
            ],
        );
        assert_eq!(read(&targets.env_file), "K=C\n");
    }

    #[test]
    fn constant_then_path_folds_onto_the_constant() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("K");
        entries(
            &mut targets,
            &[
                ("K", "C", ModifierKind::Constant, None),
                ("K", "p", ModifierKind::Path, None),
            ],
        );
        assert_eq!(read(&targets.env_file), format!("K=p{}C\n", ocx_launch::PATH_SEPARATOR));
    }

    #[test]
    fn list_constant_list_drops_the_list_before_the_constant() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.remove_raw("K");
        entries(
            &mut targets,
            &[
                ("K", "l1", ModifierKind::List, Some(",")),
                ("K", "C", ModifierKind::Constant, None),
                ("K", "l2", ModifierKind::List, Some(",")),
            ],
        );
        assert_eq!(read(&targets.env_file), "K=C,l2\n");
    }

    #[test]
    fn list_alone_still_folds_onto_the_process_value() {
        let env = ocx_env::overrides::lock();
        let tmp = tempfile::tempdir().unwrap();
        let mut targets = setup_github_env(&env, &tmp);
        env.set_raw("K", "proc");
        entries(&mut targets, &[("K", "l", ModifierKind::List, Some(","))]);
        assert_eq!(read(&targets.env_file), "K=proc,l\n");
    }
}
