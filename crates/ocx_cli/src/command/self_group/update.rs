// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use ocx_exit::ExitCode as OcxExitCode;
use ocx_package_manager::{SelfUpdateResult, SkippedReason, TagProbe, UpdateCheckResult};

use crate::api::data::self_update::{SelfUpdateData, UpdateCheckData};

/// Arguments of `ocx self update`; its help text lives on `SelfGroup::Update`.
///
/// Exits 0 for `unchanged` and `installed` (even with a hand-off failure), 88 for `update_available`
/// (`--check`), 75 for `pulled`. A probe or comparison that could not run is an error by its cause.
#[derive(Parser)]
pub struct SelfUpdate {
    /// Check for a newer OCX version without installing it.
    #[arg(long_help = "\
        Check for a newer OCX version without installing it.\n\n\
        Behaviour:\n\n\
        * Looks up the latest published version live rather than from your local index. Under \
        `--offline` the check fails (exit 81). * Always bypasses the 24h auto-check throttle \
        (explicit user intent). * Exit status: 0 if already up to date; 88 if a newer version is \
        available; otherwise the code of the error that stopped the check, as an update would \
        fail. * Output: status and, when an update is available, its identifier. JSON shape: \
        `{\"status\":\"update_available\",\"identifier\":\"ocx.sh/ocx/cli:1.2.3\"}`.\n\n\
        Pair with `--format json` for programmatic consumption.")]
    #[arg(long)]
    check: bool,
}

impl SelfUpdate {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        if self.check {
            // Live through the index chain: the local index may be stale, and only the chain routes `ocx.sh/ocx/cli`.
            let result = context
                .manager()
                .self_check_update(Some(Duration::ZERO), TagProbe::Remote)
                .await?;
            let (data, exit) = check_outcome(result)?;
            context.api().report(&data)?;
            Ok(exit)
        } else {
            let result = context.manager().self_update(&context.handoff_state()?).await?;
            // The new binary already ran its own `ocx self setup`; only the next-step line is left.
            if let Some(advisory) = crate::app::update_check::advisory_for(&result) {
                crate::app::update_check::emit_advisory(&context, &advisory);
            }
            let (data, exit) = update_outcome(result)?;
            context.api().report(&data)?;
            Ok(exit)
        }
    }
}

/// The report and exit code of a finished check; a check that could not answer is the error of its cause.
fn check_outcome(result: UpdateCheckResult) -> anyhow::Result<(UpdateCheckData, ExitCode)> {
    Ok(match result {
        UpdateCheckResult::AlreadyUpToDate => (UpdateCheckData::unchanged(), ExitCode::SUCCESS),
        UpdateCheckResult::UpdateAvailable(identifier) => (
            UpdateCheckData::update_available(identifier),
            OcxExitCode::PendingWork.into(),
        ),
        UpdateCheckResult::Skipped(reason) => return Err(skipped_error(reason)),
    })
}

/// The report and exit code of a finished update.
fn update_outcome(result: SelfUpdateResult) -> anyhow::Result<(SelfUpdateData, ExitCode)> {
    Ok(match result {
        // Even with a hand-off failure: `current` now names the binary the user asked for.
        SelfUpdateResult::AlreadyUpToDate => (SelfUpdateData::unchanged(), ExitCode::SUCCESS),
        SelfUpdateResult::Installed { from, to, handoff } => {
            (SelfUpdateData::installed(from, to, handoff), ExitCode::SUCCESS)
        }
        // `Pulled` activated nothing, so re-running is meaningful.
        SelfUpdateResult::Pulled { from, to, handoff } => {
            (SelfUpdateData::pulled(from, to, handoff), OcxExitCode::TempFail.into())
        }
        SelfUpdateResult::Skipped(reason) => return Err(skipped_error(reason)),
    })
}

/// A throttle is the one skip with no error; an explicit update passes a zero interval, so it cannot occur here.
fn skipped_error(reason: SkippedReason) -> anyhow::Error {
    match reason.into_error() {
        Some(error) => error.into(),
        None => anyhow::anyhow!("the update check was throttled"),
    }
}

#[cfg(test)]
mod tests {
    use ocx_exit::ExitCode as OcxExitCode;
    use ocx_package_manager::{HandoffFailure, SelfUpdateResult, SkippedReason, UpdateCheckResult};

    use super::{check_outcome, update_outcome};
    use std::process::ExitCode;

    /// `EX_TEMPFAIL` (sysexits 75), the only retry code.
    const EX_TEMPFAIL: u8 = OcxExitCode::TempFail as u8;
    const PENDING_WORK: u8 = OcxExitCode::PendingWork as u8;

    /// Helper: ExitCode does not impl PartialEq, so compare through its Debug form.
    fn exit_code_equals(a: ExitCode, b: u8) -> bool {
        format!("{a:?}") == format!("{:?}", ExitCode::from(b))
    }

    /// The error a skipped answer becomes, classified by the chain walk the binary performs.
    fn error_code(error: &anyhow::Error) -> OcxExitCode {
        crate::exit::classify_error(error.as_ref())
    }

    #[test]
    fn check_already_up_to_date_is_success() {
        let (data, exit) = check_outcome(UpdateCheckResult::AlreadyUpToDate).unwrap();
        assert!(exit_code_equals(exit, 0));
        assert_eq!(serde_json::to_value(&data).unwrap()["status"], "unchanged");
    }

    #[test]
    fn check_update_available_is_pending_work() {
        let identifier =
            ocx_oci::PackageRef::new_registry("ocx/cli", ocx_oci::OCX_SH_REGISTRY).clone_with_tag("1.2.3".to_string());
        let (data, exit) = check_outcome(UpdateCheckResult::UpdateAvailable(identifier)).unwrap();
        assert!(exit_code_equals(exit, PENDING_WORK));
        assert_eq!(serde_json::to_value(&data).unwrap()["status"], "update_available");
    }

    /// A check that could not run is an error with its cause's code, never a report with exit 0 or 75.
    #[test]
    fn check_that_could_not_run_is_an_error_by_cause() {
        let cases = [
            (SkippedReason::Offline, OcxExitCode::PolicyBlocked),
            (SkippedReason::NotFound, OcxExitCode::NotFound),
            (SkippedReason::NoReleaseTag, OcxExitCode::NotFound),
            (SkippedReason::Bootstrap, OcxExitCode::DataError),
            (SkippedReason::UnparseableCurrent("dev".into()), OcxExitCode::DataError),
            (SkippedReason::UnparseableLatest, OcxExitCode::DataError),
        ];
        for (reason, code) in cases {
            let label = format!("{reason:?}");
            let error = check_outcome(UpdateCheckResult::Skipped(reason)).err().expect(&label);
            assert_eq!(error_code(&error), code, "{label}");
        }
    }

    /// A completed swap is SUCCESS whether or not the hand-off finished: the
    /// binary the user asked for is the one `current` names.
    #[test]
    fn update_installed_is_success() {
        for handoff in [None, Some(HandoffFailure::Exited(OcxExitCode::PolicyBlocked as i32))] {
            let (_, exit) = update_outcome(SelfUpdateResult::Installed {
                from: Some("0.0.1".to_string()),
                to: "0.0.2".to_string(),
                handoff: handoff.clone(),
            })
            .unwrap();
            assert!(
                exit_code_equals(exit, 0),
                "Installed must exit 0; handoff = {handoff:?}"
            );
        }
    }

    /// Pulled-but-not-activated is `EX_TEMPFAIL`: re-running is meaningful.
    #[test]
    fn update_pulled_is_tempfail() {
        let (data, exit) = update_outcome(SelfUpdateResult::Pulled {
            from: None,
            to: "0.0.2".to_string(),
            handoff: Some(HandoffFailure::Exited(64)),
        })
        .unwrap();
        assert!(exit_code_equals(exit, EX_TEMPFAIL));
        assert_eq!(serde_json::to_value(&data).unwrap()["status"], "pulled");
    }

    #[test]
    fn update_that_could_not_run_is_an_error_by_cause() {
        let error = update_outcome(SelfUpdateResult::Skipped(SkippedReason::Offline))
            .err()
            .expect("offline");
        assert_eq!(error_code(&error), OcxExitCode::PolicyBlocked);
        let error = update_outcome(SelfUpdateResult::Skipped(SkippedReason::Bootstrap))
            .err()
            .expect("bootstrap");
        assert_eq!(error_code(&error), OcxExitCode::DataError);
    }
}
