// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! One process-wide switch that moves configuration, trust and signature warnings from WARN to DEBUG.
//!
//! A command that evaluates an environment (shell hook, launcher, `ocx exec`) runs from unchanged
//! configuration on every prompt or tool call, so the same static warning would repeat each time. Such
//! a command sets the switch once at start-up; every other command leaves it off and the warning stays
//! WARN. `--log-level debug` still shows them. Muting the global log level instead would hide the
//! command's own warnings and errors.

use std::sync::atomic::{AtomicBool, Ordering};

pub use log;

static QUIET: AtomicBool = AtomicBool::new(false);

/// Set once per invocation, before any configuration is read.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, Ordering::Relaxed);
}

/// Whether [`diagnostic_warn!`](crate::diagnostic_warn) logs at DEBUG.
pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// `log::warn!`, except at DEBUG while [`is_quiet`]. For a warning about static state (config, trust,
/// signatures) that an environment-evaluation command would repeat on every run.
#[macro_export]
macro_rules! diagnostic_warn {
    ($($arg:tt)+) => {{
        let level = if $crate::diagnostics::is_quiet() {
            $crate::diagnostics::log::Level::Debug
        } else {
            $crate::diagnostics::log::Level::Warn
        };
        $crate::diagnostics::log::log!(level, $($arg)+)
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
}
