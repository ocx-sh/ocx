// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_config::document::GateRefusal;
use ocx_config::managed::ManagedConfigError;
use ocx_package_manager::tasks::config_chain::blocked_reason;
use ocx_package_manager::tasks::config_chain::{
    CheckOutcome, DocumentError, SuccessorOffer, UpgradeMode, UpgradeOutcome,
};
use ocx_package_manager::tasks::patch_sync::PatchRuleSourceSync;

use crate::api::data::config_upgrade::{ConfigUpgradeReport, ConfigUpgradeStatus};
use crate::api::data::config_why::ConfigLayerOut;

/// Arguments for `ocx config upgrade`.
#[derive(Parser)]
pub struct ConfigUpgradeArgs {
    /// Report the offered successor without moving
    ///
    /// Prints the offer status and who signed the candidate root. Never writes host state. Exits 88 when a
    /// successor is offered (`would_move`), 82 when the only candidate needs a newer ocx (`blocked`), else 0.
    /// A successor that cannot be read or verified fails with the exit code of its cause.
    #[clap(long = "check", conflicts_with = "revert")]
    check: bool,

    /// Forget the recorded move and return to the previous configuration
    ///
    /// Rule-set pins stay. On a host seeded directly with a `config.v2` document this refreshes
    /// the seed's own chain, which needs the network.
    #[clap(long = "revert")]
    revert: bool,
}

impl ConfigUpgradeArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let manager = context.manager();
        let seed = super::config_update::effective_seed(&context)?;
        // The root the host follows now: the recorded move, else the seed itself.
        let from = match &seed {
            Some(seed) => super::config_update::stored_chain(&context, seed)
                .await
                .map(|state| state.root)
                .or_else(|| Some(seed.clone())),
            None => None,
        };

        if self.check {
            let report = check_report(manager.check_chain().await?, from)?;
            let exit = check_exit(report.status);
            context.api().report(&report)?;
            return Ok(exit);
        }

        let mode = if self.revert {
            UpgradeMode::Revert
        } else {
            UpgradeMode::Move
        };
        let sync = PatchRuleSourceSync::new(manager.clone(), super::config_update::sync_platforms());
        let outcome = manager.upgrade(mode, &sync).await?;
        let layers = match (&outcome, &seed) {
            (UpgradeOutcome::Moved { .. }, Some(seed)) => super::config_update::stored_chain(&context, seed)
                .await
                .map(|state| state.config_layers.iter().map(ConfigLayerOut::from_state).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let report = move_report(outcome, from, layers)?;
        context.api().report(&report)?;
        Ok(ExitCode::SUCCESS)
    }
}

/// A `--check` exits 88 when the plain upgrade would move and 82 when it would refuse the candidate; every other
/// status is a state the plain upgrade reports without failing, so it exits 0. A successor that cannot be read
/// never reaches here: it is an error.
fn check_exit(status: ConfigUpgradeStatus) -> ExitCode {
    match status {
        ConfigUpgradeStatus::WouldMove => ocx_exit::ExitCode::PendingWork.into(),
        ConfigUpgradeStatus::Blocked => ocx_exit::ExitCode::Unsupported.into(),
        _ => ExitCode::SUCCESS,
    }
}

fn bare(status: ConfigUpgradeStatus) -> ConfigUpgradeReport {
    ConfigUpgradeReport {
        status,
        from: None,
        to: None,
        verified_by: Vec::new(),
        reason: None,
        config_layers: Vec::new(),
    }
}

/// `--check`: the offer, never a move. An unreadable successor fails with the code of its cause.
fn check_report(outcome: CheckOutcome, from: Option<String>) -> anyhow::Result<ConfigUpgradeReport> {
    Ok(match outcome.successor {
        Some(SuccessorOffer::Offered { source, .. }) => ConfigUpgradeReport {
            from,
            to: Some(source),
            verified_by: outcome.verified_by,
            ..bare(ConfigUpgradeStatus::WouldMove)
        },
        Some(SuccessorOffer::Blocked { source, layer, refusal }) => ConfigUpgradeReport {
            to: Some(source),
            reason: Some(blocked_reason(&layer, &refusal)),
            ..bare(ConfigUpgradeStatus::Blocked)
        },
        Some(SuccessorOffer::Unreadable { cause, .. }) => return Err(anyhow::Error::new(cause)),
        Some(SuccessorOffer::None) | None => bare(ConfigUpgradeStatus::NoSuccessor),
    })
}

/// A move or `--revert`; a blocked candidate fails with 82, an unreadable one with the code of its cause.
fn move_report(
    outcome: UpgradeOutcome,
    from: Option<String>,
    layers: Vec<ConfigLayerOut>,
) -> anyhow::Result<ConfigUpgradeReport> {
    Ok(match outcome {
        UpgradeOutcome::Moved { root } => ConfigUpgradeReport {
            from,
            to: Some(root),
            // The root is the last layer in load order; the move records who signed what it accepted.
            verified_by: layers.last().map(|layer| layer.verified_by.clone()).unwrap_or_default(),
            config_layers: layers,
            ..bare(ConfigUpgradeStatus::Moved)
        },
        UpgradeOutcome::Reverted => bare(ConfigUpgradeStatus::Reverted),
        UpgradeOutcome::NotMoved => bare(ConfigUpgradeStatus::Unchanged),
        UpgradeOutcome::Blocked { layer, refusal, .. } => return Err(blocked_error(layer, refusal)),
        UpgradeOutcome::None(SuccessorOffer::Unreadable { cause, .. }) => return Err(anyhow::Error::new(cause)),
        UpgradeOutcome::None(_) => bare(ConfigUpgradeStatus::NoSuccessor),
    })
}

/// `config_requires_newer_ocx`, from the refusal the gate gave.
fn blocked_error(reference: String, refusal: GateRefusal) -> anyhow::Error {
    let error: ocx_package_manager::Error =
        DocumentError::RequiresNewerOcx(ManagedConfigError::RequiresNewerOcx { reference, refusal }).into();
    error.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unreadable_cause() -> ocx_package_manager::tasks::config_chain::SuccessorCause {
        ocx_package_manager::tasks::config_chain::SuccessorCause::new(
            "x",
            ocx_package_manager::Error::Document(DocumentError::NotFound { reference: "x".into() }),
        )
    }

    fn offer(source: &str) -> SuccessorOffer {
        SuccessorOffer::Offered {
            source: source.into(),
            reason: "first candidate".into(),
        }
    }

    fn blocked() -> SuccessorOffer {
        SuccessorOffer::Blocked {
            source: "corp/cfg:2".into(),
            layer: "corp/cfg:2".into(),
            refusal: unmet(),
        }
    }

    fn blocked_move() -> UpgradeOutcome {
        UpgradeOutcome::Blocked {
            source: "corp/cfg:2".into(),
            layer: "corp/cfg:2".into(),
            refusal: unmet(),
        }
    }

    fn unmet() -> GateRefusal {
        GateRefusal::Unmet {
            requirement: ">=0.8.0".into(),
            running: "0.7.0".into(),
        }
    }

    /// ADR § 7.8.3: every host-state row maps to the status the table names.
    #[test]
    fn upgrade_report_status_matrix() {
        use ConfigUpgradeStatus as S;
        let check = |successor, verified_by: &[&str]| {
            check_report(
                CheckOutcome {
                    successor,
                    verified_by: verified_by.iter().map(ToString::to_string).collect(),
                },
                Some("corp/cfg:1".into()),
            )
            .unwrap()
        };
        assert_eq!(check(None, &[]).status, S::NoSuccessor, "no managed seed");
        assert_eq!(check(Some(SuccessorOffer::None), &[]).status, S::NoSuccessor);
        let offered = check(Some(offer("corp/cfg:2")), &["alice"]);
        assert_eq!(offered.status, S::WouldMove);
        assert_eq!(
            (offered.from.as_deref(), offered.to.as_deref()),
            (Some("corp/cfg:1"), Some("corp/cfg:2"))
        );
        assert_eq!(offered.verified_by, vec!["alice".to_string()]);
        let blocked_check = check(Some(blocked()), &[]);
        assert_eq!(blocked_check.status, S::Blocked);
        assert_eq!(blocked_check.reason.as_deref(), Some("needs ocx >=0.8.0"));
        let moved = move_report(
            UpgradeOutcome::Moved {
                root: "corp/cfg:2".into(),
            },
            Some("corp/cfg:1".into()),
            Vec::new(),
        )
        .unwrap();
        assert_eq!((moved.status, moved.to.as_deref()), (S::Moved, Some("corp/cfg:2")));
        let signed_root = ConfigLayerOut {
            reference: "corp/cfg:2".into(),
            manifest_digest: ocx_oci::Digest::Sha256("a".repeat(64)),
            version: None,
            verified_by: vec!["alice".into()],
            pinned_by: None,
            first_path: Vec::new(),
            unverified_keys: Vec::new(),
        };
        let signed = move_report(
            UpgradeOutcome::Moved {
                root: "corp/cfg:2".into(),
            },
            None,
            vec![signed_root],
        )
        .unwrap();
        assert_eq!(signed.verified_by, vec!["alice".to_string()]);
        assert_eq!(
            move_report(UpgradeOutcome::Reverted, None, Vec::new()).unwrap().status,
            S::Reverted
        );
        assert_eq!(
            move_report(UpgradeOutcome::NotMoved, None, Vec::new()).unwrap().status,
            S::Unchanged
        );
        let refused = move_report(blocked_move(), None, Vec::new()).expect_err("only blocked candidates fail the move");
        assert!(refused.to_string().contains("corp/cfg:2"), "{refused}");
        assert_eq!(
            move_report(UpgradeOutcome::None(SuccessorOffer::None), None, Vec::new())
                .unwrap()
                .status,
            S::NoSuccessor
        );
    }

    /// An unreadable successor is an error with the exit code of its cause, in `--check` and in the move alike.
    #[test]
    fn an_unreadable_successor_fails_by_cause_in_both_modes() {
        let transient = ocx_package_manager::tasks::config_chain::SuccessorCause::new(
            "next",
            ocx_package_manager::Error::OciClient(ocx_oci::client::error::ClientError::RegistryTransient(Box::new(
                std::io::Error::other("connect timed out"),
            ))),
        );
        for (cause, code) in [
            (unreadable_cause(), ocx_exit::ExitCode::NotFound),
            (transient, ocx_exit::ExitCode::TempFail),
        ] {
            let offer = || SuccessorOffer::Unreadable { cause: cause.clone() };
            let check = check_report(
                CheckOutcome {
                    successor: Some(offer()),
                    verified_by: Vec::new(),
                },
                None,
            )
            .expect_err("--check fails by cause");
            assert_eq!(crate::exit::classify_error(&*check), code, "--check");
            let moved =
                move_report(UpgradeOutcome::None(offer()), None, Vec::new()).expect_err("the move fails by cause");
            assert_eq!(crate::exit::classify_error(&*moved), code, "move");
        }
    }

    #[test]
    fn check_exits_88_for_a_move_82_for_a_blocked_successor_and_0_otherwise() {
        use ConfigUpgradeStatus as S;
        assert_eq!(
            check_exit(S::WouldMove),
            ExitCode::from(ocx_exit::ExitCode::PendingWork)
        );
        assert_eq!(check_exit(S::Blocked), ExitCode::from(ocx_exit::ExitCode::Unsupported));
        for status in [S::Moved, S::NoSuccessor, S::Reverted, S::Unchanged] {
            assert_eq!(check_exit(status), ExitCode::SUCCESS, "{status}");
        }
    }

    /// The error carries the gate's own refusal and layer, not a reading of the offer's reason text.
    #[test]
    fn blocked_move_reports_the_refusal_the_gate_gave() {
        let refused = move_report(
            UpgradeOutcome::Blocked {
                source: "corp/cfg:2".into(),
                layer: "corp/cfg:3".into(),
                refusal: GateRefusal::UnknownKey { key: "widgets".into() },
            },
            None,
            Vec::new(),
        )
        .expect_err("a blocked candidate fails the move");
        let text = format!("{refused:?}");
        assert!(text.contains("corp/cfg:3") && text.contains("widgets"), "{text}");
        assert!(!text.contains("corp/cfg:2"), "{text}");
    }
}
