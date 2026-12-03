// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Hard-link groups of one vendored package: found while its layers are copied, written by a link mode after.
//!
//! Assembly copies every name as its own file, so the staged tree holds no hard link; the identity of each source
//! file is the only record that two names were one file. [`HardlinkIndex`] keeps it during the copy.
//! `keep` links the later names to the *staged* first name, so no output file shares an inode with the store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ocx_util::error::FileError;

use super::vendor_layout::VendoredHardlinkGroup;
use super::vendor_symlinks::VendorLinkMode;

/// Which file a name is, on its volume: Unix `(dev, ino)`, Windows `(volume serial, file index)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FileId(u64, u64);

/// The identity of the file at `path` and how many names it has anywhere.
#[cfg(unix)]
fn identity(path: &Path) -> std::io::Result<(FileId, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path)?;
    Ok((FileId(meta.dev(), meta.ino()), meta.nlink()))
}

#[cfg(windows)]
fn identity(path: &Path) -> std::io::Result<(FileId, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    let file = std::fs::File::open(path)?;
    // SAFETY: a zeroed `BY_HANDLE_FILE_INFORMATION` is a valid output buffer.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `file` owns a valid handle for the call; `&mut info` is writable, aligned storage.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as HANDLE, &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((
        FileId(u64::from(info.dwVolumeSerialNumber), index),
        u64::from(info.nNumberOfLinks),
    ))
}

/// The staged names of every source file that has more than one name, keyed by the source's identity.
#[derive(Debug, Default)]
pub struct HardlinkIndex {
    names: Mutex<HashMap<FileId, Vec<PathBuf>>>,
}

fn poisoned(path: &Path) -> FileError {
    FileError::new(path, std::io::Error::other("the hard-link index lock is poisoned"))
}

impl HardlinkIndex {
    /// Notes that `staged` was copied from `source`; a source with one name anywhere is not recorded.
    pub(crate) fn record(&self, source: &Path, staged: &Path) -> Result<(), FileError> {
        let (id, links) = identity(source).map_err(|e| FileError::new(source, e))?;
        if links > 1 {
            let mut names = self.names.lock().map_err(|_| poisoned(source))?;
            names.entry(id).or_default().push(staged.to_path_buf());
        }
        Ok(())
    }

    /// Writes the groups of two or more staged names under `root` as `mode` says and lists them, sorted.
    ///
    /// `relative_content` is `root` relative to the vendored root; each listed path starts with it. Call it after the
    /// symbolic links are checked: a link to a name `skip` drops must still resolve when it is judged. Blocking.
    ///
    /// # Errors
    ///
    /// An I/O failure replacing or removing a name, or a poisoned index lock.
    pub fn apply(
        &self,
        root: &Path,
        relative_content: &str,
        mode: VendorLinkMode,
    ) -> Result<Vec<VendoredHardlinkGroup>, FileError> {
        let mut groups: Vec<Vec<(String, PathBuf)>> = self
            .names
            .lock()
            .map_err(|_| poisoned(root))?
            .values()
            .filter(|paths| paths.len() > 1)
            .map(|paths| {
                let mut named: Vec<(String, PathBuf)> = paths
                    .iter()
                    .map(|path| (row_path(root, relative_content, path), path.clone()))
                    .collect();
                named.sort();
                named
            })
            .collect();
        groups.sort();
        // A name a kept link ends on stays written (it is already its own copy of the first name), or the link dangles.
        let reached = match mode {
            VendorLinkMode::Skip => Some(self.reached_names(root)?),
            _ => None,
        };
        for group in &groups {
            let (first, rest) = (&group[0].1, &group[1..]);
            for (_, name) in rest {
                match mode {
                    // Each name is already its own file.
                    VendorLinkMode::Copy => {}
                    VendorLinkMode::Skip => {
                        if !reached.as_ref().is_some_and(|set| set.contains(name)) {
                            std::fs::remove_file(name).map_err(|e| FileError::new(name, e))?;
                        }
                    }
                    VendorLinkMode::Keep => {
                        std::fs::remove_file(name).map_err(|e| FileError::new(name, e))?;
                        crate::hardlink::create(first, name)?;
                    }
                }
            }
        }
        Ok(groups
            .into_iter()
            .map(|group| VendoredHardlinkGroup {
                paths: group.into_iter().map(|(path, _)| path).collect(),
            })
            .collect())
    }
}

impl HardlinkIndex {
    /// The staged names under `root` that a symbolic link still in `root` ends on, matched by file identity.
    ///
    /// A path spelling is no key: a case-folding or normalising file system reaches one file by several spellings.
    fn reached_names(&self, root: &Path) -> Result<std::collections::HashSet<PathBuf>, FileError> {
        let mut reached_ids = std::collections::HashSet::new();
        for target in super::vendor_symlinks::link_targets(root)? {
            reached_ids.insert(identity(&target).map_err(|e| FileError::new(&target, e))?.0);
        }
        let names = self.names.lock().map_err(|_| poisoned(root))?;
        let mut reached = std::collections::HashSet::new();
        for name in names.values().flatten() {
            if reached_ids.contains(&identity(name).map_err(|e| FileError::new(name, e))?.0) {
                reached.insert(name.clone());
            }
        }
        Ok(reached)
    }
}

fn row_path(root: &Path, relative_content: &str, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    format!("{relative_content}/{}", parts.join("/"))
}

#[cfg(test)]
mod poison_tests {
    use super::*;

    #[test]
    fn a_poisoned_index_lock_is_an_error_not_a_panic() {
        let index = std::sync::Arc::new(HardlinkIndex::default());
        let held = index.clone();
        let _ = std::thread::spawn(move || {
            let _guard = held.names.lock().unwrap();
            panic!("poison the lock");
        })
        .join();
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        std::fs::write(&file, b"x").unwrap();
        std::fs::hard_link(&file, tmp.path().join("g")).unwrap();
        assert!(index.record(&file, &tmp.path().join("staged")).is_err());
        assert!(index.apply(tmp.path(), "p/x/c", VendorLinkMode::Keep).is_err());
    }
}

/// Windows: CI only.
#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::file_structure::assemble_vendored_layers;
    use ocx_util::fs::path::{LayerPlacement, RelativePath};

    #[tokio::test]
    async fn keep_links_later_names_to_one_staged_copy_not_the_store() {
        let tmp = tempfile::tempdir().unwrap();
        let layer = dunce::canonicalize(tmp.path()).unwrap().join("layer");
        std::fs::create_dir_all(&layer).unwrap();
        std::fs::write(layer.join("a"), b"two").unwrap();
        std::fs::hard_link(layer.join("a"), layer.join("b")).unwrap();
        let out = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &out)
            .await
            .unwrap();
        let groups = index.apply(&out, "p/0123456789abcdef/c", VendorLinkMode::Keep).unwrap();
        assert_eq!(groups.len(), 1);
        let id = |path: &Path| identity(path).unwrap().0;
        assert_eq!(id(&out.join("a")), id(&out.join("b")));
        assert_ne!(id(&out.join("a")), id(&layer.join("a")));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::file_structure::assemble_vendored_layers;
    use ocx_util::fs::path::{LayerPlacement, RelativePath};
    use std::os::unix::fs::MetadataExt;

    const REL: &str = "p/0123456789abcdef/c";

    /// A layer with a two-name group (`bin/a`, `bin/b`), a three-name group (`x`, `y/z`, `w`) and a lone file.
    fn layer() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let layer = dunce::canonicalize(tmp.path()).unwrap().join("layer");
        std::fs::create_dir_all(layer.join("bin")).unwrap();
        std::fs::create_dir_all(layer.join("y")).unwrap();
        std::fs::write(layer.join("bin/a"), b"two").unwrap();
        std::fs::hard_link(layer.join("bin/a"), layer.join("bin/b")).unwrap();
        std::fs::write(layer.join("x"), b"three").unwrap();
        std::fs::hard_link(layer.join("x"), layer.join("y/z")).unwrap();
        std::fs::hard_link(layer.join("x"), layer.join("w")).unwrap();
        std::fs::write(layer.join("lone"), b"one").unwrap();
        (tmp, layer)
    }

    async fn vendor(mode: VendorLinkMode) -> (tempfile::TempDir, PathBuf, PathBuf, Vec<VendoredHardlinkGroup>) {
        let (tmp, layer) = layer();
        let content = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        let groups = index.apply(&content, REL, mode).unwrap();
        (tmp, layer, content, groups)
    }

    fn paths(groups: &[VendoredHardlinkGroup]) -> Vec<Vec<&str>> {
        groups
            .iter()
            .map(|g| g.paths.iter().map(String::as_str).collect())
            .collect()
    }

    fn inode(path: &Path) -> u64 {
        std::fs::metadata(path).unwrap().ino()
    }

    fn listed() -> Vec<Vec<&'static str>> {
        vec![
            vec!["p/0123456789abcdef/c/bin/a", "p/0123456789abcdef/c/bin/b"],
            vec![
                "p/0123456789abcdef/c/w",
                "p/0123456789abcdef/c/x",
                "p/0123456789abcdef/c/y/z",
            ],
        ]
    }

    #[tokio::test]
    async fn keep_links_later_names_to_one_staged_copy_not_the_store() {
        let (_tmp, layer, out, groups) = vendor(VendorLinkMode::Keep).await;
        assert_eq!(paths(&groups), listed());
        assert_eq!(inode(&out.join("bin/a")), inode(&out.join("bin/b")));
        let three = inode(&out.join("w"));
        assert_eq!((inode(&out.join("x")), inode(&out.join("y/z"))), (three, three));
        assert_eq!(std::fs::metadata(out.join("x")).unwrap().nlink(), 3);
        for name in ["bin/a", "bin/b", "x", "y/z", "w", "lone"] {
            assert_ne!(
                inode(&out.join(name)),
                inode(&layer.join(name)),
                "{name} shares the store inode"
            );
        }
    }

    #[tokio::test]
    async fn copy_writes_every_name_as_its_own_file() {
        let (_tmp, layer, out, groups) = vendor(VendorLinkMode::Copy).await;
        assert_eq!(paths(&groups), listed());
        assert_ne!(inode(&out.join("bin/a")), inode(&out.join("bin/b")));
        assert_ne!(inode(&out.join("x")), inode(&out.join("w")));
        assert_ne!(inode(&out.join("x")), inode(&layer.join("x")));
        assert_eq!(std::fs::read(out.join("y/z")).unwrap(), b"three");
    }

    #[tokio::test]
    async fn skip_writes_the_first_name_of_each_group_only() {
        let (_tmp, _layer, out, groups) = vendor(VendorLinkMode::Skip).await;
        assert_eq!(paths(&groups), listed());
        assert!(out.join("bin/a").exists() && !out.join("bin/b").exists());
        assert!(out.join("w").exists() && !out.join("x").exists() && !out.join("y/z").exists());
        assert!(out.join("lone").exists());
    }

    /// A link to the name `skip` drops is judged while that name still exists, so it is not refused as dangling.
    #[tokio::test]
    async fn a_symlink_to_a_skipped_hardlink_name_is_not_refused() {
        let (tmp, layer) = layer();
        std::os::unix::fs::symlink("b", layer.join("bin/to_b")).unwrap();
        let content = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        let rows = crate::file_structure::apply_symlink_mode(&content, REL, VendorLinkMode::Keep).unwrap();
        let groups = index.apply(&content, REL, VendorLinkMode::Skip).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!groups.is_empty());
        // The link's target is written, as a copy of the group's first name, so the link does not dangle.
        assert_eq!(std::fs::read(content.join("bin/to_b")).unwrap(), b"two");
        assert!(!content.join("bin/b").is_symlink());
        assert_ne!(inode(&content.join("bin/b")), inode(&layer.join("bin/b")));
        // No link reaches `x` or `y/z`, so they stay unwritten.
        assert!(!content.join("x").exists() && !content.join("y/z").exists());
    }

    /// A chain of links keeps the name it ends on and no other.
    #[tokio::test]
    async fn a_chain_of_links_keeps_only_the_name_it_ends_on() {
        let (tmp, layer) = layer();
        std::os::unix::fs::symlink("to_z", layer.join("first")).unwrap();
        std::os::unix::fs::symlink("y/z", layer.join("to_z")).unwrap();
        let content = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        crate::file_structure::apply_symlink_mode(&content, REL, VendorLinkMode::Keep).unwrap();
        index.apply(&content, REL, VendorLinkMode::Skip).unwrap();
        assert_eq!(std::fs::read(content.join("first")).unwrap(), b"three");
        assert!(content.join("y/z").is_file() && !content.join("x").exists());
        assert!(content.join("w").exists() && !content.join("bin/b").exists());
        assert_ne!(
            inode(&content.join("y/z")),
            inode(&layer.join("y/z")),
            "y/z shares the store inode"
        );
    }

    /// Output reached through a linked parent directory, and a link through a directory link: the name is kept.
    #[tokio::test]
    async fn a_link_through_a_directory_link_keeps_its_name_under_a_linked_output_parent() {
        let (tmp, layer) = layer();
        std::os::unix::fs::symlink("bin", layer.join("d")).unwrap();
        std::os::unix::fs::symlink("d/b", layer.join("t")).unwrap();
        std::fs::create_dir(tmp.path().join("real")).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("real"), tmp.path().join("alias")).unwrap();
        let content = tmp.path().join("alias/out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        crate::file_structure::apply_symlink_mode(&content, REL, VendorLinkMode::Keep).unwrap();
        index.apply(&content, REL, VendorLinkMode::Skip).unwrap();
        assert_eq!(std::fs::read(content.join("t")).unwrap(), b"two");
        assert!(content.join("bin/b").is_file() && !content.join("x").exists());
        assert_ne!(
            inode(&content.join("bin/b")),
            inode(&layer.join("bin/b")),
            "bin/b shares the store inode"
        );
    }

    /// A link that leaves the content directory keeps no name, even when its path comes back to one.
    #[tokio::test]
    async fn a_link_leaving_the_package_keeps_no_skipped_name() {
        let (tmp, layer) = layer();
        let content = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        // Up past `out` and back in: it ends on `bin/b`, but only by leaving the package first.
        std::os::unix::fs::symlink("../../out/bin/b", content.join("bin/esc")).unwrap();
        std::os::unix::fs::symlink("y/z", content.join("to_z")).unwrap();
        index.apply(&content, REL, VendorLinkMode::Skip).unwrap();
        assert!(content.join("bin/a").is_file());
        assert!(content.join("y/z").is_file(), "a name a contained link reaches is kept");
        assert!(
            !content.join("bin/b").exists(),
            "a name reached only by an escaping link is kept"
        );
    }

    /// With the links themselves skipped, no name is kept for them.
    #[tokio::test]
    async fn skipped_links_keep_no_skipped_name() {
        let (tmp, layer) = layer();
        std::os::unix::fs::symlink("b", layer.join("bin/to_b")).unwrap();
        let content = tmp.path().join("out");
        let placement = LayerPlacement {
            strip: 0,
            prefix: RelativePath::default(),
        };
        let index = assemble_vendored_layers(&[layer.as_path()], &[placement], &content)
            .await
            .unwrap();
        crate::file_structure::apply_symlink_mode(&content, REL, VendorLinkMode::Skip).unwrap();
        index.apply(&content, REL, VendorLinkMode::Skip).unwrap();
        assert!(!content.join("bin/to_b").exists() && !content.join("bin/b").exists());
        assert!(content.join("bin/a").is_file());
    }

    /// A name spelled differently from the path a link resolves to is still the file the link ends on.
    #[tokio::test]
    async fn a_link_reaching_a_name_by_another_spelling_keeps_it() {
        let tmp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(tmp.path()).unwrap();
        let (src, out) = (base.join("src"), base.join("out"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(out.join("bin/z")).unwrap();
        std::fs::write(src.join("a"), b"two").unwrap();
        std::fs::hard_link(src.join("a"), src.join("b")).unwrap();
        std::fs::write(out.join("bin/a"), b"two").unwrap();
        std::fs::write(out.join("bin/b"), b"two").unwrap();
        std::os::unix::fs::symlink("b", out.join("bin/to_b")).unwrap();
        let index = HardlinkIndex::default();
        index.record(&src.join("a"), &out.join("bin/a")).unwrap();
        index.record(&src.join("b"), &out.join("bin/z/../b")).unwrap();
        index.apply(&out, REL, VendorLinkMode::Skip).unwrap();
        assert_eq!(std::fs::read(out.join("bin/to_b")).unwrap(), b"two");
    }

    #[tokio::test]
    async fn a_file_with_one_name_is_no_group() {
        let (_tmp, _layer, _out, groups) = vendor(VendorLinkMode::Keep).await;
        assert!(groups.iter().all(|g| g.paths.iter().all(|p| !p.ends_with("lone"))));
    }
}
