// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::io::Write;
use std::path::PathBuf;

use indexmap::IndexMap;
use log::*;
use serde::Serialize;

use ocx_package::metadata::env::conflict::ConstantTracker;
use ocx_package::metadata::env::list::DEFAULT_SEPARATOR;
use ocx_package::metadata::env::modifier::ModifierKind;

use super::{error, flavor::Flavor};

/// GitLab CI/CD: JSON lines `{"name","value"}` for the step-runner's `${{ export_file }}`.
///
/// There is no path channel, so every path variable, `PATH` included, is flattened onto its existing value.
pub(super) struct GitLabFlavor {
    sink: Box<dyn Write + Send>,
    buffered_paths: IndexMap<String, Vec<String>>,
    /// Separator taken from the first entry; `reconcile_list_separators` already made all entries agree.
    buffered_lists: IndexMap<String, (String, Vec<String>)>,
    buffered_constants: IndexMap<String, String>,
    constants: ConstantTracker,
}

impl GitLabFlavor {
    /// Appends to `export_file`, or writes to stdout when `None`.
    pub fn new(export_file: Option<PathBuf>) -> Result<Self, crate::ci::error::Error> {
        let sink: Box<dyn Write + Send> = match export_file {
            Some(path) => {
                let file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .map_err(|e| error::Error::File { path, source: e })?;
                Box::new(file)
            }
            None => Box::new(std::io::stdout()),
        };
        Ok(Self::new_with_writer(sink))
    }

    fn new_with_writer(sink: Box<dyn Write + Send>) -> Self {
        Self {
            sink,
            buffered_paths: IndexMap::new(),
            buffered_lists: IndexMap::new(),
            buffered_constants: IndexMap::new(),
            constants: ConstantTracker::new(),
        }
    }

    fn has_buffered(&self) -> bool {
        !self.buffered_paths.is_empty() || !self.buffered_lists.is_empty() || !self.buffered_constants.is_empty()
    }

    fn flush_inner(&mut self) -> Result<(), crate::ci::error::Error> {
        let mut lines: Vec<(String, String)> = Vec::new();
        for (key, values) in self.buffered_paths.drain(..) {
            let full = match self.buffered_constants.shift_remove(&key) {
                Some(seed) => super::prepend_onto(seed, &values),
                None => super::prepend_existing(&key, &values),
            };
            lines.push((key, full));
        }
        for (key, (separator, values)) in self.buffered_lists.drain(..) {
            let full = match self.buffered_constants.shift_remove(&key) {
                Some(seed) => super::append_onto(seed, &values, &separator),
                None => super::append_existing(&key, &values, &separator),
            };
            lines.push((key, full));
        }
        for (key, value) in self.buffered_constants.drain(..) {
            lines.push((key, value));
        }

        for (name, value) in &lines {
            write_export_line(&mut self.sink, name, value)?;
        }
        self.sink.flush().map_err(error::Error::Write)?;
        Ok(())
    }
}

impl Flavor for GitLabFlavor {
    fn write_entry(
        &mut self,
        key: &str,
        value: &str,
        kind: &ModifierKind,
        separator: Option<&str>,
    ) -> Result<(), crate::ci::error::Error> {
        // An invalid key corrupts the `name` field; values are serde-escaped and need no guard.
        if !ocx_env::is_valid_env_key(key) {
            warn!("skipping invalid env-var key {key:?} for CI export");
            return Ok(());
        }
        match kind {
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

impl Drop for GitLabFlavor {
    fn drop(&mut self) {
        if self.has_buffered()
            && let Err(e) = self.flush_inner()
        {
            error!("failed to flush CI env vars on drop: {e}");
        }
    }
}

/// Whether this process runs inside GitLab CI/CD.
pub(super) fn detect() -> bool {
    ocx_env::GITLAB_CI.get().as_deref() == Some("true")
}

#[derive(Serialize)]
struct ExportLine<'a> {
    name: &'a str,
    value: &'a str,
}

/// Writes one `{"name":"<key>","value":"<value>"}` line.
fn write_export_line(writer: &mut dyn Write, name: &str, value: &str) -> Result<(), error::Error> {
    let line = ExportLine { name, value };
    let mut encoded = serde_json::to_string(&line).map_err(|e| error::Error::Write(std::io::Error::other(e)))?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).map_err(error::Error::Write)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crate::ci::CiFlavor;
    use crate::ci::flavor::Flavor;
    use ocx_package::metadata::env::modifier::ModifierKind;

    /// A `Write` sink that records bytes into a shared buffer so tests can
    /// assert the exact JSON-lines without touching stdout or disk.
    #[derive(Clone)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    impl SharedBuf {
        fn new() -> Self {
            Self(Arc::new(Mutex::new(Vec::new())))
        }

        fn contents(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl std::io::Write for SharedBuf {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn flavor(buf: &SharedBuf) -> super::GitLabFlavor {
        super::GitLabFlavor::new_with_writer(Box::new(buf.clone()))
    }

    #[test]
    fn single_path() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("LD_LIBRARY_PATH");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("LD_LIBRARY_PATH", "/pkg/lib", &ModifierKind::Path, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            "{\"name\":\"LD_LIBRARY_PATH\",\"value\":\"/pkg/lib\"}\n"
        );
    }

    #[test]
    fn path_accumulates_across_entries() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("LD_LIBRARY_PATH");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("LD_LIBRARY_PATH", "/pkg1/lib", &ModifierKind::Path, None)
            .unwrap();
        target
            .write_entry("LD_LIBRARY_PATH", "/pkg2/lib", &ModifierKind::Path, None)
            .unwrap();
        target.flush().unwrap();

        // C1a: last applied wins and lands at the front, so `/pkg2/lib`
        // (written second) precedes `/pkg1/lib`. Both CI flavors share
        // `ci::prepend_existing`, so this direction is pinned identically
        // here and in the GitHub flavor.
        assert_eq!(
            buf.contents(),
            format!(
                "{{\"name\":\"LD_LIBRARY_PATH\",\"value\":\"/pkg2/lib{0}/pkg1/lib\"}}\n",
                ocx_launch::PATH_SEPARATOR
            )
        );
    }

    #[test]
    fn path_prepends_existing_env() {
        let env = ocx_env::overrides::lock();
        env.set_raw("LD_LIBRARY_PATH", "/existing/lib");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("LD_LIBRARY_PATH", "/pkg/lib", &ModifierKind::Path, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            format!(
                "{{\"name\":\"LD_LIBRARY_PATH\",\"value\":\"/pkg/lib{0}/existing/lib\"}}\n",
                ocx_launch::PATH_SEPARATOR
            )
        );
    }

    #[test]
    fn path_key_flattened_with_existing() {
        // GitLab has no path channel: PATH is treated like any other path var,
        // prepended onto the existing process PATH.
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::PATH, "/usr/bin");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("PATH", "/pkg/bin", &ModifierKind::Path, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            format!(
                "{{\"name\":\"PATH\",\"value\":\"/pkg/bin{0}/usr/bin\"}}\n",
                ocx_launch::PATH_SEPARATOR
            )
        );
    }

    #[test]
    fn constant() {
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("JAVA_HOME", "/pkg/java", &ModifierKind::Constant, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(buf.contents(), "{\"name\":\"JAVA_HOME\",\"value\":\"/pkg/java\"}\n");
    }

    #[test]
    fn constant_conflict_warns_last_wins() {
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("JAVA_HOME", "/pkg1/java", &ModifierKind::Constant, None)
            .unwrap();
        target
            .write_entry("JAVA_HOME", "/pkg2/java", &ModifierKind::Constant, None)
            .unwrap();
        target.flush().unwrap();

        // Only the last value survives (constants are deduplicated on flush).
        assert_eq!(buf.contents(), "{\"name\":\"JAVA_HOME\",\"value\":\"/pkg2/java\"}\n");
    }

    #[test]
    fn json_escapes_special_chars() {
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        // A value with a double-quote, backslash, and newline must be escaped
        // so each entry stays exactly one JSON line.
        target
            .write_entry("WEIRD", "a\"b\\c\nd", &ModifierKind::Constant, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(buf.contents(), "{\"name\":\"WEIRD\",\"value\":\"a\\\"b\\\\c\\nd\"}\n");
    }

    #[test]
    fn file_sink_writes_json_lines() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("LD_LIBRARY_PATH");
        let tmp = tempfile::tempdir().unwrap();
        let export = tmp.path().join("export.env");

        let mut target = super::GitLabFlavor::new(Some(export.clone())).unwrap();
        target
            .write_entry("LD_LIBRARY_PATH", "/pkg/lib", &ModifierKind::Path, None)
            .unwrap();
        target.flush().unwrap();
        drop(target);

        let content = std::fs::read_to_string(&export).unwrap();
        assert_eq!(content, "{\"name\":\"LD_LIBRARY_PATH\",\"value\":\"/pkg/lib\"}\n");
    }

    #[test]
    fn key_with_newline_skipped() {
        // A newline-bearing key is rejected: nothing is buffered and nothing
        // is emitted (Finding 3 — GitLab key charset / CWE-77 parity).
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("FOO\nINJECTED", "value", &ModifierKind::Constant, None)
            .unwrap();
        target
            .write_entry("PATH\nINJECTED", "/pkg/bin", &ModifierKind::Path, None)
            .unwrap();
        assert!(!target.has_buffered(), "invalid keys must not be buffered");
        target.flush().unwrap();

        assert_eq!(buf.contents(), "", "no line must be emitted for invalid keys");
    }

    #[test]
    fn key_with_invalid_charset_skipped() {
        // Keys with `=` or spaces are not valid identifiers and must be
        // dropped before they corrupt the JSON-lines `name` field.
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("FOO=BAR", "value", &ModifierKind::Constant, None)
            .unwrap();
        target
            .write_entry("FOO BAR", "value", &ModifierKind::Constant, None)
            .unwrap();
        assert!(!target.has_buffered(), "invalid-charset keys must not be buffered");
        target.flush().unwrap();

        assert_eq!(buf.contents(), "", "no line must be emitted for invalid-charset keys");
    }

    #[test]
    fn drop_flushes_buffered_entries() {
        // The Drop impl flushes any buffered entries that were never explicitly
        // flushed. SharedBuf uses Arc<Mutex<Vec<u8>>>, so the clone held by
        // the test outlives the flavor and can observe the flushed output.
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let target = flavor(&buf);

        // Construct a separate scope so `write_entry` can borrow `target`
        // mutably and the borrow ends before the drop assertion below.
        {
            let mut target = target;
            target
                .write_entry("DROP_TEST", "drop-value", &ModifierKind::Constant, None)
                .unwrap();
            // Intentionally NO flush() call — drop must flush instead.
            drop(target);
        }

        // The Drop impl should have serialized the buffered constant.
        assert_eq!(
            buf.contents(),
            "{\"name\":\"DROP_TEST\",\"value\":\"drop-value\"}\n",
            "Drop must flush buffered entries without an explicit flush() call"
        );
    }

    // ── W-9: `ModifierKind::List` buffering ─────────────────────────────────

    #[test]
    fn list_export_on_an_empty_ambient() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("JDK_JAVA_OPTIONS");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, Some(" "))
            .unwrap();
        target.flush().unwrap();

        assert_eq!(buf.contents(), "{\"name\":\"JDK_JAVA_OPTIONS\",\"value\":\"-ea\"}\n");
    }

    #[test]
    fn list_duplicate_contribution_moves_to_the_back() {
        // A value already present in the ambient process env is removed from
        // its old position and re-appended at the back — re-exporting an
        // already-exported list variable must not grow it.
        let env = ocx_env::overrides::lock();
        env.set_raw("JDK_JAVA_OPTIONS", "-ea -Xmx1g");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, Some(" "))
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            "{\"name\":\"JDK_JAVA_OPTIONS\",\"value\":\"-Xmx1g -ea\"}\n"
        );
    }

    #[test]
    fn list_entry_with_an_explicit_separator() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("GODEBUG");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("GODEBUG", "gctrace=1", &ModifierKind::List, Some(","))
            .unwrap();
        target
            .write_entry("GODEBUG", "madvdontneed=1", &ModifierKind::List, Some(","))
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            "{\"name\":\"GODEBUG\",\"value\":\"gctrace=1,madvdontneed=1\"}\n"
        );
    }

    #[test]
    fn list_entry_with_no_separator_defaults_to_space() {
        // By the time an entry reaches `write_entry`, `reconcile_list_separators`
        // has already settled every contributor to a key — a bare `None` here
        // legitimately means "nobody declared one", which folds with `" "`.
        let env = ocx_env::overrides::lock();
        env.remove_raw("JDK_JAVA_OPTIONS");
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target
            .write_entry("JDK_JAVA_OPTIONS", "-ea", &ModifierKind::List, None)
            .unwrap();
        target
            .write_entry("JDK_JAVA_OPTIONS", "-Xmx1g", &ModifierKind::List, None)
            .unwrap();
        target.flush().unwrap();

        assert_eq!(
            buf.contents(),
            "{\"name\":\"JDK_JAVA_OPTIONS\",\"value\":\"-ea -Xmx1g\"}\n"
        );
    }

    #[test]
    fn a_key_with_path_and_list_rows_is_written_per_kind() {
        // A key with both path and list rows still writes paths before lists, not in call order.
        let env = ocx_env::overrides::lock();
        env.remove_raw("K");
        let out = run(&[
            ("K", "l", ModifierKind::List, Some(",")),
            ("K", "p", ModifierKind::Path, None),
        ]);
        assert_eq!(out, format!("{}{}", line("p"), line("l")));
    }

    // ── constant then list/path on one key folds in declaration order ───────

    fn run(rows: &[(&str, &str, ModifierKind, Option<&str>)]) -> String {
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);
        for (key, value, kind, separator) in rows {
            target.write_entry(key, value, kind, *separator).unwrap();
        }
        target.flush().unwrap();
        buf.contents()
    }

    fn line(value: &str) -> String {
        format!("{{\"name\":\"K\",\"value\":\"{value}\"}}\n")
    }

    #[test]
    fn constant_then_list_folds_onto_the_constant() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("K");
        let out = run(&[
            ("K", "C", ModifierKind::Constant, None),
            ("K", "l", ModifierKind::List, Some(",")),
        ]);
        assert_eq!(out, line("C,l"));
    }

    #[test]
    fn list_then_constant_keeps_only_the_constant() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("K");
        let out = run(&[
            ("K", "l", ModifierKind::List, Some(",")),
            ("K", "C", ModifierKind::Constant, None),
        ]);
        assert_eq!(out, line("C"));
    }

    #[test]
    fn constant_then_path_folds_onto_the_constant() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("K");
        let out = run(&[
            ("K", "C", ModifierKind::Constant, None),
            ("K", "p", ModifierKind::Path, None),
        ]);
        assert_eq!(out, line(&format!("p{}C", ocx_launch::PATH_SEPARATOR)));
    }

    #[test]
    fn list_constant_list_drops_the_list_before_the_constant() {
        let env = ocx_env::overrides::lock();
        env.remove_raw("K");
        let out = run(&[
            ("K", "l1", ModifierKind::List, Some(",")),
            ("K", "C", ModifierKind::Constant, None),
            ("K", "l2", ModifierKind::List, Some(",")),
        ]);
        assert_eq!(out, line("C,l2"));
    }

    #[test]
    fn list_alone_still_folds_onto_the_process_value() {
        let env = ocx_env::overrides::lock();
        env.set_raw("K", "proc");
        let out = run(&[("K", "l", ModifierKind::List, Some(","))]);
        assert_eq!(out, line("proc,l"));
    }

    #[test]
    fn empty_entries_flush_writes_nothing() {
        // Calling flush() when no entries have been written must produce no
        // output and must not panic (closes coverage gap A2).
        let _env = ocx_env::overrides::lock();
        let buf = SharedBuf::new();
        let mut target = flavor(&buf);

        target.flush().unwrap();

        assert_eq!(buf.contents(), "", "flush with no entries must produce no output");
    }

    #[test]
    fn detect_gitlab_ci() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::GITLAB_CI, "true");
        env.remove(&ocx_env::GITHUB_ACTIONS);
        assert_eq!(CiFlavor::detect(), Some(CiFlavor::GitLab));
    }

    #[test]
    fn detect_no_gitlab() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::GITLAB_CI);
        assert!(!super::detect());
    }
}
