// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Hardlink primitives; safe only because package and layer content is never written after creation.
//!
//! Cross-volume links fail with `CrossesDevices` rather than falling back to a copy, so a split `$OCX_HOME` fails loudly.

use ocx_util::error::FileError;

type Result<T> = std::result::Result<T, FileError>;

/// How assembly places a regular file: share the layer's inode, or write a private copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkMode {
    /// Hardlink to the layer file; `$OCX_HOME` must sit on one volume.
    Hardlink,
    /// Private copy of data and masked mode, for trees that leave the store and for writable packages.
    Copy,
    /// `Hardlink`, except that a link refused with "permission denied" becomes a private copy.
    HardlinkOrCopy,
}

impl LinkMode {
    /// [`create_in_existing_parent`] for `Hardlink`; a data-and-mode copy for `Copy`.
    pub(crate) fn place_in_existing_parent(
        self,
        source: impl AsRef<std::path::Path>,
        dest: impl AsRef<std::path::Path>,
    ) -> Result<()> {
        match self {
            Self::Hardlink => create_in_existing_parent(source, dest),
            Self::Copy => copy_private(source.as_ref(), dest.as_ref()),
            Self::HardlinkOrCopy => {
                let (source, dest) = (source.as_ref(), dest.as_ref());
                create_in_existing_parent(source, dest).or_else(|error| copy_if_refused(error, source, dest))
            }
        }
    }

    /// [`Self::place_in_existing_parent`] where a failed hard link falls back to a private copy.
    ///
    /// Any hard-link failure falls back (a filesystem without links, NTFS' 1023-link ceiling): the copy is
    /// always valid, and its own error is the one that surfaces. `admit_copy` gets the source length and answers
    /// whether a copy of that size may be written, so a caller can charge a size budget before any bytes exist;
    /// it never runs for a hard link, and `false` yields [`Placed::Declined`] with nothing written.
    pub(crate) fn place_or_copy(
        self,
        source: impl AsRef<std::path::Path>,
        dest: impl AsRef<std::path::Path>,
        admit_copy: impl FnOnce(u64) -> bool,
    ) -> Result<Placed> {
        let (source, dest) = (source.as_ref(), dest.as_ref());
        if self != Self::Copy {
            match create_in_existing_parent(source, dest) {
                Ok(()) => return Ok(Placed::Linked),
                Err(error) => log::debug!("hard link failed, copying instead: {error}"),
            }
        }
        let length = std::fs::metadata(source)
            .map_err(|error| FileError::new(source, error))?
            .len();
        if !admit_copy(length) {
            return Ok(Placed::Declined);
        }
        copy_private(source, dest)?;
        Ok(Placed::Copied)
    }
}

/// Writes a private copy where `refusal` says the kernel forbids the link, and hands back every other failure.
///
/// Linux refuses a link to another user's read-only file (`fs.protected_hardlinks`). Any other kind, a link
/// across volumes above all, must keep failing the install.
pub(crate) fn copy_if_refused(refusal: FileError, source: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    if refusal.cause.kind() != std::io::ErrorKind::PermissionDenied {
        return Err(refusal);
    }
    log::debug!("hard link refused, copying instead: {refusal}");
    copy_private(source, dest)
}

/// How [`LinkMode::place_or_copy`] placed a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placed {
    Linked,
    Copied,
    /// The hard link failed and `admit_copy` refused the copy.
    Declined,
}

/// Writes `dest` as new bytes with the source mtime and a masked mode.
///
/// The owner can always write the copy, also where the source is a protected file of a package.
/// Setuid, setgid, sticky and group/other-write are cleared; xattr, ACL and clone metadata
/// never travel, so this reads and writes bytes instead of calling `std::fs::copy` (macOS
/// `fcopyfile` would carry them). `create_new` refuses an existing node, a planted symlink included.
pub(crate) fn copy_private(source: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    let mut input = std::fs::File::open(source).map_err(|error| FileError::new(source, error))?;
    let metadata = input.metadata().map_err(|error| FileError::new(source, error))?;
    if !metadata.is_file() {
        return Err(FileError::new(
            source,
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a regular file"),
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut output = options.open(dest).map_err(|error| FileError::new(dest, error))?;
    let result = (|| -> std::io::Result<()> {
        std::io::copy(&mut input, &mut output)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let masked = metadata.permissions().mode() & !0o7022 | 0o200;
            output.set_permissions(std::fs::Permissions::from_mode(masked))?;
        }
        output.set_modified(metadata.modified()?)
    })();
    result.map_err(|error| FileError::new(dest, error))
}

/// Hardlinks `link` to `source`, creating missing parents.
///
/// # Errors
///
/// Fails if `link` exists, or across filesystems (`CrossesDevices`).
pub fn create(source: impl AsRef<std::path::Path>, link: impl AsRef<std::path::Path>) -> Result<()> {
    let source = source.as_ref();
    let link = link.as_ref();
    hard_link_or_err(source, link).map_err(|error| FileError::new(link, error))?;
    Ok(())
}

/// [`create`] without the `create_dir_all`; `link.parent()` must already exist.
pub(crate) fn create_in_existing_parent(
    source: impl AsRef<std::path::Path>,
    link: impl AsRef<std::path::Path>,
) -> Result<()> {
    let source = source.as_ref();
    let link = link.as_ref();
    std::fs::hard_link(source, link).map_err(|error| FileError::new(link, error))?;
    Ok(())
}

fn hard_link_or_err(source: &std::path::Path, link: &std::path::Path) -> std::io::Result<()> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::hard_link(source, link)
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests move fixtures by raw rename")]
mod tests {
    use super::*;
    use std::path::Path;

    fn setup() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    fn make_file(root: &Path, name: &str, content: &[u8]) -> std::path::PathBuf {
        let p = root.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, content).unwrap();
        p
    }

    // ── LinkMode::HardlinkOrCopy ─────────────────────────────────────────────

    fn refusal(dest: &Path, kind: std::io::ErrorKind) -> FileError {
        FileError::new(dest, std::io::Error::from(kind))
    }

    /// The copy has its own inode and can be protected in full, so there is nothing to warn about.
    #[test]
    fn a_refused_link_becomes_a_private_copy_that_protects_in_full() {
        use ocx_util::fs::protected_tree::{Protection, grant_dirs, protect_tree};
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        let tree = root.join("tree");
        std::fs::create_dir(&tree).unwrap();
        let dest = tree.join("dest");

        copy_if_refused(refusal(&dest, std::io::ErrorKind::PermissionDenied), &source, &dest).unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), b"payload");
        assert!(matches!(protect_tree(&tree).unwrap(), Protection::Full));
        assert!(std::fs::metadata(&dest).unwrap().permissions().readonly());
        assert!(
            !std::fs::metadata(&source).unwrap().permissions().readonly(),
            "a shared inode"
        );
        grant_dirs(&tree).unwrap();
    }

    #[test]
    fn any_other_link_failure_still_fails() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        let dest = root.join("dest");

        let error = copy_if_refused(refusal(&dest, std::io::ErrorKind::CrossesDevices), &source, &dest).unwrap_err();

        assert_eq!(error.cause.kind(), std::io::ErrorKind::CrossesDevices);
        assert!(!dest.exists());
    }

    #[test]
    fn an_allowed_link_stays_a_link() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        let dest = root.join("dest");

        LinkMode::HardlinkOrCopy
            .place_in_existing_parent(&source, &dest)
            .unwrap();

        std::fs::write(&source, b"changed").unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"changed");
    }

    // ── LinkMode::Copy ───────────────────────────────────────────────────────

    #[cfg(unix)]
    #[test]
    fn a_copy_of_a_protected_file_is_writable_and_leaves_the_source_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o555)).unwrap();
        let dest = root.join("dest");

        LinkMode::Copy.place_in_existing_parent(&source, &dest).unwrap();

        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        assert_eq!((mode(&source), mode(&dest)), (0o555, 0o755));
    }

    #[cfg(unix)]
    fn copy_fixture(mode: u32) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let (dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(mode)).unwrap();
        let dest = root.join("dest");
        LinkMode::Copy.place_in_existing_parent(&source, &dest).unwrap();
        (dir, source, dest)
    }

    /// Setuid, setgid, sticky and group/other-write are cleared, other bits kept.
    #[cfg(unix)]
    #[test]
    fn copy_clears_special_and_group_other_write_bits() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, _source, dest) = copy_fixture(0o7777);
        assert_eq!(std::fs::metadata(&dest).unwrap().permissions().mode() & 0o7777, 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn copy_keeps_executable_and_read_bits() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, _source, dest) = copy_fixture(0o4750);
        assert_eq!(std::fs::metadata(&dest).unwrap().permissions().mode() & 0o7777, 0o750);
    }

    #[cfg(unix)]
    #[test]
    fn copy_keeps_bytes_and_mtime_on_a_new_inode() {
        use std::os::unix::fs::MetadataExt;
        let (_dir, source, dest) = copy_fixture(0o644);
        let past = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        std::fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(past)
            .unwrap();
        std::fs::remove_file(&dest).unwrap();
        LinkMode::Copy.place_in_existing_parent(&source, &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"payload");
        assert_eq!(std::fs::metadata(&dest).unwrap().modified().unwrap(), past);
        assert_ne!(
            std::fs::metadata(&dest).unwrap().ino(),
            std::fs::metadata(&source).unwrap().ino()
        );
    }

    /// A symlink planted at the destination is refused, never followed.
    #[cfg(unix)]
    #[test]
    fn copy_refuses_a_symlink_at_the_destination() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        let victim = make_file(&root, "victim", b"untouched");
        let dest = root.join("dest");
        std::os::unix::fs::symlink(&victim, &dest).unwrap();
        let err = LinkMode::Copy.place_in_existing_parent(&source, &dest).unwrap_err();
        assert_eq!(err.cause.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
    }

    // ── LinkMode::place_or_copy ──────────────────────────────────────────────

    #[test]
    fn place_or_copy_hard_links_when_it_can() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source", b"payload");
        let dest = root.join("dest");
        let placed = LinkMode::Hardlink
            .place_or_copy(&source, &dest, |_| panic!("a hard link spends no budget"))
            .unwrap();
        assert_eq!(placed, Placed::Linked);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::metadata(&dest).unwrap().ino(),
                std::fs::metadata(&source).unwrap().ino()
            );
        }
        assert_eq!(std::fs::read(&dest).unwrap(), b"payload");
    }

    /// A source on another volume cannot be hard linked; the copy still lands, and `admit_copy` can refuse it.
    ///
    /// Returns early, and counts as a pass, where `/dev/shm` is missing or shares the temp directory's device.
    #[cfg(unix)]
    #[test]
    fn place_or_copy_copies_across_volumes() {
        use std::os::unix::fs::MetadataExt;
        let (_dir, root) = setup();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            eprintln!("skipping: no /dev/shm");
            return;
        };
        if std::fs::metadata(other.path()).unwrap().dev() == std::fs::metadata(&root).unwrap().dev() {
            eprintln!("skipping: /dev/shm shares the temp directory's device");
            return;
        }
        let source = other.path().join("source");
        std::fs::write(&source, b"payload").unwrap();
        let dest = root.join("dest");
        assert!(create_in_existing_parent(&source, &dest).is_err(), "the volumes differ");
        let refused = LinkMode::Hardlink.place_or_copy(&source, &dest, |_| false).unwrap();
        assert_eq!(refused, Placed::Declined);
        assert!(!dest.exists(), "a refused copy writes nothing");
        let mut charged = 0;
        let placed = LinkMode::Hardlink
            .place_or_copy(&source, &dest, |length| {
                charged = length;
                true
            })
            .unwrap();
        assert_eq!((placed, charged), (Placed::Copied, 7));
        assert_eq!(std::fs::read(&dest).unwrap(), b"payload");
        assert_ne!(
            std::fs::metadata(&dest).unwrap().ino(),
            std::fs::metadata(&source).unwrap().ino()
        );
    }

    // ── create: happy path ───────────────────────────────────────────────────

    /// H1: create() on same filesystem — hardlink created, both paths accessible.
    #[test]
    fn create_links_file_same_directory() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source.txt", b"hello hardlink");
        let link = root.join("link.txt");

        create(&source, &link).unwrap();

        assert!(link.exists(), "link path must exist after create()");
        assert_eq!(
            std::fs::read(&link).unwrap(),
            b"hello hardlink",
            "link must contain the same bytes as the source"
        );
    }

    // ── create: parent dir missing ───────────────────────────────────────────

    /// H2: create() when link's parent directory does not exist — parent is
    /// created recursively before the hardlink is made.
    #[test]
    fn create_creates_missing_parent_dirs() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source.txt", b"content");
        // link lives inside a directory chain that does not exist yet
        let link = root.join("a").join("b").join("c").join("link.txt");

        create(&source, &link).unwrap();

        assert!(link.exists(), "link must exist even when parents were absent");
        assert_eq!(
            std::fs::read(&link).unwrap(),
            b"content",
            "link must carry the source content"
        );
    }

    // ── create: target exists ────────────────────────────────────────────────

    /// H3: create() when link path already exists — must return an error with
    /// an underlying io::ErrorKind::AlreadyExists cause.
    #[test]
    fn create_fails_if_link_exists() {
        let (_dir, root) = setup();
        let source = make_file(&root, "source.txt", b"original");
        // pre-create a file at the link path
        let link = make_file(&root, "link.txt", b"already here");

        let result = create(&source, &link);

        assert!(result.is_err(), "create() must fail when link already exists");
        // The error must wrap an io::ErrorKind::AlreadyExists
        let FileError { cause: io_err, .. } = result.unwrap_err();
        assert_eq!(
            io_err.kind(),
            std::io::ErrorKind::AlreadyExists,
            "underlying io error must be AlreadyExists"
        );
    }

    // ── create: source missing ───────────────────────────────────────────────

    /// H4: `create()` with a source that does not exist must return an error
    /// wrapping the IO failure with path context (`FileError`).
    #[test]
    fn create_returns_error_when_source_missing() {
        let (_dir, root) = setup();
        let ghost = root.join("nonexistent_source");
        let link = root.join("link");
        let result = create(&ghost, &link);
        assert!(result.is_err(), "expected error for missing source");
        if let Err(FileError { path, .. }) = result {
            let valid = path == ghost || path == link;
            assert!(
                valid,
                "InternalFile path should reference source or link, got {}",
                path.display()
            );
        } else {
            panic!("expected a FileError");
        }
    }

    // ── create: cross-device error ───────────────────────────────────────────

    /// `create()` across filesystems must return
    /// a clear `CrossesDevices` error rather than silently degrading.
    ///
    /// Strategy: source lives under a tempdir in `/tmp` while the link
    /// destination lives in `/dev/shm` (a separate tmpfs). Device numbers are
    /// verified at runtime; the test self-skips if `/dev/shm` is absent or on
    /// the same device.
    #[cfg(target_os = "linux")]
    #[test]
    fn create_errors_on_cross_device() {
        use std::os::unix::fs::MetadataExt;

        let shm = std::path::Path::new("/dev/shm");
        if !shm.exists() {
            return; // /dev/shm not present — skip.
        }

        let shm_sub = shm.join(format!("ocx_hardlink_test_{}", std::process::id()));
        std::fs::create_dir_all(&shm_sub).unwrap();

        let (_dir, root) = setup();

        let dev_tmp = std::fs::metadata(&root).unwrap().dev();
        let dev_shm = std::fs::metadata(&shm_sub).unwrap().dev();

        if dev_tmp == dev_shm {
            let _ = std::fs::remove_dir_all(&shm_sub);
            return; // same device — can't exercise cross-device
        }

        let source = make_file(&root, "source", b"cross-device content");
        let link = shm_sub.join("link");

        let result = create(&source, &link);

        let _ = std::fs::remove_dir_all(&shm_sub);

        let err = result.expect_err("cross-device create must fail");
        let FileError { cause: io_err, .. } = err;
        assert_eq!(
            io_err.kind(),
            std::io::ErrorKind::CrossesDevices,
            "cross-device must surface CrossesDevices, got {:?}",
            io_err.kind()
        );
    }

    // ── inode sharing ────────────────────────────────────────────────────────

    /// H7: On Unix, a hardlink shares the same inode as the source file.
    /// Verified by comparing `metadata().ino()` for both paths.
    #[test]
    #[cfg(unix)]
    fn hardlink_shares_inode_on_unix() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        let source = make_file(&root, "source.txt", b"shared inode content");
        let link = root.join("link.txt");

        create(&source, &link).unwrap();

        let source_ino = std::fs::metadata(&source).unwrap().ino();
        let link_ino = std::fs::metadata(&link).unwrap().ino();

        assert_eq!(
            source_ino,
            link_ino,
            "source and hardlink must share the same inode (dev={} source_ino={} link_ino={})",
            std::fs::metadata(&source).unwrap().dev(),
            source_ino,
            link_ino
        );
    }

    // ── hardlinks survive rename (temp → packages invariant) ────────────────

    /// The walker assembles into a temp directory, then the pull pipeline
    /// atomically renames the temp dir to its final location in `packages/`.
    /// POSIX `rename(2)` is inode-preserving — the directory entry moves, the
    /// inode stays — so hardlinks created in the temp dir must remain hardlinks
    /// (with the same inode as the source in `layers/`) after the rename.
    /// This test locks that invariant in so a future regression is caught by
    /// a unit test rather than by an acceptance test.
    #[test]
    #[cfg(unix)]
    fn hardlink_survives_directory_rename() {
        use std::os::unix::fs::MetadataExt;

        let (_dir, root) = setup();
        // Simulate a "layer" directory
        let layer_content = root.join("layer").join("content");
        std::fs::create_dir_all(&layer_content).unwrap();
        let source = layer_content.join("bin").join("tool");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"tool binary").unwrap();

        // Simulate a "temp package" directory
        let temp_pkg = root.join("temp").join("pkg");
        let temp_bin = temp_pkg.join("content").join("bin").join("tool");
        create(&source, &temp_bin).unwrap();
        let ino_before = std::fs::metadata(&temp_bin).unwrap().ino();
        assert_eq!(ino_before, std::fs::metadata(&source).unwrap().ino());

        // Atomically rename temp/pkg → final/pkg
        let final_pkg = root.join("final").join("pkg");
        std::fs::create_dir_all(final_pkg.parent().unwrap()).unwrap();
        std::fs::rename(&temp_pkg, &final_pkg).unwrap();

        let final_bin = final_pkg.join("content").join("bin").join("tool");
        let ino_after = std::fs::metadata(&final_bin).unwrap().ino();

        // Invariant: rename preserves the inode, so the hardlink to the layer
        // source is still intact after the move.
        assert_eq!(ino_before, ino_after, "rename must preserve inode");
        assert_eq!(
            ino_after,
            std::fs::metadata(&source).unwrap().ino(),
            "renamed file must still share its inode with the source in layers/"
        );
        assert_eq!(std::fs::read(&final_bin).unwrap(), b"tool binary");
    }

    // ── macOS-specific ───────────────────────────────────────────────────────

    #[cfg(target_os = "macos")]
    mod macos {
        use super::*;

        /// H8: macOS ad-hoc signing writes signature bytes into the file via the
        /// inode. A hardlink shares the inode, so signing either path signs both.
        ///
        /// We don't invoke the real `codesign` tool here — instead we verify the
        /// inode-equality property that the inheritance guarantee is founded on.
        /// If source and link share the same inode, any bytes written through
        /// one path (including a code signature) are immediately visible through
        /// the other.
        #[test]
        fn hardlink_inode_equal_on_macos() {
            use std::os::unix::fs::MetadataExt;

            let (_dir, root) = setup();
            let source = make_file(&root, "source", b"dummy binary content");
            let link = root.join("link");

            create(&source, &link).unwrap();

            let ino_source = std::fs::metadata(&source).unwrap().ino();
            let ino_link = std::fs::metadata(&link).unwrap().ino();
            assert_eq!(
                ino_source, ino_link,
                "macOS ad-hoc signing inherits through inode — this property requires shared \
                 inodes (source_ino={ino_source} link_ino={ino_link})"
            );
        }
    }

    // ── Windows-specific ─────────────────────────────────────────────────────

    #[cfg(windows)]
    mod windows {
        use super::*;

        /// W1: NTFS hardlink on the same volume succeeds without Developer Mode or
        /// elevated privileges. File contents are accessible through the link path.
        #[test]
        fn hardlink_on_same_ntfs_volume_succeeds() {
            let (_dir, root) = setup();
            let source = make_file(&root, "source", b"content");
            let link = root.join("link");

            create(&source, &link).unwrap();

            assert_eq!(
                std::fs::read(&link).unwrap(),
                b"content",
                "link path must contain the same bytes as the source"
            );
        }

        /// W3: On Windows, the inode equivalent is the (volume serial number,
        /// file index) pair returned by `BY_HANDLE_FILE_INFORMATION`. A
        /// hardlink on the same NTFS volume must share the file index with
        /// the source, proving they reference the same on-disk record.
        ///
        /// The probe goes through `GetFileInformationByHandle` rather than the
        /// nightly-only `MetadataExt::file_index()` accessor
        /// (rust-lang/rust#63010, `windows_by_handle`).
        #[test]
        fn hardlink_preserves_file_index_on_ntfs() {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::HANDLE;
            use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

            fn file_index(path: &std::path::Path) -> u64 {
                let f = std::fs::File::open(path).unwrap();
                let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
                // SAFETY: `f` owns a valid handle for the duration of the
                // call; `&mut info` points to writable, aligned storage.
                let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as HANDLE, &mut info) };
                assert!(
                    ok != 0,
                    "GetFileInformationByHandle: {}",
                    std::io::Error::last_os_error()
                );
                (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)
            }

            let (_dir, root) = setup();
            let source = make_file(&root, "source", b"content");
            let link = root.join("link");

            create(&source, &link).unwrap();

            // Both paths live in the same tempdir so the volume serial number
            // is implicitly equal; comparing the 64-bit file index is
            // sufficient to confirm shared-inode semantics on NTFS.
            assert_eq!(
                file_index(&source),
                file_index(&link),
                "NTFS hardlink must share the FileId with its source"
            );
        }
    }
}
