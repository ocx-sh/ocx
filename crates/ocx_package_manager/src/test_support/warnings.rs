// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The one process-global logger the unit tests of this crate share: a second `set_logger` would panic.

/// Every `warn!` this test binary emits; each test searches for a needle unique to its own fixture and never
/// drains the buffer.
static CAPTURED_WARNINGS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            CAPTURED_WARNINGS.lock().unwrap().push(record.args().to_string());
        }
    }
    fn flush(&self) {}
}

pub fn install_warning_capture() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        log::set_boxed_logger(Box::new(CapturingLogger)).expect("nothing else in this test binary installs a logger");
        log::set_max_level(log::LevelFilter::Warn);
    });
}

/// How many captured warnings contain `needle`.
pub fn warnings_about(needle: &str) -> usize {
    CAPTURED_WARNINGS
        .lock()
        .unwrap()
        .iter()
        .filter(|line| line.contains(needle))
        .count()
}

pub fn warned_about(needle: &str) -> bool {
    warnings_about(needle) > 0
}
