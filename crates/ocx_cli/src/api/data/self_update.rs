// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_oci::PackageRef;
use ocx_package_manager::HandoffFailure;
use serde::{Serialize, Serializer};

use crate::api::Printable;

/// Outcome of an update check or a self-update.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "SelfUpdateStatus")]
enum StatusKind {
    /// The installed version is the latest.
    Unchanged,
    /// A newer version is available (`--check`).
    UpdateAvailable,
    /// A newer version was pulled and activated.
    Installed,
    /// The release was downloaded but nothing was activated — `current` still
    /// names the previously installed binary.
    Pulled,
}

/// How the hand-off to the new binary's own `ocx self setup` ended, when it did not end cleanly.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[schemars(rename = "HandoffFailure")]
enum HandoffFailureData<'a> {
    /// The new binary could not be started.
    SpawnFailed {
        /// The underlying error.
        #[serde(rename = "message")]
        detail: &'a str,
    },
    /// The new binary's setup exited non-zero; `81` means it left a user-edited profile alone.
    Exited {
        /// The setup's exit code.
        exit_code: i32,
    },
    /// The new binary's setup was killed by a signal (Unix only).
    Signalled {
        /// The signal number.
        signal: i32,
    },
}

impl<'a> From<&'a HandoffFailure> for HandoffFailureData<'a> {
    fn from(failure: &'a HandoffFailure) -> Self {
        match failure {
            HandoffFailure::SpawnFailed(detail) => Self::SpawnFailed { detail },
            HandoffFailure::Exited(exit_code) => Self::Exited { exit_code: *exit_code },
            HandoffFailure::Signalled(signal) => Self::Signalled { signal: *signal },
        }
    }
}

fn serialize_handoff<S: Serializer>(handoff: &Option<HandoffFailure>, serializer: S) -> Result<S::Ok, S::Error> {
    handoff.as_ref().map(HandoffFailureData::from).serialize(serializer)
}

impl std::fmt::Display for StatusKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Must match the serde `snake_case` names.
        match self {
            Self::Unchanged => f.write_str("unchanged"),
            Self::UpdateAvailable => f.write_str("update_available"),
            Self::Installed => f.write_str("installed"),
            Self::Pulled => f.write_str("pulled"),
        }
    }
}

/// Result of `ocx self update --check`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct UpdateCheckData {
    /// What the check found.
    status: StatusKind,
    /// Identifier of the available update; present iff status = `update_available`.
    #[serde(skip_serializing_if = "Option::is_none")]
    identifier: Option<PackageRef>,
}

impl UpdateCheckData {
    pub fn unchanged() -> Self {
        Self {
            status: StatusKind::Unchanged,
            identifier: None,
        }
    }

    pub fn update_available(identifier: PackageRef) -> Self {
        Self {
            status: StatusKind::UpdateAvailable,
            identifier: Some(identifier),
        }
    }
}

impl Printable for UpdateCheckData {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "UpdateCheckData";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        // Only fields with a payload get a row.
        let mut rows: Vec<(String, String)> = vec![("Status".into(), self.status.to_string())];

        if let Some(identifier) = &self.identifier {
            rows.push(("Identifier".into(), identifier.to_string()));
        }

        printer.print_fields(rows);
    }
}

/// Result of `ocx self update`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SelfUpdateData {
    /// What the update did.
    status: StatusKind,
    /// Previously installed version; present on `installed` and `pulled` when
    /// the old binary's version query succeeded. Absent when that query was not
    /// available (binary absent, non-zero exit, malformed JSON output).
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    /// Newly downloaded version; present iff status is `installed` or `pulled`.
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    /// How the hand-off to the new binary's own `ocx self setup` ended, when it
    /// did not end cleanly. Present on `installed` (the swap landed, some setup
    /// surface may not have been written) and on `pulled` (nothing was
    /// activated); absent whenever the child completed.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "serialize_handoff")]
    #[schemars(with = "Option<HandoffFailureData<'static>>")]
    handoff: Option<HandoffFailure>,
}

impl SelfUpdateData {
    pub fn unchanged() -> Self {
        Self {
            status: StatusKind::Unchanged,
            from: None,
            to: None,
            handoff: None,
        }
    }

    pub fn installed(from: Option<String>, to: String, handoff: Option<HandoffFailure>) -> Self {
        Self {
            status: StatusKind::Installed,
            from,
            to: Some(to),
            handoff,
        }
    }

    pub fn pulled(from: Option<String>, to: String, handoff: Option<HandoffFailure>) -> Self {
        Self {
            status: StatusKind::Pulled,
            from,
            to: Some(to),
            handoff,
        }
    }
}

impl Printable for SelfUpdateData {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "SelfUpdateData";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        // Only fields with a payload get a row.
        let mut rows: Vec<(String, String)> = vec![("Status".into(), self.status.to_string())];

        if let Some(from) = &self.from {
            rows.push(("From".into(), from.clone()));
        }
        if let Some(to) = &self.to {
            rows.push(("To".into(), to.clone()));
        }
        if let Some(handoff) = &self.handoff {
            rows.push(("Handoff".into(), handoff.to_string()));
        }

        printer.print_fields(rows);
    }
}

#[cfg(test)]
mod tests {
    use ocx_package_manager::HandoffFailure;
    use serde_json::json;

    use super::{SelfUpdateData, UpdateCheckData};

    // ── UpdateCheckData JSON shape snapshots ─────────────────────────────────

    /// An up-to-date check serializes to `{"status":"unchanged"}` only: no `identifier`, and no skip
    /// fields, which no report carries any more.
    #[test]
    fn update_check_data_already_up_to_date_omits_optional_fields() {
        let value = serde_json::to_value(UpdateCheckData::unchanged()).unwrap();
        assert_eq!(value, json!({"status": "unchanged"}));
    }

    /// `UpdateAvailable` carries the identifier under a typed field name.
    #[test]
    fn update_check_data_update_available_carries_identifier() {
        let identifier =
            ocx_oci::PackageRef::new_registry("ocx/cli", ocx_oci::OCX_SH_REGISTRY).clone_with_tag("1.2.3".to_string());
        let value = serde_json::to_value(UpdateCheckData::update_available(identifier)).unwrap();
        assert_eq!(value["status"], json!("update_available"));
        let id = value["identifier"].as_str().unwrap();
        assert!(
            id.contains("1.2.3"),
            "identifier must carry the version tag; got {id:?}"
        );
    }

    // ── SelfUpdateData JSON shape snapshots ───────────────────────────────────

    /// `AlreadyUpToDate` carries only `status`.
    #[test]
    fn self_update_data_already_up_to_date_omits_optional_fields() {
        let value = serde_json::to_value(SelfUpdateData::unchanged()).unwrap();
        assert_eq!(value, json!({"status": "unchanged"}));
    }

    /// `Installed { from: Some, to }` carries both `from` and `to` — and, when
    /// the hand-off completed, no `handoff` key.
    #[test]
    fn self_update_data_installed_with_known_from() {
        let data = SelfUpdateData::installed(Some("0.2.9".to_string()), "0.3.0".to_string(), None);
        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(value, json!({"status": "installed", "from": "0.2.9", "to": "0.3.0"}));
    }

    /// `Installed { from: None, to }` (bootstrap) omits `from` instead of
    /// serializing it as `""` — the old wire format coerced absent to empty.
    #[test]
    fn self_update_data_installed_with_unknown_from_omits_field() {
        let data = SelfUpdateData::installed(None, "0.3.0".to_string(), None);
        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(value, json!({"status": "installed", "to": "0.3.0"}));
        assert!(value.get("from").is_none(), "absent from must be omitted");
    }

    /// A swap that landed with an unfinished setup stays `installed` and adds
    /// the structured `handoff` — the status must not become a failure.
    #[test]
    fn self_update_data_installed_carries_a_handoff_failure() {
        let data = SelfUpdateData::installed(
            Some("0.6.0".to_string()),
            "0.6.1".to_string(),
            Some(HandoffFailure::Exited(81)),
        );
        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(
            value,
            json!({
                "status": "installed",
                "from": "0.6.0",
                "to": "0.6.1",
                "handoff": {"type": "exited", "exit_code": 81},
            })
        );
    }

    /// `Pulled` is its own status, carrying what was downloaded and why it was
    /// not activated.
    #[test]
    fn self_update_data_pulled_reports_its_own_status() {
        let data = SelfUpdateData::pulled(
            Some("0.6.0".to_string()),
            "0.6.1".to_string(),
            Some(HandoffFailure::SpawnFailed("permission denied".to_string())),
        );
        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(
            value,
            json!({
                "status": "pulled",
                "from": "0.6.0",
                "to": "0.6.1",
                "handoff": {"type": "spawn_failed", "message": "permission denied"},
            })
        );
    }

    /// A signalled child serializes under its own reason.
    #[test]
    fn self_update_data_pulled_reports_a_signalled_child() {
        let data = SelfUpdateData::pulled(None, "0.6.1".to_string(), Some(HandoffFailure::Signalled(9)));
        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(value["handoff"], json!({"type": "signalled", "signal": 9}));
    }
}
