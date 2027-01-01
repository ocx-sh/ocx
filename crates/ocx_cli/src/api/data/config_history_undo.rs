// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use ocx_package_manager::tasks::config_chain::UndoOutcome;
use serde::Serialize;

use crate::api::Printable;

/// What `ocx config history undo` did.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConfigHistoryUndoStatus {
    /// The recorded move was forgotten.
    Undone,
    /// No move was recorded.
    Unchanged,
}

impl std::fmt::Display for ConfigHistoryUndoStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Undone => "undone",
            Self::Unchanged => "unchanged",
        })
    }
}

impl From<UndoOutcome> for ConfigHistoryUndoStatus {
    fn from(outcome: UndoOutcome) -> Self {
        match outcome {
            UndoOutcome::Undone => Self::Undone,
            UndoOutcome::Unchanged => Self::Unchanged,
        }
    }
}

/// `ocx config history undo`.
///
/// Plain format: a key/value table.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct ConfigHistoryUndoReport {
    /// What the run did.
    pub status: ConfigHistoryUndoStatus,
}

impl Printable for ConfigHistoryUndoReport {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "ConfigHistoryUndoReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        printer.print_table(
            &["Field".into(), "Value".into()],
            &[vec!["Status".into()], vec![Cell::from(self.status.to_string())]],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_serializes_as_it_prints() {
        for (outcome, word) in [(UndoOutcome::Undone, "undone"), (UndoOutcome::Unchanged, "unchanged")] {
            let status = ConfigHistoryUndoStatus::from(outcome);
            assert_eq!(status.to_string(), word);
            assert_eq!(
                serde_json::to_value(ConfigHistoryUndoReport { status }).unwrap(),
                serde_json::json!({"status": word})
            );
        }
    }
}
