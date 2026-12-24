// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! How many names a file has.

use std::path::Path;

/// The number of hard links to the file at `path`; a link at `path` itself is not followed.
///
/// # Errors
///
/// When `path` cannot be stat'd or opened.
pub fn link_count(path: &Path) -> std::io::Result<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        Ok(std::fs::symlink_metadata(path)?.nlink())
    }
    #[cfg(windows)]
    {
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;

        let info = super::same_dir::handle_information(path, FILE_FLAG_OPEN_REPARSE_POINT)?;
        Ok(u64::from(info.nNumberOfLinks))
    }
    #[cfg(not(any(unix, windows)))]
    {
        // No link count API here; one name is the answer that warns about nothing.
        std::fs::symlink_metadata(path).map(|_| 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hard_link_counts_and_a_missing_path_is_an_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("file");
        std::fs::write(&file, b"x").expect("write");
        assert_eq!(link_count(&file).expect("one name"), 1);

        std::fs::hard_link(&file, tmp.path().join("second")).expect("hard link");
        assert_eq!(link_count(&file).expect("two names"), 2);

        assert!(link_count(&tmp.path().join("missing")).is_err());
    }
}
