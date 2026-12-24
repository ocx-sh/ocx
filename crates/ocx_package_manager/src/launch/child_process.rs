// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The spawn primitives, private to [`crate::launch`] so no command can skip [`Launch`](super::Launch).
//!
//! `on_started` receives the pid that will run the tool: ocx's own before `execvp(2)` on Unix,
//! the child's after the spawn elsewhere (`adr_exec_resolution_record.md` § "Rationale from code: launch").

use std::future::Future;
use std::path::Path;
use std::process::ExitStatus;

use super::LaunchError;
use ocx_config::env::Env;

/// Stop a child whose launch was refused after it started, and wait for it to be gone.
///
/// Neither failure propagates: the caller is already returning the refusal.
async fn stop_refused_child(child: &mut tokio::process::Child) {
    let kill = child.start_kill();
    match (kill, child.wait().await) {
        (Ok(()), Ok(_)) => {}
        (Err(kill_error), Ok(_)) => {
            log::debug!("the refused launch had already exited: {kill_error}");
        }
        (Ok(()), Err(wait_error)) => {
            log::warn!("failed to reap the refused launch: {wait_error}");
        }
        (Err(kill_error), Err(wait_error)) => {
            log::warn!("failed to stop the refused launch: {kill_error}; and to reap it: {wait_error}");
        }
    }
}

/// Wait for `child` while swallowing Ctrl-C on Windows.
///
/// Ctrl-C reaches every process on the console. With the default handler the parent dies first and
/// orphans an interactive child (`ocx shell`); a registered handler replaces it, and is drained here.
#[cfg(windows)]
async fn wait_ignoring_ctrl_c(child: &mut tokio::process::Child) -> std::io::Result<ExitStatus> {
    let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
    loop {
        tokio::select! {
            status = child.wait() => return status,
            _ = ctrl_c.recv() => {}
        }
    }
}

/// The signals that ask ocx to end: SIGINT, SIGTERM and SIGHUP.
///
/// A signal ocx was started ignoring (`nohup`, a background job) is left ignored, so the child
/// inherits that too. Off Unix none is watched and [`Self::recv`] never returns.
pub struct TerminationSignals {
    #[cfg(unix)]
    streams: Vec<(i32, tokio::signal::unix::Signal)>,
}

impl TerminationSignals {
    /// Starts watching; from here on these signals no longer end the process by themselves.
    ///
    /// # Errors
    ///
    /// The handler cannot be installed.
    #[cfg(unix)]
    pub fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};

        let streams = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
            .into_iter()
            .filter(|number| !is_ignored(*number))
            .map(|number| Ok((number, signal(SignalKind::from_raw(number))?)))
            .collect::<std::io::Result<_>>()?;
        Ok(Self { streams })
    }

    /// Off Unix: watches nothing.
    ///
    /// # Errors
    ///
    /// Never.
    #[cfg(not(unix))]
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {})
    }

    /// Waits for the next of the watched signals and returns its number.
    pub async fn recv(&mut self) -> i32 {
        #[cfg(unix)]
        {
            std::future::poll_fn(|context| {
                for (number, stream) in &mut self.streams {
                    if stream.poll_recv(context).is_ready() {
                        return std::task::Poll::Ready(*number);
                    }
                }
                std::task::Poll::Pending
            })
            .await
        }
        #[cfg(not(unix))]
        {
            std::future::pending().await
        }
    }
}

#[cfg(unix)]
fn is_ignored(number: i32) -> bool {
    // SAFETY: a null new action only reads the current one into `current`, a zeroed plain C struct.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(number, std::ptr::null(), &mut current) == 0 && current.sa_sigaction == libc::SIG_IGN
    }
}

/// Passes signal `number` on to the running, not yet reaped, child `pid`.
#[cfg(unix)]
fn forward_signal(pid: libc::pid_t, number: i32) {
    use std::os::fd::AsRawFd as _;

    // A terminal's Ctrl-C already reached every process of its foreground group, and many tools
    // read a second SIGINT as "quit now, skip the clean-up". So none is sent when the child shares
    // that group with ocx.
    if number == libc::SIGINT
        && let Ok(terminal) = std::fs::File::open("/dev/tty")
    {
        // SAFETY: all three only read process group ids.
        let delivered = unsafe {
            let group = libc::getpgrp();
            libc::tcgetpgrp(terminal.as_raw_fd()) == group && libc::getpgid(pid) == group
        };
        if delivered {
            return;
        }
    }
    // SAFETY: the child is not reaped yet, so `pid` cannot name another process.
    if unsafe { libc::kill(pid, number) } != 0 {
        log::debug!("could not pass signal {number} on: {}", std::io::Error::last_os_error());
    }
}

/// Exit with the child's status, skipping the drop chain.
#[cfg(not(unix))]
#[inline(never)] // ensure the diverging path is not inlined away in tests
#[expect(
    clippy::disallowed_methods,
    reason = "replaces the process: the child's status is ocx's status"
)]
fn propagate_exit_status(status: ExitStatus) -> ! {
    std::process::exit(ocx_util::child_process::exit_code_from_status(status));
}

/// Run `program` with `args` and exactly `env`, replacing the running process (`execvp(2)` on
/// Unix; spawn, wait and exit elsewhere). Returns only on failure.
#[cfg_attr(
    unix,
    expect(
        clippy::disallowed_methods,
        reason = "the one place ocx replaces itself with a tool; the record is emitted first"
    )
)]
pub async fn exec<F, Fut>(program: &Path, args: &[String], env: Env, on_started: F) -> LaunchError
where
    F: FnOnce(u32) -> Fut,
    Fut: Future<Output = Result<(), LaunchError>>,
{
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;

        if let Err(error) = on_started(std::process::id()).await {
            return error;
        }

        let mut cmd = std::process::Command::new(program);
        cmd.args(args).env_clear().envs(env);
        LaunchError::Spawn {
            resolved: program.to_path_buf(),
            source: cmd.exec(),
        }
    }
    #[cfg(not(unix))]
    {
        // Not `status()`: it yields no `Child`, so the record could never name the tool's pid.
        let mut child = match tokio::process::Command::new(program)
            .args(args)
            .env_clear()
            .envs(env)
            .spawn()
        {
            Ok(child) => child,
            Err(source) => {
                return LaunchError::Spawn {
                    resolved: program.to_path_buf(),
                    source,
                };
            }
        };

        let pid = child
            .id()
            .expect("a just-spawned child that has not been awaited still holds its pid");

        if let Err(error) = on_started(pid).await {
            stop_refused_child(&mut child).await;
            return error;
        }

        match wait_ignoring_ctrl_c(&mut child).await {
            Ok(status) => propagate_exit_status(status),
            Err(source) => LaunchError::Spawn {
                resolved: program.to_path_buf(),
                source,
            },
        }
    }
}

/// Spawn `program` with `args` and exactly `env`, wait, and return its [`ExitStatus`].
///
/// On Unix a SIGINT, SIGTERM or SIGHUP sent to ocx is passed on to the child, and the wait goes on:
/// the child decides how to end. On Windows ocx ignores Ctrl-C and lets the child decide.
///
/// # Errors
///
/// [`LaunchError::Spawn`] when the child cannot be started or waited on, or `on_started`'s refusal.
pub async fn spawn_and_wait<F, Fut>(
    program: &Path,
    args: &[String],
    env: Env,
    on_started: F,
) -> Result<ExitStatus, LaunchError>
where
    F: FnOnce(u32) -> Fut,
    Fut: Future<Output = Result<(), LaunchError>>,
{
    let spawn_error = |source: std::io::Error| LaunchError::Spawn {
        resolved: program.to_path_buf(),
        source,
    };

    // Before the spawn, so no signal falls between the two; a caught signal is reset to its default
    // in the child.
    #[cfg(unix)]
    let mut signals = TerminationSignals::new().map_err(spawn_error)?;

    let mut child = tokio::process::Command::new(program)
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        // Or a cancelled task (timeout, abort) orphans the child process.
        .kill_on_drop(true)
        .spawn()
        .map_err(spawn_error)?;

    let pid = child
        .id()
        .expect("a just-spawned child that has not been awaited still holds its pid");
    if let Err(error) = on_started(pid).await {
        // Not `kill_on_drop`: it neither reports a failed kill nor waits for the process to go.
        stop_refused_child(&mut child).await;
        return Err(error);
    }

    #[cfg(unix)]
    {
        let pid = libc::pid_t::try_from(pid).map_err(|error| spawn_error(std::io::Error::other(error)))?;
        loop {
            tokio::select! {
                status = child.wait() => return status.map_err(spawn_error),
                number = signals.recv() => forward_signal(pid, number),
            }
        }
    }

    #[cfg(windows)]
    {
        wait_ignoring_ctrl_c(&mut child).await.map_err(spawn_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal a launch hands back; its identity is all these tests read.
    fn refusal() -> LaunchError {
        LaunchError::IncompleteRecordInputs {
            command: "ocx exec".to_string(),
        }
    }

    /// A live child is reaped, not merely signalled — `Child::id` clears only
    /// after a successful wait, so it is the one observable that separates the
    /// two.
    #[cfg(unix)]
    #[tokio::test]
    async fn stopping_a_refused_child_waits_for_it_to_be_gone() {
        let mut child = tokio::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("/bin/sleep is present on every unix");

        stop_refused_child(&mut child).await;

        assert!(
            child.id().is_none(),
            "a refused launch must leave nothing running, and only the wait establishes that"
        );
    }

    /// The branch that used to return early: a child already reaped refuses the
    /// kill, and the wait must still run rather than be skipped on the strength
    /// of that failure.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_kill_that_fails_because_the_child_is_gone_is_not_an_escalation() {
        // `/usr/bin/true`, not `/bin/true`: macOS ships no `/bin/true`, while
        // both platforms carry the `/usr/bin` spelling. The sibling tests reach
        // for `/bin/sleep` and `/bin/mkdir`, which macOS does have.
        let mut child = tokio::process::Command::new("/usr/bin/true")
            .spawn()
            .expect("/usr/bin/true is present on linux and macOS");
        child.wait().await.expect("the child exits immediately");

        // `start_kill` now fails; this must still return rather than hang on a
        // second wait for a process that no longer exists.
        stop_refused_child(&mut child).await;

        assert!(child.id().is_none());
    }

    /// On Unix the refusal lands strictly before `execvp`, and reaching the
    /// assertions at all is half the proof: had the callback moved after the
    /// syscall, this test process would have been *replaced* by the child and
    /// the run would end here.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_launch_never_reaches_the_tool() {
        let root = tempfile::tempdir().expect("tempdir");
        let marker = root.path().join("ran");
        let args = vec![marker.to_string_lossy().into_owned()];

        let error = exec(Path::new("/bin/mkdir"), &args, Env::clean(), |_| async {
            Err(refusal())
        })
        .await;

        assert!(
            matches!(error, LaunchError::IncompleteRecordInputs { .. }),
            "got: {error:?}"
        );
        assert!(!marker.exists(), "a refused launch must not have run the tool");
    }

    /// The same refusal where the child exists before the callback can run:
    /// `exec` must stop it and hand the refusal back rather than wait out a tool
    /// the policy already rejected.
    ///
    /// **Unexercised on this repo's Linux CI** — it is compiled only under
    /// `cfg(not(unix))`, so a Windows runner is the first thing that will ever
    /// build or run it.
    #[cfg(not(unix))]
    #[tokio::test]
    async fn a_refused_launch_stops_the_child_it_already_spawned() {
        let program = ocx_env::dynamic("COMSPEC").map_or_else(
            || std::path::PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            std::path::PathBuf::from,
        );
        // The conventional Windows sleep: long enough that the refusal, not the
        // child finishing on its own, is what ends the launch.
        let args = vec!["/C".to_string(), "ping -n 30 127.0.0.1 >NUL".to_string()];

        let error = exec(&program, &args, Env::clean(), |_| async { Err(refusal()) }).await;

        assert!(
            matches!(error, LaunchError::IncompleteRecordInputs { .. }),
            "got: {error:?}"
        );
    }
}
