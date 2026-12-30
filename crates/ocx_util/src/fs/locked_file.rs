// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Single canonical primitive for in-place locked file I/O.
//!
//! Only for files with no unlocked concurrent reader: writes land in place, never by rename.

use std::io::{Read, Seek, SeekFrom, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::file_lock::FileLock;
use crate::error::{FileError, SerializationError};

const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(60);

/// A file opened with an advisory lock held for the lifetime of this guard.
///
/// All I/O goes through the lock-owning handle: Windows fails a second handle on the range with `ERROR_LOCK_VIOLATION`.
#[derive(Debug)]
pub struct LockedFile {
    lock: FileLock,
    path: PathBuf,
}

/// Whether the locked handle still refers to the file at `path`, i.e. it was not unlinked or replaced while we waited.
///
/// Not `cfg`-split: std opens with `FILE_SHARE_DELETE`, so Windows also lets a rename replace a held file.
/// A gone or unreadable path is a mismatch; the caller reopens.
fn lock_matches_path(lock: &mut FileLock, path: &Path) -> bool {
    // A duplicate shares the open file description, so dropping it leaves the lock held (Windows likewise).
    let Ok(duplicate) = lock.file_mut().try_clone() else {
        return false;
    };
    match (
        same_file::Handle::from_file(duplicate),
        same_file::Handle::from_path(path),
    ) {
        (Ok(held), Ok(current)) => held == current,
        _ => false,
    }
}

/// Opens `path` for locking, creating it, with a single attempt and no sleep.
///
/// A try-lock runs on async worker threads; retrying here would stall the runtime for the whole backoff schedule.
fn open_lock_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

/// Opens the regular file at `path` for reading and writing, creating nothing and following no link.
///
/// Writable because NFS grants an exclusive lock only on a handle that may write.
fn open_existing(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    let file = options.open(path)?;
    // Windows opens the link itself here, which this refuses.
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// [`open_lock_file`], waiting out a delete-pending name until `deadline`.
///
/// Windows refuses every open of a deleted name with `ERROR_ACCESS_DENIED` until its last handle closes; without the
/// wait, a peer's lock-file cleanup surfaces as an I/O error. Each sleep is clamped to the time left, or a short
/// timeout overshoots by the whole backoff schedule.
fn open_lock_file_until(path: &Path, deadline: std::time::Instant) -> std::io::Result<std::fs::File> {
    #[cfg(windows)]
    {
        let mut opened = open_lock_file(path);
        for backoff in super::WINDOWS_TRANSIENT_BACKOFF {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() || !matches!(&opened, Err(error) if super::is_transient_windows_error(error)) {
                break;
            }
            #[expect(
                clippy::disallowed_methods,
                reason = "a blocking retry loop; the caller runs it under spawn_blocking"
            )]
            std::thread::sleep(super::jittered_backoff(backoff).min(remaining));
            opened = open_lock_file(path);
        }
        opened
    }
    #[cfg(not(windows))]
    {
        let _ = deadline;
        open_lock_file(path)
    }
}

impl LockedFile {
    /// Acquire an exclusive lock on `path`, creating it and its parents, within [`DEFAULT_LOCK_TIMEOUT`].
    pub async fn open_exclusive(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        Self::open_exclusive_with_timeout(path, DEFAULT_LOCK_TIMEOUT).await
    }

    /// [`Self::open_exclusive`] with a caller-supplied timeout.
    pub async fn open_exclusive_with_timeout(path: impl Into<PathBuf>, timeout: Duration) -> Result<Self, FileError> {
        let path = path.into();
        let error_path = path.clone();
        match tokio::task::spawn_blocking(move || Self::open_exclusive_blocking_with_timeout(path, timeout)).await {
            Ok(result) => result,
            Err(join_error) => Err(FileError::new(&error_path, std::io::Error::other(join_error))),
        }
    }

    /// Acquire a shared lock on `path`; `Ok(None)` if the file does not exist.
    pub async fn open_shared(path: impl Into<PathBuf>) -> Result<Option<Self>, FileError> {
        Self::open_shared_with_timeout(path, DEFAULT_LOCK_TIMEOUT).await
    }

    /// [`Self::open_shared`] with a caller-supplied timeout.
    pub async fn open_shared_with_timeout(
        path: impl Into<PathBuf>,
        timeout: Duration,
    ) -> Result<Option<Self>, FileError> {
        let path = path.into();
        let open_path = path.clone();
        let open_result = tokio::task::spawn_blocking(move || std::fs::OpenOptions::new().read(true).open(&open_path))
            .await
            .map_err(std::io::Error::other)
            .and_then(std::convert::identity);

        let file = match open_result {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(FileError::new(&path, error)),
        };

        let lock = FileLock::lock_shared_with_timeout(file, timeout)
            .await
            .map_err(|e| FileError::new(&path, e))?;
        Ok(Some(Self { lock, path }))
    }

    /// Try an exclusive lock without blocking, creating the file and its parents; `Ok(None)` on contention.
    ///
    /// Opens once and never sleeps, so an open failure such as a Windows delete-pending name is `Err`, not `Ok(None)`.
    pub async fn try_exclusive(path: impl Into<PathBuf>) -> Result<Option<Self>, FileError> {
        let path = path.into();
        let error_path = path.clone();
        match tokio::task::spawn_blocking(move || Self::try_exclusive_blocking(path)).await {
            Ok(result) => result,
            Err(join_error) => Err(FileError::new(&error_path, std::io::Error::other(join_error))),
        }
    }

    /// Read the full contents from offset 0 through the lock-owning handle.
    ///
    /// `block_in_place`, since `spawn_blocking` would need the handle moved off this guard.
    ///
    /// # Panics
    ///
    /// On a `current_thread` Tokio runtime.
    pub(crate) async fn read_bytes(&mut self) -> Result<Vec<u8>, FileError> {
        let path = &self.path;
        let file = self.lock.file_mut();
        tokio::task::block_in_place(|| {
            file.seek(SeekFrom::Start(0)).map_err(|e| FileError::new(path, e))?;
            let mut buf = Vec::new();
            file.read_to_end(&mut buf).map_err(|e| FileError::new(path, e))?;
            Ok(buf)
        })
    }

    /// Truncate, write `bytes` and `sync_data` through the lock-owning handle; the caller holds an exclusive lock.
    ///
    /// Not a publish primitive: an unlocked reader sees the rewrite mid-flight, so shared files publish by rename.
    ///
    /// # Panics
    ///
    /// On a `current_thread` Tokio runtime.
    pub(crate) async fn replace_bytes(&mut self, bytes: &[u8]) -> Result<(), FileError> {
        let path = &self.path;
        let file = self.lock.file_mut();
        tokio::task::block_in_place(|| {
            file.set_len(0).map_err(|e| FileError::new(path, e))?;
            file.seek(SeekFrom::Start(0)).map_err(|e| FileError::new(path, e))?;
            file.write_all(bytes).map_err(|e| FileError::new(path, e))?;
            file.sync_data().map_err(|e| FileError::new(path, e))?;
            Ok(())
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Test-only: does the held handle still name the file at `self.path`?
    /// Exposes [`lock_matches_path`] so a test can drive both outcomes of the
    /// flock+unlink verify predicate directly.
    #[cfg(test)]
    fn handle_matches_path(&mut self) -> bool {
        let path = self.path.clone();
        lock_matches_path(&mut self.lock, &path)
    }

    // ── Synchronous API, for callers already on a blocking thread ──────────

    /// Synchronous sibling of [`Self::open_exclusive_with_timeout`].
    pub fn open_exclusive_blocking_with_timeout(
        path: impl Into<PathBuf>,
        timeout: Duration,
    ) -> Result<Self, FileError> {
        let path = path.into();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| FileError::new(parent, e))?;
        }
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let file = open_lock_file_until(&path, deadline).map_err(|e| FileError::new(&path, e))?;
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let mut lock = FileLock::lock_exclusive_blocking_with_timeout(file, remaining)
                .map_err(|e| FileError::new(&path, e))?;
            // A lock file unlinked while we waited leaves us a dangling inode, and a later `clean` removes the guarded dir.
            if lock_matches_path(&mut lock, &path) {
                return Ok(Self { lock, path });
            }
            drop(lock);
            if std::time::Instant::now() >= deadline {
                return Err(FileError::new(
                    &path,
                    std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "lock file was unlinked during acquisition",
                    ),
                ));
            }
        }
    }

    /// An exclusive lock on the file already at `path`, without blocking; `Ok(None)` on contention.
    ///
    /// Creates nothing and refuses a link.
    ///
    /// # Errors
    ///
    /// The file is absent, cannot be opened for writing, or the file system cannot lock it.
    pub fn try_existing_exclusive_blocking(path: &Path) -> Result<Option<Self>, FileError> {
        let file = open_existing(path).map_err(|e| FileError::new(path, e))?;
        let mut lock = match FileLock::try_exclusive(file) {
            Ok(Some(lock)) => lock,
            Ok(None) => return Ok(None),
            // POSIX lets a conflicting record lock, which SMB mounts emulate `flock` with, answer `EACCES`.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => return Ok(None),
            Err(error) => return Err(FileError::new(path, error)),
        };
        // A file replaced between the open and the lock leaves a lock that nobody else asks for.
        Ok(lock_matches_path(&mut lock, path).then(|| Self {
            lock,
            path: path.to_path_buf(),
        }))
    }

    /// Up to `cap` bytes from the start, through the lock-owning handle. Blocking.
    ///
    /// # Errors
    ///
    /// The file cannot be read.
    pub fn read_blocking(&mut self, cap: u64) -> Result<Vec<u8>, FileError> {
        let path = &self.path;
        let file = self.lock.file_mut();
        file.seek(SeekFrom::Start(0)).map_err(|e| FileError::new(path, e))?;
        let mut buffer = Vec::new();
        file.take(cap)
            .read_to_end(&mut buffer)
            .map_err(|e| FileError::new(path, e))?;
        Ok(buffer)
    }

    /// The metadata of the locked file itself, whatever its path names by now. Blocking.
    ///
    /// # Errors
    ///
    /// The handle cannot be stat'd.
    pub fn metadata_blocking(&mut self) -> Result<std::fs::Metadata, FileError> {
        let path = &self.path;
        self.lock.file_mut().metadata().map_err(|e| FileError::new(path, e))
    }

    /// Writes `bytes` from the start, cuts the file to their length and syncs, through the lock-owning handle. Blocking.
    ///
    /// # Errors
    ///
    /// The file cannot be written or synced.
    pub fn overwrite_blocking(&mut self, bytes: &[u8]) -> Result<(), FileError> {
        let path = &self.path;
        let file = self.lock.file_mut();
        file.seek(SeekFrom::Start(0)).map_err(|e| FileError::new(path, e))?;
        file.write_all(bytes).map_err(|e| FileError::new(path, e))?;
        file.set_len(bytes.len() as u64).map_err(|e| FileError::new(path, e))?;
        file.sync_data().map_err(|e| FileError::new(path, e))
    }

    /// Synchronous sibling of [`Self::try_exclusive`].
    pub fn try_exclusive_blocking(path: impl Into<PathBuf>) -> Result<Option<Self>, FileError> {
        let path = path.into();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| FileError::new(parent, e))?;
        }
        // Bounded: a mismatch reopens a fresh inode at once, and `None` on exhaustion reads as busy.
        for _ in 0..8 {
            let file = open_lock_file(&path).map_err(|e| FileError::new(&path, e))?;
            let Some(mut lock) = FileLock::try_exclusive(file).map_err(|e| FileError::new(&path, e))? else {
                return Ok(None);
            };
            if lock_matches_path(&mut lock, &path) {
                return Ok(Some(Self { lock, path }));
            }
            drop(lock);
        }
        Ok(None)
    }
}

// ── Codec wrappers ────────────────────────────────────────────────────────────

/// `serde_json` codec over [`LockedFile`]; an empty or unparseable file reads as `None` (kill-9 recovery).
pub struct LockedJsonFile<T> {
    inner: LockedFile,
    _marker: PhantomData<T>,
}

impl<T: serde::Serialize + serde::de::DeserializeOwned> LockedJsonFile<T> {
    /// Acquire an exclusive lock on `path`, creating it and its parents.
    pub async fn open_exclusive(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        let inner = LockedFile::open_exclusive(path).await?;
        Ok(Self {
            inner,
            _marker: PhantomData,
        })
    }

    /// [`Self::open_exclusive`] with a caller-supplied timeout.
    pub async fn open_exclusive_with_timeout(path: impl Into<PathBuf>, timeout: Duration) -> Result<Self, FileError> {
        let inner = LockedFile::open_exclusive_with_timeout(path, timeout).await?;
        Ok(Self {
            inner,
            _marker: PhantomData,
        })
    }

    /// Acquire a shared lock on `path`; `Ok(None)` if the file does not exist.
    pub async fn open_shared(path: impl Into<PathBuf>) -> Result<Option<Self>, FileError> {
        let maybe_inner = LockedFile::open_shared(path).await?;
        Ok(maybe_inner.map(|inner| Self {
            inner,
            _marker: PhantomData,
        }))
    }

    /// [`Self::open_shared`] with a caller-supplied timeout.
    pub async fn open_shared_with_timeout(
        path: impl Into<PathBuf>,
        timeout: Duration,
    ) -> Result<Option<Self>, FileError> {
        let maybe_inner = LockedFile::open_shared_with_timeout(path, timeout).await?;
        Ok(maybe_inner.map(|inner| Self {
            inner,
            _marker: PhantomData,
        }))
    }

    /// Read and parse under the lock; empty or unparseable is `Ok(None)`.
    pub async fn read(&mut self) -> Result<Option<T>, FileError> {
        let bytes = self.inner.read_bytes().await?;
        if bytes.is_empty() {
            return Ok(None);
        }
        match serde_json::from_slice::<T>(&bytes) {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                log::warn!(
                    "JSON file '{}' is unparseable ({error}) — treating as empty for recovery.",
                    self.inner.path().display()
                );
                Ok(None)
            }
        }
    }

    /// Write `value` as pretty-printed JSON in place.
    pub async fn write(&mut self, value: &T) -> crate::error::Result<()> {
        let bytes = serde_json::to_vec_pretty(value).map_err(SerializationError::from)?;
        Ok(self.inner.replace_bytes(&bytes).await?)
    }
}

/// `toml` codec over [`LockedFile`]; an empty or unparseable file reads as `None` (kill-9 recovery).
pub struct LockedTomlFile<T> {
    inner: LockedFile,
    _marker: PhantomData<T>,
}

impl<T: serde::Serialize + serde::de::DeserializeOwned> LockedTomlFile<T> {
    /// Acquire an exclusive lock on `path`, creating it and its parents.
    pub async fn open_exclusive(path: impl Into<PathBuf>) -> Result<Self, FileError> {
        let inner = LockedFile::open_exclusive(path).await?;
        Ok(Self {
            inner,
            _marker: PhantomData,
        })
    }

    /// [`Self::open_exclusive`] with a caller-supplied timeout.
    pub async fn open_exclusive_with_timeout(path: impl Into<PathBuf>, timeout: Duration) -> Result<Self, FileError> {
        let inner = LockedFile::open_exclusive_with_timeout(path, timeout).await?;
        Ok(Self {
            inner,
            _marker: PhantomData,
        })
    }

    /// Acquire a shared lock on `path`; `Ok(None)` if the file does not exist.
    pub async fn open_shared(path: impl Into<PathBuf>) -> Result<Option<Self>, FileError> {
        let maybe_inner = LockedFile::open_shared(path).await?;
        Ok(maybe_inner.map(|inner| Self {
            inner,
            _marker: PhantomData,
        }))
    }

    /// [`Self::open_shared`] with a caller-supplied timeout.
    pub async fn open_shared_with_timeout(
        path: impl Into<PathBuf>,
        timeout: Duration,
    ) -> Result<Option<Self>, FileError> {
        let maybe_inner = LockedFile::open_shared_with_timeout(path, timeout).await?;
        Ok(maybe_inner.map(|inner| Self {
            inner,
            _marker: PhantomData,
        }))
    }

    /// Read and parse under the lock; empty, invalid UTF-8 or unparseable is `Ok(None)`.
    pub async fn read(&mut self) -> Result<Option<T>, FileError> {
        let bytes = self.inner.read_bytes().await?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let text = match std::str::from_utf8(&bytes) {
            Ok(s) => s,
            Err(error) => {
                log::warn!(
                    "TOML file '{}' contains invalid UTF-8 ({error}) — treating as empty for recovery.",
                    self.inner.path().display()
                );
                return Ok(None);
            }
        };
        match toml::from_str::<T>(text) {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                log::warn!(
                    "TOML file '{}' is unparseable ({error}) — treating as empty for recovery.",
                    self.inner.path().display()
                );
                Ok(None)
            }
        }
    }

    /// Write `value` as TOML in place.
    pub async fn write(&mut self, value: &T) -> Result<(), FileError> {
        let text = toml::to_string(value).map_err(|e| FileError::new(self.inner.path(), std::io::Error::other(e)))?;
        self.inner.replace_bytes(text.as_bytes()).await
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests move fixtures by raw rename")]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    // ── LockedFile tests ──────────────────────────────────────────────────────

    // All tests that call read_bytes / replace_bytes use block_in_place, which
    // requires the multi-threaded Tokio runtime.

    #[tokio::test(flavor = "multi_thread")]
    async fn open_exclusive_acquires_and_replaces_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.lock");
        let mut locked = LockedFile::open_exclusive(&path).await.unwrap();
        locked.replace_bytes(b"hello world").await.unwrap();
        let bytes = locked.read_bytes().await.unwrap();
        assert_eq!(bytes, b"hello world");
    }

    #[tokio::test]
    async fn open_shared_returns_none_when_file_absent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nonexistent.lock");
        let result = LockedFile::open_shared(&path).await.unwrap();
        assert!(result.is_none(), "open_shared on absent file must return None");
    }

    // ── The file that is already there ────────────────────────────────────────

    #[test]
    fn an_existing_file_is_locked_and_never_created() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mark.json");
        let absent = LockedFile::try_existing_exclusive_blocking(&path).expect_err("nothing to lock");
        assert_eq!(absent.cause.kind(), std::io::ErrorKind::NotFound);
        assert!(!path.exists(), "a request for a lock must create nothing");
        assert!(LockedFile::try_existing_exclusive_blocking(dir.path()).is_err());

        std::fs::write(&path, b"").unwrap();
        let held = LockedFile::try_existing_exclusive_blocking(&path)
            .unwrap()
            .expect("free");
        assert!(LockedFile::try_existing_exclusive_blocking(&path).unwrap().is_none());
        drop(held);
        assert!(LockedFile::try_existing_exclusive_blocking(&path).unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::write(&target, b"untouched").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(LockedFile::try_existing_exclusive_blocking(&link).is_err());
    }

    #[test]
    fn overwrite_cuts_to_the_new_length_and_read_stops_at_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mark.json");
        std::fs::write(&path, b"a long first document").unwrap();
        let mut locked = LockedFile::try_existing_exclusive_blocking(&path)
            .unwrap()
            .expect("free");
        assert_eq!(locked.read_blocking(6).unwrap(), b"a long");
        locked.overwrite_blocking(b"short").unwrap();
        assert_eq!(locked.read_blocking(64).unwrap(), b"short");
    }

    // ── flock+unlink verify predicate (Codex Finding 6) ───────────────────────
    //
    // The lock guards against a concurrent holder (e.g. `ocx clean`'s temp
    // sweep) removing the lock file by path while another opener holds it,
    // leaving that opener on a dangling inode and the guarded directory exposed
    // as an orphan. `lock_matches_path` is the predicate that detects the
    // dangling/replaced case; these drive both of its outcomes directly.

    /// GREEN side: a freshly acquired lock's handle names the file at its path.
    ///
    /// Runs on Windows too, where it is also the cheapest check that acquiring
    /// did not *lose* the lock: `try_exclusive_blocking` calls the predicate
    /// before it returns, so by this line a duplicate handle has been made and
    /// dropped (see `lock_matches_path`).
    #[test]
    fn handle_matches_path_is_true_for_a_live_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.lock");
        let mut lock = LockedFile::try_exclusive_blocking(&path).unwrap().expect("acquire");
        assert!(lock.handle_matches_path(), "a live lock handle must match its own path");
    }

    /// RED side: once the lock file is unlinked (what a racing sweep does), the
    /// held handle points at a dangling inode and no longer matches the path.
    ///
    /// Stays Unix-gated for a named reason, not a generic one: `DeleteFileW` on
    /// a handle Rust still holds leaves the name in place as delete-pending
    /// rather than unlinking it, so the state this drives does not exist on
    /// Windows. Replacement there is a rename, covered below on both platforms.
    #[cfg(unix)]
    #[test]
    fn handle_matches_path_is_false_after_unlink() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gone.lock");
        let mut lock = LockedFile::try_exclusive_blocking(&path).unwrap().expect("acquire");
        std::fs::remove_file(&path).unwrap();
        assert!(
            !lock.handle_matches_path(),
            "an unlinked lock file must not match — the handle is now dangling"
        );
    }

    /// RED side: when a different file takes over the path, the stale handle
    /// must not match it.
    ///
    /// Replacement **by rename**, not by unlink-and-recreate: that is what
    /// `fs::write_private_file_atomic` does when `auth::store` publishes the docker
    /// config, so it is the case the predicate now has to catch. It is also the
    /// only executable form of the claim in `lock_matches_path`'s doc comment —
    /// that a rename over a target Rust holds open succeeds on Windows too,
    /// because std opens with `FILE_SHARE_DELETE`. If that were wrong, the
    /// `expect` below is where it says so, on the platform rather than in prose.
    #[test]
    fn handle_matches_path_is_false_after_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replaced.lock");
        let mut old = LockedFile::try_exclusive_blocking(&path).unwrap().expect("acquire");
        let fresh = dir.path().join("fresh");
        std::fs::write(&fresh, b"").unwrap();
        std::fs::rename(&fresh, &path).expect("rename over a target held open");
        assert!(
            !old.handle_matches_path(),
            "a replaced lock file must not match the stale handle"
        );
    }

    /// The verify-and-retry loop must still return `None` on genuine contention
    /// (a live holder in the same process), not spin or falsely re-acquire.
    ///
    /// The duplicate-drop detector. `lock_matches_path` hands the held file to
    /// `same_file::Handle` through a `try_clone`, and that duplicate is dropped
    /// on the way out of the first acquire above. If dropping it released the
    /// lock, the second acquire would succeed and this reds. Do not re-gate it:
    /// the failure mode it covers is a Windows one.
    #[test]
    fn try_exclusive_blocking_returns_none_under_contention() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("busy.lock");
        let _held = LockedFile::try_exclusive_blocking(&path)
            .unwrap()
            .expect("first holder");
        let second = LockedFile::try_exclusive_blocking(&path).unwrap();
        assert!(second.is_none(), "a contended try-lock must return None");
    }

    /// Leaves `path` delete-pending and returns the handle that keeps it so; every open of it then fails
    /// with `ERROR_ACCESS_DENIED` until that handle drops. std's `remove_file` unlinks at once on current
    /// NTFS, so it cannot plant this state.
    #[cfg(windows)]
    fn plant_delete_pending(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_GENERIC_READ};

        let waiter = std::fs::File::create(path).unwrap();
        let doomed = std::fs::OpenOptions::new()
            .access_mode(DELETE | FILE_GENERIC_READ)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(path)
            .unwrap();
        drop(doomed);
        let refused = std::fs::OpenOptions::new().read(true).open(path).unwrap_err();
        assert_eq!(
            refused.raw_os_error(),
            Some(5),
            "the planted file must be delete-pending"
        );
        waiter
    }

    #[cfg(windows)]
    fn release_after(waiter: std::fs::File, delay: Duration) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            #[expect(clippy::disallowed_methods, reason = "a test releasing a handle from a plain thread")]
            std::thread::sleep(delay);
            drop(waiter);
        })
    }

    #[cfg(windows)]
    #[test]
    fn open_exclusive_waits_out_a_delete_pending_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending-blocking.lock");
        let releaser = release_after(plant_delete_pending(&path), Duration::from_millis(150));
        let acquired = LockedFile::open_exclusive_blocking_with_timeout(&path, Duration::from_secs(10));
        releaser.join().unwrap();
        acquired.expect("a delete-pending lock file must be waited out, not reported as an I/O error");
    }

    #[cfg(windows)]
    #[test]
    fn try_exclusive_returns_promptly_on_a_delete_pending_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending-try.lock");
        let pending = plant_delete_pending(&path);
        let started = std::time::Instant::now();
        let acquired = LockedFile::try_exclusive_blocking(&path);
        let elapsed = started.elapsed();
        drop(pending);
        assert!(
            !matches!(acquired, Ok(Some(_))),
            "a delete-pending name is busy to a try-lock, not acquired"
        );
        assert!(
            elapsed < Duration::from_millis(500),
            "a try-lock must not sleep, took {elapsed:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn open_exclusive_never_outlasts_its_timeout_on_a_delete_pending_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending-timeout.lock");
        let pending = plant_delete_pending(&path);
        let started = std::time::Instant::now();
        let acquired = LockedFile::open_exclusive_blocking_with_timeout(&path, Duration::from_millis(100));
        let elapsed = started.elapsed();
        drop(pending);
        let error = acquired.expect_err("the name is still delete-pending when the timeout passes");
        assert_eq!(error.cause.raw_os_error(), Some(5), "the last open error must surface");
        assert!(
            elapsed < Duration::from_millis(500),
            "a 100 ms timeout must not wait out the retry schedule, took {elapsed:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn replace_bytes_truncates_then_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.lock");
        let mut locked = LockedFile::open_exclusive(&path).await.unwrap();
        // Write 1KB first.
        locked.replace_bytes(&[b'x'; 1024]).await.unwrap();
        // Replace with 100B.
        locked.replace_bytes(&[b'y'; 100]).await.unwrap();
        let bytes = locked.read_bytes().await.unwrap();
        assert_eq!(
            bytes.len(),
            100,
            "file must be exactly 100 bytes after truncate-then-write"
        );
        assert!(bytes.iter().all(|&b| b == b'y'), "all bytes must be 'y'");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn read_bytes_returns_empty_for_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.lock");
        let mut locked = LockedFile::open_exclusive(&path).await.unwrap();
        let bytes = locked.read_bytes().await.unwrap();
        assert!(bytes.is_empty(), "freshly created file must read back as empty");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn concurrent_open_exclusive_serialises() {
        let dir = tempfile::tempdir().unwrap();
        let path = Arc::new(dir.path().join("test.lock"));

        let first = LockedFile::open_exclusive((*path).clone()).await.unwrap();

        let path_clone = path.clone();
        let second_fut = tokio::spawn(async move { LockedFile::open_exclusive((*path_clone).clone()).await });

        // Give the second future a chance to run; it must still be blocked.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !second_fut.is_finished(),
            "second exclusive open must block behind first"
        );

        drop(first);
        second_fut.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn concurrent_open_shared_coexist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.lock");
        // Create the file first so shared opens can find it.
        {
            let mut writer = LockedFile::open_exclusive(&path).await.unwrap();
            writer.replace_bytes(b"data").await.unwrap();
        }

        let guard_a = LockedFile::open_shared(&path).await.unwrap();
        let guard_b = LockedFile::open_shared(&path).await.unwrap();
        assert!(guard_a.is_some(), "first shared open must succeed");
        assert!(guard_b.is_some(), "second shared open must succeed concurrently");
        drop(guard_a);
        drop(guard_b);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn try_exclusive_returns_none_when_contended() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.lock");

        // Hold exclusive lock with first handle.
        let first = LockedFile::open_exclusive(&path).await.unwrap();

        // Non-blocking try must fail while first is held.
        let second = LockedFile::try_exclusive(&path).await.unwrap();
        assert!(second.is_none(), "try_exclusive must return None when contended");

        drop(first);
    }

    // ── LockedJsonFile tests ──────────────────────────────────────────────────

    #[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq)]
    struct JsonData {
        name: String,
        value: i64,
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_json_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        let original = JsonData {
            name: "hello".to_string(),
            value: 42,
        };

        let mut locked: LockedJsonFile<JsonData> = LockedJsonFile::open_exclusive(&path).await.unwrap();
        locked.write(&original).await.unwrap();
        let read_back = locked.read().await.unwrap();
        assert_eq!(read_back, Some(original));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_json_file_empty_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        let mut locked: LockedJsonFile<JsonData> = LockedJsonFile::open_exclusive(&path).await.unwrap();
        let result = locked.read().await.unwrap();
        assert!(result.is_none(), "empty file must return None");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_json_file_unparseable_recovers_empty_with_warn() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        // Write corrupt content directly to the file.
        std::fs::write(&path, b"not valid json { garbage").unwrap();

        let mut locked: LockedJsonFile<JsonData> = LockedJsonFile::open_exclusive(&path).await.unwrap();
        let result = locked.read().await.unwrap();
        // Must recover to Ok(None) + log warn (not error/panic).
        assert!(result.is_none(), "corrupt JSON must recover to None");
    }

    // ── LockedTomlFile tests ──────────────────────────────────────────────────

    #[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq)]
    struct TomlData {
        name: String,
        count: u32,
        tags: Vec<String>,
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_toml_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = TomlData {
            name: "test".to_string(),
            count: 99,
            tags: vec!["a".to_string(), "b".to_string()],
        };

        let mut locked: LockedTomlFile<TomlData> = LockedTomlFile::open_exclusive(&path).await.unwrap();
        locked.write(&original).await.unwrap();
        let read_back = locked.read().await.unwrap();
        assert_eq!(read_back, Some(original));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_toml_file_empty_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut locked: LockedTomlFile<TomlData> = LockedTomlFile::open_exclusive(&path).await.unwrap();
        let result = locked.read().await.unwrap();
        assert!(result.is_none(), "empty file must return None");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_toml_file_unparseable_recovers_empty_with_warn() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // Write corrupt content directly.
        std::fs::write(&path, b"[broken toml {\n  not = valid").unwrap();

        let mut locked: LockedTomlFile<TomlData> = LockedTomlFile::open_exclusive(&path).await.unwrap();
        let result = locked.read().await.unwrap();
        assert!(result.is_none(), "corrupt TOML must recover to None");
    }

    // ── HashMap codec tests (additional coverage) ─────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn locked_json_file_hashmap_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("map.json");

        let mut map = HashMap::<String, String>::new();
        map.insert("key1".to_string(), "value1".to_string());
        map.insert("key2".to_string(), "value2".to_string());

        let mut locked: LockedJsonFile<HashMap<String, String>> = LockedJsonFile::open_exclusive(&path).await.unwrap();
        locked.write(&map).await.unwrap();
        let read_back = locked.read().await.unwrap();
        assert_eq!(read_back, Some(map));
    }

    // ── Windows cfg-gated tests ───────────────────────────────────────────────

    #[cfg(target_os = "windows")]
    mod windows {
        use super::*;
        use crate::fs::file_lock::FileLock;

        /// On Windows `FileLock` takes an advisory byte-range lock
        /// (`LockFileEx`). That lock does NOT prevent a second *open* of the
        /// same path: a raw `OpenOptions::open` still succeeds, handing the
        /// caller an unlocked handle that bypasses the advisory lock. This is
        /// exactly why callers must go through `LockedFile` (which owns the one
        /// lock-bearing handle) instead of opening the file directly.
        ///
        /// The lock itself is still genuinely exclusive: a second
        /// `try_exclusive` on the freshly opened handle reports contention
        /// rather than acquiring.
        #[test]
        fn second_raw_open_succeeds_but_lock_stays_exclusive() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("test.lock");
            // Create the file.
            std::fs::File::create(&path).unwrap();
            let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
            let _lock = FileLock::try_exclusive(file).unwrap().expect("acquired exclusive");

            // A second raw open succeeds — the advisory lock does not block opens.
            let second = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .expect("second raw open must succeed despite the advisory lock");

            // But the lock is still exclusive: locking the second handle is contended.
            let contended = FileLock::try_exclusive(second).unwrap();
            assert!(
                contended.is_none(),
                "second try_exclusive must observe contention while the first lock is held"
            );
        }

        /// Demonstrates that `replace_bytes` via the lock-owning handle does
        /// not hit `ERROR_LOCK_VIOLATION` even after many sequential rewrites.
        #[tokio::test(flavor = "multi_thread")]
        async fn replace_bytes_via_locked_handle_succeeds() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("test.lock");
            let mut locked = LockedFile::open_exclusive(&path).await.unwrap();
            for i in 0u32..100 {
                locked
                    .replace_bytes(format!("iteration {i}").as_bytes())
                    .await
                    .expect("replace_bytes must succeed on lock-owning handle");
            }
            let bytes = locked.read_bytes().await.unwrap();
            assert_eq!(bytes, b"iteration 99");
        }
    }
}
