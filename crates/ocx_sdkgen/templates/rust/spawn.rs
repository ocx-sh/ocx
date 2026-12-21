// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Runs one `ocx` process: the caller's environment plus the binary pin, no shell, bounded output, a deadline and
//! cancellation, ending the whole process tree when a call is cut short.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::runtime::{CancelToken, Error, Limits};
use super::wire::Invocation;

/// How often a running child is checked for exit, cancellation and over-long output.
const POLL: Duration = Duration::from_millis(5);
/// The least time the pipes get to drain after ocx exited, so a zero `cancel_grace` cannot fail a finished run.
const DRAIN_FLOOR: Duration = Duration::from_secs(1);

/// Held while a child is spawned: macOS cannot open a pipe that is close-on-exec from the start, so a child spawned
/// on another thread in between would inherit it and hold this call's output open.
#[cfg(unix)]
static SPAWNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What one run produced.
#[derive(Debug)]
pub(crate) struct Output {
    /// The exit status; `None` when a signal ended the process.
    pub(crate) status: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// The one read of this process's environment; everything else works from the snapshot it returns.
// `expect` here warns as unfulfilled in every consumer whose clippy.toml does not ban `vars_os`.
#[allow(
    clippy::disallowed_methods,
    reason = "the SDK is the boundary that reads the caller's environment"
)]
pub(crate) fn parent_environment() -> Vec<(OsString, OsString)> {
    std::env::vars_os().collect()
}

/// `parent` as it is, then `caller`'s entries, then `OCX_BINARY_PIN` naming `binary`.
///
/// Only the caller removes anything: an entry with a value replaces the parent's variable of that name, one without a
/// value removes it. The pin is written last and replaces an entry of that name in any letter case, so a Windows
/// `ocx_binary_pin` never rides along beside it.
pub(crate) fn child_environment(
    parent: impl IntoIterator<Item = (OsString, OsString)>,
    caller: &[(OsString, Option<OsString>)],
    binary: &Path,
) -> Vec<(OsString, OsString)> {
    let mut environment: Vec<_> = parent.into_iter().collect();
    for (key, value) in caller {
        environment.retain(|(existing, _)| !same_variable(existing, key));
        if let Some(value) = value {
            environment.push((key.clone(), value.clone()));
        }
    }
    environment.retain(|(key, _)| !key.eq_ignore_ascii_case("OCX_BINARY_PIN"));
    environment.push((OsString::from("OCX_BINARY_PIN"), binary.as_os_str().to_owned()));
    environment
}

/// Whether two names are one variable: Windows ignores their letter case, so a removal has to as well.
fn same_variable(left: &OsStr, right: &OsStr) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

/// Runs `binary` with `invocation` and the given environment, waiting for it under `limits` and `cancel`.
///
/// A call leads its own process tree (a process group on Unix, a Job Object on Windows), so a call that is cut short
/// ends the processes the child started too. A `passthrough` call, whose child runs a program the caller may want to
/// interrupt from the terminal, stays in the caller's group unless it has a deadline or a cancel token: the group
/// would stop the terminal's Ctrl-C from reaching it, and only a call the SDK can end needs the tree.
///
/// # Errors
///
/// [`Error::Spawn`] when the process cannot start or be waited on, [`Error::OutputTooLarge`] when stdout or stderr
/// pass their limit, [`Error::Cancelled`] when `cancel` fires, [`Error::TimedOut`] (naming `command`) when
/// [`Limits::timeout`] passes. The child is killed in the first two cases; in the last two it is interrupted and
/// killed only when it outlasts [`Limits::cancel_grace`], which is no bound at all when it is too large to add to the
/// clock. The child is never left running, and with its own tree neither is a process it started that holds the
/// output; a `passthrough` call outside the caller's group kills the child alone.
pub(crate) fn run(
    command: &'static str,
    binary: &Path,
    invocation: &Invocation,
    environment: Vec<(OsString, OsString)>,
    limits: &Limits,
    cancel: Option<&CancelToken>,
    passthrough: bool,
) -> Result<Output, Error> {
    let mut process = Command::new(binary);
    process
        .args(&invocation.arguments)
        .env_clear()
        .envs(environment)
        .stdin(if invocation.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let isolate = !passthrough || limits.timeout.is_some() || cancel.is_some();
    let (mut child, tree) = Tree::start(&mut process, isolate).map_err(Error::Spawn)?;
    // A timeout too large to add to the clock never expires.
    let deadline = limits
        .timeout
        .and_then(|timeout| Some((Instant::now().checked_add(timeout)?, timeout)));

    let stdout_over = Arc::new(AtomicBool::new(false));
    let stderr_over = Arc::new(AtomicBool::new(false));
    let stdout = child
        .stdout
        .take()
        .map(|pipe| read_capped(pipe, limits.max_stdout, &stdout_over));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| read_capped(pipe, limits.max_stderr, &stderr_over));
    let writer = child
        .stdin
        .take()
        .zip(invocation.stdin.clone())
        .map(|(mut pipe, secret)| {
            thread::spawn(move || {
                // The child may exit without reading its stdin; the exit status is what reports that.
                let _ = pipe.write_all(secret.expose());
            })
        });

    let status = loop {
        if let Some(error) = overflow(&stdout_over, &stderr_over, limits) {
            terminate(&mut child, &tree);
            return Err(error);
        }
        if cancel.is_some_and(CancelToken::is_cancelled) {
            interrupt_then_terminate(&mut child, &tree, limits.cancel_grace);
            return Err(Error::Cancelled);
        }
        if let Some((at, timeout)) = deadline
            && Instant::now() >= at
        {
            interrupt_then_terminate(&mut child, &tree, limits.cancel_grace);
            return Err(Error::TimedOut { timeout, command });
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::park_timeout(POLL),
            Err(error) => {
                terminate(&mut child, &tree);
                return Err(Error::Spawn(error));
            }
        }
    };

    if let Err(error) = await_readers(
        stdout.as_ref(),
        stderr.as_ref(),
        writer.as_ref(),
        cancel,
        limits.cancel_grace,
    ) {
        // Whatever still holds the output belongs to the child's tree: ending it closes the pipes for the readers.
        tree.kill(&mut child);
        return Err(error);
    }
    let stdout = collect(stdout);
    let stderr = collect(stderr);
    if let Some(writer) = writer {
        // A panic in the writer thread has nothing to report: it only writes a buffer.
        let _ = writer.join();
    }
    if let Some(error) = overflow(&stdout_over, &stderr_over, limits) {
        return Err(error);
    }
    Ok(Output {
        status: status.code(),
        stdout,
        stderr,
    })
}

/// The error for the stream that passed its limit, if one did.
fn overflow(stdout: &AtomicBool, stderr: &AtomicBool, limits: &Limits) -> Option<Error> {
    let (stream, limit) = if stdout.load(Ordering::Relaxed) {
        ("stdout", limits.max_stdout)
    } else if stderr.load(Ordering::Relaxed) {
        ("stderr", limits.max_stderr)
    } else {
        return None;
    };
    Some(Error::OutputTooLarge { stream, limit })
}

/// Reads `pipe` up to `cap` bytes; one byte more flags `exceeded` and stops.
fn read_capped(mut pipe: impl Read + Send + 'static, cap: usize, exceeded: &Arc<AtomicBool>) -> JoinHandle<Vec<u8>> {
    let exceeded = Arc::clone(exceeded);
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 8192];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            if buffer.len() + read > cap {
                exceeded.store(true, Ordering::Relaxed);
                break;
            }
            // A `Read` that reports more than it was given is broken; stop reading rather than panic.
            let Some(filled) = chunk.get(..read) else {
                break;
            };
            buffer.extend_from_slice(filled);
        }
        buffer
    })
}

/// Waits until the pipe threads are done, which they are once every holder of the pipes has closed them.
///
/// A daemonised grandchild can keep the pipes open long after the child exited, so the wait ends at `bound`
/// ([`Error::Spawn`]) or on cancel ([`Error::Cancelled`]) instead of joining without end.
// A reader thread stays parked while anything outside the child's tree (a `passthrough` call in the caller's group,
// a process that left the group) holds the pipe, until that process exits.
fn await_readers(
    stdout: Option<&JoinHandle<Vec<u8>>>,
    stderr: Option<&JoinHandle<Vec<u8>>>,
    writer: Option<&JoinHandle<()>>,
    cancel: Option<&CancelToken>,
    bound: Duration,
) -> Result<(), Error> {
    // A bound too large to add to the clock never expires.
    let deadline = Instant::now().checked_add(bound.max(DRAIN_FLOOR));
    let running = || {
        stdout.is_some_and(|handle| !handle.is_finished())
            || stderr.is_some_and(|handle| !handle.is_finished())
            || writer.is_some_and(|handle| !handle.is_finished())
    };
    while running() {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Error::Cancelled);
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Error::Spawn(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the output stayed open after ocx exited",
            )));
        }
        thread::park_timeout(POLL);
    }
    Ok(())
}

fn collect(reader: Option<JoinHandle<Vec<u8>>>) -> Vec<u8> {
    reader.and_then(|handle| handle.join().ok()).unwrap_or_default()
}

/// Ends the child and everything it started, then reaps the child.
fn terminate(child: &mut Child, tree: &Tree) {
    tree.kill(child);
    // `wait` returns the status of a child `kill` already ended; it reaps either way.
    let _ = child.wait();
}

/// Asks the child to stop the way a terminal's Ctrl-C does and gives it `grace` to exit, then kills the tree: the
/// child's exit does not mean what it started has exited too.
///
/// There is no interrupt to send on Windows, so the tree is killed at once there.
fn interrupt_then_terminate(child: &mut Child, tree: &Tree, grace: Duration) {
    if tree.interrupt(child) {
        // A grace too large to add to the clock never expires: the wait ends when the child exits.
        let deadline = Instant::now().checked_add(grace);
        while deadline.is_none_or(|deadline| Instant::now() < deadline) {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            thread::park_timeout(POLL);
        }
    }
    terminate(child, tree);
}

/// How far a kill reaches: the child alone, or the child and every process it started. The platform forms below
/// share one shape: `start`, `interrupt`, `kill`.
#[cfg(unix)]
struct Tree {
    /// The child leads its own process group, named by its pid.
    group: bool,
}

#[cfg(unix)]
const SIGINT: i32 = 2;
#[cfg(unix)]
const SIGKILL: i32 = 9;

// `std` has no call that signals a process group, and the SDK has no libc dependency, so `kill(2)` is declared here.
#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "the one libc call the process-group kill needs; the crate has no libc dependency"
)]
unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

#[cfg(unix)]
impl Tree {
    /// Spawns `command`, as the leader of its own process group when `isolate`.
    fn start(command: &mut Command, isolate: bool) -> std::io::Result<(Child, Self)> {
        use std::os::unix::process::CommandExt;
        if isolate {
            command.process_group(0);
        }
        let _spawning = SPAWNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok((command.spawn()?, Self { group: isolate }))
    }

    /// Whether the interrupt was delivered.
    fn interrupt(&self, child: &Child) -> bool {
        self.signal(child, SIGINT)
    }

    /// Kills the tree. Call it before the child is reaped where it can: a reaped leader frees its pid, and
    /// `ESRCH` or, in theory, a new process of the same number is what a late group signal reaches. A child that is
    /// not a group leader is killed alone.
    fn kill(&self, child: &mut Child) {
        if self.group {
            self.signal(child, SIGKILL);
        }
        // Fails when the child already exited, which is the state wanted.
        let _ = child.kill();
    }

    #[allow(unsafe_code, reason = "calls the libc `kill` declared above")]
    fn signal(&self, child: &Child, signal: i32) -> bool {
        let Ok(pid) = i32::try_from(child.id()) else {
            return false;
        };
        // A negative pid names the process group with that number, which the child leads when `group` is set.
        let target = if self.group { -pid } else { pid };
        // SAFETY: `kill` takes two integers and reads or writes no memory of this process; a pid that no longer
        // exists makes it fail with `ESRCH`, which is reported as `false`.
        unsafe { kill(target, signal) == 0 }
    }
}

/// The Job Object holding the child and what it starts, or none when the child could not be put in one (it already
/// runs in a job that forbids nesting), which leaves the direct child as the only thing a kill reaches.
#[cfg(windows)]
struct Tree {
    job: Option<Job>,
}

#[cfg(windows)]
impl Tree {
    /// Spawns `command` and, when `isolate`, puts the child in a kill-on-close Job Object right away.
    // shortcut: a grandchild the child starts before it joins the job escapes it; `std` offers no suspended start.
    fn start(command: &mut Command, isolate: bool) -> std::io::Result<(Child, Self)> {
        let child = command.spawn()?;
        let job = if isolate { Job::with(&child) } else { None };
        Ok((child, Self { job }))
    }

    fn interrupt(&self, _child: &Child) -> bool {
        false
    }

    fn kill(&self, child: &mut Child) {
        if let Some(job) = &self.job {
            job.terminate();
        }
        // Fails when the child already exited, which is the state wanted.
        let _ = child.kill();
    }
}

#[cfg(windows)]
type Handle = *mut std::ffi::c_void;

/// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` with its `JOBOBJECT_BASIC_LIMIT_INFORMATION` and `IO_COUNTERS` flattened
/// in order; only `limit_flags` is set, the kernel reads the whole of it.
#[cfg(windows)]
#[allow(dead_code, reason = "the fields exist for the layout the kernel reads")]
#[derive(Default)]
#[repr(C)]
struct JobLimits {
    per_process_user_time: i64,
    per_job_user_time: i64,
    limit_flags: u32,
    minimum_working_set: usize,
    maximum_working_set: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
    io_counters: [u64; 6],
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[cfg(windows)]
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
#[cfg(windows)]
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;

// The Win32 job calls, declared here because the SDK has no `windows-sys` dependency.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "the Win32 calls the Job Object kill needs; the crate has no windows-sys dependency"
)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const std::ffi::c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, information: *const std::ffi::c_void, length: u32) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

/// An owned Job Object handle. Closing it kills what is still in the job, so a call that returns leaves nothing of
/// its tree behind.
#[cfg(windows)]
struct Job(Handle);

#[cfg(windows)]
impl Job {
    /// A kill-on-close job holding `child`; `None` when the job cannot be made or the child cannot join it.
    #[allow(unsafe_code, reason = "calls the Win32 job functions declared above")]
    fn with(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        let limits = JobLimits {
            limit_flags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            ..JobLimits::default()
        };
        let length = u32::try_from(size_of::<JobLimits>()).ok()?;
        // SAFETY: `CreateJobObjectW` takes no pointers when both are null. `limits` is a live `#[repr(C)]` value of
        // the layout and `length` the size the call reads for this information class. `child` owns the process
        // handle for the whole call. The handle made here is owned by the returned `Job` or closed by its drop.
        unsafe {
            let job = Self(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            if job.0.is_null() {
                return None;
            }
            let set = SetInformationJobObject(
                job.0,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&raw const limits).cast(),
                length,
            );
            // Fails when the child is already in a job that forbids nesting.
            (set != 0 && AssignProcessToJobObject(job.0, child.as_raw_handle()) != 0).then_some(job)
        }
    }

    #[allow(unsafe_code, reason = "calls the Win32 job functions declared above")]
    fn terminate(&self) {
        // SAFETY: `self.0` is a live job handle until `drop`; the call reads no memory of this process.
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }
}

#[cfg(windows)]
impl Drop for Job {
    #[allow(unsafe_code, reason = "calls the Win32 job functions declared above")]
    fn drop(&mut self) {
        // SAFETY: `self.0` is a handle this value owns and closes exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
