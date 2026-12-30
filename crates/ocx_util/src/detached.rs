// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Blocking work on a thread that is never joined.

/// Why detached work has no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DetachedError {
    /// The thread could not be started.
    #[error("thread '{name}' could not be started: {kind}")]
    Thread {
        name: &'static str,
        kind: std::io::ErrorKind,
    },
    /// The work panicked.
    #[error("the work on a detached thread panicked")]
    Panic,
    /// The deadline passed.
    #[error("the work on a detached thread passed its deadline")]
    Timeout,
}

/// Runs `work` on a plain thread named `name` and waits for its result.
///
/// On the blocking pool a hung call would hold the runtime's shutdown past the caller's deadline,
/// since an aborted task cannot cancel the work it is waiting on; a thread is abandoned instead and
/// dies with the process.
///
/// # Errors
///
/// [`DetachedError::Thread`] when the thread cannot start, [`DetachedError::Panic`] when `work` panics.
pub async fn run<Work, Output>(name: &'static str, work: Work) -> Result<Output, DetachedError>
where
    Work: FnOnce() -> Output + Send + 'static,
    Output: Send + 'static,
{
    run_with(name, work, |name, job| {
        std::thread::Builder::new().name(name.to_owned()).spawn(job).map(drop)
    })
    .await
}

/// [`run`] under a deadline: a thread still working when `deadline` passes is abandoned and the
/// result is [`DetachedError::Timeout`].
///
/// What an abandoned thread returns later is dropped there at once, so a lock it got is released.
///
/// # Errors
///
/// [`DetachedError::Timeout`] at the deadline, otherwise as [`run`].
pub async fn run_within<Work, Output>(
    name: &'static str,
    deadline: std::time::Duration,
    work: Work,
) -> Result<Output, DetachedError>
where
    Work: FnOnce() -> Output + Send + 'static,
    Output: Send + 'static,
{
    tokio::time::timeout(deadline, run(name, work))
        .await
        .unwrap_or(Err(DetachedError::Timeout))
}

/// [`run`] with the thread start supplied, so a start that fails can be tested.
async fn run_with<Work, Output, Spawn>(name: &'static str, work: Work, spawn: Spawn) -> Result<Output, DetachedError>
where
    Work: FnOnce() -> Output + Send + 'static,
    Output: Send + 'static,
    Spawn: FnOnce(&'static str, Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
{
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let spawned = spawn(
        name,
        Box::new(move || {
            // The receiver is gone once the deadline passed.
            let _ = sender.send(work());
        }),
    );
    if let Err(error) = spawned {
        return Err(DetachedError::Thread {
            name,
            kind: error.kind(),
        });
    }
    // A panic drops the sender.
    receiver.await.map_err(|_| DetachedError::Panic)
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn real_thread(name: &'static str, job: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        std::thread::Builder::new().name(name.to_owned()).spawn(job).map(drop)
    }

    #[tokio::test]
    async fn a_thread_that_cannot_start_is_not_a_panic() {
        let refused = run_with("ocx-test", || 1, |_, _| Err(io::Error::other("no threads left"))).await;
        assert_eq!(
            refused,
            Err(DetachedError::Thread {
                name: "ocx-test",
                kind: io::ErrorKind::Other
            })
        );

        let panicked = run_with("ocx-test", || -> u8 { panic!("work that breaks") }, real_thread).await;
        assert_eq!(panicked, Err(DetachedError::Panic));

        assert_eq!(run_with("ocx-test", || 7, real_thread).await, Ok(7));
    }

    #[tokio::test]
    async fn a_thread_still_working_at_the_deadline_is_a_timeout() {
        let (release, hold) = std::sync::mpsc::channel::<()>();
        let stuck = run_within("ocx-test-stuck", std::time::Duration::from_millis(50), move || {
            let _ = hold.recv();
        })
        .await;
        assert_eq!(stuck, Err(DetachedError::Timeout));
        drop(release);

        let quick = run_within("ocx-test-quick", std::time::Duration::from_secs(5), || 3).await;
        assert_eq!(quick, Ok(3));
    }

    #[tokio::test]
    async fn a_result_nobody_waits_for_is_dropped_on_its_thread() {
        struct Held(std::sync::mpsc::Sender<()>);
        impl Drop for Held {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let (release, hold) = std::sync::mpsc::channel::<()>();
        let (released, dropped) = std::sync::mpsc::channel();
        let late = run_within("ocx-test-late", std::time::Duration::from_millis(50), move || {
            let _ = hold.recv();
            Held(released)
        })
        .await;
        assert!(matches!(late, Err(DetachedError::Timeout)));
        drop(release);
        dropped
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the late result is dropped, not kept");
    }

    #[tokio::test]
    async fn the_work_runs_on_the_named_thread() {
        let name = run("ocx-test-named", || std::thread::current().name().map(str::to_owned)).await;
        assert_eq!(name, Ok(Some("ocx-test-named".to_owned())));
    }
}
