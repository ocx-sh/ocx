// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The concurrency-safe CAS writer behind a blob directory or cache: hash while writing, verify, publish atomically.
//!
//! Temp file in `<root>/.tmp/`, `sync_data`, a symlink-ancestor check before each `create_dir_all`, then a
//! no-clobber publish. A racing writer that lost re-verifies the winner; the occupant is verified before it counts
//! as present, so a planted or corrupt file never short-circuits a write.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ocx_util::fs::PersistOutcome;

use crate::Digest;
use crate::copy::MAX_COPIED_BLOB_BYTES;
use crate::digest::DigestHasher;

use super::export_marker::{self, ExportMarker, ExportMarkerError};
use super::stream::FileIdentity;
use super::{LookupError, blob_dir_path, registry_slug_is_safe};

/// Staging directory under a root; never a registry slug, never read.
pub(super) const TMP_DIR: &str = ".tmp";

/// What one write did to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    Written,
    /// A corrupt occupant was replaced.
    Replaced,
    /// A verified copy was already there; nothing was written.
    AlreadyPresent,
    /// The cache could not take the blob; the cache was warned about, the caller goes on without a copy.
    Skipped,
}

/// What a blob directory's `data` file holds right now.
enum Occupant {
    Absent,
    Verified,
    /// Present but not the expected bytes, or not a regular file.
    Corrupt,
}

enum State {
    /// A verified copy exists; the bytes written are discarded.
    Present,
    /// A cache that is not written: the bytes are dropped.
    Discard,
    Staging {
        temp: tempfile::NamedTempFile,
        hasher: Box<DigestHasher>,
        replace: bool,
    },
}

/// A streaming writer for one blob; see the module doc for the protocol.
pub struct BlobWriter {
    root: PathBuf,
    registry: String,
    digest: Digest,
    state: State,
    /// Set for a cache write, where a failed publish is a warning and never an error.
    cache: Option<BlobCacheDir>,
}

impl std::fmt::Debug for BlobWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlobWriter")
            .field("root", &self.root)
            .field("registry", &self.registry)
            .field("digest", &self.digest)
            .finish_non_exhaustive()
    }
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> LookupError + '_ {
    |source| LookupError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn unusable_registry(root: &Path, registry: &str) -> LookupError {
    LookupError::Io {
        path: root.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("registry '{registry}' has no usable directory name"),
        ),
    }
}

/// Refuses `path` when it, or any ancestor from `root` down, is a symlink; `root`'s own parent and above are trusted.
pub(super) fn refuse_symlinks(root: &Path, path: &Path) -> Result<(), LookupError> {
    ocx_util::fs::refuse_if_symlink_in_path_sync(path, root.parent()).map_err(|error| LookupError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(error),
    })
}

/// A temp file in `dir` whose final mode is the umask default, never the private tempfile default.
pub(super) fn umask_temp_in(dir: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    #[cfg_attr(not(unix), allow(unused_mut))] // the mode is set on unix only
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    builder.tempfile_in(dir)
}

/// Hashes the `data` file of `dir` against `digest`. `size` is the blob's length where the caller knows it.
fn inspect_occupant(dir: &Path, digest: &Digest, size: Option<u64>) -> Result<Occupant, LookupError> {
    let data = dir.join("data");
    let Some((file, metadata)) = ocx_util::fs::open_regular(&data).map_err(io_error(&data))? else {
        return Ok(if std::fs::symlink_metadata(&data).is_ok() {
            Occupant::Corrupt
        } else {
            Occupant::Absent
        });
    };
    // Never hashed to the end: a planted sparse file of any length would stall every write of this blob.
    let limit = size.unwrap_or(MAX_COPIED_BLOB_BYTES);
    if metadata.len() > limit || size.is_some_and(|size| metadata.len() != size) {
        return Ok(Occupant::Corrupt);
    }
    // The file can grow after the stat.
    let mut file = file.take(limit.saturating_add(1));
    let mut hasher = DigestHasher::new(digest.algorithm());
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(io_error(&data))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(if hasher.finalize() == *digest {
        Occupant::Verified
    } else {
        Occupant::Corrupt
    })
}

/// Refuses a write when the sibling `digest` file names a different full digest: the shard path is another blob's.
fn refuse_foreign_shard(dir: &Path, digest: &Digest) -> Result<(), LookupError> {
    let Ok(bytes) = ocx_util::fs::read_bounded(&dir.join("digest"), 256) else {
        return Ok(());
    };
    let named = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| Digest::try_from(text.trim()).ok());
    match named {
        Some(existing) if existing != *digest => Err(LookupError::ShardCollision {
            path: dir.to_path_buf(),
            existing: existing.to_string(),
            digest: digest.to_string(),
        }),
        _ => Ok(()),
    }
}

/// The staging temp under `root`, after the ancestor check and with the staging directory present.
fn new_temp(root: &Path) -> Result<tempfile::NamedTempFile, LookupError> {
    let tmp_dir = root.join(TMP_DIR);
    refuse_symlinks(root, &tmp_dir)?;
    std::fs::create_dir_all(&tmp_dir).map_err(io_error(&tmp_dir))?;
    umask_temp_in(&tmp_dir).map_err(io_error(&tmp_dir))
}

impl BlobWriter {
    /// Starts a write of `digest` under `root` for `registry`; `size` is the blob's length where the caller knows it.
    ///
    /// # Errors
    ///
    /// Disk failure creating the temp directory, or a symlinked ancestor; [`LookupError::ShardCollision`] when the
    /// shard path belongs to another digest.
    pub fn root_for(root: &Path, registry: &str, digest: &Digest, size: Option<u64>) -> Result<Self, LookupError> {
        if !registry_slug_is_safe(registry) {
            return Err(unusable_registry(root, registry));
        }
        let dir = blob_dir_path(root, registry, digest);
        refuse_symlinks(root, &dir)?;
        let replace = match inspect_occupant(&dir, digest, size)? {
            Occupant::Verified => {
                return Ok(Self::new(root, registry, digest, State::Present));
            }
            Occupant::Corrupt => {
                refuse_foreign_shard(&dir, digest)?;
                true
            }
            Occupant::Absent => false,
        };
        let state = State::Staging {
            temp: new_temp(root)?,
            hasher: Box::new(DigestHasher::new(digest.algorithm())),
            replace,
        };
        Ok(Self::new(root, registry, digest, state))
    }

    fn new(root: &Path, registry: &str, digest: &Digest, state: State) -> Self {
        Self {
            root: root.to_path_buf(),
            registry: registry.to_string(),
            digest: digest.clone(),
            state,
            cache: None,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether a verified copy already occupies the destination, so no byte needs writing.
    pub fn is_present(&self) -> bool {
        matches!(self.state, State::Present)
    }

    pub fn registry(&self) -> &str {
        &self.registry
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }

    /// Appends `bytes` to the temp file and the running hash. Blocking.
    ///
    /// # Errors
    ///
    /// Disk failure. A cache write never fails: it warns, drops its temp file and discards the rest.
    pub fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let written = match &mut self.state {
            State::Present | State::Discard => Ok(()),
            State::Staging { temp, hasher, .. } => {
                hasher.update(bytes);
                temp.as_file_mut().write_all(bytes)
            }
        };
        match (written, &self.cache) {
            (Err(source), Some(cache)) => {
                let error = LookupError::Io {
                    path: self.root.clone(),
                    source,
                };
                cache.warn_not_written(&self.registry, &self.digest, &error);
                // Never published: a partial temp file goes with the staging state.
                self.state = State::Discard;
                Ok(())
            }
            (written, _) => written,
        }
    }

    /// Verifies the hash and publishes the blob. A mismatch deletes the temp file. Blocking.
    ///
    /// # Errors
    ///
    /// [`LookupError::DigestMismatch`], [`LookupError::ShardCollision`], else I/O.
    pub fn finish(mut self) -> Result<WriteOutcome, LookupError> {
        let (cache, registry, digest) = (self.cache.take(), self.registry.clone(), self.digest.clone());
        match (self.publish(), cache) {
            (Err(error @ LookupError::Io { .. }), Some(cache)) => {
                cache.warn_not_written(&registry, &digest, &error);
                Ok(WriteOutcome::Skipped)
            }
            (result, _) => result,
        }
    }

    fn publish(self) -> Result<WriteOutcome, LookupError> {
        let (temp, hasher, replace) = match self.state {
            State::Staging { temp, hasher, replace } => (temp, hasher, replace),
            State::Present => return Ok(WriteOutcome::AlreadyPresent),
            State::Discard => return Ok(WriteOutcome::Skipped),
        };
        let dir = blob_dir_path(&self.root, &self.registry, &self.digest);
        let data = dir.join("data");
        let actual = hasher.finalize();
        if actual != self.digest {
            return Err(LookupError::DigestMismatch {
                path: data,
                expected: self.digest.to_string(),
                actual: actual.to_string(),
            });
        }
        temp.as_file().sync_data().map_err(io_error(&data))?;
        // What was just hashed: the only length a good occupant can have.
        let size = temp.as_file().metadata().map_err(io_error(&data))?.len();
        refuse_symlinks(&self.root, &dir)?;
        std::fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        // The recovery file lands before `data`, so a failure here leaves nothing published. Only the collision
        // check reads it and accepts a missing one; a prune between the two steps can leave `data` without it.
        refuse_foreign_shard(&dir, &self.digest)?;
        write_digest_file(&self.root, &dir, &self.digest)?;

        if replace {
            return publish_replacing(temp, &dir, &self.digest, size);
        }
        publish_noclobber(temp, &dir, &self.digest, size, &mut inspect_occupant)
    }
}

/// [`inspect_occupant`], injectable so a test can make the occupant vanish.
type Inspect<'a> = dyn FnMut(&Path, &Digest, Option<u64>) -> Result<Occupant, LookupError> + 'a;

/// Publishes without clobbering, retrying while the occupant a refused publish collided with keeps vanishing.
fn publish_noclobber(
    mut temp: tempfile::NamedTempFile,
    dir: &Path,
    digest: &Digest,
    size: u64,
    inspect: &mut Inspect<'_>,
) -> Result<WriteOutcome, LookupError> {
    let data = dir.join("data");
    for _ in 0..PUBLISH_ATTEMPTS {
        match ocx_util::fs::persist_temp_file_noclobber(temp, &data).map_err(io_error(&data))? {
            PersistOutcome::Published => return Ok(WriteOutcome::Written),
            PersistOutcome::Occupied(back) => match inspect(dir, digest, Some(size))? {
                Occupant::Verified => return Ok(WriteOutcome::AlreadyPresent),
                Occupant::Corrupt => {
                    refuse_foreign_shard(dir, digest)?;
                    return publish_replacing(back, dir, digest, size);
                }
                // The occupant was removed between the refused publish and the look: publish again.
                Occupant::Absent => temp = back,
            },
        }
    }
    Err(LookupError::Io {
        path: data,
        source: std::io::Error::other("blob kept vanishing while it was being published"),
    })
}

/// How often a publish retries after the occupant it collided with disappeared.
const PUBLISH_ATTEMPTS: usize = 4;

/// Replaces a corrupt occupant; a failed replace is still success when the target now verifies.
fn publish_replacing(
    temp: tempfile::NamedTempFile,
    dir: &Path,
    digest: &Digest,
    size: u64,
) -> Result<WriteOutcome, LookupError> {
    let data = dir.join("data");
    match ocx_util::fs::persist_temp_file(temp, &data) {
        Ok(()) => Ok(WriteOutcome::Replaced),
        Err(error) => match inspect_occupant(dir, digest, Some(size)) {
            Ok(Occupant::Verified) => Ok(WriteOutcome::AlreadyPresent),
            _ => Err(LookupError::Io {
                path: data,
                source: error,
            }),
        },
    }
}

/// Writes the recovery `digest` file naming the full digest of the shard's blob.
fn write_digest_file(root: &Path, dir: &Path, digest: &Digest) -> Result<(), LookupError> {
    let target = dir.join("digest");
    let mut temp = new_temp(root)?;
    temp.write_all(digest.to_string().as_bytes())
        .map_err(io_error(&target))?;
    // Unsynced, a crash after the rename can leave an empty `digest` beside a published `data`.
    temp.as_file().sync_data().map_err(io_error(&target))?;
    ocx_util::fs::persist_temp_file(temp, &target).map_err(io_error(&target))
}

/// The level below a cache directory that holds its blobs, and so is what a blob directory reads.
pub(super) const BLOBS_DIR: &str = "blobs";

/// The file that marks a directory as a cache of OCX.
pub(super) const CACHE_MARK_FILE: &str = "ocx-cache.json";

#[derive(serde::Serialize)]
struct CacheMark {
    schema_version: u32,
}

/// `path` as it would resolve once created: links followed where it exists, `..` applied to what came before.
fn real_path(path: &Path) -> PathBuf {
    use std::path::Component;

    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut real = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            // `real` holds no link, so its parent is the physical one.
            Component::ParentDir => {
                real.pop();
            }
            Component::Normal(name) => {
                real.push(name);
                if let Ok(resolved) = std::fs::canonicalize(&real) {
                    real = resolved;
                }
            }
            root => real.push(root),
        }
    }
    real
}

/// Why the cache is equal to, inside or around the home or a blob directory, or `None` when it is apart. Blocking.
pub(super) fn overlap(location: &CacheLocation) -> Option<String> {
    let dir = real_path(&location.dir);
    let meets = |other: &Path| {
        let other = real_path(other);
        dir.starts_with(&other) || other.starts_with(&dir)
    };
    if meets(&location.home) {
        return Some("it overlaps the OCX home".to_owned());
    }
    location
        .blob_dirs
        .iter()
        .find(|blob_dir| meets(blob_dir))
        .map(|blob_dir| format!("it overlaps the blob directory '{}'", blob_dir.display()))
}

/// Publishes the mark in `dir` before `blobs/` first appears; an existing mark is never rewritten. Blocking.
fn write_cache_mark(dir: &Path, blobs: &Path) -> Result<(), LookupError> {
    if std::fs::symlink_metadata(blobs).is_ok() {
        return Ok(());
    }
    let path = dir.join(CACHE_MARK_FILE);
    std::fs::create_dir_all(dir).map_err(io_error(dir))?;
    let bytes = serde_json::to_vec(&CacheMark { schema_version: 1 })
        .map_err(std::io::Error::other)
        .map_err(io_error(&path))?;
    let mut temp = umask_temp_in(dir).map_err(io_error(&path))?;
    temp.write_all(&bytes).map_err(io_error(&path))?;
    temp.as_file().sync_data().map_err(io_error(&path))?;
    // `Occupied` is a mark another process or a prune wrote: it stays.
    let _: PersistOutcome = ocx_util::fs::persist_temp_file_noclobber(temp, &path).map_err(io_error(&path))?;
    Ok(())
}

/// Where a blob cache sits, and the directories it must be kept apart from.
#[derive(Debug, Clone)]
pub struct CacheLocation {
    /// The cache directory.
    pub dir: PathBuf,
    /// The OCX home of this invocation.
    pub home: PathBuf,
    /// The read-only blob directories of this invocation.
    pub blob_dirs: Vec<PathBuf>,
    /// Whether this machine only reads the cache.
    pub read_only: bool,
}

/// A shared blob cache root: a blob directory this process also writes.
#[derive(Debug, Clone)]
pub struct BlobCacheDir {
    root: PathBuf,
    /// Whether nothing below the cache directory may be written, touched or removed.
    pub(super) read_only: bool,
    /// The cache directory to mark before `root` first appears; `None` where no mark belongs.
    mark_dir: Option<PathBuf>,
    /// The home's central lock root; the marker lock lives there, never in the cache, which holds only blobs.
    locks: Option<PathBuf>,
    /// What this process knows of the marker, shared by every clone.
    marker: Arc<Mutex<MarkerCell>>,
    /// Set once the cache as a whole was warned about.
    unusable_warned: Arc<AtomicBool>,
    /// Entries already warned about, so one bad entry is one warning however often it is met.
    reported: Arc<Mutex<std::collections::HashSet<Digest>>>,
}

/// One lock for both, so a writer that waited for it always sees the refusal the writer before it recorded.
#[derive(Debug, Default)]
struct MarkerCell {
    state: MarkerState,
    /// Registries already warned about; each is refused alone, the marker stays usable.
    refused: std::collections::HashSet<String>,
}

#[derive(Debug, Default)]
enum MarkerState {
    #[default]
    Unread,
    /// The marker as this process last read or wrote it; a registry missing here is re-read under the lock.
    Known(ExportMarker),
    /// The marker file is invalid or of an unsupported version: warned once, then left alone.
    Refused,
}

/// How long a writer waits for another process to finish updating the marker.
const MARKER_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

impl PartialEq for BlobCacheDir {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
    }
}

impl Eq for BlobCacheDir {}

impl BlobCacheDir {
    /// A cache whose blobs sit directly in `root`, never marked, without touching the disk; nothing is created until the first write.
    pub fn at(root: PathBuf) -> Self {
        Self {
            root,
            read_only: false,
            mark_dir: None,
            locks: None,
            marker: Arc::default(),
            unusable_warned: Arc::default(),
            reported: Arc::default(),
        }
    }

    /// Serializes marker updates across processes through a lock under `locks`. Without one, only the handles
    /// of this process are serialized.
    #[must_use]
    pub fn with_locks(mut self, locks: PathBuf) -> Self {
        self.locks = Some(locks);
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Opens the cache directory `location.dir`, whose blobs sit in `blobs/`; a directory that cannot be used is
    /// one warning and `None`.
    pub async fn open(location: CacheLocation, locks: PathBuf) -> Option<Self> {
        let dir = location.dir.clone();
        let read_only = location.read_only;
        let blobs = dir.join(BLOBS_DIR);
        let checked = async {
            // A link at `dir` itself is the operator's choice and is followed; below it every link is refused.
            Self::check_is_dir(&dir).await?;
            ocx_util::fs::refuse_if_symlink_in_path(&blobs, Some(&dir))
                .await
                .map_err(std::io::Error::other)?;
            Self::check_is_dir(&blobs).await?;
            tokio::task::spawn_blocking(move || overlap(&location).is_some())
                .await
                .map_err(std::io::Error::other)
        };
        match checked.await {
            Ok(overlapping) => {
                // A missing mount or a wrong path would otherwise show as nothing but misses.
                if read_only
                    && matches!(tokio::fs::metadata(&blobs).await, Err(error) if error.kind() == std::io::ErrorKind::NotFound)
                {
                    ocx_util::diagnostic_warn!(
                        "blob cache '{}' does not exist; nothing is read from it",
                        blobs.display()
                    );
                }
                let mut cache = Self::at(blobs).with_locks(locks);
                cache.read_only = read_only;
                cache.mark_dir = (!overlapping).then_some(dir);
                Some(cache)
            }
            Err(error) => {
                // A version that this process starts opens the cache again and warns itself. Not `diagnostic_warn!`,
                // which would hide the line in `ocx exec`.
                let line = format!("blob cache '{}' is not used: {error}", dir.display());
                if !ocx_util::diagnostics::keep(format_args!("{line}")) {
                    log::warn!("{line}");
                }
                None
            }
        }
    }

    /// Refuses a path that exists and is not a directory; a missing one passes.
    async fn check_is_dir(path: &Path) -> std::io::Result<()> {
        match tokio::fs::metadata(path).await {
            Ok(metadata) if !metadata.is_dir() => Err(std::io::Error::new(
                std::io::ErrorKind::NotADirectory,
                "not a directory",
            )),
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// One warning for the cache as a whole, shared by every clone; later ones are debug lines.
    fn warn_unusable(&self, registry: &str, error: &LookupError) {
        let root = self.root.display();
        if self.unusable_warned.swap(true, Ordering::Relaxed) {
            log::debug!("blob cache '{root}': {error}");
            return;
        }
        // Behind a linked registry directory nothing is read either.
        let effect = if self.slug_is_link(registry) {
            format!("blobs of '{registry}' are neither read nor kept")
        } else {
            "new blobs are not kept".to_owned()
        };
        log::warn!("blob cache '{root}': {effect}: {error}; further such problems are logged at debug level");
    }

    /// One warning per bad entry.
    pub fn warn_entry(&self, digest: &Digest, message: &dyn std::fmt::Display) {
        let first = self
            .reported
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(digest.clone());
        if first {
            log::warn!("{message}");
        } else {
            log::debug!("{message}");
        }
    }

    /// An entry that could not be looked at; a link at `<registry slug>` hides every entry, so it warns once.
    pub(super) fn warn_unreadable(&self, registry: &str, digest: &Digest, error: &LookupError) {
        if self.slug_is_link(registry) {
            self.warn_unusable(registry, error);
        } else {
            self.warn_entry(digest, &format_args!("skipping cached blob {digest}: {error}"));
        }
    }

    fn slug_is_link(&self, registry: &str) -> bool {
        let slug = self.root.join(ocx_util::prelude::StringExt::to_relaxed_slug(&registry));
        std::fs::symlink_metadata(slug).is_ok_and(|metadata| metadata.is_symlink())
    }

    /// A blob the cache did not take; silent when its entry was already warned about.
    fn warn_not_written(&self, registry: &str, digest: &Digest, error: &LookupError) {
        // A failure at an entry that exists is that blob's alone, and must not spend the cache-wide warning.
        let entry = blob_dir_path(&self.root, registry, digest);
        let own = matches!(error, LookupError::Io { path, .. } if path.starts_with(&entry))
            && std::fs::symlink_metadata(&entry).is_ok()
            && !self.slug_is_link(registry);
        let reported = self
            .reported
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(digest);
        if own || reported {
            self.warn_entry(digest, &format_args!("blob {digest} not written to the cache: {error}"));
        } else {
            self.warn_unusable(registry, error);
        }
    }

    /// A writer for `digest` under the logical `registry`.
    ///
    /// A cache that cannot be written is one warning and a writer that drops the bytes; a read-only one drops them
    /// without a warning.
    ///
    /// # Errors
    ///
    /// A registry without a usable directory name, or [`LookupError::ShardCollision`].
    pub fn writer(&self, registry: &str, digest: &Digest, size: Option<u64>) -> Result<BlobWriter, LookupError> {
        if !Self::holds_registry(registry) {
            return Err(unusable_registry(&self.root, registry));
        }
        if self.read_only {
            return Ok(BlobWriter::new(&self.root, registry, digest, State::Discard));
        }
        let staged = self
            .mark_dir
            .as_ref()
            .map_or(Ok(()), |dir| write_cache_mark(dir, &self.root))
            .and_then(|()| BlobWriter::root_for(&self.root, registry, digest, size));
        match staged {
            Ok(mut writer) => {
                if writer.is_present() {
                    // What a command would have written is in use, or a prune by age takes it from under daily installs.
                    super::stream::record_use_at(&super::blob_data_path(&self.root, registry, digest));
                }
                self.note_registry(registry);
                writer.cache = Some(self.clone());
                Ok(writer)
            }
            Err(error @ LookupError::Io { .. }) => {
                self.warn_not_written(registry, digest, &error);
                Ok(BlobWriter::new(&self.root, registry, digest, State::Discard))
            }
            Err(error) => Err(error),
        }
    }

    /// False for a registry whose slug directory could not sit beside the marker file at the cache root.
    pub(super) fn holds_registry(registry: &str) -> bool {
        registry_slug_is_safe(registry)
            && ocx_util::prelude::StringExt::to_relaxed_slug(&registry) != export_marker::MARKER_FILE
    }

    /// Records `registry` in the cache's advisory `ocx-export.json`; a failure or a slug collision is one warning.
    fn note_registry(&self, registry: &str) {
        if let Err(error) = self.try_note_registry(registry) {
            log::warn!(
                "blob cache '{}' export marker not updated: {error}",
                self.root.display()
            );
        }
    }

    fn try_note_registry(&self, registry: &str) -> Result<(), ExportMarkerError> {
        let slug = ocx_util::prelude::StringExt::to_relaxed_slug(&registry);
        let mut marker = self.marker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if marker.refused.contains(registry) {
            return Ok(());
        }
        match &marker.state {
            MarkerState::Refused => return Ok(()),
            MarkerState::Known(known) if known.registries.get(&slug).is_some_and(|name| name == registry) => {
                return Ok(());
            }
            _ => {}
        }
        match self.merge_under_lock(registry) {
            Ok(merged) => {
                marker.state = MarkerState::Known(merged);
                Ok(())
            }
            Err(error @ ExportMarkerError::Invalid { .. }) => {
                marker.state = MarkerState::Refused;
                Err(error)
            }
            Err(error) => {
                marker.refused.insert(registry.to_owned());
                Err(error)
            }
        }
    }

    /// Re-reads the marker, adds `registry` and publishes it, all under a cross-process lock: a snapshot cached
    /// before another process added its registry would otherwise be written back and erase that entry.
    ///
    /// The lock is keyed by the cache root's identity under the home's lock root, so it serializes the processes
    /// of one home; processes of different homes sharing the cache can still lose an entry of this advisory
    /// marker, never a blob.
    fn merge_under_lock(&self, registry: &str) -> Result<ExportMarker, ExportMarkerError> {
        // Never a lock on the marker itself: the marker is replaced by rename, which strands a lock on its inode.
        let _lock = match &self.locks {
            Some(locks) => Some(
                ocx_util::fs::lock_scoped_blocking(locks, "blob-cache-marker", &self.root, "", MARKER_LOCK_TIMEOUT)
                    .map_err(|error| LookupError::Io {
                        path: self.root.clone(),
                        source: std::io::Error::other(error),
                    })?,
            ),
            None => None,
        };
        let mut marker = export_marker::read_marker(&self.root)?.unwrap_or_default();
        export_marker::merge_registry(&mut marker, registry)?;
        export_marker::write_marker(&self.root, &marker)?;
        Ok(marker)
    }

    /// Writes already-hashed metadata through the same protocol.
    ///
    /// # Errors
    ///
    /// As [`BlobWriter::finish`].
    pub async fn write_verified(&self, registry: &str, digest: &Digest, bytes: &[u8]) -> Result<(), LookupError> {
        let cache = self.clone();
        let (registry, digest, bytes) = (registry.to_string(), digest.clone(), bytes.to_vec());
        tokio::task::spawn_blocking(move || {
            let mut writer = cache.writer(&registry, &digest, Some(bytes.len() as u64))?;
            writer.write(&bytes).map_err(io_error(&cache.root))?;
            writer.finish().map(|_| ())
        })
        .await
        .map_err(|join| LookupError::Io {
            path: self.root.clone(),
            source: std::io::Error::other(join),
        })?
    }

    /// Adds `entries` to the list of `subject`; a read-only cache takes none.
    ///
    /// # Errors
    ///
    /// As [`ReferrerList::merge`](super::referrers::ReferrerList::merge).
    pub async fn merge_referrers(
        &self,
        registry: &str,
        subject: &Digest,
        entries: Vec<super::referrers::Referrer>,
    ) -> Result<(), LookupError> {
        if self.read_only || !Self::holds_registry(registry) {
            return Ok(());
        }
        let cache = self.clone();
        let (registry, subject) = (registry.to_owned(), subject.clone());
        tokio::task::spawn_blocking(move || {
            let rules = super::referrers::MergeRules {
                locks: cache.locks.as_deref(),
                keep_accepted: false,
                replace_when_full: true,
            };
            super::referrers::ReferrerList::merge(&cache.root, &registry, &subject, &entries, rules)
        })
        .await
        .map_err(|join| LookupError::Io {
            path: self.root.clone(),
            source: std::io::Error::other(join),
        })?
    }

    pub(super) fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Removes the `data` file of one entry, after an ancestor check; never follows a link.
    ///
    /// # Errors
    ///
    /// I/O failure other than "not found".
    pub async fn remove(&self, registry: &str, digest: &Digest) -> Result<(), LookupError> {
        self.remove_if(registry, digest, None).await
    }

    /// As [`remove`](Self::remove), but only when the file is still the one `expected` describes: a verified
    /// replacement published after the bad copy was read is left alone.
    pub(super) async fn remove_if(
        &self,
        registry: &str,
        digest: &Digest,
        expected: Option<&FileIdentity>,
    ) -> Result<(), LookupError> {
        if self.read_only || !Self::holds_registry(registry) {
            return Ok(());
        }
        let dir = blob_dir_path(&self.root, registry, digest);
        ocx_util::fs::refuse_if_symlink_in_path(&dir, self.root.parent())
            .await
            .map_err(|error| LookupError::Io {
                path: dir.clone(),
                source: std::io::Error::other(error),
            })?;
        let data = dir.join("data");
        if let Some(expected) = expected {
            match tokio::fs::symlink_metadata(&data).await {
                Ok(current) if FileIdentity::of(&current) == *expected => {}
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(source) => return Err(LookupError::Io { path: data, source }),
            }
        }
        // Check-then-unlink: a verified replacement published after the check is unlinked too, costing one re-download.
        match tokio::fs::remove_file(&data).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(LookupError::Io { path: data, source }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_lookup::test_support::{put_blob_as, sha256};

    use crate::blob_lookup::{BlobLookup, blob_data_path, blob_dir_path};

    const REG: &str = "registry.test";

    fn write_all(root: &Path, digest: &Digest, bytes: &[u8]) -> Result<WriteOutcome, LookupError> {
        let mut writer = BlobWriter::root_for(root, REG, digest, None)?;
        writer.write(bytes).map_err(|source| LookupError::Io {
            path: root.to_path_buf(),
            source,
        })?;
        writer.finish()
    }

    fn tmp_is_empty(root: &Path) -> bool {
        std::fs::read_dir(root.join(".tmp")).map_or(true, |mut entries| entries.next().is_none())
    }

    #[tokio::test]
    async fn merge_referrers_drops_accepted_and_a_read_only_cache_takes_none() {
        use crate::blob_lookup::referrers::{Referrer, ReferrerList};

        let (root, subject) = (tempfile::tempdir().unwrap(), sha256(b"subject"));
        let entry = || vec![Referrer::of_manifest(&sha256(b"{}"), b"{}").accepted(true)];
        let listed = || ReferrerList::read(root.path(), REG, &subject).unwrap().entries;

        let read_only = open_at(root.path(), true).await;
        read_only.merge_referrers(REG, &subject, entry()).await.unwrap();
        assert!(listed().is_empty());

        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache.merge_referrers(REG, &subject, entry()).await.unwrap();
        assert_eq!(listed().len(), 1);
        assert!(!listed()[0].accepted, "only the home keeps a claim of acceptance");
    }

    #[test]
    fn noclobber_drops_temp() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        assert_eq!(
            write_all(root.path(), &digest, b"payload").unwrap(),
            WriteOutcome::Written
        );
        assert_eq!(
            write_all(root.path(), &digest, b"payload").unwrap(),
            WriteOutcome::AlreadyPresent
        );
        assert!(tmp_is_empty(root.path()));
    }

    #[test]
    fn mismatch_deletes_temp() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        let error = write_all(root.path(), &digest, b"other").expect_err("wrong bytes");
        assert!(matches!(error, LookupError::DigestMismatch { .. }), "{error:?}");
        assert!(tmp_is_empty(root.path()));
        assert!(!blob_data_path(root.path(), REG, &digest).exists());
    }

    #[test]
    fn verified_occupant_short_circuits() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        put_blob_as(root.path(), REG, &digest, b"payload");
        std::fs::write(
            blob_dir_path(root.path(), REG, &digest).join("digest"),
            digest.to_string(),
        )
        .unwrap();
        assert_eq!(
            write_all(root.path(), &digest, b"payload").unwrap(),
            WriteOutcome::AlreadyPresent
        );
    }

    #[test]
    fn corrupt_occupant_replaced() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        put_blob_as(root.path(), REG, &digest, b"tampered");
        assert_eq!(
            write_all(root.path(), &digest, b"payload").unwrap(),
            WriteOutcome::Replaced
        );
        assert_eq!(
            std::fs::read(blob_data_path(root.path(), REG, &digest)).unwrap(),
            b"payload"
        );
    }

    #[test]
    fn shard_collision_refused() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        // A different digest that shares the 32-hex shard prefix: same directory, other full digest.
        let mut hex = digest.hex().to_string();
        hex.replace_range(32.., &"0".repeat(hex.len() - 32));
        let sibling = Digest::Sha256(hex);
        assert_ne!(sibling, digest);
        put_blob_as(root.path(), REG, &digest, b"payload");
        std::fs::write(
            blob_dir_path(root.path(), REG, &digest).join("digest"),
            digest.to_string(),
        )
        .unwrap();

        let error = BlobWriter::root_for(root.path(), REG, &sibling, None)
            .and_then(|writer| writer.finish())
            .expect_err("another digest owns the shard");
        assert!(matches!(error, LookupError::ShardCollision { .. }), "{error:?}");
    }

    #[cfg(unix)]
    #[test]
    fn umask_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        write_all(root.path(), &digest, b"payload").unwrap();
        let mode = std::fs::metadata(blob_data_path(root.path(), REG, &digest))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_ne!(mode, 0o600, "the umask default, never the private tempfile default");
        assert_eq!(mode & !0o666, 0, "never wider than a plain file");
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_ancestor_refused() {
        let outside = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let link = root.path().join("linked");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        let digest = sha256(b"payload");

        let error = write_all(&link, &digest, b"payload").expect_err("a symlinked ancestor");
        assert!(matches!(error, LookupError::Io { .. }), "{error:?}");
        assert!(
            std::fs::read_dir(outside.path()).unwrap().next().is_none(),
            "nothing is written through the link"
        );
    }

    #[cfg(unix)]
    #[test]
    fn digest_file_failure_publishes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        // A directory where the `digest` file belongs: the recovery file cannot be written.
        std::fs::create_dir_all(blob_dir_path(root.path(), REG, &digest).join("digest")).unwrap();
        // A directory is not a readable digest file, so the foreign-shard check passes and the write fails.
        let error = write_all(root.path(), &digest, b"payload").expect_err("digest file unwritable");
        assert!(matches!(error, LookupError::Io { .. }), "{error:?}");
        assert!(
            !blob_data_path(root.path(), REG, &digest).exists(),
            "no data without its digest file"
        );
    }

    #[test]
    fn marker_with_unknown_version_refused_for_a_cache() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(export_marker::MARKER_FILE),
            br#"{"format_version":9,"registries":{}}"#,
        )
        .unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        assert!(cache.try_note_registry(REG).is_err());
        let after = std::fs::read(root.path().join(export_marker::MARKER_FILE)).unwrap();
        assert!(String::from_utf8(after).unwrap().contains("\"format_version\":9"));
    }

    #[test]
    fn handles_on_one_dir_keep_each_others_registries() {
        let root = tempfile::tempdir().unwrap();
        let locks = tempfile::tempdir().unwrap();
        let first = BlobCacheDir::at(root.path().to_path_buf()).with_locks(locks.path().to_path_buf());
        let second = BlobCacheDir::at(root.path().to_path_buf()).with_locks(locks.path().to_path_buf());
        first.try_note_registry("one.test").unwrap();
        second.try_note_registry("two.test").unwrap();
        // `first` still holds its snapshot without `two.test`; it must not write that snapshot back.
        first.try_note_registry("three.test").unwrap();
        let marker = export_marker::read_marker(root.path()).unwrap().unwrap();
        let registries: Vec<_> = marker.registries.values().map(String::as_str).collect();
        assert_eq!(registries, ["one.test", "three.test", "two.test"]);
    }

    #[test]
    fn noting_a_registry_leaves_no_file_in_the_cache_but_the_marker() {
        let root = tempfile::tempdir().unwrap();
        let locks = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf()).with_locks(locks.path().to_path_buf());
        cache.writer(REG, &sha256(b"payload"), None).unwrap();
        let mut stack = vec![root.path().to_path_buf()];
        let mut files = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    stack.push(entry.path());
                } else {
                    files.push(entry.path());
                }
            }
        }
        assert_eq!(files, [root.path().join(export_marker::MARKER_FILE)]);
    }

    #[test]
    fn unsupported_marker_is_refused_once_per_handle() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(export_marker::MARKER_FILE),
            br#"{"format_version":9,"registries":{}}"#,
        )
        .unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache
            .try_note_registry(REG)
            .expect_err("first note reports the refusal");
        // Fixing the file would let a re-read succeed; the handle must not re-read.
        std::fs::remove_file(root.path().join(export_marker::MARKER_FILE)).unwrap();
        cache.try_note_registry(REG).expect("refusal is reported once");
        assert!(!root.path().join(export_marker::MARKER_FILE).exists());
    }

    #[test]
    fn a_registry_slugged_locks_is_refused_once_per_handle() {
        let root = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache
            .try_note_registry("locks")
            .expect_err("first note reports the reserved slug");
        cache
            .try_note_registry("locks")
            .expect("the refusal is reported once, not on every call");
        cache
            .try_note_registry("ghcr.io")
            .expect("a later registry is still noted");
        let marker = export_marker::read_marker(root.path()).unwrap().unwrap();
        assert!(marker.registries.values().any(|registry| registry == "ghcr.io"));
    }

    #[test]
    fn a_colliding_registry_is_refused_once_per_handle() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(export_marker::MARKER_FILE),
            br#"{"format_version":1,"registries":{"GHCR.IO":"GHCR.IO"}}"#,
        )
        .unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache
            .try_note_registry("ghcr.io")
            .expect_err("one slug, two registries");
        cache
            .try_note_registry("ghcr.io")
            .expect("the refusal is reported once, not on every blob");
    }

    /// Without a mark a prune leaves the directory alone, so an older directory must not gain one.
    #[test]
    fn only_a_directory_without_blobs_gets_the_mark() {
        let root = tempfile::tempdir().unwrap();
        let (older, new) = (root.path().join("older"), root.path().join("new"));
        std::fs::create_dir_all(older.join("blobs")).unwrap();
        write_cache_mark(&older, &older.join("blobs")).unwrap();
        assert!(!older.join(CACHE_MARK_FILE).exists());

        write_cache_mark(&new, &new.join("blobs")).unwrap();
        assert!(new.join(CACHE_MARK_FILE).is_file());
        assert!(!new.join("blobs").exists(), "the mark comes first");
    }

    #[test]
    fn parallel_writers_report_one_refusal() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(export_marker::MARKER_FILE),
            br#"{"format_version":1,"registries":{"GHCR.IO":"GHCR.IO"}}"#,
        )
        .unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        let start = std::sync::Barrier::new(16);
        let refusals = std::thread::scope(|scope| {
            let writers: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        cache.try_note_registry("ghcr.io").is_err()
                    })
                })
                .collect();
            writers
                .into_iter()
                .map(|w| w.join().unwrap())
                .filter(|refused| *refused)
                .count()
        });
        assert_eq!(refusals, 1);
    }

    #[test]
    fn publish_retries_when_the_occupant_vanishes() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"payload");
        let dir = blob_dir_path(root.path(), REG, &digest);
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("data");
        std::fs::write(&data, b"squatter").unwrap();
        let mut temp = new_temp(root.path()).unwrap();
        temp.write_all(b"payload").unwrap();

        let mut looks = 0;
        let mut inspect = |dir: &Path, digest: &Digest, size: Option<u64>| {
            looks += 1;
            if looks == 1 {
                std::fs::remove_file(dir.join("data")).unwrap();
                return Ok(Occupant::Absent);
            }
            inspect_occupant(dir, digest, size)
        };
        let outcome = publish_noclobber(temp, &dir, &digest, 7, &mut inspect).expect("retry publishes");
        assert_eq!(outcome, WriteOutcome::Written);
        assert_eq!(std::fs::read(&data).unwrap(), b"payload");
    }

    #[test]
    fn marker_read_once_per_cache() {
        let root = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache.try_note_registry(REG).unwrap();
        // Corrupting the file would fail a re-read; the cached marker answers a known registry.
        std::fs::write(root.path().join(export_marker::MARKER_FILE), b"not json").unwrap();
        cache.try_note_registry(REG).expect("known registry needs no re-read");
    }

    #[test]
    fn concurrent_writers_converge() {
        let root = tempfile::tempdir().unwrap();
        let digest = sha256(b"shared payload");
        let outcomes: Vec<WriteOutcome> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..16)
                .map(|_| scope.spawn(|| write_all(root.path(), &digest, b"shared payload").expect("write")))
                .collect();
            handles.into_iter().map(|h| h.join().expect("thread")).collect()
        });
        assert_eq!(outcomes.iter().filter(|o| **o == WriteOutcome::Written).count(), 1);
        assert_eq!(
            std::fs::read(blob_data_path(root.path(), REG, &digest)).unwrap(),
            b"shared payload"
        );
        assert!(tmp_is_empty(root.path()));
    }

    /// Warnings of the current thread; the async tests here run on one thread.
    struct Capture;

    thread_local! {
        static WARNINGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    impl log::Log for Capture {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::Level::Warn
        }

        fn log(&self, record: &log::Record<'_>) {
            if self.enabled(record.metadata()) {
                WARNINGS.with_borrow_mut(|warnings| warnings.push(record.args().to_string()));
            }
        }

        fn flush(&self) {}
    }

    fn capture_warnings() {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        INSTALL.call_once(|| {
            log::set_logger(&Capture).expect("no other test installs a logger");
            log::set_max_level(log::LevelFilter::Warn);
        });
        WARNINGS.with_borrow_mut(Vec::clear);
    }

    fn warnings() -> Vec<String> {
        WARNINGS.with_borrow(Clone::clone)
    }

    async fn open_at(outer: &Path, read_only: bool) -> BlobCacheDir {
        let location = CacheLocation {
            dir: outer.join("cache"),
            home: outer.join("home"),
            blob_dirs: Vec::new(),
            read_only,
        };
        BlobCacheDir::open(location, outer.join("locks"))
            .await
            .expect("a usable cache")
    }

    /// Every path below `root` with its bytes and modification time.
    fn snapshot(root: &Path) -> std::collections::BTreeMap<PathBuf, (Option<Vec<u8>>, std::time::SystemTime)> {
        let mut found = std::collections::BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(path) = stack.pop() {
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                stack.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            }
            let bytes = metadata.is_file().then(|| std::fs::read(&path).unwrap());
            found.insert(path, (bytes, metadata.modified().unwrap()));
        }
        found
    }

    #[tokio::test]
    async fn a_read_only_cache_is_used_and_never_changed() {
        let _env = ocx_env::overrides::lock();
        let outer = tempfile::tempdir().unwrap();
        let blobs = outer.path().join("cache").join(BLOBS_DIR);
        let good = sha256(b"good");
        put_blob_as(&blobs, REG, &good, b"good");
        let bad = sha256(b"bad");
        put_blob_as(&blobs, REG, &bad, b"tampered");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 60 * 60);
        for digest in [&good, &bad] {
            let data = blob_data_path(&blobs, REG, digest);
            let file = std::fs::File::options().write(true).open(data).unwrap();
            file.set_modified(old).unwrap();
        }
        let before = snapshot(&outer.path().join("cache"));
        capture_warnings();
        let cache = open_at(outer.path(), true).await;
        let lookup = BlobLookup::new(Vec::new(), Some(cache.clone()));

        assert!(lookup.read_metadata(REG, &good, 1024).await.unwrap().is_some());
        let absent = sha256(b"absent");
        assert!(lookup.read_metadata(REG, &absent, 1024).await.unwrap().is_none());
        let mut writer = cache.writer(REG, &absent, None).unwrap();
        writer.write(b"absent").unwrap();
        assert_eq!(writer.finish().unwrap(), WriteOutcome::Skipped);
        assert_eq!(warnings(), Vec::<String>::new(), "a hit and a miss are silent");

        let mut walk = lookup.walk(REG, &bad);
        let stream = walk.next_source().await.unwrap().expect("offered");
        walk.reject(stream.origin).await;
        assert_eq!(walk.exhausted().unwrap().discarded_cache_entries, 0);
        cache.remove(REG, &good).await.unwrap();

        let warned = warnings();
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains(&bad.to_string()), "{warned:?}");
        assert!(
            !warned[0].contains("discard") && !warned[0].contains("remov"),
            "{warned:?}"
        );
        assert_eq!(snapshot(&outer.path().join("cache")), before);
    }

    #[tokio::test]
    async fn a_read_only_cache_without_blobs_is_one_warning_naming_the_path() {
        let outer = tempfile::tempdir().unwrap();
        capture_warnings();
        let cache = open_at(outer.path(), true).await;
        cache.writer(REG, &sha256(b"payload"), None).unwrap();

        let warned = warnings();
        assert_eq!(warned.len(), 1, "{warned:?}");
        let blobs = outer.path().join("cache").join(BLOBS_DIR);
        assert!(warned[0].contains(&blobs.display().to_string()), "{warned:?}");
        assert!(!outer.path().join("cache").exists(), "nothing is created");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cache_that_cannot_be_written_serves_hits_silently_and_warns_once_on_a_miss() {
        use std::os::unix::fs::PermissionsExt as _;

        let _env = ocx_env::overrides::lock();
        let outer = tempfile::tempdir().unwrap();
        let dir = outer.path().join("cache");
        let blobs = dir.join(BLOBS_DIR);
        let held = sha256(b"held");
        put_blob_as(&blobs, REG, &held, b"held");
        let locked = [dir.clone(), blobs.clone()];
        let mode = |mode| {
            for path in &locked {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
            }
        };
        mode(0o555);
        // Root writes anyway, so there is nothing to prove.
        if std::fs::create_dir(blobs.join("probe")).is_ok() {
            mode(0o755);
            return;
        }
        capture_warnings();
        let cache = open_at(outer.path(), false).await;
        let lookup = BlobLookup::new(Vec::new(), Some(cache.clone()));
        let hit = lookup.read_metadata(REG, &held, 1024).await.unwrap();
        let after_hit = warnings();
        for bytes in [&b"one"[..], b"two"] {
            let mut writer = cache.writer(REG, &sha256(bytes), None).unwrap();
            writer.write(bytes).unwrap();
            writer.finish().unwrap();
        }
        mode(0o755);

        assert!(hit.is_some());
        assert_eq!(after_hit, Vec::<String>::new());
        let warned = warnings();
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("new blobs are not kept"), "{warned:?}");
        assert!(warned[0].contains("ermission denied"), "the reason: {warned:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_linked_registry_directory_says_its_blobs_are_neither_read_nor_kept() {
        let outer = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let blobs = outer.path().join("cache").join(BLOBS_DIR);
        std::fs::create_dir_all(&blobs).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), blobs.join(REG)).unwrap();
        capture_warnings();
        let cache = open_at(outer.path(), false).await;
        let lookup = BlobLookup::new(Vec::new(), Some(cache.clone()));
        let digest = sha256(b"payload");

        assert!(lookup.read_metadata(REG, &digest, 1024).await.unwrap().is_none());
        cache.writer(REG, &digest, None).unwrap();

        let warned = warnings();
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("neither read nor kept"), "{warned:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_at_the_cache_directory_is_followed_and_a_file_is_refused() {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        std::fs::write(root.join("file"), b"").unwrap();
        let location = |dir: &str| CacheLocation {
            dir: root.join(dir),
            home: root.join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };

        assert!(BlobCacheDir::open(location("file"), root.join("locks")).await.is_none());
        let cache = BlobCacheDir::open(location("link"), root.join("locks"))
            .await
            .expect("a link at the directory itself is followed");
        let digest = sha256(b"payload");
        cache.write_verified(REG, &digest, b"payload").await.unwrap();
        assert!(blob_data_path(&root.join("real").join(BLOBS_DIR), REG, &digest).is_file());
    }

    #[test]
    fn an_unwritable_cache_takes_the_bytes_and_keeps_none() {
        let blocker = tempfile::NamedTempFile::new().unwrap();
        let cache = BlobCacheDir::at(blocker.path().to_path_buf());
        let other = cache.clone();
        for (handle, bytes) in [(&cache, b"one"), (&other, b"two")] {
            let mut writer = handle.writer(REG, &sha256(bytes), None).expect("never an error");
            assert!(!writer.is_present());
            writer.write(bytes).unwrap();
            writer.finish().expect("never an error");
        }
        assert!(other.unusable_warned.load(Ordering::Relaxed));
    }

    #[test]
    fn registry_named_like_the_marker_is_refused_and_the_marker_survives() {
        let root = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        cache.writer(REG, &sha256(b"payload"), None).unwrap();
        let marker = root.path().join(export_marker::MARKER_FILE);
        let before = std::fs::read(&marker).unwrap();

        let error = cache
            .writer(export_marker::MARKER_FILE, &sha256(b"other"), None)
            .expect_err("no usable directory name");
        assert!(
            matches!(&error, LookupError::Io { source, .. } if source.kind() == std::io::ErrorKind::InvalidInput),
            "{error:?}"
        );
        assert_eq!(std::fs::read(&marker).unwrap(), before);
    }

    /// A sparse file planted as `data` is judged by its length, not hashed to the end.
    // NTFS allocates what `set_len` asks for, so the file is not sparse there and fills the disk.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn oversized_occupant_is_replaced_without_hashing() {
        for size in [Some(7), None] {
            let root = tempfile::tempdir().unwrap();
            let digest = sha256(b"payload");
            put_blob_as(root.path(), REG, &digest, b"");
            std::fs::File::options()
                .write(true)
                .open(blob_data_path(root.path(), REG, &digest))
                .unwrap()
                .set_len(1 << 40)
                .unwrap();
            let (sender, receiver) = std::sync::mpsc::channel();
            let path = root.path().to_path_buf();
            std::thread::spawn(move || {
                let mut writer = BlobWriter::root_for(&path, REG, &sha256(b"payload"), size).unwrap();
                writer.write(b"payload").unwrap();
                let _ = sender.send(writer.finish());
            });
            let outcome = receiver
                .recv_timeout(std::time::Duration::from_secs(20))
                .expect("the sparse file must not be hashed");
            assert_eq!(outcome.unwrap(), WriteOutcome::Replaced, "{size:?}");
        }
    }

    #[test]
    fn a_failed_cache_write_is_skipped_and_publishes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        let digest = sha256(b"payload");
        let mut writer = cache.writer(REG, &digest, None).unwrap();
        writer.write(b"pay").unwrap();
        // A read-only handle fails every write, as a full disk does.
        let State::Staging { temp, .. } = &mut writer.state else {
            panic!("staging");
        };
        *temp.as_file_mut() = std::fs::File::open(temp.path()).unwrap();

        writer.write(b"load").expect("a cache write never fails the caller");
        writer.write(b"more").expect("discarded");
        assert_eq!(writer.finish().unwrap(), WriteOutcome::Skipped);
        assert!(!blob_data_path(root.path(), REG, &digest).exists());
        assert!(tmp_is_empty(root.path()));
        assert!(cache.unusable_warned.load(Ordering::Relaxed));
    }

    #[test]
    fn a_failed_store_write_stays_an_error() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = BlobWriter::root_for(root.path(), REG, &sha256(b"payload"), None).unwrap();
        let State::Staging { temp, .. } = &mut writer.state else {
            panic!("staging");
        };
        *temp.as_file_mut() = std::fs::File::open(temp.path()).unwrap();
        writer.write(b"payload").expect_err("a store write failure is reported");
    }

    #[test]
    fn one_bad_entry_does_not_spend_the_cache_wide_warning() {
        let root = tempfile::tempdir().unwrap();
        let cache = BlobCacheDir::at(root.path().to_path_buf());
        let digest = sha256(b"payload");
        std::fs::create_dir_all(blob_data_path(root.path(), REG, &digest)).unwrap();

        let mut writer = cache.writer(REG, &digest, Some(7)).unwrap();
        writer.write(b"payload").unwrap();

        assert_eq!(writer.finish().unwrap(), WriteOutcome::Skipped);
        assert!(!cache.unusable_warned.load(Ordering::Relaxed));
        assert!(cache.reported.lock().unwrap().contains(&digest));
    }

    #[cfg(unix)]
    #[test]
    fn real_path_applies_parent_steps_after_a_missing_component() {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("home")).unwrap();
        std::os::unix::fs::symlink(root.join("home"), root.join("link")).unwrap();
        for spelled in [
            "missing/../home/cache",
            "missing/../link/cache",
            "home/missing/../cache",
        ] {
            assert_eq!(real_path(&root.join(spelled)), root.join("home/cache"), "{spelled}");
            let location = CacheLocation {
                dir: root.join(spelled),
                home: root.join("home"),
                blob_dirs: Vec::new(),
                read_only: false,
            };
            assert!(overlap(&location).is_some(), "{spelled}");
        }
    }
}
