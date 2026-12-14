// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_oci::Digest;
use ocx_util::time::Timestamp;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// Top-level `status` of the `ocx config update` report.
///
/// Each variant serializes as its `snake_case` name.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ConfigUpdateStatus {
    /// No managed-config tier is configured.
    NotConfigured,
    /// The registry was probed and its digest matches the local snapshot —
    /// verified current. Reported only when the probe actually ran.
    Unchanged,
    /// A new snapshot was fetched and persisted (full-update path only).
    Updated,
    /// A probe-only report (`--check`) that found work the plain run would do — no swap
    /// was attempted. A check that cannot be made is an error, never a status.
    WouldUpdate,
}

impl std::fmt::Display for ConfigUpdateStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => f.write_str("not_configured"),
            Self::Unchanged => f.write_str("unchanged"),
            Self::Updated => f.write_str("updated"),
            Self::WouldUpdate => f.write_str("would_update"),
        }
    }
}

/// CLI report for `ocx config update` — both the full-update path and the
/// `--check` probe-only path (mirrors `ocx self update --check`).
///
/// Plain format: key/value table; rows with no payload are suppressed.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ConfigUpdateData {
    /// What the run found or did.
    pub(crate) status: ConfigUpdateStatus,
    /// The effective managed-config source (flag > env > seed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<String>,
    /// The local snapshot's manifest digest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) digest: Option<Digest>,
    /// When the snapshot was last fetched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fetched_at: Option<Timestamp>,
    /// The tier's refresh policy (`apply` / `notify` / `manual`).
    #[serde(rename = "refresh", skip_serializing_if = "Option::is_none")]
    pub(crate) policy: Option<String>,
    /// Active kill switches (e.g. `OCX_NO_CONFIG_REFRESH`), by env-var name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) kill_switches: Vec<String>,
    /// Whether the registry's current digest differs from the local
    /// snapshot; `false` unless a `--check` probe detected drift.
    pub(crate) drift: bool,
    /// The tag the local snapshot was fetched under (snapshot v2 bookkeeping —
    /// shows which floating/pinned tag the tier tracks).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tag: Option<String>,
    /// The instant until which the background tick is paused
    /// (`ocx config update --pause`); absent when no pause is in force.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pause_ends_at: Option<Timestamp>,
    /// The version spec pinned alongside an in-force pause
    /// (`--pause <d> <VERSION>`); absent when the pause carries no pin.
    #[serde(rename = "pinned_version", skip_serializing_if = "Option::is_none")]
    pub(crate) pinned: Option<String>,
    /// The `config.v2` additions; flattened so the legacy keys above keep their place.
    #[serde(flatten)]
    pub(crate) chain: ConfigUpdateChain,
}

/// Whether a successor is offered to the host.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SuccessorStatus {
    /// A successor is available and the host may follow it.
    Offered,
    /// A successor exists but policy or trust blocks it.
    Blocked,
    /// No successor is named.
    NoSuccessor,
}

/// The successor a refresh found.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct SuccessorOut {
    /// Whether a successor is offered, blocked or absent.
    pub status: SuccessorStatus,
    /// The successor root reference, when one is named.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Why the successor is blocked.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What a refresh did to one chain document.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LayerDrift {
    /// The document resolves to the same digest as before.
    Unchanged,
    /// The document's tag now resolves to a different digest.
    Moved,
    /// The document was not in the chain before this refresh.
    #[serde(rename = "added")]
    New,
}

/// One chain document after a refresh.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct UpdateLayerOut {
    /// The document's repository reference.
    pub reference: String,
    /// Digest of the document's manifest after the refresh.
    pub manifest_digest: Digest,
    /// The version annotation, when the document carries one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The version annotation before the refresh, when it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    /// What the refresh did to this document.
    #[serde(rename = "status")]
    pub drift: LayerDrift,
    /// Why the document is blocked, when it is.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

/// Outcome of the legacy-package refresh a `config.v2` host still runs.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LegacyRefreshStatus {
    /// The legacy refresh completed.
    Refreshed,
    /// The legacy refresh failed; `reason` says why.
    Failed,
}

/// The legacy refresh and why it failed, when it did.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct LegacyRefreshOut {
    /// Whether the legacy refresh completed.
    pub status: LegacyRefreshStatus,
    /// Why the legacy refresh failed.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Additive `config.v2` fields of [`ConfigUpdateData`]; all omitted on a legacy host.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Default)]
pub struct ConfigUpdateChain {
    /// The successor a refresh found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) successor: Option<SuccessorOut>,
    /// One row per chain document after the refresh.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) config_layers: Vec<UpdateLayerOut>,
    /// Whether any document is blocked (`false` outside `--check`), so a script needs no walk of `config_layers`.
    pub(crate) blocked: bool,
    /// One row per rule source, the `ocx patch sync` shape.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) rule_sets: Vec<super::patch_sync::RuleSetOut>,
    /// The legacy-package refresh a `config.v2` host still runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) legacy_refresh: Option<LegacyRefreshOut>,
    /// When the chain was last refreshed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_refreshed_at: Option<Timestamp>,
    /// `--check` only: why the stored chain does not apply (a deleted document, a torn pointer); absent when it does.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub(crate) chain_unusable: Option<String>,
}

/// The stderr line for an offered successor; silent for every other state, so a host whose binary cannot
/// satisfy the candidate sees nothing (ADR § 7.8.2). The JSON `successor` object reports those states.
pub fn successor_notice(offer: &ocx_package_manager::tasks::config_chain::SuccessorOffer) -> Option<String> {
    use ocx_package_manager::tasks::config_chain::SuccessorOffer;

    match offer {
        SuccessorOffer::Offered { source, .. } => Some(format!(
            "A successor configuration is available: {}. Run 'ocx config upgrade' to move.",
            ocx_config::terminal::escape_for_terminal(source)
        )),
        SuccessorOffer::Blocked { .. } | SuccessorOffer::Unreadable { .. } | SuccessorOffer::None => None,
    }
}

impl Printable for ConfigUpdateData {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "ConfigUpdateData";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: Vec<(String, String)> = vec![("Status".into(), self.status.to_string())];

        if let Some(source) = &self.source {
            rows.push(("Source".into(), sanitize_for_terminal(source)));
        }
        if let Some(digest) = &self.digest {
            rows.push(("Digest".into(), digest.to_string()));
        }
        if let Some(fetched_at) = &self.fetched_at {
            rows.push(("Fetched at".into(), fetched_at.to_string()));
        }
        if let Some(policy) = &self.policy {
            rows.push(("Refresh".into(), sanitize_for_terminal(policy)));
        }
        for (index, kill_switch) in self.kill_switches.iter().enumerate() {
            let label = if index == 0 {
                "Kill switches".to_string()
            } else {
                String::new()
            };
            rows.push((label, sanitize_for_terminal(kill_switch)));
        }
        if matches!(
            self.status,
            ConfigUpdateStatus::Unchanged | ConfigUpdateStatus::WouldUpdate
        ) {
            rows.push(("Drift".into(), self.drift.to_string()));
        }
        if let Some(tag) = &self.tag {
            rows.push(("Tag".into(), sanitize_for_terminal(tag)));
        }
        if let Some(pause_ends_at) = &self.pause_ends_at {
            rows.push(("Paused until".into(), pause_ends_at.to_string()));
        }
        if let Some(pinned) = &self.pinned {
            rows.push(("Pinned version".into(), sanitize_for_terminal(pinned)));
        }

        printer.print_fields(rows);
    }
}

/// Reads a persisted RFC 3339 instant; an unreadable one is reported as absent rather than as text.
pub fn parse_timestamp(raw: &str) -> Option<Timestamp> {
    raw.parse::<Timestamp>()
        .inspect_err(|error| tracing::debug!(%error, raw, "unreadable timestamp left out of the report"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_notice_silent_below_gate() {
        use ocx_package_manager::tasks::config_chain::SuccessorOffer;

        let offered = SuccessorOffer::Offered {
            source: "corp/cfg:2".into(),
            reason: "first candidate".into(),
        };
        let notice = successor_notice(&offered).expect("an offer is announced");
        assert_eq!(
            notice,
            "A successor configuration is available: corp/cfg:2. Run 'ocx config upgrade' to move."
        );
        for silent in [
            SuccessorOffer::Blocked {
                source: "corp/cfg:2".into(),
                layer: "corp/cfg:2".into(),
                refusal: ocx_config::document::GateRefusal::Unmet {
                    requirement: ">=0.8.0".into(),
                    running: "0.7.0".into(),
                },
            },
            SuccessorOffer::Unreadable {
                cause: ocx_package_manager::tasks::config_chain::SuccessorCause::new(
                    "corp/cfg:2",
                    ocx_package_manager::Error::Document(
                        ocx_package_manager::tasks::config_chain::DocumentError::NotFound { reference: "x".into() },
                    ),
                ),
            },
            SuccessorOffer::None,
        ] {
            assert_eq!(successor_notice(&silent), None, "{silent:?} prints nothing");
        }
    }

    #[test]
    fn update_report_uses_the_frozen_keys() {
        let report = ConfigUpdateData {
            status: ConfigUpdateStatus::WouldUpdate,
            source: None,
            digest: None,
            fetched_at: None,
            policy: Some("apply".into()),
            kill_switches: Vec::new(),
            drift: false,
            tag: None,
            pause_ends_at: None,
            pinned: Some("1.2".into()),
            chain: ConfigUpdateChain {
                config_layers: vec![UpdateLayerOut {
                    reference: "corp/cfg:1".into(),
                    manifest_digest: Digest::Sha256("a".repeat(64)),
                    version: None,
                    previous_version: None,
                    drift: LayerDrift::New,
                    blocked: Some("needs ocx 0.9".into()),
                }],
                chain_unusable: Some("a document is missing".into()),
                legacy_refresh: Some(LegacyRefreshOut {
                    status: LegacyRefreshStatus::Failed,
                    reason: Some("offline".into()),
                }),
                successor: Some(SuccessorOut {
                    status: SuccessorStatus::Blocked,
                    source: None,
                    reason: Some("gate".into()),
                }),
                ..Default::default()
            },
        };
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["drift"], false);
        assert_eq!(value["blocked"], false);
        assert_eq!(value["refresh"], "apply");
        assert_eq!(value["pinned_version"], "1.2");
        assert_eq!(value["message"], "a document is missing");
        assert_eq!(value["config_layers"][0]["status"], "added");
        assert_eq!(value["config_layers"][0]["message"], "needs ocx 0.9");
        assert_eq!(value["legacy_refresh"]["message"], "offline");
        assert_eq!(value["successor"]["message"], "gate");
        for old in ["policy", "pinned", "chain_unusable", "reason"] {
            assert!(value.get(old).is_none(), "{old} must be gone");
        }
        assert!(value["config_layers"][0].get("drift").is_none());
    }

    #[test]
    fn a_persisted_instant_reports_in_utc_whole_seconds() {
        let at = parse_timestamp("2026-07-08T14:00:00.123456789+02:00").expect("valid RFC 3339");
        assert_eq!(at.to_string(), "2026-07-08T12:00:00Z");
        assert!(parse_timestamp("old").is_none());
    }
}
