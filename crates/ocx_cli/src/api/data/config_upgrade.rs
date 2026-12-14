// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use serde::Serialize;

use super::config_why::ConfigLayerOut;
use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// What `ocx config upgrade` found or did.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConfigUpgradeStatus {
    /// The host moved to the successor.
    Moved,
    /// `--check`: a successor is offered.
    WouldMove,
    /// No successor is named.
    NoSuccessor,
    /// Only candidates the running ocx cannot satisfy exist.
    Blocked,
    /// A named successor could not be read.
    Unreadable,
    /// `--revert` forgot the recorded move.
    Reverted,
    /// `--revert` found no recorded move.
    Unchanged,
}

impl std::fmt::Display for ConfigUpgradeStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Moved => "moved",
            Self::WouldMove => "would_move",
            Self::NoSuccessor => "no_successor",
            Self::Blocked => "blocked",
            Self::Unreadable => "unreadable",
            Self::Reverted => "reverted",
            Self::Unchanged => "unchanged",
        })
    }
}

/// `ocx config upgrade [--check] [--revert]`.
///
/// Plain format: a key/value table; rows with no payload are suppressed. JSON format omits unset
/// optionals; `signer_identities` is absent when nobody signed the candidate.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct ConfigUpgradeReport {
    /// What the run found or did.
    pub status: ConfigUpgradeStatus,
    /// The root the host moved from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The successor root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Signers that verified the successor root.
    #[serde(rename = "signer_identities", skip_serializing_if = "Vec::is_empty")]
    pub verified_by: Vec<String>,
    /// Why the status is `blocked` or `unreadable`.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The chain after the move.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub config_layers: Vec<ConfigLayerOut>,
}

impl Printable for ConfigUpgradeReport {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "ConfigUpgradeReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut fields: Vec<Cell> = vec!["Status".into()];
        let mut values: Vec<Cell> = vec![Cell::from(self.status.to_string())];
        for (label, value) in [("From", &self.from), ("To", &self.to), ("Message", &self.reason)] {
            if let Some(value) = value {
                fields.push(label.into());
                values.push(Cell::from(sanitize_for_terminal(value)));
            }
        }
        if !self.verified_by.is_empty() {
            fields.push("Signer identities".into());
            values.push(Cell::from(sanitize_for_terminal(&self.verified_by.join(", "))));
        }
        printer.print_table(&["Field".into(), "Value".into()], &[fields, values]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_status_serializes_alone() {
        let report = ConfigUpgradeReport {
            status: ConfigUpgradeStatus::Unchanged,
            from: None,
            to: None,
            verified_by: Vec::new(),
            reason: None,
            config_layers: Vec::new(),
        };
        assert_eq!(
            serde_json::to_value(&report).unwrap(),
            serde_json::json!({"status": "unchanged"})
        );
    }

    #[test]
    fn a_status_with_a_successor_serializes_status_and_to() {
        let upgrade = ConfigUpgradeReport {
            status: ConfigUpgradeStatus::Unchanged,
            from: None,
            to: Some("corp/cfg:2".into()),
            verified_by: Vec::new(),
            reason: None,
            config_layers: Vec::new(),
        };
        let value = serde_json::to_value(&upgrade).unwrap();
        assert_eq!(value, serde_json::json!({"status": "unchanged", "to": "corp/cfg:2"}));
    }
}
