// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Removing cache entries by age and size, one prune at a time.

mod entries;
mod mark;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ocx_util::detached;
use ocx_util::retention::RetentionPolicy;
use ocx_util::value_format::PruneInterval;
use tokio::time::Instant;

use super::writer::CACHE_MARK_FILE;
use super::{CacheLocation, local_now};

/// Whether a prune removes what it selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// List only, without a lock.
    DryRun,
    Remove,
}

/// What a removal was of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalKind {
    /// A cache entry.
    Blob,
    /// An abandoned temporary file.
    Temp,
}

/// What happened to one selected entry.
#[derive(Debug)]
pub enum RemovalResult {
    Deleted,
    /// A dry run selected it.
    WouldDelete,
    Failed(std::io::Error),
}

/// One entry a prune selected.
#[derive(Debug)]
pub struct Removal {
    pub kind: RemovalKind,
    pub result: RemovalResult,
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    pub last_used: SystemTime,
}

/// What a prune did and what is left; what could not be listed or measured is not in the remaining totals.
#[derive(Debug, Default)]
pub struct PruneOutcome {
    /// What could not be listed first, then the rest in removal order.
    pub removals: Vec<Removal>,
    pub remaining_count: u64,
    pub remaining_bytes: u64,
    /// The times were judged by the clock of this machine, not by the file system of the cache.
    pub local_clock: bool,
}

/// Why a cache was not pruned, or not wholly.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
#[exit(family = "CachePruneError")]
pub enum PruneError {
    #[error("{} is not pruned, [cache] read_only is set", dir.display())]
    #[exit(
        PolicyBlocked,
        slug = "cache_read_only",
        summary = "The cache is not pruned because [cache] read_only is set"
    )]
    ReadOnly { dir: PathBuf },
    #[error("{} is not pruned, {reason}", dir.display())]
    #[exit(
        ConfigError,
        slug = "cache_dir_refused",
        summary = "The directory is not a cache that may be pruned"
    )]
    Refused {
        dir: PathBuf,
        reason: String,
        /// The only thing missing is the mark file, which the user may create.
        missing_mark: bool,
    },
    #[error("{} is not pruned, its lock was not free within 60 s", dir.display())]
    #[exit(
        TempFail,
        slug = "cache_prune_locked",
        summary = "Another prune holds the lock of the cache"
    )]
    Locked { dir: PathBuf },
    #[error("no permission to lock '{}'", path.display())]
    #[exit(
        PermissionDenied,
        slug = "cache_lock_denied",
        summary = "No permission to lock the cache"
    )]
    LockDenied { path: PathBuf, source: std::io::Error },
    #[error("cannot lock '{}'", path.display())]
    #[exit(IoError, slug = "cache_lock_io", summary = "The cache could not be locked")]
    LockIo { path: PathBuf, source: std::io::Error },
    #[error("no permission to remove or list '{}'", path.display())]
    #[exit(
        PermissionDenied,
        slug = "cache_entry_denied",
        summary = "No permission to remove or list a cache entry"
    )]
    EntryDenied { path: PathBuf, source: std::io::Error },
    #[error("cannot remove or list '{}'", path.display())]
    #[exit(
        IoError,
        slug = "cache_entry_io",
        summary = "A cache entry could not be removed or listed"
    )]
    EntryIo { path: PathBuf, source: std::io::Error },
}

impl PruneError {
    /// What the user can do about it, for a `help:` line. Holds a path: escape it for a terminal.
    pub fn help(&self) -> Option<String> {
        match self {
            Self::Refused {
                dir,
                missing_mark: true,
                ..
            } => Some(format!(
                "if it is only a cache, create an empty file {}",
                dir.join(CACHE_MARK_FILE).display()
            )),
            _ => None,
        }
    }
}

/// The one warning of a prune after an install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneWarning {
    pub message: String,
}

impl std::fmt::Display for PruneWarning {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

/// Prunes the cache at `location` to `policy`, waiting for the lock of another prune.
///
/// An entry that cannot be listed or removed is a [`RemovalResult::Failed`] in the outcome, not an error.
///
/// # Errors
///
/// [`PruneError`] when the cache is refused, only read or locked too long, or its `blobs/` not listable.
pub async fn prune(location: &CacheLocation, policy: &RetentionPolicy, mode: Mode) -> Result<PruneOutcome, PruneError> {
    prune_waiting(location, policy, mode, WAIT).await
}

/// How long [`prune`] waits for the lock, and how often it asks again while another prune holds it.
#[derive(Debug, Clone, Copy)]
struct Wait {
    total: Duration,
    retry: Duration,
}

const WAIT: Wait = Wait {
    total: Duration::from_secs(60),
    retry: Duration::from_millis(200),
};

/// How long the write of the time of a finished prune may take.
const RECORD_WITHIN: Duration = Duration::from_secs(5);

async fn prune_waiting(
    location: &CacheLocation,
    policy: &RetentionPolicy,
    mode: Mode,
    wait: Wait,
) -> Result<PruneOutcome, PruneError> {
    if mode == Mode::Remove && location.read_only {
        return Err(PruneError::ReadOnly {
            dir: location.dir.clone(),
        });
    }
    let checked = location.clone();
    if !off_runtime(&location.dir, move || entries::has_blobs(&checked)).await? {
        return Ok(PruneOutcome::default());
    }
    let mark = match mode {
        Mode::DryRun => None,
        Mode::Remove => wait_for_lock(&location.dir, wait).await?,
    };
    let (listed, policy) = (location.clone(), *policy);
    let swept = off_runtime(&location.dir, move || {
        let Some(plan) = entries::list_admitted(&listed, &policy, mode)? else {
            return Ok(None);
        };
        entries::pause("go-listed");
        if let Some(links) = &plan.links {
            log::warn!("{links}");
        }
        let now = plan.now;
        Ok(Some((plan.carry_out(mode, None).0, now)))
    })
    .await;
    let (outcome, now) = match swept {
        Ok(Some(swept)) => swept,
        skipped => {
            if let Some(mark) = mark {
                mark.release(RECORD_WITHIN).await;
            }
            return skipped.map(|_| PruneOutcome::default());
        }
    };
    if let Some(mark) = mark
        && let Err(error) = mark.record_pruned(now, RECORD_WITHIN).await
    {
        // Not an error: the caller would lose the report of what is gone.
        log::warn!("{}", unrecorded(&location.dir, &error));
    }
    Ok(outcome)
}

fn unrecorded(dir: &Path, error: &std::io::Error) -> String {
    format!("the time of the prune of {} is not written: {error}", dir.display())
}

/// File work of a prune, on a thread that a hung network drive cannot keep the process waiting for.
async fn off_runtime<Output: Send + 'static>(
    dir: &Path,
    work: impl FnOnce() -> Result<Output, PruneError> + Send + 'static,
) -> Result<Output, PruneError> {
    detached::run("ocx-cache-prune", work).await.unwrap_or_else(|error| {
        Err(PruneError::EntryIo {
            path: dir.to_path_buf(),
            source: std::io::Error::other(error),
        })
    })
}

/// The lock on the mark, or `None` on a file system without locks.
async fn wait_for_lock(dir: &Path, wait: Wait) -> Result<Option<mark::Mark>, PruneError> {
    let started = Instant::now();
    loop {
        match mark::lock(dir, wait.total.saturating_sub(started.elapsed())).await {
            mark::Request::Locked(mark) => return Ok(Some(mark)),
            mark::Request::Unsupported => return Ok(None),
            mark::Request::Shared => return Err(shared_mark(dir)),
            mark::Request::Denied(source) | mark::Request::Failed(source) => return Err(lock_error(dir, source)),
            mark::Request::Held if started.elapsed() < wait.total => {
                #[cfg(test)]
                WAITING.set(true);
                tokio::time::sleep(wait.retry).await;
            }
            mark::Request::Held | mark::Request::NoAnswer => return Err(PruneError::Locked { dir: dir.to_path_buf() }),
        }
    }
}

/// The refusal of a mark that is a hard link to another file, which recording the prune would overwrite.
fn shared_mark(dir: &Path) -> PruneError {
    PruneError::Refused {
        dir: dir.to_path_buf(),
        reason: format!("its {CACHE_MARK_FILE} is a hard link to another file; delete it and create an empty one"),
        missing_mark: false,
    }
}

fn lock_error(dir: &Path, source: std::io::Error) -> PruneError {
    let path = dir.join(CACHE_MARK_FILE);
    if source.kind() == std::io::ErrorKind::PermissionDenied {
        PruneError::LockDenied { path, source }
    } else {
        PruneError::LockIo { path, source }
    }
}

/// Prunes when `interval` has passed since the last prune, within a time limit, and never fails the caller.
///
/// Silent when another prune holds the lock, unless this one is a week overdue, and when the cache cannot be
/// written. The caller prints the warning.
pub async fn prune_after_install(
    location: &CacheLocation,
    policy: &RetentionPolicy,
    interval: PruneInterval,
) -> Option<PruneWarning> {
    prune_after_install_within(location, policy, interval, AFTER_INSTALL).await
}

/// The time limits of a prune after an install, the last two counted from its start.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// The most one request to the cache may take.
    answer: Duration,
    /// When listing and removal stop, which leaves the rest of `total` to record the time and release the lock.
    work: Duration,
    total: Duration,
}

const AFTER_INSTALL: Limits = Limits {
    answer: Duration::from_secs(5),
    work: Duration::from_secs(8),
    total: Duration::from_secs(10),
};

const OVERDUE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

async fn prune_after_install_within(
    location: &CacheLocation,
    policy: &RetentionPolicy,
    interval: PruneInterval,
    limits: Limits,
) -> Option<PruneWarning> {
    let interval = match interval {
        PruneInterval::Always => Duration::ZERO,
        PruneInterval::Every(every) => every.get(),
        PruneInterval::Never => return None,
    };
    if location.read_only || (policy.max_age.is_none() && policy.max_size.is_none()) {
        return None;
    }
    let message = due_prune(location, *policy, interval, limits).await?;
    Some(PruneWarning { message })
}

/// Whether `period` has passed since `last`; a time that is absent or in the future counts as long ago.
fn is_due(last: Option<SystemTime>, period: Duration, now: SystemTime) -> bool {
    last.and_then(|last| now.duration_since(last).ok())
        .is_none_or(|since| since >= period)
}

/// The warning of a prune after an install that has a limit and may write, or `None`.
async fn due_prune(
    location: &CacheLocation,
    policy: RetentionPolicy,
    interval: Duration,
    limits: Limits,
) -> Option<String> {
    let dir = location.dir.display();
    let not_pruned = |reason: String| Some(format!("{dir} is not pruned, {reason}"));
    let failed = |error: PruneError| match error {
        PruneError::Refused { .. } => Some(match error.help() {
            Some(help) => format!("{error}; {help}"),
            None => error.to_string(),
        }),
        // One line without a cause chain, so the cause is spelled out here.
        error => Some(match std::error::Error::source(&error) {
            Some(cause) => format!("{dir} is not pruned: {error}: {cause}"),
            None => format!("{dir} is not pruned: {error}"),
        }),
    };
    let started = Instant::now();
    let (stop, end) = (started + limits.work, started + limits.total);
    // What the next request may take.
    let within = || limits.answer.min(end.saturating_duration_since(Instant::now()));
    let unanswered = |what: &str, waited: Duration| {
        let limit = if waited == limits.answer {
            format!("{waited:?}")
        } else {
            format!("the {:?} a prune after an install may take", limits.total)
        };
        not_pruned(format!("{what} did not answer within {limit}"))
    };

    let checked = location.clone();
    let hang = hang_point("look");
    let look = off_runtime(&location.dir, move || {
        hang();
        Ok(entries::has_blobs(&checked)?.then(|| mark::peek_last_pruned_at(&checked.dir)))
    });
    let waited = within();
    let last = match tokio::time::timeout(waited, look).await {
        Err(_) => return unanswered("it", waited),
        Ok(Err(error)) => return failed(error),
        Ok(Ok(None)) => return None,
        Ok(Ok(Some(last))) => last,
    };
    // The clock of this machine, because asking the file system takes a write, on every install.
    if !is_due(last, interval, local_now()) {
        return None;
    }

    let waited = within();
    let mark = match mark::lock(&location.dir, waited).await {
        mark::Request::Locked(mark) => mark,
        mark::Request::Held => {
            // Unlike for due, an unreadable or future time is not overdue: a first prune may run, clocks differ.
            let since = last.and_then(|last| local_now().duration_since(last).ok());
            let overdue = since.is_some_and(|since| since >= interval.saturating_add(OVERDUE));
            return if overdue {
                not_pruned("another prune holds its lock and the last one is more than a week overdue".to_owned())
            } else {
                None
            };
        }
        mark::Request::Unsupported => return not_pruned("its file system has no locks".to_owned()),
        mark::Request::Shared => return failed(shared_mark(&location.dir)),
        mark::Request::NoAnswer => return unanswered("its lock", waited),
        mark::Request::Denied(_) => return None,
        mark::Request::Failed(error) if error.kind() == std::io::ErrorKind::ReadOnlyFilesystem => return None,
        mark::Request::Failed(error) => return failed(lock_error(&location.dir, error)),
    };

    // Again under the lock, by the clock of the cache, which machines agree on.
    let probed = location.clone();
    let hang = hang_point("probe");
    let probe = off_runtime(&location.dir, move || {
        hang();
        entries::cache_now(&probed)
    });
    let waited = within();
    let now = match tokio::time::timeout(waited, probe).await {
        Ok(Ok(now)) if is_due(mark.last_pruned_at(), interval, now) => now,
        skipped => {
            mark.release(within()).await;
            return match skipped {
                Err(_) => unanswered("its staging directory", waited),
                Ok(Err(PruneError::EntryDenied { .. })) => None,
                Ok(Err(PruneError::EntryIo { source, .. }))
                    if source.kind() == std::io::ErrorKind::ReadOnlyFilesystem =>
                {
                    None
                }
                Ok(Err(error)) => failed(error),
                Ok(Ok(_)) => None,
            };
        }
    };

    // The thread stops between two entries; the timeout covers a single call that does not return.
    let remaining = stop.saturating_duration_since(Instant::now());
    let deadline = std::time::Instant::now() + remaining;
    let listed = location.clone();
    let work = off_runtime(&location.dir, move || {
        let Some(mut plan) = entries::list_admitted(&listed, &policy, Mode::Remove)? else {
            return Ok(None);
        };
        entries::pause("go-listed");
        let links = plan.links.take();
        let (outcome, stopped) = plan.carry_out(Mode::Remove, Some(deadline));
        Ok(Some((outcome, stopped, links)))
    });
    let stopped = || {
        Some(format!(
            "{dir} is not wholly pruned, a prune after an install stops after {:?}; run `ocx cache prune`",
            limits.work
        ))
    };
    let warning = match tokio::time::timeout(remaining, work).await {
        Err(_) => stopped(),
        Ok(Err(error)) => {
            mark.release(within()).await;
            return failed(error);
        }
        Ok(Ok(None)) => {
            mark.release(within()).await;
            return None;
        }
        Ok(Ok(Some((_, true, _)))) => stopped(),
        // One warning at most, so a failed removal is said before the links.
        Ok(Ok(Some((outcome, false, links)))) => failed_removals(&location.dir, &outcome)
            .or_else(|| links.map(|links| format!("{dir} is not wholly pruned, {links}"))),
    };
    match mark.record_pruned(now, within()).await {
        Ok(()) => warning,
        Err(error) => warning.or_else(|| Some(unrecorded(&location.dir, &error))),
    }
}

#[cfg(test)]
thread_local! {
    /// The step of a prune after an install on this thread whose request never returns.
    static HANG: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
    /// Whether a prune on this thread waits for a held lock, so it has passed its first look at the cache.
    static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What the thread of a request runs first; a test makes one step never return.
fn hang_point(_step: &str) -> impl FnOnce() + Send + 'static {
    #[cfg(test)]
    let hangs = HANG.get() == _step;
    move || {
        #[cfg(test)]
        if hangs {
            loop {
                std::thread::park();
            }
        }
    }
}

/// One warning for all entries that stayed.
fn failed_removals(dir: &Path, outcome: &PruneOutcome) -> Option<String> {
    let mut failed = outcome.removals.iter().filter_map(|removal| match &removal.result {
        RemovalResult::Failed(error) => Some((&removal.path, error)),
        _ => None,
    });
    let (path, error) = failed.next()?;
    Some(format!(
        "{} is not wholly pruned, {} removal(s) failed, the first of '{}': {error}; run `ocx cache prune`",
        dir.display(),
        failed.count() + 1,
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::time::Duration;

    use ocx_util::fs::LockedFile;

    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const MARK: &str = "ocx-cache.json";
    const OLD: &str = "blobs/ghcr.io/sha256/ab/000000000000000000000000000001";
    const NEW: &str = "blobs/ghcr.io/sha256/ab/000000000000000000000000000002";

    /// A marked cache, apart from the home.
    fn cache() -> (tempfile::TempDir, CacheLocation) {
        let temp = tempfile::tempdir().unwrap();
        let location = CacheLocation {
            dir: temp.path().join("cache"),
            home: temp.path().join("home"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        write(&location.dir.join(MARK), b"", Duration::ZERO);
        (temp, location)
    }

    /// Writes `path` with `bytes`, last modified `age` ago.
    fn write(path: &Path, bytes: &[u8], age: Duration) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        aged(path, age);
    }

    fn aged(path: &Path, age: Duration) {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        options.read(true);
        // Windows sets a time only through a writing handle, and opens a directory only with this flag.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(options.write(true), 0x0200_0000);
        options
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - age)
            .unwrap();
    }

    /// Every name below `root` with its modification time; no link is followed.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, SystemTime> {
        let mut found = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(path) = pending.pop() {
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                pending.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            }
            found.insert(path, metadata.modified().unwrap());
        }
        found
    }

    fn older_than(age: Duration) -> RetentionPolicy {
        RetentionPolicy {
            max_age: Some(age),
            max_size: None,
        }
    }

    fn at_most(bytes: u64) -> RetentionPolicy {
        RetentionPolicy {
            max_age: None,
            max_size: Some(bytes),
        }
    }

    fn removed(location: &CacheLocation, outcome: &PruneOutcome) -> Vec<(PathBuf, RemovalKind, u64)> {
        outcome
            .removals
            .iter()
            .map(|removal| {
                let path = removal.path.strip_prefix(&location.dir).unwrap();
                (path.to_path_buf(), removal.kind, removal.size)
            })
            .collect()
    }

    #[tokio::test]
    async fn a_dry_run_of_a_read_only_cache_changes_no_name_and_no_time() {
        let (temp, mut location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        write(&location.dir.join("blobs/.tmp/.tmpAbC123"), b"left", 2 * DAY);
        location.read_only = true;
        let before = snapshot(temp.path());

        let outcome = prune(&location, &at_most(0), Mode::DryRun).await.unwrap();

        assert_eq!(snapshot(temp.path()), before);
        assert!(outcome.local_clock);
        assert_eq!(outcome.removals.len(), 2);
        assert!(
            outcome
                .removals
                .iter()
                .all(|removal| matches!(removal.result, RemovalResult::WouldDelete))
        );
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (0, 0));
    }

    #[tokio::test]
    async fn a_writable_dry_run_takes_the_time_of_the_cache_and_removes_nothing() {
        let (_temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);

        let outcome = prune(&location, &older_than(DAY), Mode::DryRun).await.unwrap();

        assert!(!outcome.local_clock);
        assert_eq!(outcome.removals.len(), 1);
        assert!(location.dir.join(OLD).join("data").exists());
        // The probe file is gone again.
        assert_eq!(std::fs::read_dir(location.dir.join("blobs/.tmp")).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_read_only_cache_is_not_pruned() {
        let (temp, mut location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        location.read_only = true;
        let before = snapshot(temp.path());

        let error = prune(&location, &at_most(0), Mode::Remove).await.unwrap_err();

        assert!(matches!(error, PruneError::ReadOnly { .. }), "{error}");
        assert_eq!(snapshot(temp.path()), before);
    }

    #[tokio::test]
    async fn the_oldest_entries_go_and_the_time_is_recorded() {
        let (_temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"1234", 10 * DAY);
        write(&location.dir.join(OLD).join("digest"), b"12", 10 * DAY);
        write(&location.dir.join(NEW).join("data"), b"12345", DAY);
        // Without `data` the newest file counts.
        let halfway = "blobs/localhost_5000/sha512/cd/000000000000000000000000000003";
        write(&location.dir.join(halfway).join("digest"), b"1", 5 * DAY);

        let outcome = prune(&location, &at_most(5), Mode::Remove).await.unwrap();

        assert_eq!(
            removed(&location, &outcome),
            [
                (OLD.into(), RemovalKind::Blob, 6),
                (halfway.into(), RemovalKind::Blob, 1)
            ]
        );
        assert!(
            outcome
                .removals
                .iter()
                .all(|removal| matches!(removal.result, RemovalResult::Deleted))
        );
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (1, 5));
        assert!(!location.dir.join(OLD).exists());
        assert!(location.dir.join(NEW).join("data").exists());
        assert_eq!(std::fs::read_dir(location.dir.join("blobs/.tmp")).unwrap().count(), 0);
        let mark = std::fs::read_to_string(location.dir.join(MARK)).unwrap();
        assert!(mark.contains("last_pruned_at"), "{mark}");
    }

    #[tokio::test]
    async fn without_a_limit_only_abandoned_files_of_ocx_go() {
        let (_temp, location) = cache();
        let tmp = location.dir.join("blobs/.tmp");
        write(&location.dir.join(OLD).join("data"), b"old", 1000 * DAY);
        write(&tmp.join(".tmpAbC123"), b"four", 2 * DAY);
        write(&tmp.join("prune-AbC123/entry/data"), b"123", 2 * DAY);
        aged(&tmp.join("prune-AbC123"), 2 * DAY);
        let kept = [
            ".tmpYoung1",
            "prune-Young1",
            ".tmp-short",
            "prune-AbC1234",
            "notes",
            ".tmpDir123",
            "prune-File12",
        ];
        write(&tmp.join(kept[0]), b"", DAY / 2);
        std::fs::create_dir(tmp.join(kept[1])).unwrap();
        for name in [kept[2], kept[3], kept[4], kept[6]] {
            write(&tmp.join(name), b"", 2 * DAY);
        }
        std::fs::create_dir(tmp.join(kept[5])).unwrap();
        aged(&tmp.join(kept[5]), 2 * DAY);

        let outcome = prune(&location, &RetentionPolicy::default(), Mode::Remove)
            .await
            .unwrap();

        let mut gone = removed(&location, &outcome);
        gone.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(
            gone,
            [
                ("blobs/.tmp/.tmpAbC123".into(), RemovalKind::Temp, 4),
                ("blobs/.tmp/prune-AbC123".into(), RemovalKind::Temp, 3)
            ]
        );
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (1, 3));
        let mut left: Vec<_> = std::fs::read_dir(&tmp)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = kept.map(str::to_owned);
        expected.sort();
        assert_eq!(left, expected);
    }

    #[tokio::test]
    async fn an_entry_still_being_written_stays() {
        let (_temp, location) = cache();
        let writing = location.dir.join(OLD);
        write(&writing.join("digest"), b"12", DAY / 2);

        let outcome = prune(&location, &at_most(0), Mode::Remove).await.unwrap();
        assert_eq!(removed(&location, &outcome), []);
        assert!(writing.join("digest").exists());

        write(&writing.join("data"), b"new", Duration::ZERO);
        let outcome = prune(&location, &at_most(0), Mode::Remove).await.unwrap();
        assert_eq!(removed(&location, &outcome), [(OLD.into(), RemovalKind::Blob, 5)]);
    }

    #[test]
    fn a_file_that_arrives_while_the_moved_entry_is_emptied_goes_too() {
        let temp = tempfile::tempdir().unwrap();
        let holder = temp.path().join("prune-AbC123");
        write(&holder.join("entry/data"), b"late", Duration::ZERO);
        let mut calls = 0;

        entries::empty(&holder, |path| {
            calls += 1;
            if calls == 1 {
                let cause = std::io::ErrorKind::DirectoryNotEmpty.into();
                return Err(ocx_util::error::FileError::new(path, cause));
            }
            ocx_util::fs::protected_tree::remove_tree_blocking(path)
        })
        .unwrap();

        assert_eq!(calls, 2);
        assert!(!holder.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_entries_ocx_could_have_written_are_touched() {
        use std::os::unix::fs::symlink;

        let (temp, location) = cache();
        let dir = &location.dir;
        let hex = "000000000000000000000000000009";
        let outside = temp.path().join("outside");
        for path in ["a/sha256/ab", "sha256/ab", "ab", ""] {
            write(&outside.join(path).join(hex).join("data"), b"keep", 10 * DAY);
        }
        let strangers = [
            "notes".to_owned(),
            "blobs/notes".to_owned(),
            "blobs/ghcr.io/notes".to_owned(),
            "blobs/ghcr.io/sha256/ab/notes".to_owned(),
            format!("blobs/ghcr:io/sha256/ab/{hex}/data"),
            format!("blobs/ocx-export.json/sha256/ab/{hex}/data"),
            format!("blobs/ghcr.io/md5/ab/{hex}/data"),
            format!("blobs/ghcr.io/sha256/AC/{hex}/data"),
            format!("blobs/ghcr.io/sha256/abc/{hex}/data"),
            format!("blobs/ghcr.io/sha256/ab/{hex}0/data"),
            "blobs/ghcr.io/sha256/ab/00000000000000000000000000000G/data".to_owned(),
        ];
        for stranger in &strangers {
            write(&dir.join(stranger), b"keep", 10 * DAY);
        }
        write(&dir.join(OLD).join("data"), b"old", 10 * DAY);
        // A link inside an entry goes with the entry, its target stays.
        symlink(&outside, dir.join(OLD).join("link")).unwrap();
        symlink(outside.join("a"), dir.join("blobs/linked.io")).unwrap();
        std::fs::create_dir_all(dir.join("blobs/quay.io/sha256")).unwrap();
        symlink(outside.join("ab"), dir.join("blobs/quay.io/sha256/cd")).unwrap();
        symlink(outside.join("sha256"), dir.join("blobs/quay.io/sha384")).unwrap();
        symlink(outside.join(hex), dir.join("blobs/ghcr.io/sha256/ab").join(hex)).unwrap();
        let before = snapshot(&outside);

        let outcome = prune(&location, &at_most(0), Mode::Remove).await.unwrap();

        assert_eq!(removed(&location, &outcome), [(OLD.into(), RemovalKind::Blob, 3)]);
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (0, 0));
        assert_eq!(snapshot(&outside), before);
        for stranger in &strangers {
            assert!(dir.join(stranger).exists(), "{stranger}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cache_that_may_be_something_else_is_refused() {
        use std::os::unix::fs::symlink;

        let (temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let root = temp.path().to_path_buf();
        let refused = [
            CacheLocation {
                home: location.dir.clone(),
                ..location.clone()
            },
            CacheLocation {
                home: location.dir.join("home"),
                ..location.clone()
            },
            CacheLocation {
                home: root.clone(),
                ..location.clone()
            },
            CacheLocation {
                blob_dirs: vec![location.dir.join("blobs")],
                ..location.clone()
            },
        ];
        let before = snapshot(&root);
        for case in &refused {
            for mode in [Mode::DryRun, Mode::Remove] {
                let error = prune(case, &at_most(0), mode).await.unwrap_err();
                assert!(matches!(error, PruneError::Refused { .. }), "{error}");
                assert_eq!(error.help(), None, "no file makes an overlap a cache");
            }
        }
        assert_eq!(snapshot(&root), before);

        let mark = location.dir.join(MARK);
        let elsewhere = root.join("elsewhere");
        write(&elsewhere, b"", Duration::ZERO);
        std::fs::remove_file(&mark).unwrap();
        for plant in ["nothing", "link", "directory"] {
            match plant {
                "link" => symlink(&elsewhere, &mark).unwrap(),
                "directory" => {
                    std::fs::remove_file(&mark).unwrap();
                    std::fs::create_dir(&mark).unwrap();
                }
                _ => {}
            }
            let error = prune(&location, &at_most(0), Mode::Remove).await.unwrap_err();
            assert!(matches!(error, PruneError::Refused { .. }), "{plant}: {error}");
            let help = format!("if it is only a cache, create an empty file {}", mark.display());
            assert_eq!(error.help(), (plant == "nothing").then_some(help), "{plant}");
            assert!(location.dir.join(OLD).join("data").exists());
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cache_without_a_real_blobs_directory_has_nothing_to_prune() {
        let (temp, location) = cache();
        let outcome = prune(&location, &at_most(0), Mode::Remove).await.unwrap();
        assert!(outcome.removals.is_empty());
        assert!(!location.dir.join("blobs").exists());

        let outside = temp.path().join("outside");
        write(
            &outside.join("ghcr.io/sha256/ab/000000000000000000000000000001/data"),
            b"keep",
            10 * DAY,
        );
        std::os::unix::fs::symlink(&outside, location.dir.join("blobs")).unwrap();
        let before = snapshot(&outside);
        let outcome = prune(&location, &at_most(0), Mode::Remove).await.unwrap();
        assert!(outcome.removals.is_empty());
        assert_eq!(snapshot(&outside), before);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_linked_staging_directory_takes_nothing() {
        let (temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let outside = temp.path().join("outside");
        write(&outside.join(".tmpAbC123"), b"keep", 10 * DAY);
        std::os::unix::fs::symlink(&outside, location.dir.join("blobs/.tmp")).unwrap();
        let before = snapshot(&outside);

        let error = prune(&location, &at_most(0), Mode::Remove).await.unwrap_err();
        assert!(matches!(error, PruneError::EntryIo { .. }), "{error}");
        let outcome = prune(&location, &at_most(0), Mode::DryRun).await.unwrap();

        assert!(outcome.local_clock);
        assert_eq!(removed(&location, &outcome), [(OLD.into(), RemovalKind::Blob, 3)]);
        assert!(location.dir.join(OLD).join("data").exists());
        assert_eq!(snapshot(&outside), before);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_removal_does_not_stop_the_next_one() {
        use std::os::unix::fs::PermissionsExt as _;

        let (_temp, location) = cache();
        let stuck = "blobs/ghcr.io/sha256/ee/000000000000000000000000000004";
        write(&location.dir.join(stuck).join("data"), b"stuck", 20 * DAY);
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let parent = location.dir.join(stuck).parent().unwrap().to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();

        let outcome = prune(&location, &at_most(0), Mode::Remove).await;
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let outcome = outcome.unwrap();

        assert!(
            matches!(&outcome.removals[0].result, RemovalResult::Failed(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied),
            "{:?}",
            outcome.removals[0]
        );
        assert!(matches!(outcome.removals[1].result, RemovalResult::Deleted));
        assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (1, 5));
        assert!(location.dir.join(stuck).join("data").exists());
        assert!(!location.dir.join(OLD).exists());
        assert_eq!(std::fs::read_dir(location.dir.join("blobs/.tmp")).unwrap().count(), 0);
    }

    const SHORT: Wait = Wait {
        total: Duration::from_millis(100),
        retry: Duration::from_millis(10),
    };

    fn hold(location: &CacheLocation) -> LockedFile {
        LockedFile::try_existing_exclusive_blocking(&location.dir.join(MARK))
            .unwrap()
            .expect("free")
    }

    #[tokio::test]
    async fn a_lock_held_too_long_is_locked_and_nothing_goes() {
        let (_temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let _held = hold(&location);

        let error = prune_waiting(&location, &at_most(0), Mode::Remove, SHORT)
            .await
            .unwrap_err();

        assert!(matches!(error, PruneError::Locked { .. }), "{error}");
        assert!(location.dir.join(OLD).join("data").exists());
        // A dry run takes no lock.
        let outcome = prune(&location, &at_most(0), Mode::DryRun).await.unwrap();
        assert_eq!(outcome.removals.len(), 1);
    }

    #[tokio::test]
    async fn a_lock_that_is_released_is_taken() {
        let (_temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let held = hold(&location);
        let release = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(held);
        };
        let wait = Wait {
            total: Duration::from_secs(10),
            retry: Duration::from_millis(10),
        };
        let policy = at_most(0);

        let (outcome, ()) = tokio::join!(prune_waiting(&location, &policy, Mode::Remove, wait), release);

        assert_eq!(outcome.unwrap().removals.len(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_mark_that_cannot_be_opened_for_writing_stops_the_prune() {
        use std::os::unix::fs::PermissionsExt as _;

        let (_temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        std::fs::set_permissions(location.dir.join(MARK), std::fs::Permissions::from_mode(0o444)).unwrap();

        let error = prune(&location, &at_most(0), Mode::Remove).await.unwrap_err();

        assert!(matches!(error, PruneError::LockDenied { .. }), "{error}");
        let cause = std::error::Error::source(&error).expect("the reason").to_string();
        assert!(!error.to_string().contains(&cause), "printed twice in a chain: {error}");
        assert!(location.dir.join(OLD).join("data").exists());
    }

    const AMPLE: Limits = Limits {
        answer: Duration::from_secs(10),
        work: Duration::from_secs(10),
        total: Duration::from_secs(20),
    };
    const ALWAYS: PruneInterval = PruneInterval::Always;

    fn every(age: Duration) -> PruneInterval {
        PruneInterval::Every(age.into())
    }

    /// A marked cache with one entry of ten days ago, last pruned at `last`.
    fn pruned_at(last: &str) -> (tempfile::TempDir, CacheLocation) {
        let (temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let mark = location.dir.join(MARK);
        std::fs::write(&mark, format!(r#"{{"last_pruned_at":"{last}"}}"#)).unwrap();
        // Windows reads this time instead while a lock is held.
        if cfg!(windows)
            && let Ok(last) = chrono::DateTime::parse_from_rfc3339(last)
        {
            let file = std::fs::File::options().write(true).open(&mark).unwrap();
            file.set_modified(last.into()).unwrap();
        }
        (temp, location)
    }

    fn ago(age: Duration) -> String {
        chrono::DateTime::<chrono::Utc>::from(SystemTime::now() - age).to_rfc3339()
    }

    fn mark_of(location: &CacheLocation) -> String {
        std::fs::read_to_string(location.dir.join(MARK)).unwrap()
    }

    async fn after_install(location: &CacheLocation, interval: PruneInterval) -> Option<String> {
        prune_after_install_within(location, &older_than(DAY), interval, AMPLE)
            .await
            .map(|warning| warning.to_string())
    }

    #[tokio::test]
    async fn a_due_prune_after_an_install_removes_and_records_without_a_warning() {
        for last in [ago(2 * DAY).as_str(), "2999-01-01T00:00:00Z", "soon"] {
            let (_temp, location) = pruned_at(last);

            assert_eq!(after_install(&location, every(DAY)).await, None, "{last}");

            assert!(!location.dir.join(OLD).exists(), "{last}");
            let mark = mark_of(&location);
            assert!(mark.contains("last_pruned_at") && !mark.contains(last), "{mark}");
        }
    }

    #[tokio::test]
    async fn nothing_happens_when_no_prune_is_wanted_or_due() {
        let (temp, location) = pruned_at(&ago(DAY / 2));
        let read_only = CacheLocation {
            read_only: true,
            ..location.clone()
        };
        let before = snapshot(temp.path());

        assert_eq!(after_install(&location, every(DAY)).await, None);
        assert_eq!(after_install(&location, PruneInterval::Never).await, None);
        assert_eq!(after_install(&read_only, ALWAYS).await, None);
        let unlimited = prune_after_install(&location, &RetentionPolicy::default(), ALWAYS).await;
        assert_eq!(unlimited, None);

        assert_eq!(snapshot(temp.path()), before);
    }

    #[tokio::test]
    async fn a_held_lock_is_silent_until_the_last_prune_is_a_week_overdue() {
        let ahead = "2999-01-01T00:00:00Z".to_owned();
        for (last, warns) in [
            (ago(3 * DAY), false),
            (ago(9 * DAY), true),
            ("soon".to_owned(), false),
            (ahead, false),
        ] {
            let (_temp, location) = pruned_at(&last);
            let _held = hold(&location);

            let warning = after_install(&location, every(DAY)).await;

            assert_eq!(warning.is_some(), warns, "{last}: {warning:?}");
            assert!(location.dir.join(OLD).exists());
        }
    }

    #[tokio::test]
    async fn a_prune_that_takes_too_long_warns_once_and_records_the_time() {
        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        let limits = Limits {
            work: Duration::ZERO,
            ..AMPLE
        };

        let warning = prune_after_install_within(&location, &older_than(DAY), ALWAYS, limits)
            .await
            .expect("a warning");

        assert!(warning.message.contains("`ocx cache prune`"), "{warning}");
        assert!(location.dir.join(OLD).exists());
        assert!(!mark_of(&location).contains("2001"));
    }

    #[tokio::test]
    async fn a_failed_prune_warns_once_and_records_nothing() {
        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        // The probe for the time of the cache cannot make a directory of a file.
        write(&location.dir.join("blobs/.tmp"), b"", Duration::ZERO);

        let warning = after_install(&location, ALWAYS).await.expect("a warning");

        assert!(warning.contains("is not pruned"), "{warning}");
        assert!(mark_of(&location).contains("2001"));
    }

    #[tokio::test]
    async fn a_refused_directory_is_one_warning() {
        let (_temp, mut location) = pruned_at("2001-01-01T00:00:00Z");
        location.home = location.dir.clone();

        let warning = after_install(&location, ALWAYS).await.expect("a warning");

        assert!(warning.contains("overlaps the OCX home"), "{warning}");
        assert!(location.dir.join(OLD).exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cache_that_cannot_be_written_is_silent() {
        use std::os::unix::fs::PermissionsExt as _;

        for read_only in [MARK, "blobs/.tmp"] {
            let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
            std::fs::create_dir_all(location.dir.join("blobs/.tmp")).unwrap();
            let path = location.dir.join(read_only);
            let writable = std::fs::metadata(&path).unwrap().permissions();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o555)).unwrap();

            let warning = after_install(&location, ALWAYS).await;
            std::fs::set_permissions(&path, writable).unwrap();

            assert_eq!(warning, None, "{read_only}");
            assert!(location.dir.join(OLD).exists());
            assert!(mark_of(&location).contains("2001"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_entry_that_stays_is_one_warning_after_an_install() {
        use std::os::unix::fs::PermissionsExt as _;

        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        let parent = location.dir.join(OLD).parent().unwrap().to_path_buf();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();

        let warning = after_install(&location, ALWAYS).await;
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();

        let warning = warning.expect("a warning");
        assert!(warning.contains("1 removal(s)"), "{warning}");
        assert!(!mark_of(&location).contains("2001"));
    }

    #[tokio::test]
    async fn a_time_that_cannot_be_written_keeps_the_report_of_what_was_removed() {
        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        mark::FAIL_RECORD.set(true);

        let outcome = prune(&location, &older_than(DAY), Mode::Remove).await;
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let warning = after_install(&location, ALWAYS).await;
        mark::FAIL_RECORD.set(false);

        assert_eq!(outcome.unwrap().removals.len(), 1);
        let warning = warning.expect("a warning");
        assert!(warning.contains("time of the prune"), "{warning}");
    }

    /// Takes all permissions of `dir`; `false` for a user who reads it anyway, as root does.
    #[cfg(unix)]
    fn hide(dir: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::read_dir(dir).is_err()
    }

    #[cfg(unix)]
    fn show(dir: &Path) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    const HIDDEN: &str = "blobs/ghcr.io/sha256/ee";

    #[cfg(unix)]
    #[tokio::test]
    async fn a_directory_that_cannot_be_read_is_one_failure_and_the_rest_goes() {
        let entry = format!("{HIDDEN}/000000000000000000000000000004");
        for name in [HIDDEN, &entry] {
            let (_temp, location) = cache();
            let hidden = location.dir.join(name);
            write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
            write(&location.dir.join(&entry).join("data"), b"stuck", 10 * DAY);
            if !hide(&hidden) {
                return;
            }

            let dry = prune(&location, &at_most(0), Mode::DryRun).await;
            let outcome = prune(&location, &at_most(0), Mode::Remove).await;
            show(&hidden);

            let (dry, outcome) = (dry.unwrap(), outcome.unwrap());
            for found in [&dry, &outcome] {
                assert_eq!(
                    removed(&location, found),
                    [(name.into(), RemovalKind::Blob, 0), (OLD.into(), RemovalKind::Blob, 3)]
                );
                assert!(matches!(&found.removals[0].result, RemovalResult::Failed(error)
                    if error.kind() == std::io::ErrorKind::PermissionDenied));
            }
            assert!(matches!(dry.removals[1].result, RemovalResult::WouldDelete));
            assert!(!location.dir.join(OLD).exists());
            assert_eq!((outcome.remaining_count, outcome.remaining_bytes), (0, 0));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_blobs_itself_not_listable_is_an_error() {
        for (name, is_error) in [("blobs", true), ("blobs/.tmp", false)] {
            let (_temp, location) = cache();
            let hidden = location.dir.join(name);
            std::fs::create_dir_all(&hidden).unwrap();
            if !hide(&hidden) {
                return;
            }

            let result = prune(&location, &at_most(0), Mode::DryRun).await;
            show(&hidden);

            if is_error {
                assert!(matches!(result, Err(PruneError::EntryDenied { .. })), "{result:?}");
            } else {
                assert_eq!(
                    removed(&location, &result.unwrap()),
                    [(name.into(), RemovalKind::Temp, 0)]
                );
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_directory_that_cannot_be_listed_is_one_warning_after_an_install() {
        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        let hidden = location.dir.join(HIDDEN);
        std::fs::create_dir_all(&hidden).unwrap();
        if !hide(&hidden) {
            return;
        }

        let warning = after_install(&location, ALWAYS).await;
        show(&hidden);

        let warning = warning.expect("a warning");
        assert!(warning.contains("1 removal(s)"), "{warning}");
        assert!(!location.dir.join(OLD).exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn links_are_one_warning_after_an_install() {
        let (temp, location) = pruned_at("2001-01-01T00:00:00Z");
        for name in ["one.io", "two.io"] {
            std::os::unix::fs::symlink(temp.path(), location.dir.join("blobs").join(name)).unwrap();
        }

        let warning = after_install(&location, ALWAYS).await.expect("a warning");

        assert!(warning.contains("and 1 more are links"), "{warning}");
        assert!(!location.dir.join(OLD).exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cache_path_that_changes_while_the_lock_is_waited_for_is_refused() {
        use std::os::unix::fs::symlink;

        let (temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let held = hold(&location);
        let link = temp.path().join("link");
        symlink(&location.dir, &link).unwrap();
        // A marked home: a cache in every way but that it is the home.
        write(&location.home.join(MARK), b"", Duration::ZERO);
        write(&location.home.join(OLD).join("data"), b"home", 10 * DAY);
        let through_link = CacheLocation {
            dir: link.clone(),
            ..location.clone()
        };
        let retarget = async {
            let started = Instant::now();
            while !WAITING.get() {
                assert!(
                    started.elapsed() < Duration::from_secs(10),
                    "the prune never waited for the lock"
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            std::fs::remove_file(&link).unwrap();
            symlink(&location.home, &link).unwrap();
            drop(held);
        };
        let wait = Wait {
            total: Duration::from_secs(10),
            retry: Duration::from_millis(10),
        };
        let policy = at_most(0);

        let (outcome, ()) = tokio::join!(prune_waiting(&through_link, &policy, Mode::Remove, wait), retarget);

        assert!(matches!(outcome, Err(PruneError::Refused { .. })), "{outcome:?}");
        assert!(location.home.join(OLD).join("data").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_mark_linked_to_another_file_is_refused_and_keeps_its_content() {
        let (temp, location) = cache();
        write(&location.dir.join(OLD).join("data"), b"old", 10 * DAY);
        let victim = temp.path().join("victim");
        write(&victim, b"keep", Duration::ZERO);
        std::fs::remove_file(location.dir.join(MARK)).unwrap();
        std::fs::hard_link(&victim, location.dir.join(MARK)).unwrap();

        let error = prune(&location, &at_most(0), Mode::Remove).await.unwrap_err();
        assert!(error.to_string().contains("hard link to another file"), "{error}");
        assert!(matches!(error, PruneError::Refused { .. }), "{error}");

        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert!(location.dir.join(OLD).join("data").exists());
    }

    #[tokio::test]
    async fn a_missing_mark_is_named_after_an_install_with_what_to_do() {
        let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
        std::fs::remove_file(location.dir.join(MARK)).unwrap();

        let warning = after_install(&location, ALWAYS).await.expect("a warning");

        assert!(warning.contains("create an empty file"), "{warning}");
    }

    #[tokio::test]
    async fn a_step_that_does_not_answer_is_warned_about_within_the_total() {
        let short = Limits {
            answer: Duration::from_secs(1),
            ..AMPLE
        };
        let capped = Limits {
            total: Duration::from_millis(300),
            ..AMPLE
        };
        for (step, limits, says) in [
            ("look", short, "it did not answer within 1s"),
            ("probe", short, "its staging directory did not answer within 1s"),
            (
                "look",
                capped,
                "did not answer within the 300ms a prune after an install may take",
            ),
        ] {
            let (_temp, location) = pruned_at("2001-01-01T00:00:00Z");
            HANG.set(step);
            let started = Instant::now();

            let warning = prune_after_install_within(&location, &older_than(DAY), ALWAYS, limits).await;
            HANG.set("");

            let warning = warning.expect("a warning");
            assert!(warning.message.contains(says), "{step}: {warning}");
            assert!(started.elapsed() < Duration::from_secs(5), "{step}");
            assert!(location.dir.join(OLD).exists());
        }
    }
}
