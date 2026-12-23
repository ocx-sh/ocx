// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Names both archive entries when the file system ignores case and gives them one name.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::error::Error;

/// Returns [`Error::CaseCollision`] when what occupies `relative` below `root` is spelled differently, else `error`.
///
/// Call it only after a refusal: it lists directories, and it never turns a refusal into a pass.
pub(super) fn refine(root: &Path, relative: &Path, error: Error) -> Error {
    let mut directory = root.to_path_buf();
    let mut first = PathBuf::new();
    let mut second = PathBuf::new();
    for component in relative.components() {
        let wanted = component.as_os_str();
        // Nothing holds this name, so the refusal had another cause, such as a full disk.
        let Some(found) = name_on_disk(&directory, wanted) else {
            return error;
        };
        directory.push(&found);
        first.push(found);
        second.push(wanted);
        // A link is the occupant; listing through it could leave the root.
        if crate::fs::symlink::is_link(&directory) {
            break;
        }
    }
    // On a case-sensitive file system the other spelling is only a neighbour: `second` itself is absent.
    if first == second || std::fs::symlink_metadata(root.join(&second)).is_err() {
        error
    } else {
        Error::CaseCollision { first, second }
    }
}

/// The entry of `directory` named `wanted`, or else the one that differs from it only in case.
///
/// The fold only approximates the file system's own; a miss keeps the original, less specific error.
fn name_on_disk(directory: &Path, wanted: &OsStr) -> Option<OsString> {
    let folded = wanted.to_string_lossy().to_lowercase();
    let mut other = None;
    for entry in std::fs::read_dir(directory).ok()?.flatten() {
        let name = entry.file_name();
        if name == wanted {
            return Some(name);
        }
        if name.to_string_lossy().to_lowercase() == folded {
            other = Some(name);
        }
    }
    other
}

/// Whether `directory` gives two names that differ only in case to one file.
#[cfg(test)]
pub(super) fn ignores_case(directory: &Path) -> bool {
    std::fs::write(directory.join("probe"), b"").unwrap();
    directory.join("PROBE").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refined(root: &Path, relative: &str) -> Error {
        refine(root, Path::new(relative), Error::EntryEscape(relative.into()))
    }

    /// On a case-sensitive file system the other spelling is a neighbour, so the refusal had another cause.
    #[test]
    fn another_spelling_is_a_collision_only_where_case_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let collides = ignores_case(dir.path());
        std::fs::create_dir(dir.path().join("E")).unwrap();
        std::fs::write(dir.path().join("E/Term"), b"x").unwrap();

        for (relative, on_disk) in [("E/term", "E/Term"), ("e/Term", "E/Term"), ("e/term", "E/Term")] {
            match refined(dir.path(), relative) {
                Error::EntryEscape(_) if !collides => {}
                Error::CaseCollision { first, second } if collides => {
                    assert_eq!((first, second), (on_disk.into(), relative.into()));
                }
                other => panic!("{relative}: got {other}"),
            }
        }
    }

    #[test]
    fn a_free_name_or_an_occupant_spelled_the_same_keeps_the_original_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), b"x").unwrap();
        std::fs::create_dir(dir.path().join("E")).unwrap();

        for relative in ["a", "absent", "E/absent", "e/absent"] {
            let error = refined(dir.path(), relative);
            assert!(matches!(error, Error::EntryEscape(_)), "{relative}: got {error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_walk_stops_at_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("Evil"), b"x").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("a")).unwrap();

        let error = refined(dir.path(), "a/evil");
        assert!(matches!(error, Error::EntryEscape(_)), "got {error}");
    }
}
