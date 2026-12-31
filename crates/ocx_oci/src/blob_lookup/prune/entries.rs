// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The entries of a cache and its abandoned temporary files. Everything here blocks.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ocx_util::error::FileError;
use ocx_util::fs::protected_tree::remove_tree_blocking;
use ocx_util::prelude::StringExt as _;
use ocx_util::retention::{Candidate, RetentionPolicy, select};

use super::super::writer::{self, BLOBS_DIR, BlobCacheDir, CACHE_MARK_FILE as MARK_FILE, TMP_DIR};
use super::super::{CacheLocation, local_now};
use super::{Mode, PruneError, PruneOutcome, Removal, RemovalKind, RemovalResult};
use crate::Algorithm;
use crate::cas_path::{CAS_SHARD_PREFIX_LEN, CAS_SHARD_SUFFIX_LEN};

/// What stands before the six random characters of a download in the staging directory.
const DOWNLOAD_PREFIX: &str = ".tmp";
/// The same for the directory a prune moves an entry into.
const PRUNE_PREFIX: &str = "prune-";
const ABANDONED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Whether there is anything to prune, after the refusals that keep other directories safe.
pub(super) fn has_blobs(location: &CacheLocation) -> Result<bool, PruneError> {
    let dir = &location.dir;
    let blobs = dir.join(BLOBS_DIR);
    match std::fs::symlink_metadata(&blobs) {
        Ok(metadata) if metadata.is_symlink() => {
            log::warn!("'{}' is a link, nothing behind it is pruned", blobs.display());
            return Ok(false);
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(entry_error(&blobs, error)),
    }
    let refused = |reason: String| PruneError::Refused {
        dir: dir.clone(),
        reason,
        missing_mark: false,
    };
    if let Some(reason) = writer::overlap(location) {
        return Err(refused(reason));
    }
    let mark = dir.join(MARK_FILE);
    match std::fs::symlink_metadata(&mark) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(refused(format!("its {MARK_FILE} is not a regular file"))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(PruneError::Refused {
            dir: dir.clone(),
            reason: format!("it has {BLOBS_DIR}/ but no {MARK_FILE}"),
            missing_mark: true,
        }),
        Err(error) => Err(entry_error(&mark, error)),
    }
}

/// [`Plan::list`] after the refusals of [`has_blobs`] once more, `None` when nothing is left to prune: waiting for
/// the lock takes up to a minute, in which a link at the cache path may have changed.
pub(super) fn list_admitted(
    location: &CacheLocation,
    policy: &RetentionPolicy,
    mode: Mode,
) -> Result<Option<Plan>, PruneError> {
    if !has_blobs(location)? {
        return Ok(None);
    }
    Plan::list(location, policy, mode).map(Some)
}

/// What one prune found and selected; nothing is removed until [`Plan::carry_out`].
pub(super) struct Plan {
    blobs: PathBuf,
    staging: PathBuf,
    /// The time of the file system of the cache, or of this machine when `local_clock`.
    pub(super) now: SystemTime,
    local_clock: bool,
    /// In removal order: entries, then abandoned files.
    selected: Vec<Selected>,
    entry_count: u64,
    entry_bytes: u64,
    /// What could not be listed or measured, reported as removals that failed.
    unlisted: Vec<Removal>,
    /// The one line about the links nothing is pruned behind.
    pub(super) links: Option<String>,
}

struct Selected {
    kind: RemovalKind,
    path: PathBuf,
    size: u64,
    last_used: SystemTime,
}

/// What became of one selected item that did not fail.
enum Fate {
    Removed,
    /// Used since the listing.
    Kept,
    /// Another process removed it.
    Gone,
}

impl Plan {
    pub(super) fn list(location: &CacheLocation, policy: &RetentionPolicy, mode: Mode) -> Result<Self, PruneError> {
        let blobs = location.dir.join(BLOBS_DIR);
        let staging = blobs.join(TMP_DIR);
        let linked = ocx_util::fs::symlink::is_link(&staging);
        if linked && mode == Mode::Remove {
            return Err(entry_error(&staging, io::Error::other("it is a link")));
        }
        let mut links = if linked { vec![staging.clone()] } else { Vec::new() };
        let mut unlisted = Vec::new();
        let probed = if location.read_only || linked {
            None
        } else {
            match probe(&staging) {
                Ok(now) => Some(now),
                Err(error) if mode == Mode::Remove => return Err(entry_error(&staging, error)),
                Err(_) => None,
            }
        };
        let now = probed.unwrap_or_else(local_now);

        let mut candidates = Vec::new();
        let entries = entry_dirs(&blobs, &mut links, &mut unlisted)?;
        step("found", &blobs);
        for entry in entries {
            match measure(&entry) {
                Ok((_, last_used)) if is_being_written(&entry, last_used, now) => {}
                Ok((size, last_used)) => candidates.push(Candidate {
                    key: entry,
                    size,
                    last_used,
                }),
                Err(error) if is_gone(&error) => {}
                Err(error) => unlisted.push((RemovalKind::Blob, entry, error)),
            }
        }
        let entry_count = candidates.len() as u64;
        let entry_bytes = candidates
            .iter()
            .fold(0_u64, |sum, candidate| sum.saturating_add(candidate.size));
        let mut selected: Vec<Selected> = select(candidates, policy, now)
            .into_iter()
            .map(|candidate| Selected {
                kind: RemovalKind::Blob,
                path: candidate.key,
                size: candidate.size,
                last_used: candidate.last_used,
            })
            .collect();
        if !linked {
            selected.extend(abandoned(&staging, now, &mut unlisted));
        }
        Ok(Self {
            blobs,
            staging,
            now,
            local_clock: probed.is_none(),
            selected,
            entry_count,
            entry_bytes,
            unlisted: unlisted
                .into_iter()
                .map(|(kind, path, error)| Removal {
                    kind,
                    result: RemovalResult::Failed(error),
                    last_used: std::fs::symlink_metadata(&path)
                        .and_then(|metadata| metadata.modified())
                        .unwrap_or(now),
                    path,
                    size: 0,
                })
                .collect(),
            links: links.first().map(|first| match links.len() - 1 {
                0 => format!("'{}' is a link, nothing behind it is pruned", first.display()),
                more => format!(
                    "'{}' and {more} more are links, nothing behind them is pruned",
                    first.display()
                ),
            }),
        })
    }

    /// Removes what was selected, or reports it for [`Mode::DryRun`]; a failure does not stop the rest.
    ///
    /// Nothing is taken after `stop`; the second value says that items were left for that reason.
    pub(super) fn carry_out(mut self, mode: Mode, stop: Option<Instant>) -> (PruneOutcome, bool) {
        let mut outcome = PruneOutcome {
            removals: std::mem::take(&mut self.unlisted),
            remaining_count: self.entry_count,
            remaining_bytes: self.entry_bytes,
            local_clock: self.local_clock,
        };
        let unlisted = outcome.removals.len();
        let mut stopped = false;
        for item in std::mem::take(&mut self.selected) {
            if stop.is_some_and(|stop| Instant::now() >= stop) {
                stopped = true;
                break;
            }
            let (result, gone) = match mode {
                Mode::DryRun => (Some(RemovalResult::WouldDelete), true),
                Mode::Remove => match self.remove(&item) {
                    Ok(Fate::Removed) => (Some(RemovalResult::Deleted), true),
                    Ok(Fate::Kept) => (None, false),
                    Ok(Fate::Gone) => (None, true),
                    Err(error) => (Some(RemovalResult::Failed(error)), false),
                },
            };
            if gone && item.kind == RemovalKind::Blob {
                outcome.remaining_count -= 1;
                outcome.remaining_bytes = outcome.remaining_bytes.saturating_sub(item.size);
            }
            let Some(result) = result else { continue };
            outcome.removals.push(Removal {
                kind: item.kind,
                result,
                path: item.path,
                size: item.size,
                last_used: item.last_used,
            });
            if mode == Mode::Remove && outcome.removals.len() == unlisted + 1 {
                pause("go-removed");
            }
        }
        (outcome, stopped)
    }

    fn remove(&self, item: &Selected) -> io::Result<Fate> {
        let removed = (|| {
            // Again, directly before: a level may have become a link since the listing.
            for path in [&item.path, &self.staging] {
                writer::refuse_symlinks(&self.blobs, path).map_err(io::Error::other)?;
            }
            match item.kind {
                RemovalKind::Blob => self.remove_entry(item),
                RemovalKind::Temp => remove_temp(item),
            }
        })();
        match removed {
            // A stale handle alone is enough: the drive may still answer for the path from its cache.
            Err(error)
                if error.kind() == io::ErrorKind::StaleNetworkFileHandle
                    || std::fs::symlink_metadata(&item.path).is_err_and(|error| is_gone(&error)) =>
            {
                Ok(Fate::Gone)
            }
            removed => removed,
        }
    }

    /// One rename takes the whole entry out of the cache, which removes it; deleting what moved is best effort.
    fn remove_entry(&self, item: &Selected) -> io::Result<Fate> {
        let holder = tempfile::Builder::new()
            .prefix(PRUNE_PREFIX)
            .tempdir_in(&self.staging)?
            .keep();
        step("held", &item.path);
        // The time is compared directly before the rename: making the holder can stall on a network drive, also past
        // the point where a prune after an install gave up, and a hit in that time must keep the entry.
        // Windows refuses the rename while another process has a file of the entry open.
        let moved = ocx_util::fs::retry_windows_transient_blocking(|| {
            step("move", &item.path);
            if read_again(&item.path)? != item.last_used {
                return Ok(Fate::Kept);
            }
            #[expect(clippy::disallowed_methods, reason = "moves an entry away, publishes nothing")]
            std::fs::rename(&item.path, holder.join("entry"))?;
            Ok(Fate::Removed)
        });
        if !matches!(moved, Ok(Fate::Removed)) {
            // Empty; a later prune takes it when this fails.
            let _ = std::fs::remove_dir(&holder);
            return moved;
        }
        // A network drive keeps a file that a process still reads, so its directory cannot go yet.
        // No reader finds the entry any more; what stays is abandoned, and a later prune takes it.
        if let Err(error) = empty(&holder, remove_tree_blocking) {
            log::debug!("{error}");
        }
        Ok(Fate::Removed)
    }
}

const EMPTY_ATTEMPTS: usize = 4;

/// Removes `holder` with `remove`, again when a file arrived meanwhile.
///
/// On NFS, a machine that writes the entry at this moment still writes into the moved directory, and goes on reading
/// from there what is left.
pub(super) fn empty(holder: &Path, mut remove: impl FnMut(&Path) -> Result<(), FileError>) -> Result<(), FileError> {
    for _ in 1..EMPTY_ATTEMPTS {
        match remove(holder) {
            Err(error) if error.cause.kind() == io::ErrorKind::DirectoryNotEmpty => {}
            result => return result,
        }
    }
    remove(holder)
}

fn remove_temp(item: &Selected) -> io::Result<Fate> {
    let metadata = std::fs::symlink_metadata(&item.path)?;
    if metadata.modified()? != item.last_used {
        return Ok(Fate::Kept);
    }
    if metadata.is_dir() {
        remove_tree_blocking(&item.path).map_err(|error| error.cause)?;
    } else {
        std::fs::remove_file(&item.path)?;
    }
    Ok(Fate::Removed)
}

/// Whether another process removed what was asked for; NFS calls a file a second machine removed stale.
fn is_gone(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::StaleNetworkFileHandle
    )
}

fn entry_error(path: &Path, source: io::Error) -> PruneError {
    let path = path.to_path_buf();
    if source.kind() == io::ErrorKind::PermissionDenied {
        PruneError::EntryDenied { path, source }
    } else {
        PruneError::EntryIo { path, source }
    }
}

/// [`probe`] before a listing, which refuses a linked staging directory.
pub(super) fn cache_now(location: &CacheLocation) -> Result<SystemTime, PruneError> {
    let staging = location.dir.join(BLOBS_DIR).join(TMP_DIR);
    if ocx_util::fs::symlink::is_link(&staging) {
        return Err(entry_error(&staging, io::Error::other("it is a link")));
    }
    probe(&staging).map_err(|error| entry_error(&staging, error))
}

/// The time the file system of the cache gives a new file, so that machines with different clocks agree.
fn probe(staging: &Path) -> io::Result<SystemTime> {
    std::fs::create_dir_all(staging)?;
    writer::umask_temp_in(staging)?.as_file().metadata()?.modified()
}

/// The entries of `dir`; none when it is not there.
fn children(dir: &Path) -> io::Result<Vec<std::fs::DirEntry>> {
    match std::fs::read_dir(dir) {
        Ok(entries) => entries.collect(),
        Err(error) if is_gone(&error) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn is_registry(name: &str) -> bool {
    BlobCacheDir::holds_registry(name) && name.to_relaxed_slug() == name
}

fn is_algorithm(name: &str) -> bool {
    Algorithm::ALL.iter().any(|algorithm| algorithm.prefix() == name)
}

fn is_shard(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// What could not be listed or measured.
type Unlisted = Vec<(RemovalKind, PathBuf, io::Error)>;

/// Every `<registry>/<algorithm>/<2 hex>/<30 hex>` directory below `blobs`, with no link on the way.
///
/// A directory below `blobs` that cannot be listed goes to `unlisted`; only `blobs` itself is an error.
fn entry_dirs(blobs: &Path, links: &mut Vec<PathBuf>, unlisted: &mut Unlisted) -> Result<Vec<PathBuf>, PruneError> {
    let levels: [fn(&str) -> bool; 4] = [
        is_registry,
        is_algorithm,
        |name| is_shard(name, CAS_SHARD_PREFIX_LEN),
        |name| is_shard(name, CAS_SHARD_SUFFIX_LEN),
    ];
    let mut dirs = vec![blobs.to_path_buf()];
    for is_named in levels {
        let mut below = Vec::new();
        for dir in dirs {
            let listed = match children(&dir) {
                Ok(listed) => listed,
                Err(error) if dir == blobs => return Err(entry_error(&dir, error)),
                Err(error) => {
                    unlisted.push((RemovalKind::Blob, dir, error));
                    continue;
                }
            };
            for child in listed {
                if !child.file_name().to_str().is_some_and(is_named) {
                    continue;
                }
                match child.file_type() {
                    Ok(kind) if kind.is_symlink() => links.push(child.path()),
                    Ok(kind) if kind.is_dir() => below.push(child.path()),
                    Ok(_) => {}
                    Err(error) if is_gone(&error) => {}
                    Err(error) => unlisted.push((RemovalKind::Blob, child.path(), error)),
                }
            }
        }
        dirs = below;
    }
    Ok(dirs)
}

/// The bytes of all files of an entry, and the time of `data`, else of the newest file, else of the directory.
fn measure(entry: &Path) -> io::Result<(u64, SystemTime)> {
    let data = entry.join("data");
    let (mut size, mut data_time, mut newest) = (0_u64, None, None);
    let mut pending = vec![entry.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for child in children(&dir)? {
            let path = child.path();
            // Not `DirEntry::metadata`: on Windows the listing can hold an older time than the file.
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                let modified = metadata.modified()?;
                size = size.saturating_add(metadata.len());
                newest = newest.max(Some(modified));
                if path == data {
                    data_time = Some(modified);
                }
            }
        }
    }
    let last_used = match data_time.or(newest) {
        Some(time) => time,
        None => std::fs::symlink_metadata(entry)?.modified()?,
    };
    Ok((size, last_used))
}

/// Whether `data`, which a download writes last, is still to come; a download that died is an entry after a day.
///
/// On NFS, `data` written into a directory that a prune moves away lands there, and only its writer finds it.
fn is_being_written(entry: &Path, last_used: SystemTime, now: SystemTime) -> bool {
    now.duration_since(last_used).unwrap_or_default() <= ABANDONED_AFTER
        && std::fs::symlink_metadata(entry.join("data")).is_err_and(|error| is_gone(&error))
}

/// The time of an entry read from an open file, which a network file system answers freshly.
fn read_again(entry: &Path) -> io::Result<SystemTime> {
    let data = entry.join("data");
    if std::fs::symlink_metadata(&data).is_ok_and(|metadata| metadata.is_file())
        && let Some((_, metadata)) = ocx_util::fs::open_regular(&data)?
    {
        return metadata.modified();
    }
    Ok(measure(entry)?.1)
}

/// Whether `name` is `prefix` and the six characters `tempfile` adds.
fn is_made_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 6 && rest.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

/// What OCX left in the staging directory more than a day ago, oldest first.
fn abandoned(staging: &Path, now: SystemTime, unlisted: &mut Unlisted) -> Vec<Selected> {
    let mut found = Vec::new();
    let listed = children(staging).unwrap_or_else(|error| {
        unlisted.push((RemovalKind::Temp, staging.to_path_buf(), error));
        Vec::new()
    });
    for child in listed {
        let path = child.path();
        let stat = std::fs::symlink_metadata(&path).and_then(|metadata| Ok((metadata.modified()?, metadata)));
        let (last_used, metadata) = match stat {
            Ok(stat) => stat,
            Err(error) if is_gone(&error) => continue,
            Err(error) => {
                unlisted.push((RemovalKind::Temp, path, error));
                continue;
            }
        };
        let name = child.file_name();
        let Some(name) = name.to_str() else { continue };
        let is_ours = (metadata.is_file() && is_made_name(name, DOWNLOAD_PREFIX))
            || (metadata.is_dir() && is_made_name(name, PRUNE_PREFIX));
        if !is_ours || now.duration_since(last_used).unwrap_or_default() <= ABANDONED_AFTER {
            continue;
        }
        let size = if metadata.is_dir() {
            // A tree that cannot be read is still selected, so that its removal reports why.
            measure(&path).map_or(0, |(size, _)| size)
        } else {
            metadata.len()
        };
        found.push(Selected {
            kind: RemovalKind::Temp,
            path,
            size,
            last_used,
        });
    }
    found.sort_by(|left, right| (left.last_used, &left.path).cmp(&(right.last_used, &right.path)));
    found
}

/// Appends a line to `<path>.reached`, then waits for `<path>.<go>`, so a test can act between two steps.
#[cfg(any(test, feature = "__testing"))]
#[expect(
    clippy::disallowed_methods,
    reason = "a test holds this thread until its file appears"
)]
pub(super) fn pause(go: &str) {
    use std::io::Write as _;

    let Some(base) = ocx_env::__OCX_TESTING_CACHE_PRUNE_PAUSE.get_os() else {
        return;
    };
    let named = |suffix: &str| {
        let mut name = base.clone();
        name.push(".");
        name.push(suffix);
        PathBuf::from(name)
    };
    if let Ok(mut reached) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(named("reached"))
    {
        let _ = writeln!(reached, "{go}");
    }
    while !named(go).exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(any(test, feature = "__testing")))]
pub(super) fn pause(_go: &str) {}

#[cfg(test)]
type AtStep = fn(&str, &Path);

#[cfg(test)]
thread_local! {
    /// What a test on this thread does between two steps of a prune.
    static AT_STEP: std::cell::Cell<Option<AtStep>> = const { std::cell::Cell::new(None) };
}

fn step(_name: &str, _path: &Path) {
    #[cfg(test)]
    if let Some(act) = AT_STEP.get() {
        act(_name, _path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_time(entry: &Path, time: SystemTime) {
        let data = std::fs::OpenOptions::new()
            .write(true)
            .open(entry.join("data"))
            .unwrap();
        data.set_modified(time).unwrap();
    }

    #[test]
    fn what_changed_after_the_listing_is_not_removed() {
        let temp = tempfile::tempdir().unwrap();
        let location = CacheLocation {
            dir: temp.path().join("cache"),
            home: temp.path().join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        let shard = location.dir.join("blobs/ghcr.io/sha256/ab");
        let old = SystemTime::now() - 10 * ABANDONED_AFTER;
        let entry = |last: u8| shard.join(format!("{last:030}"));
        for last in [1, 2, 3] {
            std::fs::create_dir_all(entry(last)).unwrap();
            std::fs::write(entry(last).join("data"), b"old").unwrap();
            set_time(&entry(last), old);
        }
        let policy = RetentionPolicy {
            max_age: None,
            max_size: Some(0),
        };
        let plan = Plan::list(&location, &policy, Mode::Remove).unwrap();

        // Entry 1 is used, another machine removes entry 2.
        set_time(&entry(1), SystemTime::now());
        std::fs::remove_dir_all(entry(2)).unwrap();
        let (outcome, stopped) = plan.carry_out(Mode::Remove, None);

        assert!(!stopped);
        let removed: Vec<_> = outcome.removals.iter().map(|removal| removal.path.clone()).collect();
        assert_eq!(removed, [entry(3)]);
        assert!(matches!(outcome.removals[0].result, RemovalResult::Deleted));
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (1, 3));
        assert!(entry(1).join("data").exists());

        set_time(&entry(1), old);
        let plan = Plan::list(&location, &policy, Mode::Remove).unwrap();
        let (outcome, stopped) = plan.carry_out(Mode::Remove, Some(Instant::now()));

        assert!(stopped);
        assert!(outcome.removals.is_empty());
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (1, 3));
        assert!(entry(1).join("data").exists());
    }

    #[cfg(windows)]
    thread_local! {
        /// The file another process has open, and how often the entry was about to be moved.
        static HELD: std::cell::RefCell<Option<std::fs::File>> = const { std::cell::RefCell::new(None) };
        static MOVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// Prunes one entry whose file is open until `at_step` lets go of it; returns the entry and what happened.
    #[cfg(windows)]
    fn prune_an_open_entry(temp: &Path, at_step: AtStep) -> (PathBuf, PruneOutcome) {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_SHARE_READ: u32 = 1;

        let location = CacheLocation {
            dir: temp.join("cache"),
            home: temp.join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        let entry = location.dir.join(format!("blobs/ghcr.io/sha256/ab/{:030}", 1));
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::write(entry.join("data"), b"old").unwrap();
        set_time(&entry, SystemTime::now() - 10 * ABANDONED_AFTER);
        let policy = RetentionPolicy {
            max_age: None,
            max_size: Some(0),
        };
        let plan = Plan::list(&location, &policy, Mode::Remove).unwrap();
        let mut options = std::fs::OpenOptions::new();
        let open = options.read(true).share_mode(FILE_SHARE_READ).open(entry.join("data"));
        HELD.set(Some(open.unwrap()));
        AT_STEP.set(Some(at_step));
        let (outcome, _) = plan.carry_out(Mode::Remove, None);
        AT_STEP.set(None);
        (entry, outcome)
    }

    #[cfg(windows)]
    #[test]
    fn an_entry_goes_once_no_other_process_has_it_open() {
        let temp = tempfile::tempdir().unwrap();
        let (entry, outcome) = prune_an_open_entry(temp.path(), |name, _| {
            if name == "move" {
                MOVES.set(MOVES.get() + 1);
                if MOVES.get() == 2 {
                    HELD.take();
                }
            }
        });

        assert_eq!(MOVES.get(), 2, "the open file refuses the first move");
        assert!(matches!(outcome.removals[0].result, RemovalResult::Deleted));
        assert!(!entry.exists());
    }

    #[cfg(windows)]
    #[test]
    fn an_entry_used_while_the_move_waits_is_kept() {
        let temp = tempfile::tempdir().unwrap();
        let (entry, outcome) = prune_an_open_entry(temp.path(), |name, path| {
            if name == "move" {
                MOVES.set(MOVES.get() + 1);
                if MOVES.get() == 2 {
                    HELD.take();
                    set_time(path, SystemTime::now());
                }
            }
        });

        assert_eq!(MOVES.get(), 2, "the open file refuses the first move");
        assert!(outcome.removals.is_empty());
        assert!(entry.join("data").exists());
    }

    /// A directory that cannot be read stands in for a file a network drive still keeps open.
    #[cfg(unix)]
    #[test]
    fn an_entry_that_left_the_cache_is_removed_although_its_files_stay() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = tempfile::tempdir().unwrap();
        let location = CacheLocation {
            dir: temp.path().join("cache"),
            home: temp.path().join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        let entry = location.dir.join(format!("blobs/ghcr.io/sha256/ab/{:030}", 1));
        std::fs::create_dir_all(entry.join("held")).unwrap();
        std::fs::write(entry.join("data"), b"old").unwrap();
        std::fs::write(entry.join("held/file"), b"").unwrap();
        set_time(&entry, SystemTime::now() - 10 * ABANDONED_AFTER);
        let policy = RetentionPolicy {
            max_age: None,
            max_size: Some(0),
        };
        let plan = Plan::list(&location, &policy, Mode::Remove).unwrap();
        let set_mode = |dir: &Path, mode| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        set_mode(&entry.join("held"), 0o000);

        let (outcome, _) = plan.carry_out(Mode::Remove, None);

        assert!(matches!(outcome.removals[0].result, RemovalResult::Deleted));
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (0, 0));
        assert!(!entry.exists());
        let left = children(&location.dir.join("blobs").join(TMP_DIR)).unwrap();
        assert_eq!(
            left.len(),
            1,
            "what could not be deleted stays in the staging directory"
        );
        set_mode(&left[0].path().join("entry/held"), 0o755);
    }

    /// A cache with entry 1 older than every limit.
    fn one_old_entry() -> (tempfile::TempDir, CacheLocation, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let location = CacheLocation {
            dir: temp.path().join("cache"),
            home: temp.path().join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        let entry = location.dir.join(format!("blobs/ghcr.io/sha256/ab/{:030}", 1));
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::write(entry.join("data"), b"old").unwrap();
        set_time(&entry, SystemTime::now() - 10 * ABANDONED_AFTER);
        (temp, location, entry)
    }

    const EVERYTHING: RetentionPolicy = RetentionPolicy {
        max_age: None,
        max_size: Some(0),
    };

    #[test]
    fn a_hit_while_the_holder_is_made_keeps_the_entry() {
        let (_temp, location, entry) = one_old_entry();
        let plan = Plan::list(&location, &EVERYTHING, Mode::Remove).unwrap();
        AT_STEP.set(Some(|name, path| {
            if name == "held" {
                set_time(path, SystemTime::now());
            }
        }));

        let (outcome, _) = plan.carry_out(Mode::Remove, None);
        AT_STEP.set(None);

        assert!(outcome.removals.is_empty(), "{:?}", outcome.removals);
        assert!(entry.join("data").exists());
        let holders = children(&location.dir.join("blobs").join(TMP_DIR)).unwrap();
        assert!(holders.is_empty(), "the empty holder goes");
    }

    #[test]
    fn an_entry_that_vanishes_while_listed_is_no_failure() {
        let (_temp, location, _entry) = one_old_entry();
        AT_STEP.set(Some(|name, blobs| {
            if name == "found" {
                std::fs::remove_dir_all(blobs.join("ghcr.io")).unwrap();
            }
        }));

        let plan = Plan::list(&location, &EVERYTHING, Mode::DryRun);
        AT_STEP.set(None);

        let (outcome, _) = plan.unwrap().carry_out(Mode::DryRun, None);
        assert!(outcome.removals.is_empty(), "{:?}", outcome.removals);
    }
}
