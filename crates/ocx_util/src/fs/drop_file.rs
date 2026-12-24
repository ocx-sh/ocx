// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use crate::error::FileError;

/// A utility struct that deletes a file or directory when dropped, unless explicitly retained.
pub struct DropFile {
    path: Option<std::path::PathBuf>,
}

impl DropFile {
    pub fn new(path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
        }
    }

    /// Prevents the file or directory from being deleted when dropped.
    pub fn retain(&mut self) {
        self.path = None;
    }

    /// Deletes the file or directory now, unless retained.
    pub fn unlink(&mut self) -> Result<(), FileError> {
        let path = match &self.path {
            Some(path) => path,
            None => return Ok(()),
        };

        if path.is_dir() {
            // A package directory is read-only, which a plain recursive removal cannot empty.
            crate::fs::protected_tree::remove_tree_blocking(path)?;
        } else {
            std::fs::remove_file(path).map_err(|error| FileError::new(path, error))?;
        }

        Ok(())
    }
}

impl Drop for DropFile {
    fn drop(&mut self) {
        if let Err(error) = self.unlink() {
            log::debug!("Failed to remove file: {}", error);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    #[test]
    fn dropping_removes_a_tree_with_a_read_only_directory() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().join("root");
        let locked = root.join("locked");
        std::fs::create_dir_all(&locked).expect("directories");
        std::fs::write(locked.join("file"), b"x").expect("file");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).expect("chmod");

        drop(DropFile::new(&root));

        assert!(!root.exists());
    }
}
