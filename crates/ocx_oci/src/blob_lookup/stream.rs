// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The ordered walk over every source of one blob, driven by a caller that verifies what it is handed.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::Digest;

use super::writer::{BlobCacheDir, refuse_symlinks};
use super::{BlobLookup, LookupError, blob_data_path, registry_slug_is_safe};

/// Which source answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupOrigin {
    /// The blob directory at this position in the lookup's list.
    Dir(usize),
    Cache,
}

/// An opened, unverified `data` file.
#[derive(Debug)]
pub struct LookupStream {
    pub origin: LookupOrigin,
    pub reader: tokio::fs::File,
    pub size: u64,
}

/// Who a `data` file was when it was opened: a replacement published since has another identity.
///
/// Unix goes by the file number alone: a replacement is a new file, and a reused number costs one more download. Size
/// and time are no help on SMB, where the first open of a file another machine changed can still report the old ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileIdentity {
    #[cfg(unix)]
    inode: (u64, u64),
    #[cfg(not(unix))]
    size_and_time: (u64, Option<std::time::SystemTime>),
}

impl FileIdentity {
    pub(super) fn of(metadata: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Self {
            #[cfg(unix)]
            inode: (metadata.dev(), metadata.ino()),
            #[cfg(not(unix))]
            size_and_time: (metadata.len(), metadata.modified().ok()),
        }
    }
}

/// How far an entry's time may be from this machine's clock, either way, before a hit sets it again.
const USE_RECORDED_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);

/// Marks the cache entry at `path`, open as `file`, as just used; returns the metadata it has afterwards.
///
/// A failure is silent: the entry then only looks older than it is.
fn record_use(file: &File, path: &Path, metadata: Metadata) -> Metadata {
    let Ok(modified) = metadata.modified() else {
        return metadata;
    };
    let distance = super::local_now()
        .duration_since(modified)
        .unwrap_or_else(|ahead| ahead.duration());
    if distance <= USE_RECORDED_WITHIN {
        return metadata;
    }
    // A Windows handle opened for reading may not set times.
    #[cfg(windows)]
    let writable = {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        std::fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    };
    #[cfg(windows)]
    let touched = writable.and_then(|writable| ocx_util::fs::touch_now(&writable));
    #[cfg(not(windows))]
    let touched = ocx_util::fs::touch_now(file);
    match touched {
        // Read again: where a file is known by its time, a later removal compares against the new one.
        Ok(()) => file.metadata().unwrap_or(metadata),
        Err(error) => {
            log::debug!("could not record the use of '{}': {error}", path.display());
            metadata
        }
    }
}

/// [`record_use`] for the cache entry at `path`, which the caller has not open; a link is left alone. Blocking.
pub(super) fn record_use_at(path: &Path) {
    if let Ok(Some((file, metadata))) = ocx_util::fs::open_regular_no_follow(path) {
        record_use(&file, path, metadata);
    }
}

/// What a walk found once every source was tried without a clean copy and no directory held a bad one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkEnd {
    /// Cache entries removed after failing verification, counted for the caller's message.
    pub discarded_cache_entries: usize,
}

/// One blob's walk: blob directories in list order, then the cache.
///
/// The caller reads and verifies each stream, then either returns or calls [`reject`](Self::reject) and asks for
/// the next. A bad directory copy is remembered, so exhausting the sources is the 65 verdict rather than "absent";
/// a bad cache entry is removed and is only a miss.
#[derive(Debug)]
pub struct LookupWalk<'a> {
    lookup: &'a BlobLookup,
    registry: String,
    digest: Digest,
    next: usize,
    /// A longer cache entry is not offered.
    limit: u64,
    bad_dir_copies: usize,
    last_bad_dir_copy: Option<PathBuf>,
    /// The copy most recently offered; a rejection removes that copy and nothing newer.
    offered: Option<FileIdentity>,
    discarded_cache_entries: usize,
}

impl<'a> LookupWalk<'a> {
    pub(super) fn new(lookup: &'a BlobLookup, registry: &str, digest: &Digest) -> Self {
        Self {
            lookup,
            registry: registry.to_string(),
            digest: digest.clone(),
            next: 0,
            limit: u64::MAX,
            bad_dir_copies: 0,
            last_bad_dir_copy: None,
            offered: None,
            discarded_cache_entries: 0,
        }
    }

    /// Skips a cache entry longer than `limit`, with a warning, and leaves it in place: the caller reads no further
    /// than the size a manifest states, and a manifest that states too little must not cost a good entry.
    pub fn at_most(mut self, limit: u64) -> Self {
        self.limit = limit;
        self
    }

    /// The next source holding a regular `data` file, unverified; `None` once every source was offered.
    ///
    /// # Errors
    ///
    /// A source that exists but cannot be opened.
    pub async fn next_source(&mut self) -> Result<Option<LookupStream>, LookupError> {
        let total = self.lookup.dirs().len() + usize::from(self.lookup.cache().is_some());
        if !registry_slug_is_safe(&self.registry) {
            self.next = total;
        }
        while self.next < total {
            let position = self.next;
            self.next += 1;
            let (origin, root) = match self.lookup.dirs().get(position) {
                Some(dir) => (LookupOrigin::Dir(position), dir.clone()),
                None => match self.lookup.cache() {
                    Some(cache) => (LookupOrigin::Cache, cache.root().to_path_buf()),
                    None => continue,
                },
            };
            let path = blob_data_path(&root, &self.registry, &self.digest);
            // Home and `--blob-dir` follow links (operator-provided, digest-verified); ocx writes the cache, which may be shared.
            let cache = self.lookup.cache().filter(|_| origin == LookupOrigin::Cache);
            if let Some(cache) = cache {
                if !BlobCacheDir::holds_registry(&self.registry) {
                    continue;
                }
                if let Err(error) = refuse_symlinks(&root, &path) {
                    cache.warn_unreadable(&self.registry, &self.digest, &error);
                    continue;
                }
            }
            #[cfg(test)]
            if let Some(act) = BEFORE_OPEN.get() {
                act(&path);
            }
            let opened = {
                let path = path.clone();
                let record = cache.is_some_and(|cache| !cache.read_only);
                let limit = self.limit;
                let shared = cache.is_some();
                tokio::task::spawn_blocking(move || {
                    // A link swapped into the cache after the walk above must not pass its target's time on.
                    let opened = if shared {
                        ocx_util::fs::open_regular_no_follow(&path)?
                    } else {
                        ocx_util::fs::open_regular(&path)?
                    };
                    Ok(opened.map(|(file, metadata)| {
                        // An entry too long to be offered is not used.
                        let metadata = if record && metadata.len() <= limit {
                            record_use(&file, &path, metadata)
                        } else {
                            metadata
                        };
                        (file, metadata)
                    }))
                })
                .await
            };
            let opened = opened.map_err(|join| LookupError::Io {
                path: path.clone(),
                source: std::io::Error::other(join),
            })?;
            let opened = match opened.map_err(|source| LookupError::Io {
                path: path.clone(),
                source,
            }) {
                Ok(opened) => opened,
                // Only the cache is tolerant: the home and a blob directory keep their errors.
                Err(error) => match cache {
                    Some(cache) => {
                        cache.warn_unreadable(&self.registry, &self.digest, &error);
                        continue;
                    }
                    None => return Err(error),
                },
            };
            match opened {
                Some((file, metadata)) => {
                    if let Some(cache) = cache
                        && metadata.len() > self.limit
                    {
                        cache.warn_entry(
                            &self.digest,
                            &format_args!(
                                "skipping cached blob {}: longer than the expected {} bytes",
                                self.digest, self.limit
                            ),
                        );
                        continue;
                    }
                    self.offered = Some(FileIdentity::of(&metadata));
                    return Ok(Some(LookupStream {
                        origin,
                        reader: tokio::fs::File::from_std(file),
                        size: metadata.len(),
                    }));
                }
                None => match cache {
                    Some(cache) => {
                        if tokio::fs::symlink_metadata(&path).await.is_ok() {
                            cache.warn_entry(
                                &self.digest,
                                &format_args!("skipping cached blob {}: not a regular file", self.digest),
                            );
                        }
                    }
                    None => self.lookup.warn_if_missing_dir(&root).await,
                },
            }
        }
        Ok(None)
    }

    /// Records that the stream from `origin` failed verification or ended short.
    ///
    /// A directory copy is remembered; a cache entry is removed (one warning) and counted, or only warned about
    /// when the cache is read-only.
    pub async fn reject(&mut self, origin: LookupOrigin) {
        match origin {
            LookupOrigin::Dir(position) => {
                self.bad_dir_copies += 1;
                if let Some(dir) = self.lookup.dirs().get(position) {
                    let path = blob_data_path(dir, &self.registry, &self.digest);
                    log::warn!("blob '{}' in a blob directory failed verification", path.display());
                    self.last_bad_dir_copy = Some(path);
                }
            }
            LookupOrigin::Cache => {
                if let Some(cache) = self.lookup.cache() {
                    if cache.read_only {
                        cache.warn_entry(
                            &self.digest,
                            &format_args!(
                                "cached blob {} in '{}' failed verification; it stays there",
                                self.digest,
                                cache.root().display()
                            ),
                        );
                        return;
                    }
                    self.discarded_cache_entries += 1;
                    cache.warn_entry(
                        &self.digest,
                        &format_args!(
                            "discarding cached blob {} from '{}'",
                            self.digest,
                            cache.root().display()
                        ),
                    );
                    if let Err(error) = cache
                        .remove_if(&self.registry, &self.digest, self.offered.as_ref())
                        .await
                    {
                        log::debug!("could not remove the bad cache entry: {error}");
                    }
                }
            }
        }
    }

    /// Records that the stream from `origin` failed with `error` before its end, which says nothing about its bytes.
    ///
    /// A cache entry stays, with one warning; a directory copy counts as [`reject`](Self::reject) does.
    pub async fn unreadable(&mut self, origin: LookupOrigin, error: &std::io::Error) {
        match (origin, self.lookup.cache()) {
            (LookupOrigin::Cache, Some(cache)) => cache.warn_entry(
                &self.digest,
                &format_args!("skipping cached blob {}: {error}", self.digest),
            ),
            _ => {
                log::warn!("could not read blob {} from {origin:?}: {error}", self.digest);
                self.reject(origin).await;
            }
        }
    }

    /// The verdict once [`next_source`](Self::next_source) returned `None`.
    ///
    /// # Errors
    ///
    /// [`LookupError::DigestMismatch`] when any blob directory held a bad copy.
    pub fn exhausted(&self) -> Result<WalkEnd, LookupError> {
        if self.bad_dir_copies > 0 {
            return Err(LookupError::DigestMismatch {
                path: self.last_bad_dir_copy.clone().unwrap_or_default(),
                expected: self.digest.to_string(),
                actual: "unverified content".to_string(),
            });
        }
        Ok(WalkEnd {
            discarded_cache_entries: self.discarded_cache_entries,
        })
    }
}

#[cfg(test)]
thread_local! {
    /// What a test on this thread does between the look at the path and the open.
    static BEFORE_OPEN: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use super::super::test_support::{put_blob, put_blob_as, sha256};
    use super::super::{BlobLookup, blob_data_path};
    use super::{BlobCacheDir, LookupOrigin};

    const REG: &str = "registry.test";
    const HOUR: Duration = Duration::from_secs(60 * 60);
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn set_modified(path: &Path, time: SystemTime) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    }

    fn modified(path: &Path) -> SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    /// Whether a hit on a cache entry stamped `stamp` moves its time to the present.
    async fn hit_refreshes(stamp: SystemTime) -> bool {
        let cache = tempfile::tempdir().unwrap();
        let digest = put_blob(cache.path(), REG, b"payload");
        let data = blob_data_path(cache.path(), REG, &digest);
        set_modified(&data, stamp);
        let stamp = modified(&data);
        let lookup = BlobLookup::new(Vec::new(), Some(BlobCacheDir::at(cache.path().to_path_buf())));
        lookup.open_stream(REG, &digest).await.unwrap().expect("a hit");
        let after = modified(&data);
        if after == stamp {
            return false;
        }
        let off = SystemTime::now().duration_since(after).unwrap_or_else(|e| e.duration());
        assert!(off < HOUR, "refreshed to the present, not {off:?} away");
        true
    }

    #[tokio::test]
    async fn a_hit_refreshes_an_entry_older_than_a_day() {
        let _env = ocx_env::overrides::lock();
        assert!(hit_refreshes(SystemTime::now() - 2 * DAY).await);
    }

    #[tokio::test]
    async fn a_hit_leaves_an_hour_old_entry() {
        let _env = ocx_env::overrides::lock();
        assert!(!hit_refreshes(SystemTime::now() - HOUR).await);
    }

    #[tokio::test]
    async fn a_hit_refreshes_an_entry_dated_in_the_future() {
        let _env = ocx_env::overrides::lock();
        assert!(hit_refreshes(SystemTime::now() + 10 * DAY).await);
    }

    #[tokio::test]
    async fn a_hit_under_a_clock_30_days_behind_refreshes_a_fresh_entry() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::__OCX_TESTING_CACHE_CLOCK_OFFSET, "-2592000");
        assert!(hit_refreshes(SystemTime::now() - HOUR).await);
    }

    /// An install that fetched what the cache already holds uses the entry as much as one that read it.
    #[tokio::test]
    async fn a_write_refreshes_an_entry_already_there() {
        let _env = ocx_env::overrides::lock();
        let root = tempfile::tempdir().unwrap();
        let digest = put_blob(root.path(), REG, b"payload");
        let data = blob_data_path(root.path(), REG, &digest);
        set_modified(&data, SystemTime::now() - 2 * DAY);
        let cache = BlobCacheDir::at(root.path().to_path_buf());

        cache.write_verified(REG, &digest, b"payload").await.unwrap();

        let off = SystemTime::now()
            .duration_since(modified(&data))
            .unwrap_or_else(|e| e.duration());
        assert!(off < HOUR, "{off:?}");
    }

    #[tokio::test]
    async fn a_bad_entry_that_was_refreshed_is_still_removed() {
        let _env = ocx_env::overrides::lock();
        let cache = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        put_blob_as(cache.path(), REG, &digest, b"tampered");
        let data = blob_data_path(cache.path(), REG, &digest);
        set_modified(&data, SystemTime::now() - 2 * DAY);
        let lookup = BlobLookup::new(Vec::new(), Some(BlobCacheDir::at(cache.path().to_path_buf())));

        assert!(lookup.read_metadata(REG, &digest, 1024).await.unwrap().is_none());
        assert!(!data.exists(), "the refresh must not look like a replacement");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_swapped_into_the_cache_keeps_its_target_s_time() {
        let _env = ocx_env::overrides::lock();
        let cache = tempfile::tempdir().unwrap();
        let digest = put_blob(cache.path(), REG, b"payload");
        let target = blob_data_path(cache.path(), REG, &digest).with_file_name("target");
        std::fs::write(&target, b"payload").unwrap();
        set_modified(&target, SystemTime::now() - 2 * DAY);
        let stamp = modified(&target);
        let lookup = BlobLookup::new(Vec::new(), Some(BlobCacheDir::at(cache.path().to_path_buf())));
        super::BEFORE_OPEN.set(Some(|data| {
            std::fs::remove_file(data).unwrap();
            std::os::unix::fs::symlink(data.with_file_name("target"), data).unwrap();
        }));

        let stream = lookup.open_stream(REG, &digest).await;
        super::BEFORE_OPEN.set(None);

        assert!(stream.unwrap().is_none(), "a link is not offered");
        assert_eq!(modified(&target), stamp);
    }

    #[tokio::test]
    async fn a_blob_directory_copy_that_cannot_be_read_is_a_bad_copy() {
        let dir = tempfile::tempdir().unwrap();
        let digest = put_blob(dir.path(), REG, b"payload");
        let lookup = BlobLookup::new(vec![dir.path().to_path_buf()], None);
        let mut walk = lookup.walk(REG, &digest);
        let stream = walk.next_source().await.unwrap().expect("a hit");

        walk.unreadable(stream.origin, &std::io::Error::other("stale file handle"))
            .await;

        assert!(walk.next_source().await.unwrap().is_none());
        assert!(walk.exhausted().is_err());
    }

    #[tokio::test]
    async fn a_blob_directory_keeps_its_times() {
        let _env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().unwrap();
        let digest = put_blob(dir.path(), REG, b"payload");
        let data = blob_data_path(dir.path(), REG, &digest);
        set_modified(&data, SystemTime::now() - 2 * DAY);
        let stamp = modified(&data);
        let lookup = BlobLookup::new(vec![dir.path().to_path_buf()], None);

        let stream = lookup.open_stream(REG, &digest).await.unwrap().expect("a hit");
        assert_eq!(stream.origin, LookupOrigin::Dir(0));
        assert_eq!(modified(&data), stamp);
    }
}
