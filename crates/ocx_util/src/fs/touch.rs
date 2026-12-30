// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Setting a file time to the present.

/// Sets the access and modification time of `file` to "now" as its file system sees it.
///
/// Windows has no such request: it writes the clock of this machine, also to a file on a network drive.
///
/// # Errors
///
/// The time cannot be set, for example on a read-only file system.
pub fn touch_now(file: &std::fs::File) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd as _;
        // The kernel's "now", never a time value: a user who may write a file but does not own it gets
        // EPERM for an explicit time.
        let now = libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_NOW,
        };
        let times = [now, now];
        // SAFETY: `file` keeps the descriptor open for the call, and `times` is the two entries it reads.
        if unsafe { libc::futimens(file.as_raw_fd(), times.as_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    // Windows: the handle must carry `FILE_WRITE_ATTRIBUTES`.
    #[cfg(not(unix))]
    {
        let now = std::time::SystemTime::now();
        file.set_times(std::fs::FileTimes::new().set_accessed(now).set_modified(now))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::touch_now;

    #[test]
    fn sets_both_times_to_now() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        let day = Duration::from_secs(24 * 60 * 60);
        let old = SystemTime::now() - 2 * day;
        let file = std::fs::File::create(&path).unwrap();
        file.set_times(std::fs::FileTimes::new().set_accessed(old).set_modified(old))
            .unwrap();

        // Unix takes a handle opened for reading; Windows needs one that may write attributes.
        let handle = std::fs::File::options()
            .read(true)
            .write(cfg!(windows))
            .open(&path)
            .unwrap();
        touch_now(&handle).unwrap();

        let metadata = std::fs::metadata(&path).unwrap();
        for time in [metadata.modified().unwrap(), metadata.accessed().unwrap()] {
            assert!(time > old + day, "{time:?}");
        }
    }
}
