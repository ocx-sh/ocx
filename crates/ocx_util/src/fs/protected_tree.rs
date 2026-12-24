// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Trees whose write permission is removed: protect them, open them again, delete them.

use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::FileError;

/// How far [`protect_tree`] got.
#[derive(Debug)]
pub enum Protection {
    /// Every entry lost its write permission.
    Full,
    /// Some entry refused the change; `first` is the first refusal.
    Partial { first: FileError },
}

/// Removes every write permission below and at `content`, entering no link.
///
/// On Windows only files change.
///
/// # Errors
///
/// A tree that cannot be read.
pub fn protect_tree(content: &Path) -> Result<Protection, FileError> {
    protect_with(content, &mut clear_write)
}

/// [`protect_tree`] with the mode change as a parameter, so a test can refuse it.
fn protect_with(
    content: &Path,
    change: &mut dyn FnMut(&Path, &Metadata) -> io::Result<()>,
) -> Result<Protection, FileError> {
    let metadata = std::fs::symlink_metadata(content).map_err(|e| FileError::new(content, e))?;
    let mut first = None;
    protect_entry(content, &metadata, change, &mut first)?;
    Ok(match first {
        None => Protection::Full,
        Some(first) => Protection::Partial { first },
    })
}

/// Content before its directory. A refusal is kept in `first` and the walk goes on.
fn protect_entry(
    path: &Path,
    metadata: &Metadata,
    change: &mut dyn FnMut(&Path, &Metadata) -> io::Result<()>,
    first: &mut Option<FileError>,
) -> Result<(), FileError> {
    // A junction counts as a link here too.
    if metadata.is_symlink() {
        return Ok(());
    }
    if metadata.is_dir() {
        for (child, metadata) in entries(path)? {
            protect_entry(&child, &metadata, change, first)?;
        }
        if cfg!(windows) {
            return Ok(());
        }
    }
    // Skipped, so that a read-only file of another user is no refusal.
    if !metadata.permissions().readonly()
        && let Err(error) = change(path, metadata)
    {
        first.get_or_insert_with(|| FileError::new(path, error));
    }
    Ok(())
}

/// The entries of the directory `dir`, each with its own metadata, not that of a link target.
fn entries(dir: &Path) -> Result<Vec<(PathBuf, Metadata)>, FileError> {
    let failed = |e| FileError::new(dir, e);
    std::fs::read_dir(dir)
        .map_err(failed)?
        .map(|entry| {
            let entry = entry.map_err(failed)?;
            let metadata = entry.metadata().map_err(|e| FileError::new(entry.path(), e))?;
            Ok((entry.path(), metadata))
        })
        .collect()
}

fn clear_write(path: &Path, metadata: &Metadata) -> io::Result<()> {
    #[cfg(unix)]
    if metadata.is_dir() {
        return change_dir(path, |mode| mode & !0o222);
    }
    let mut permissions = metadata.permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions)
}

/// Changes a directory's mode through a handle that refuses a link.
#[cfg(unix)]
fn change_dir(path: &Path, new_mode: impl FnOnce(u32) -> u32) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};

    let dir = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)?;
    let mode = dir.metadata()?.permissions().mode();
    dir.set_permissions(std::fs::Permissions::from_mode(new_mode(mode)))
}

/// Gives the owner write permission back on every directory below and at `root`, entering no link.
///
/// Does nothing on Windows, where no directory loses it.
///
/// # Errors
///
/// A directory that cannot be read or changed: the first one, after the walk has tried the rest.
pub fn grant_dirs(root: &Path) -> Result<(), FileError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let metadata = std::fs::symlink_metadata(root).map_err(|e| FileError::new(root, e))?;
        if !metadata.is_dir() {
            return Ok(());
        }
        // Skipped, so that a writable directory of another user is no refusal.
        let mut result = if metadata.permissions().mode() & 0o200 == 0 {
            change_dir(root, |mode| mode | 0o200).map_err(|e| FileError::new(root, e))
        } else {
            Ok(())
        };
        for (child, metadata) in entries(root)? {
            if metadata.is_dir() {
                result = result.and(grant_dirs(&child));
            }
        }
        result
    }
    #[cfg(not(unix))]
    {
        std::fs::symlink_metadata(root).map_err(|e| FileError::new(root, e))?;
        Ok(())
    }
}

/// Deletes `root` and everything below it, following no link.
///
/// Directories get write permission back only if the plain removal is refused; files never do.
///
/// # Errors
///
/// A missing `root` is an error of kind [`std::io::ErrorKind::NotFound`].
pub async fn remove_tree(root: &Path) -> Result<(), FileError> {
    let owned = root.to_path_buf();
    tokio::task::spawn_blocking(move || remove_tree_blocking(&owned))
        .await
        .map_err(|e| FileError::new(root, io::Error::other(e)))?
}

/// [`remove_tree`] for a synchronous caller.
///
/// # Errors
///
/// As [`remove_tree`].
pub fn remove_tree_blocking(root: &Path) -> Result<(), FileError> {
    let mut result = std::fs::remove_dir_all(root);
    if result
        .as_ref()
        .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
    {
        // A refused grant is not the answer: the second removal says whether anything is left.
        if let Err(error) = grant_dirs(root) {
            log::debug!("{error}");
        }
        result = std::fs::remove_dir_all(root);
    }
    result.map_err(|e| FileError::new(root, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A missing root keeps the io kind, for both removal forms.
    #[tokio::test]
    async fn c054_missing_root_is_not_found() {
        let temp = tempfile::tempdir().expect("temp dir");
        let missing = temp.path().join("absent");
        let error = remove_tree(&missing).await.expect_err("nothing to remove");
        assert_eq!(error.cause.kind(), std::io::ErrorKind::NotFound);
        let error = remove_tree_blocking(&missing).expect_err("nothing to remove");
        assert_eq!(error.cause.kind(), std::io::ErrorKind::NotFound);
    }

    #[cfg(unix)]
    mod links {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        use std::path::PathBuf;

        use super::*;

        fn mode(path: &Path) -> u32 {
            std::fs::symlink_metadata(path).expect("metadata").permissions().mode() & 0o777
        }

        fn chmod(path: &Path, mode: u32) {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        }

        /// `root/link` points at `outside/`, which holds `file`; both have the given modes.
        fn linked(dir_mode: u32, file_mode: u32) -> (tempfile::TempDir, PathBuf, PathBuf) {
            let temp = tempfile::tempdir().expect("temp dir");
            let outside = temp.path().join("outside");
            let root = temp.path().join("root");
            std::fs::create_dir(&outside).expect("outside");
            std::fs::create_dir(&root).expect("root");
            std::fs::write(outside.join("file"), b"keep").expect("file");
            symlink(&outside, root.join("link")).expect("link");
            chmod(&outside.join("file"), file_mode);
            chmod(&outside, dir_mode);
            (temp, root, outside)
        }

        fn assert_untouched(outside: &Path, dir_mode: u32, file_mode: u32) {
            assert_eq!(mode(outside), dir_mode, "the directory outside keeps its mode");
            assert_eq!(
                mode(&outside.join("file")),
                file_mode,
                "the file outside keeps its mode"
            );
            assert_eq!(std::fs::read(outside.join("file")).expect("read"), b"keep");
        }

        /// Deleting follows no link.
        #[tokio::test]
        async fn c054_remove_keeps_a_link_target() {
            let (_temp, root, outside) = linked(0o755, 0o644);
            remove_tree(&root).await.expect("removes");
            assert!(!root.exists());
            assert_untouched(&outside, 0o755, 0o644);
        }

        /// Protecting enters no link.
        #[test]
        fn c054_protect_keeps_a_link_target() {
            let (_temp, root, outside) = linked(0o755, 0o644);
            assert!(matches!(protect_tree(&root), Ok(Protection::Full)));
            assert_eq!(mode(&root), 0o555);
            assert_untouched(&outside, 0o755, 0o644);
            chmod(&root, 0o755);
        }

        /// Giving permission back follows no link.
        #[test]
        fn c054_grant_keeps_a_link_target() {
            let (_temp, root, outside) = linked(0o555, 0o444);
            chmod(&root, 0o555);
            grant_dirs(&root).expect("grants");
            assert_eq!(mode(&root), 0o755);
            assert_untouched(&outside, 0o555, 0o444);
            chmod(&outside, 0o755);
        }

        /// `root/a/b/file`, then every directory 0555 and the file 0444.
        fn read_only_tree() -> (tempfile::TempDir, PathBuf) {
            let temp = tempfile::tempdir().expect("temp dir");
            let root = temp.path().join("root");
            std::fs::create_dir_all(root.join("a/b")).expect("tree");
            std::fs::write(root.join("a/b/file"), b"keep").expect("file");
            chmod(&root.join("a/b/file"), 0o444);
            for dir in ["a/b", "a", ""] {
                chmod(&root.join(dir), 0o555);
            }
            (temp, root)
        }

        /// A tree of read-only directories goes away, for both removal forms.
        #[tokio::test]
        async fn c073_read_only_directories_go_away() {
            let (_temp, root) = read_only_tree();
            remove_tree(&root).await.expect("removes");
            assert!(!root.exists());
            let (_temp, root) = read_only_tree();
            remove_tree_blocking(&root).expect("removes");
            assert!(!root.exists());
        }

        /// A read-only root over writable content, and a read-only subtree under a writable root.
        #[test]
        fn c073_partly_read_only_trees_go_away() {
            for read_only in ["", "a"] {
                let temp = tempfile::tempdir().expect("temp dir");
                let root = temp.path().join("root");
                std::fs::create_dir_all(root.join("a/b")).expect("tree");
                std::fs::write(root.join("a/file"), b"x").expect("file");
                chmod(&root.join(read_only), 0o555);
                remove_tree_blocking(&root).expect("removes");
                assert!(!root.exists(), "read-only {read_only:?}");
            }
        }

        /// Files get no write permission back.
        #[test]
        fn c073_another_hard_link_stays_read_only() {
            let (temp, root) = read_only_tree();
            let other = temp.path().join("other");
            std::fs::hard_link(root.join("a/b/file"), &other).expect("hard link");
            remove_tree_blocking(&root).expect("removes");
            assert_eq!(mode(&other), 0o444);
        }

        /// Replacing a protected directory works.
        #[tokio::test]
        async fn c073_move_dir_replaces_a_read_only_target() {
            let (temp, dst) = read_only_tree();
            let src = temp.path().join("src");
            std::fs::create_dir(&src).expect("src");
            crate::fs::move_dir(&src, &dst).await.expect("moves");
            assert!(!dst.join("a").exists());
        }

        #[test]
        fn protect_clears_files_and_directories() {
            let temp = tempfile::tempdir().expect("temp dir");
            let root = temp.path().join("root");
            std::fs::create_dir_all(root.join("a")).expect("tree");
            std::fs::write(root.join("a/tool"), b"x").expect("file");
            chmod(&root.join("a/tool"), 0o755);
            assert!(matches!(protect_tree(&root), Ok(Protection::Full)));
            for path in ["", "a", "a/tool"] {
                assert_eq!(mode(&root.join(path)), 0o555, "{path:?}");
            }
            grant_dirs(&root).expect("grants");
        }

        /// A refusal is reported once, with the first error, and the walk goes on.
        #[test]
        fn refused_changes_give_partial_and_the_walk_goes_on() {
            let temp = tempfile::tempdir().expect("temp dir");
            for name in ["one", "two", "three"] {
                std::fs::write(temp.path().join(name), b"x").expect("file");
            }
            let mut asked = Vec::new();
            let result = protect_with(temp.path(), &mut |path, _| {
                asked.push(path.to_path_buf());
                Err(std::io::ErrorKind::PermissionDenied.into())
            });
            let Ok(Protection::Partial { first }) = result else {
                panic!("expected Partial, got {result:?}");
            };
            assert_eq!(asked.len(), 4, "three files and their directory");
            assert_eq!(first.path, asked[0]);
            assert_eq!(first.cause.kind(), std::io::ErrorKind::PermissionDenied);
        }

        /// A file without write bits is not touched: a file of another user gives no false warning.
        #[test]
        fn protect_skips_what_is_read_only_already() {
            let (_temp, root) = read_only_tree();
            let result = protect_with(&root, &mut |_, _| Err(std::io::ErrorKind::PermissionDenied.into()));
            assert!(matches!(result, Ok(Protection::Full)), "{result:?}");
            grant_dirs(&root).expect("grants");
        }
    }
}
