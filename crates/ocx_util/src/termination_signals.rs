// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Watches the signals that ask a process to end; platform conditionals stay inside.

/// The signals that ask ocx to end: SIGINT, SIGTERM and SIGHUP.
///
/// A signal ocx was started ignoring (`nohup`, a background job) is left ignored, so a child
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

        let numbers = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP].map(|number| (number, is_ignored(number)));
        #[cfg(target_os = "linux")]
        if numbers.contains(&(libc::SIGINT, false)) {
            interrupt_sender::watch()?;
        }
        let streams = numbers
            .into_iter()
            .filter(|(_, ignored)| !ignored)
            .map(|(number, _)| Ok((number, signal(SignalKind::from_raw(number))?)))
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

/// True when the last SIGINT came from a process (`kill -INT`), not from Ctrl-C in a terminal.
///
/// Always false off Linux: macOS names the terminal program as the sender of a Ctrl-C, so the two look the same.
pub fn interrupt_came_from_a_process() -> bool {
    #[cfg(target_os = "linux")]
    {
        interrupt_sender::FROM_PROCESS.load(std::sync::atomic::Ordering::SeqCst)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
mod interrupt_sender {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(super) static FROM_PROCESS: AtomicBool = AtomicBool::new(false);

    /// Notes the sender of every SIGINT from here on. Must run before tokio watches SIGINT: handlers run in the
    /// order of registration, and a reader that tokio woke must find the sender already noted.
    pub(super) fn watch() -> std::io::Result<()> {
        static WATCHING: Mutex<bool> = Mutex::new(false);
        let mut watching = WATCHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !*watching {
            // SAFETY: the action only stores to an atomic, which is async-signal-safe.
            unsafe {
                // The kernel's own codes, a terminal's among them, are positive; `kill` and its kin are not.
                signal_hook_registry::register_sigaction(libc::SIGINT, |info| {
                    FROM_PROCESS.store(info.si_code <= 0, Ordering::SeqCst);
                })?;
            }
            *watching = true;
        }
        Ok(())
    }
}
