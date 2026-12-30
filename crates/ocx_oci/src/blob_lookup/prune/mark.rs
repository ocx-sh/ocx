// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The lock and the document on `ocx-cache.json`.
//!
//! A cache on a network drive can hang any call, so each one runs in [`ocx_util::detached`].

use std::io::{self, Read as _};
use std::path::Path;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, SecondsFormat, Utc};
use ocx_util::detached::{self, DetachedError};
use ocx_util::fs::{FileLock, LockedFile};
use serde_json::{Map, Value};

use super::super::writer::CACHE_MARK_FILE as MARK_FILE;

const SCHEMA_VERSION: &str = "schema_version";
const LAST_PRUNED_AT: &str = "last_pruned_at";
/// Far above any document OCX writes; a larger file counts as damaged.
const MAX_BYTES: u64 = 64 * 1024;
const THREAD: &str = "ocx-cache-mark";

/// What a request for the lock on a cache's mark came to.
#[derive(Debug)]
pub(super) enum Request {
    Locked(Mark),
    /// Another process or machine holds the lock.
    Held,
    /// The file system has no locks.
    Unsupported,
    /// The mark is another name of a file that is no mark, which a write would destroy.
    #[cfg_attr(not(unix), expect(dead_code, reason = "only unix counts the names of a file"))]
    Shared,
    Denied(io::Error),
    Failed(io::Error),
    /// No answer in time.
    NoAnswer,
}

/// The locked mark of a cache; dropping it releases the lock.
#[derive(Debug)]
pub(super) struct Mark {
    file: LockedFile,
    /// The whole object, so that fields of a later release survive a write.
    document: Map<String, Value>,
}

/// Asks once for the lock on the mark in `dir`, without waiting for another holder and without creating it.
pub(super) async fn lock(dir: &Path, answer_within: Duration) -> Request {
    let path = dir.join(MARK_FILE);
    detached::run_within(THREAD, answer_within, move || request(&path))
        .await
        .unwrap_or_else(|error| match error {
            DetachedError::Timeout => Request::NoAnswer,
            error => Request::Failed(io::Error::other(error)),
        })
}

/// The time of the last prune, read without the lock. Blocking.
///
/// `None` as for [`Mark::last_pruned_at`]. Where the lock of another process blocks the read, as on Windows and SMB, it
/// is the time the file was last written, which only a prune changes.
pub(super) fn peek_last_pruned_at(dir: &Path) -> Option<SystemTime> {
    let (file, _) = ocx_util::fs::open_regular(&dir.join(MARK_FILE)).ok()??;
    let mut bytes = Vec::new();
    match (&file).take(MAX_BYTES).read_to_end(&mut bytes) {
        Ok(_) => pruned_at(&serde_json::from_slice(&bytes).ok()?),
        Err(error) if FileLock::blocks_read(&error) => file.metadata().ok()?.modified().ok(),
        Err(_) => None,
    }
}

fn pruned_at(document: &Map<String, Value>) -> Option<SystemTime> {
    let text = document.get(LAST_PRUNED_AT)?.as_str()?;
    DateTime::parse_from_rfc3339(text).ok().map(SystemTime::from)
}

/// [`lock`] on its own thread.
fn request(path: &Path) -> Request {
    #[cfg(any(test, feature = "__testing"))]
    match ocx_env::__OCX_TESTING_CACHE_LOCK.get().as_deref() {
        Some("hang") => loop {
            std::thread::park();
        },
        Some("unsupported") => return Request::Unsupported,
        _ => {}
    }
    let mut file = match LockedFile::try_existing_exclusive_blocking(path) {
        Ok(Some(file)) => file,
        Ok(None) => return Request::Held,
        Err(error) => return refused(error.cause),
    };
    // Empty or damaged counts as never pruned.
    let document: Map<String, Value> = match file.read_blocking(MAX_BYTES) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if FileLock::blocks_read(&error.cause) => return Request::Held,
        Err(error) => return Request::Failed(error.cause),
    };
    // Two names of a real mark are fine: on NFS it is published by a link, and a crash can leave the other name.
    #[cfg(unix)]
    if !document.contains_key(SCHEMA_VERSION) {
        match file.metadata_blocking() {
            Ok(metadata) if std::os::unix::fs::MetadataExt::nlink(&metadata) > 1 => return Request::Shared,
            Ok(_) => {}
            Err(error) => return Request::Failed(error.cause),
        }
    }
    Request::Locked(Mark { file, document })
}

fn refused(error: io::Error) -> Request {
    if FileLock::is_unsupported(&error) {
        Request::Unsupported
    } else if error.kind() == io::ErrorKind::PermissionDenied {
        Request::Denied(error)
    } else {
        Request::Failed(error)
    }
}

#[cfg(test)]
thread_local! {
    /// Makes every write of the time on this thread fail.
    pub(super) static FAIL_RECORD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Mark {
    /// When the last prune finished; `None` for never, also for a time nothing can read.
    pub(super) fn last_pruned_at(&self) -> Option<SystemTime> {
        pruned_at(&self.document)
    }

    /// Releases the lock without writing; closing the file can hang, so not on the caller's thread.
    pub(super) async fn release(self, answer_within: Duration) {
        // Nothing to report: a thread that stays releases the lock when the process ends.
        let _ = detached::run_within(THREAD, answer_within, move || drop(self)).await;
    }

    /// Writes `at` as the time of the last prune, then releases the lock.
    ///
    /// # Errors
    ///
    /// The write or the sync failed, or did not return within `answer_within`.
    pub(super) async fn record_pruned(mut self, at: SystemTime, answer_within: Duration) -> io::Result<()> {
        #[cfg(test)]
        if FAIL_RECORD.get() {
            return Err(io::Error::other("a test fails this write"));
        }
        let at = DateTime::<Utc>::from(at).to_rfc3339_opts(SecondsFormat::Secs, true);
        detached::run_within(THREAD, answer_within, move || {
            self.document.entry(SCHEMA_VERSION).or_insert(1.into());
            self.document.insert(LAST_PRUNED_AT.to_owned(), at.into());
            let bytes = serde_json::to_vec(&self.document)?;
            self.file.overwrite_blocking(&bytes).map_err(|error| error.cause)
        })
        .await
        .map_err(io::Error::other)?
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufRead as _;
    use std::path::PathBuf;
    use std::process::Stdio;

    use ocx_util::retention::RetentionPolicy;
    use ocx_util::value_format::PruneInterval;

    use super::super::super::CacheLocation;
    use super::super::{Limits, Mode, Wait, prune_after_install_within, prune_waiting};
    use super::*;

    const EVERYTHING: RetentionPolicy = RetentionPolicy {
        max_age: None,
        max_size: Some(0),
    };

    /// A positional test filter that matches no test and tells a child which cache to use.
    const CHILD_DIR: &str = "ocx-child-cache=";
    const SOON: Duration = Duration::from_secs(10);

    fn child_dir() -> Option<PathBuf> {
        std::env::args().find_map(|argument| argument.strip_prefix(CHILD_DIR).map(PathBuf::from))
    }

    /// This test binary again, running only `test` of this module.
    #[expect(clippy::disallowed_types, reason = "a test runs its own binary as a second process")]
    fn child(test: &str, dir: &Path) -> std::process::Command {
        let module = "blob_lookup::prune::mark::tests";
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                &format!("{module}::{test}"),
                "--nocapture",
                "--test-threads=1",
            ])
            .arg(format!("{CHILD_DIR}{}", dir.display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        command
    }

    fn marked(content: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MARK_FILE), content).unwrap();
        dir
    }

    async fn locked(dir: &Path) -> Mark {
        match lock(dir, SOON).await {
            Request::Locked(mark) => mark,
            other => panic!("the lock is free, got {other:?}"),
        }
    }

    /// Child half of `a_lock_held_by_another_process_is_held`; does nothing in an ordinary run.
    #[test]
    fn child_holds_the_lock() {
        let Some(dir) = child_dir() else { return };
        let _held = LockedFile::try_existing_exclusive_blocking(&dir.join(MARK_FILE))
            .unwrap()
            .expect("free");
        println!("ocx-child-ready");
        // Until the parent closes the pipe.
        std::io::stdin().read_line(&mut String::new()).unwrap();
    }

    #[tokio::test]
    async fn a_lock_held_by_another_process_is_held() {
        let dir = marked("");
        let mut holder = child("child_holds_the_lock", dir.path()).spawn().unwrap();
        // Kept open until the child ends, which still prints its test result.
        let mut printed = io::BufReader::new(holder.stdout.take().unwrap()).lines();
        let ready = printed.by_ref().any(|line| line.unwrap().contains("ocx-child-ready"));
        assert!(ready, "the child never got the lock");

        let second = lock(dir.path(), SOON).await;
        assert!(matches!(second, Request::Held), "{second:?}");

        drop(holder.stdin.take());
        printed.for_each(drop);
        assert!(holder.wait().unwrap().success(), "the child failed");
        locked(dir.path()).await;
    }

    /// Child half of the two tests of the test variable; does nothing in an ordinary run.
    #[tokio::test]
    async fn child_asks_for_the_lock() {
        let Some(dir) = child_dir() else { return };
        let request = lock(&dir, Duration::from_millis(200)).await;
        println!("ocx-child-got {request:?}");

        let location = CacheLocation {
            home: dir.join("home"),
            dir: dir.join("cache"),
            blob_dirs: Vec::new(),
            read_only: false,
        };
        std::fs::create_dir_all(location.dir.join("blobs")).unwrap();
        std::fs::write(location.dir.join(MARK_FILE), "").unwrap();
        let policy = RetentionPolicy {
            max_age: Some(Duration::from_secs(1)),
            max_size: None,
        };
        let limits = Limits {
            answer: Duration::from_secs(1),
            work: SOON,
            total: SOON,
        };
        let entry = location
            .dir
            .join("blobs/ghcr.io/sha256/ab/000000000000000000000000000001");
        std::fs::create_dir_all(&entry).unwrap();
        std::fs::write(entry.join("data"), "old").unwrap();
        let wait = Wait {
            total: Duration::from_millis(100),
            retry: Duration::from_millis(10),
        };
        match prune_waiting(&location, &EVERYTHING, Mode::Remove, wait).await {
            Ok(outcome) => println!("ocx-child-pruned {} left {}", outcome.removals.len(), entry.exists()),
            Err(error) => println!("ocx-child-refused {:?}", ocx_exit::ClassifyExitCode::classify(&error)),
        }
        let warning = prune_after_install_within(&location, &policy, PruneInterval::Always, limits).await;
        let warning = warning.map(|warning| warning.message).unwrap_or_default();
        println!("ocx-child-warned {warning}");
    }

    /// Everything a child with the test variable at `value` printed; fails when it does not end.
    fn asked_with(value: &str) -> String {
        let dir = marked("");
        let mut asking = child("child_asks_for_the_lock", dir.path())
            .env(ocx_env::__OCX_TESTING_CACHE_LOCK.name, value)
            .spawn()
            .unwrap();
        let mut stdout = asking.stdout.take().unwrap();
        let (sender, printed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let read = io::Read::read_to_string(&mut stdout, &mut text).map(|_| text);
            let _ = sender.send(read);
        });
        let printed = printed.recv_timeout(Duration::from_secs(60));
        if printed.is_err() {
            asking.kill().unwrap();
        }
        assert!(asking.wait().unwrap().success(), "the child failed or did not end");
        printed.expect("the child did not end").unwrap()
    }

    #[test]
    fn a_request_that_hangs_does_not_keep_the_process_alive() {
        let printed = asked_with("hang");
        assert!(printed.contains("ocx-child-got NoAnswer"), "{printed}");
        assert!(printed.contains("its lock did not answer within 1s"), "{printed}");
        assert!(printed.contains("ocx-child-refused Some(TempFail)"), "{printed}");
    }

    #[test]
    fn a_file_system_without_locks_is_its_own_outcome() {
        let printed = asked_with("unsupported");
        assert!(printed.contains("ocx-child-got Unsupported"), "{printed}");
        assert!(printed.contains("its file system has no locks"), "{printed}");
        assert!(printed.contains("ocx-child-pruned 1 left false"), "{printed}");
    }

    #[tokio::test]
    async fn an_absent_mark_stays_absent() {
        let dir = tempfile::tempdir().unwrap();
        let request = lock(dir.path(), SOON).await;
        assert!(
            matches!(&request, Request::Failed(error) if error.kind() == io::ErrorKind::NotFound),
            "{request:?}"
        );
        assert!(!dir.path().join(MARK_FILE).exists());
    }

    #[test]
    fn a_refusal_is_sorted_by_what_the_caller_can_do() {
        let denied = refused(io::ErrorKind::PermissionDenied.into());
        assert!(
            matches!(&denied, Request::Denied(error) if error.kind() == io::ErrorKind::PermissionDenied),
            "{denied:?}"
        );
        assert!(matches!(
            refused(io::ErrorKind::Unsupported.into()),
            Request::Unsupported
        ));
        assert!(matches!(
            refused(io::ErrorKind::ReadOnlyFilesystem.into()),
            Request::Failed(_)
        ));
    }

    #[tokio::test]
    async fn a_write_keeps_the_file_and_the_fields_it_does_not_know() {
        let before =
            r#"{"schema_version":1,"later":{"a":[1,2]},"last_pruned_at":"2001-01-01T00:00:00.123456789+00:00"}"#;
        let dir = marked(before);
        // A rename over the mark would give it another inode, and a waiter would lock a file nobody asks for.
        #[cfg(unix)]
        let inode = || std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(dir.path().join(MARK_FILE)).unwrap());
        #[cfg(unix)]
        let before_write = inode();

        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_531_200);
        locked(dir.path()).await.record_pruned(at, SOON).await.unwrap();

        assert_eq!(
            std::fs::read_to_string(dir.path().join(MARK_FILE)).unwrap(),
            r#"{"schema_version":1,"later":{"a":[1,2]},"last_pruned_at":"2026-12-29T08:00:00Z"}"#
        );
        assert_eq!(locked(dir.path()).await.last_pruned_at(), Some(at));
        #[cfg(unix)]
        assert_eq!(inode(), before_write);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_a_second_name_of_another_file_is_not_locked_for_a_write() {
        for (content, shared) in [("keep", true), (r#"{"schema_version":1}"#, false)] {
            let dir = marked(content);
            std::fs::hard_link(dir.path().join(MARK_FILE), dir.path().join("second")).unwrap();

            let request = lock(dir.path(), SOON).await;

            assert_eq!(matches!(request, Request::Shared), shared, "{content}: {request:?}");
            assert_eq!(matches!(request, Request::Locked(_)), !shared, "{content}: {request:?}");
        }
    }

    #[tokio::test]
    async fn an_empty_or_damaged_document_was_never_pruned() {
        for content in [
            "",
            "{",
            "[1]",
            r#"{"schema_version":1}"#,
            r#"{"last_pruned_at":"soon"}"#,
            r#"{"last_pruned_at":5}"#,
        ] {
            let dir = marked(content);
            assert_eq!(locked(dir.path()).await.last_pruned_at(), None, "{content:?}");
        }

        let dir = marked("not json");
        let at = SystemTime::UNIX_EPOCH;
        locked(dir.path()).await.record_pruned(at, SOON).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(MARK_FILE)).unwrap(),
            r#"{"schema_version":1,"last_pruned_at":"1970-01-01T00:00:00Z"}"#
        );
    }
}
