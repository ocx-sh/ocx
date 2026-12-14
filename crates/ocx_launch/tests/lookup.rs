// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Contract table for the one command lookup shared by `ocx exec` and the launcher.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use ocx_launch::lookup::{LookupInput, is_trampoline, pathext_extensions, resolve_command};

/// A scratch directory under the system temp dir, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ocx_launch_lookup_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).expect("create dir");
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes `dir/name` with the given Unix mode (ignored on Windows).
fn write_file(dir: &Path, name: &str, mode: u32) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, b"#!/bin/sh\n").expect("write file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set mode");
    }
    #[cfg(not(unix))]
    let _ = mode;
    path
}

fn join(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs).expect("join paths")
}

fn find(
    command: &str,
    path: Option<&OsStr>,
    pathext: Option<&OsStr>,
    cwd: &Path,
    exclude: &[PathBuf],
) -> Option<PathBuf> {
    resolve_command(
        OsStr::new(command),
        &LookupInput {
            path,
            pathext,
            cwd,
            exclude,
        },
    )
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[test]
fn pathext_default_list_appends_exe_when_absent() {
    assert_eq!(pathext_extensions(None), [".COM", ".EXE", ".BAT", ".CMD"]);
    assert_eq!(pathext_extensions(Some(".BAT;.CMD")), [".BAT", ".CMD", ".EXE"]);
}

#[test]
fn pathext_keeps_the_given_order_and_drops_empty_entries() {
    assert_eq!(pathext_extensions(Some(".CMD;;.EXE; ")), [".CMD", ".EXE"]);
}

#[test]
fn pathext_drops_an_entry_that_could_leave_the_searched_directory() {
    assert_eq!(
        pathext_extensions(Some(".CMD;.\\..\\x;./y;.a/b;.c:d;..;.EXE")),
        [".CMD", ".EXE"]
    );
}

#[test]
fn pathext_exe_in_any_case_is_not_appended_twice() {
    assert_eq!(pathext_extensions(Some(".exe;.cmd")), [".exe", ".cmd"]);
}

#[cfg(unix)]
mod unix {
    use super::*;

    #[test]
    fn a_bare_name_is_found_on_path() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let tool = write_file(&bin, "tool", 0o755);
        let path = join(&[&bin]);
        let found = find("tool", Some(&path), None, &scratch.0, &[]).expect("tool found");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn a_bare_name_without_path_is_not_found() {
        let scratch = Scratch::new();
        write_file(&scratch.0, "tool", 0o755);
        assert_eq!(find("tool", None, None, &scratch.0, &[]), None);
    }

    #[test]
    fn a_command_with_a_separator_is_tested_against_cwd_not_path() {
        let scratch = Scratch::new();
        let sub = scratch.dir("sub");
        let tool = write_file(&sub, "tool", 0o755);
        let found = find("sub/tool", None, None, &scratch.0, &[]).expect("found relative to cwd");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn a_command_with_a_separator_is_not_searched_on_path() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        write_file(&bin, "tool", 0o755);
        let elsewhere = scratch.dir("elsewhere");
        let path = join(&[&bin]);
        assert_eq!(find("sub/tool", Some(&path), None, &elsewhere, &[]), None);
    }

    #[test]
    fn an_empty_path_entry_is_skipped_not_read_as_cwd() {
        let scratch = Scratch::new();
        write_file(&scratch.0, "tool", 0o755);
        let other = scratch.dir("other");
        let path = OsString::from(format!(":{}", other.display()));
        assert_eq!(find("tool", Some(&path), None, &scratch.0, &[]), None);
    }

    #[test]
    fn an_empty_path_value_finds_nothing() {
        let scratch = Scratch::new();
        write_file(&scratch.0, "tool", 0o755);
        assert_eq!(find("tool", Some(OsStr::new("")), None, &scratch.0, &[]), None);
    }

    #[test]
    fn an_excluded_directory_is_skipped() {
        let scratch = Scratch::new();
        let first = scratch.dir("first");
        let second = scratch.dir("second");
        write_file(&first, "tool", 0o755);
        let behind = write_file(&second, "tool", 0o755);
        let path = join(&[&first, &second]);
        let found = find("tool", Some(&path), None, &scratch.0, std::slice::from_ref(&first)).expect("falls to second");
        assert!(same_file(&found, &behind));
    }

    #[test]
    fn excluding_every_directory_finds_nothing() {
        let scratch = Scratch::new();
        let only = scratch.dir("only");
        write_file(&only, "tool", 0o755);
        let path = join(&[&only]);
        assert_eq!(
            find("tool", Some(&path), None, &scratch.0, std::slice::from_ref(&only)),
            None
        );
    }

    #[test]
    fn a_file_without_the_exec_bit_is_not_found() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        write_file(&bin, "tool", 0o644);
        let path = join(&[&bin]);
        assert_eq!(find("tool", Some(&path), None, &scratch.0, &[]), None);
    }

    #[test]
    fn a_non_executable_file_does_not_shadow_a_later_executable() {
        let scratch = Scratch::new();
        let first = scratch.dir("first");
        let second = scratch.dir("second");
        write_file(&first, "tool", 0o644);
        let behind = write_file(&second, "tool", 0o755);
        let path = join(&[&first, &second]);
        let found = find("tool", Some(&path), None, &scratch.0, &[]).expect("executable found");
        assert!(same_file(&found, &behind));
    }

    #[test]
    fn a_directory_named_like_the_command_is_not_found() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        fs::create_dir(bin.join("tool")).expect("mkdir");
        let path = join(&[&bin]);
        assert_eq!(find("tool", Some(&path), None, &scratch.0, &[]), None);
    }

    /// Pinned to `which::which_in`, as `ocx exec` resolves it today: a relative entry is read against `cwd`.
    #[test]
    fn a_relative_path_entry_resolves_against_cwd() {
        let scratch = Scratch::new();
        let rel = scratch.dir("rel");
        let tool = write_file(&rel, "tool", 0o755);
        let found = find("tool", Some(OsStr::new("rel")), None, &scratch.0, &[]).expect("relative entry searched");
        assert!(same_file(&found, &tool));
    }

    /// Pinned to `which::which_in`: `~` is the home directory, not a directory named `~` under `cwd`.
    #[test]
    fn a_tilde_entry_is_not_a_literal_directory_under_cwd() {
        let scratch = Scratch::new();
        let literal = scratch.dir("~");
        write_file(&literal, "ocx_launch_lookup_tilde_probe", 0o755);
        let found = find(
            "ocx_launch_lookup_tilde_probe",
            Some(OsStr::new("~")),
            None,
            &scratch.0,
            &[],
        );
        assert_eq!(found, None);
    }

    #[test]
    fn pathext_is_not_applied_on_unix() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        write_file(&bin, "tool.cmd", 0o755);
        let path = join(&[&bin]);
        assert_eq!(
            find("tool", Some(&path), Some(OsStr::new(".CMD")), &scratch.0, &[]),
            None
        );
    }

    #[test]
    fn a_file_with_a_sibling_toolchain_record_is_a_trampoline() {
        let scratch = Scratch::new();
        let tool = write_file(&scratch.0, "tool", 0o755);
        fs::write(
            scratch.0.join("tool.launch"),
            br#"{"type":"toolchain","schema_version":1,"tier":"global","ocx_path":"/o/ocx"}"#,
        )
        .expect("write record");
        assert!(is_trampoline(&tool));
    }

    #[test]
    fn a_file_without_a_sibling_record_is_not_a_trampoline() {
        let scratch = Scratch::new();
        let tool = write_file(&scratch.0, "tool", 0o755);
        assert!(!is_trampoline(&tool));
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    #[test]
    fn pathext_comes_from_the_input_not_the_process() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let tool = write_file(&bin, "tool.bat", 0);
        let path = join(&[&bin]);
        let found = find("tool", Some(&path), Some(OsStr::new(".BAT")), &scratch.0, &[]).expect("tool.bat found");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn a_missing_pathext_reads_as_the_default_list() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let tool = write_file(&bin, "tool.exe", 0);
        let path = join(&[&bin]);
        let found = find("tool", Some(&path), None, &scratch.0, &[]).expect("tool.exe found");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn bat_and_cmd_files_are_found() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let bat = write_file(&bin, "one.bat", 0);
        let cmd = write_file(&bin, "two.cmd", 0);
        let path = join(&[&bin]);
        assert!(same_file(
            &find("one", Some(&path), None, &scratch.0, &[]).expect("bat"),
            &bat
        ));
        assert!(same_file(
            &find("two", Some(&path), None, &scratch.0, &[]).expect("cmd"),
            &cmd
        ));
    }

    #[test]
    fn pathext_order_decides_between_cmd_and_exe() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let cmd = write_file(&bin, "tool.cmd", 0);
        write_file(&bin, "tool.exe", 0);
        let path = join(&[&bin]);
        let found = find("tool", Some(&path), Some(OsStr::new(".CMD;.EXE")), &scratch.0, &[]).expect("found");
        assert!(same_file(&found, &cmd));
    }

    #[test]
    fn an_earlier_directory_wins_over_an_earlier_extension() {
        let scratch = Scratch::new();
        let first = scratch.dir("first");
        let second = scratch.dir("second");
        let bat = write_file(&first, "tool.bat", 0);
        write_file(&second, "tool.exe", 0);
        let path = join(&[&first, &second]);
        let found = find("tool", Some(&path), Some(OsStr::new(".EXE;.BAT")), &scratch.0, &[]).expect("found");
        assert!(same_file(&found, &bat));
    }

    #[test]
    fn a_name_with_an_extension_is_accepted_as_given() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let tool = write_file(&bin, "tool.bat", 0);
        let path = join(&[&bin]);
        let found = find("tool.bat", Some(&path), Some(OsStr::new(".EXE")), &scratch.0, &[]).expect("found");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn the_command_name_folds_case() {
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        let tool = write_file(&bin, "tool.exe", 0);
        let path = join(&[&bin]);
        let found = find("TOOL", Some(&path), None, &scratch.0, &[]).expect("found");
        assert!(same_file(&found, &tool));
    }

    #[test]
    fn an_excluded_directory_folds_ascii_case_and_separators() {
        let scratch = Scratch::new();
        let first = scratch.dir("first");
        let second = scratch.dir("second");
        write_file(&first, "tool.exe", 0);
        let behind = write_file(&second, "tool.exe", 0);
        let path = join(&[&first, &second]);
        let spelled = PathBuf::from(first.to_string_lossy().to_ascii_uppercase().replace('\\', "/"));
        let found = find("tool", Some(&path), None, &scratch.0, &[spelled]).expect("falls to second");
        assert!(same_file(&found, &behind));
    }

    #[test]
    fn an_empty_path_entry_is_skipped() {
        let scratch = Scratch::new();
        write_file(&scratch.0, "tool.exe", 0);
        let other = scratch.dir("other");
        let path = OsString::from(format!(";{}", other.display()));
        assert_eq!(find("tool", Some(&path), None, &scratch.0, &[]), None);
    }

    /// The process `PATHEXT` lists `.PROBE`, the given one does not: `tool.probe` is never a candidate. A process
    /// that ran a `which` lookup before this test may hold its `PATHEXT` cached already; nextest and Bazel run each
    /// test in a process of its own.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the process PATHEXT is the input this test proves the lookup ignores"
    )]
    fn a_process_pathext_extension_absent_from_the_given_list_is_never_tried() {
        // SAFETY: Windows environment calls are serialised by the OS, and no test of this binary reads `PATHEXT`
        // from the process while the lookup takes it as input; `.EXE` stays listed for any later reader.
        unsafe { std::env::set_var("PATHEXT", ".PROBE;.EXE") };
        let scratch = Scratch::new();
        let bin = scratch.dir("bin");
        write_file(&bin, "tool.probe", 0);
        let path = join(&[&bin]);
        assert_eq!(
            find("tool", Some(&path), Some(OsStr::new(".EXE")), &scratch.0, &[]),
            None
        );
    }

    #[test]
    fn a_file_with_a_sibling_record_is_a_trampoline() {
        let scratch = Scratch::new();
        let tool = write_file(&scratch.0, "tool.exe", 0);
        fs::write(
            scratch.0.join("tool.launch"),
            br#"{"type":"toolchain","schema_version":1,"tier":"global","ocx_path":"C:\\o\\ocx.exe"}"#,
        )
        .expect("write record");
        assert!(is_trampoline(&tool));
    }
}
