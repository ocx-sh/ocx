// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! One process-wide switch that moves configuration, trust and signature warnings from WARN to DEBUG.
//!
//! A command that evaluates an environment (shell hook, launcher, `ocx exec`) runs from unchanged
//! configuration on every prompt or tool call, so the same static warning would repeat each time. Such
//! a command sets the switch once at start-up; every other command leaves it off and the warning stays
//! WARN. `--log-level debug` still shows them. Muting the global log level instead would hide the
//! command's own warnings and errors.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

pub use log;

static QUIET: AtomicBool = AtomicBool::new(false);

/// The lines a live [`Held`] keeps back; `None` without one.
static HELD: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// Set once per invocation, before any configuration is read.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, Ordering::Relaxed);
}

/// Whether [`diagnostic_warn!`](crate::diagnostic_warn) logs at DEBUG.
pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// Keeps every [`diagnostic_warn!`](crate::diagnostic_warn) of this process back until [`Held::finish`]: for
/// work whose warnings another process prints when the work succeeds. One at a time.
#[derive(Debug)]
#[must_use = "the warnings kept so far are lost without `finish`"]
pub struct Held(());

impl Held {
    pub fn begin() -> Self {
        *HELD.lock().unwrap_or_else(PoisonError::into_inner) = Some(Vec::new());
        Self(())
    }

    /// Every line kept back, each once, in the order they came. The caller logs them.
    pub fn finish(self) -> Vec<String> {
        Self::take()
    }

    fn take() -> Vec<String> {
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_default()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        Self::take();
    }
}

/// Hands `line` to the live [`Held`]; `false` when there is none, and the caller prints it.
pub fn keep(line: fmt::Arguments<'_>) -> bool {
    if !is_held() {
        return false;
    }
    // Written out before the lock is taken again: an argument may log while it is formatted.
    let line = line.to_string();
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(lines) = held.as_mut() else { return false };
    if !lines.contains(&line) {
        lines.push(line);
    }
    true
}

/// Whether a [`Held`] lives. A warning that is printed once per process does not count as printed then.
pub fn is_held() -> bool {
    HELD.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// `log::warn!`, except at DEBUG while [`is_quiet`] and kept back while a [`Held`] lives. For a warning about static state (config, trust,
/// signatures) that an environment-evaluation command would repeat on every run.
#[macro_export]
macro_rules! diagnostic_warn {
    ($($arg:tt)+) => {{
        let level = if $crate::diagnostics::is_quiet() {
            $crate::diagnostics::log::Level::Debug
        } else {
            $crate::diagnostics::log::Level::Warn
        };
        // `match`, because the arguments are read once and may borrow a temporary.
        match format_args!($($arg)+) {
            line => {
                if !$crate::diagnostics::keep(line) {
                    $crate::diagnostics::log::log!(level, "{line}")
                }
            }
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_switch_round_trips() {
        set_quiet(true);
        assert!(is_quiet());
        set_quiet(false);
        assert!(!is_quiet());
    }

    #[test]
    fn a_held_warning_waits_for_the_holder() {
        assert!(!keep(format_args!("nobody holds it")));
        let held = Held::begin();
        let name = "x";
        diagnostic_warn!("first {name}");
        diagnostic_warn!("second {}", 2);
        diagnostic_warn!("first {name}");
        assert_eq!(held.finish(), ["first x", "second 2"]);
        assert!(!keep(format_args!("nobody holds it")));
    }
}
