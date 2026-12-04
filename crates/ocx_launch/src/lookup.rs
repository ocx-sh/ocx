// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The one command lookup `ocx exec` and the launcher share, over explicit inputs: it never reads the process
//! environment.

use std::ffi::{OsStr, OsString};
use std::io::Read as _;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use which::sys::{RealSys, Sys};

use crate::launch::{LaunchKind, MAX_RECORD_BYTES, RECORD_EXTENSION, peek_kind, record_path_for};

/// What a lookup searches.
#[derive(Debug, Clone, Copy)]
pub struct LookupInput<'a> {
    /// The `PATH` value to search; `None` finds only a command that holds a separator.
    pub path: Option<&'a OsStr>,
    /// The `PATHEXT` value of the environment the command starts in; `None` reads as the default list.
    pub pathext: Option<&'a OsStr>,
    /// The directory a command with a separator, and a relative `PATH` entry, resolve against.
    pub cwd: &'a Path,
    /// Directories skipped during the search.
    pub exclude: &'a [PathBuf],
}

/// Resolves `command` the way `ocx exec` does; `None` when nothing matches.
///
/// Empty `PATH` entries are dropped (one means the working directory on Unix, CWE-426); an empty result is
/// "nothing to search", never `Some("")`. Excluded directories are removed segment-exact from the search copy.
#[must_use]
pub fn resolve_command(command: &OsStr, input: &LookupInput) -> Option<PathBuf> {
    let path = search_path(input);
    #[cfg(windows)]
    {
        resolve_windows(command, path.as_deref(), input)
    }
    #[cfg(not(windows))]
    {
        which::which_in(command, path.as_deref(), input.cwd).ok()
    }
}

/// `PATH` without empty segments or excluded directories; `None` when nothing is left to search.
#[must_use]
pub fn search_path(input: &LookupInput) -> Option<OsString> {
    // A re-join through `join_paths`, since a manual join tears a quoted Windows segment.
    let joined =
        std::env::join_paths(std::env::split_paths(input.path?).filter(|segment| !segment.as_os_str().is_empty()))
            .ok()?;
    let pruned = input
        .exclude
        .iter()
        .fold(joined, |value, dir| crate::remove_segment(&value, dir.as_os_str()));
    (!pruned.is_empty()).then_some(pruned)
}

/// Windows: directory outermost, then the candidate names, as `cmd` searches; extension-outermost would let a
/// later-`PATH` `tool.exe` shadow an earlier-`PATH` `tool.bat`.
///
/// A name ending in a given `PATHEXT` extension is its only candidate; any other name tries each given extension,
/// then itself.
#[cfg(windows)]
fn resolve_windows(command: &OsStr, path: Option<&OsStr>, input: &LookupInput) -> Option<PathBuf> {
    let extensions = pathext_extensions(input.pathext.and_then(OsStr::to_str));
    let executable = Path::new(command).extension().is_some_and(|own| {
        extensions
            .iter()
            .any(|extension| own.eq_ignore_ascii_case(extension.trim_start_matches('.')))
    });
    let mut candidates: Vec<OsString> = Vec::new();
    if !executable {
        candidates.extend(extensions.iter().map(|extension| {
            let mut candidate = command.to_os_string();
            candidate.push(extension);
            candidate
        }));
    }
    candidates.push(command.to_os_string());
    let probe = |dirs: Option<&OsStr>| {
        candidates.iter().find_map(|candidate| {
            let config = which::WhichConfig::new_with_sys(NoPathext)
                .binary_name(candidate.clone())
                .custom_cwd(input.cwd.to_path_buf());
            match dirs {
                Some(dirs) => config.custom_path_list(dirs.to_os_string()),
                None => config,
            }
            .first_result()
            .ok()
        })
    };
    if command_is_path(command) {
        return probe(path);
    }
    std::env::split_paths(path?)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| probe(Some(dir.as_os_str())))
}

/// `which`'s real system with no `PATH` and no `PATHEXT`: it tests each candidate as named and never appends an
/// extension of the process's own `PATHEXT`.
#[cfg(windows)]
#[derive(Clone, Copy)]
struct NoPathext;

#[cfg(windows)]
impl Sys for NoPathext {
    type ReadDirEntry = std::fs::DirEntry;
    type Metadata = std::fs::Metadata;

    fn is_windows(&self) -> bool {
        true
    }

    fn current_dir(&self) -> std::io::Result<PathBuf> {
        RealSys.current_dir()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        RealSys.home_dir()
    }

    fn env_split_paths(&self, paths: &OsStr) -> Vec<PathBuf> {
        RealSys.env_split_paths(paths)
    }

    fn env_path(&self) -> Option<OsString> {
        None
    }

    fn env_path_ext(&self) -> Option<OsString> {
        None
    }

    fn env_windows_path_ext(&self) -> std::borrow::Cow<'static, [String]> {
        std::borrow::Cow::Borrowed(&[])
    }

    fn metadata(&self, path: &Path) -> std::io::Result<Self::Metadata> {
        RealSys.metadata(path)
    }

    fn symlink_metadata(&self, path: &Path) -> std::io::Result<Self::Metadata> {
        RealSys.symlink_metadata(path)
    }

    fn read_dir(&self, path: &Path) -> std::io::Result<Box<dyn Iterator<Item = std::io::Result<Self::ReadDirEntry>>>> {
        RealSys.read_dir(path)
    }

    fn is_valid_executable(&self, path: &Path) -> std::io::Result<bool> {
        RealSys.is_valid_executable(path)
    }
}

/// True unless `command` is exactly one normal path component; `Path::join` discards its base for a rooted or
/// prefixed value, so a looser test (a separator check misses `C:tool`) stats outside every directory.
pub fn command_is_path(command: &OsStr) -> bool {
    let mut components = Path::new(command).components();
    !matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

/// Whether a regular file's mode carries an execute bit.
///
/// Callers filter to `is_file()` first: a directory's `x` bit means traversable.
#[cfg(unix)]
#[must_use]
pub fn has_execute_bit(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

/// The extensions a Windows lookup tries, from a `PATHEXT` value (the default list when absent).
///
/// `.EXE` is appended when absent, or a hardened `PATHEXT=.BAT;.CMD` hides every `<name>.exe` shim. An entry
/// holding `/`, `\`, `:` or `..` is dropped.
#[must_use]
pub fn pathext_extensions(pathext: Option<&str>) -> Vec<String> {
    let mut extensions: Vec<String> = pathext
        .unwrap_or(".COM;.EXE;.BAT;.CMD")
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        // `which` joins a candidate holding a separator to the working directory, so such an entry would leave the
        // `PATH` directory being searched and pass the `l/` exclusion and the own-record check.
        .filter(|entry| !entry.contains(['/', '\\', ':']) && !entry.contains(".."))
        .map(str::to_string)
        .collect();
    if !extensions
        .iter()
        .any(|extension| extension.eq_ignore_ascii_case(".EXE"))
    {
        extensions.push(".EXE".to_string());
    }
    extensions
}

/// Whether `candidate` is an OCX launcher: a file with a sibling `NAME.launch` record of kind `toolchain`.
///
/// `package` and `deferred` records are not trampolines, so `ocx launcher exec` re-entry stays allowed. Any I/O
/// error answers "not a trampoline".
#[must_use]
pub fn is_trampoline(candidate: &Path) -> bool {
    sibling_record_kind(candidate) == Some(LaunchKind::Toolchain)
}

/// The `kind` of the `NAME.launch` record beside `candidate` (or of `candidate` itself when it is a record); `None`
/// when there is no readable regular record or it holds no valid `kind`.
#[must_use]
pub fn sibling_record_kind(candidate: &Path) -> Option<LaunchKind> {
    let record = if candidate
        .extension()
        .is_some_and(|extension| extension == RECORD_EXTENSION)
    {
        candidate.to_path_buf()
    } else if let Some(text) = candidate.to_str() {
        PathBuf::from(record_path_for(text, cfg!(windows)))
    } else {
        // `record_path_for` over a path that is not Unicode, which `ocx exec` and the Unix launcher still start.
        let exe = cfg!(windows)
            && candidate
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
        let mut record = if exe {
            candidate.with_extension("")
        } else {
            candidate.to_path_buf()
        }
        .into_os_string();
        record.push(".");
        record.push(RECORD_EXTENSION);
        PathBuf::from(record)
    };
    peek_kind(&read_regular_prefix(&record, MAX_RECORD_BYTES + 1)?)
}

/// At most `limit` bytes of a regular file; `None` for anything else or on any error.
///
/// `O_NONBLOCK` keeps an open of a FIFO from waiting for a writer on the path every `exec` takes.
pub fn read_regular_prefix(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a lone bare name may be joined onto a package directory.
    ///
    /// The package scan does `dir.join(command)`, and `join` with anything
    /// carrying its own root or prefix *replaces* the base — so a name that is
    /// not exactly one normal component would stat outside every package
    /// directory and be reported as a copy the package ships (CWE-22 class).
    /// `C:tool` is the Windows form that a separator test cannot see: it has
    /// no separator at all, yet `join` keeps only the drive.
    #[test]
    fn command_is_path_admits_only_a_single_normal_component() {
        for bare in ["tool", "tool.exe", "tool-1.2"] {
            assert!(
                !command_is_path(OsStr::new(bare)),
                "'{bare}' is a lone bare name and must be package-scanned"
            );
        }
        for bearing in ["..", "a/b", "./tool", "/abs/tool", ""] {
            assert!(
                command_is_path(OsStr::new(bearing)),
                "'{bearing}' must delegate to resolve_command, never be joined onto a package dir"
            );
        }
        #[cfg(windows)]
        for bearing in ["C:tool", "C:\\tool", "\\\\server\\share\\tool"] {
            assert!(
                command_is_path(OsStr::new(bearing)),
                "'{bearing}' carries a drive/prefix that would replace the package dir on join"
            );
        }
    }

    #[test]
    fn the_sibling_record_kind_is_read_once_for_every_kind() {
        let dir = std::env::temp_dir().join(format!("ocx_launch_sibling_kind_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("tool");
        std::fs::write(&tool, b"").unwrap();
        assert_eq!(sibling_record_kind(&tool), None, "no record beside the file");

        let record = PathBuf::from(record_path_for(tool.to_str().unwrap(), cfg!(windows)));
        std::fs::write(&record, br#"{"kind":"direct","schema_version":1}"#).unwrap();
        assert_eq!(sibling_record_kind(&tool), Some(LaunchKind::Direct));
        assert_eq!(
            sibling_record_kind(&record),
            Some(LaunchKind::Direct),
            "a record path reads itself"
        );
        assert!(!is_trampoline(&tool), "a direct record is not a toolchain trampoline");

        std::fs::write(&record, br#"{"kind":"toolchain","schema_version":1,"tier":"global"}"#).unwrap();
        assert_eq!(sibling_record_kind(&tool), Some(LaunchKind::Toolchain));
        assert!(is_trampoline(&tool));

        std::fs::write(&record, br#"{"kind":"unknown","schema_version":1}"#).unwrap();
        assert_eq!(sibling_record_kind(&tool), None, "a record with no valid kind");

        // A direct record of a large closure is far above 64 KiB and still names its kind.
        let padding = "x".repeat(200 * 1024);
        let large = format!(r#"{{"kind":"direct","schema_version":1,"pad":"{padding}"}}"#);
        std::fs::write(&record, large.as_bytes()).unwrap();
        assert_eq!(sibling_record_kind(&tool), Some(LaunchKind::Direct));

        let oversized = format!(r#"{{"kind":"direct","pad":"{}"}}"#, "x".repeat(1024 * 1024));
        std::fs::write(&record, oversized.as_bytes()).unwrap();
        assert_eq!(sibling_record_kind(&tool), None, "above the 1 MiB record ceiling");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A candidate whose path is not UTF-8 still has its record read, or a trampoline there would pass unrefused.
    #[test]
    #[cfg(unix)]
    fn the_sibling_record_of_a_non_utf8_path_is_read() {
        use std::os::unix::ffi::OsStrExt;
        let dir = std::env::temp_dir()
            .join(format!("ocx_launch_sibling_non_utf8_{}", std::process::id()))
            .join(OsStr::from_bytes(b"bin-\xff"));
        // macOS APFS refuses a name that is not UTF-8; only that refusal skips, any other error fails.
        match std::fs::create_dir_all(&dir) {
            Err(error) if error.raw_os_error() == Some(libc::EILSEQ) => {
                eprintln!("skipped: the file system refuses a non-UTF-8 file name ({error})");
                return;
            }
            result => result.unwrap(),
        }
        let tool = dir.join("tool");
        std::fs::write(&tool, b"").unwrap();
        std::fs::write(
            dir.join("tool.launch"),
            br#"{"kind":"toolchain","schema_version":1,"tier":"global"}"#,
        )
        .unwrap();
        assert!(is_trampoline(&tool));
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
