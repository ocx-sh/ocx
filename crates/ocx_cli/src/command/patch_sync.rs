// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx patch sync` — refresh descriptors and companions.

use std::process::ExitCode;

use clap::Args;

use crate::api::data::patch_sync::{PatchSyncReport, RuleSetOut, RuleSetStatus, UnsupportedRuleOut};
use crate::options;

/// Arguments for `ocx patch sync`.
#[derive(Args)]
pub struct PatchSyncArgs {
    #[clap(flatten)]
    platform: options::PlatformOption,
}

impl PatchSyncArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let platforms = platforms_or_concrete_matrix(self.platform.platform.clone());

        if context.manager().patch_v2().is_some_and(|v2| v2.is_v2_world()) {
            return sync_rule_sets(&context, platforms).await;
        }

        let report = context
            .manager()
            .sync_patches(&platforms)
            .await
            .map_err(anyhow::Error::new)?;

        context.api().report(&PatchSyncReport::new(report))?;

        Ok(ExitCode::SUCCESS)
    }
}

/// The pin a source stands under, as the library's admission keys it.
pub(crate) fn read_source_pin(
    context: &crate::app::Context,
    source: &str,
) -> Option<ocx_package_manager::patch::admit::Pin> {
    use ocx_package_manager::patch::admit::{PinKey, read_pin};

    let location = ocx_oci::PackageRef::parse_with_default_registry(source, context.default_registry()).ok()?;
    let key = match location.digest() {
        Some(digest) => PinKey::Digest(digest),
        None => PinKey::Tag(location.tag_or_latest().to_owned()),
    };
    read_pin(context.file_structure(), &location.without_specifiers(), &key)
        .ok()
        .flatten()
}

/// One source's report row; `before` is its pin as read ahead of the sync, to tell `pinned` from `unchanged`.
///
/// A failed attempt keeps the last pin, which is what the row then reports.
pub(crate) fn rule_set_row(
    context: &crate::app::Context,
    report: &ocx_package_manager::tasks::patch_sync::SourceSyncReport,
    before: Option<&ocx_package_manager::patch::admit::Pin>,
) -> RuleSetOut {
    use ocx_package_manager::tasks::patch_sync::SourceSyncStatus;

    let pin = read_source_pin(context, &report.source);
    let (status, reason, detail) = match &report.status {
        SourceSyncStatus::Admitted => {
            let moved = before.map(|pin| &pin.digest) != pin.as_ref().map(|pin| &pin.digest);
            let status = if moved {
                RuleSetStatus::Pinned
            } else {
                RuleSetStatus::Unchanged
            };
            (status, None, None)
        }
        SourceSyncStatus::Failed(error) => {
            let (_, detail) = crate::exit::classify_decision(&**error);
            (
                RuleSetStatus::Failed,
                Some(ocx_util::error::render_chain(&**error)),
                detail.map(str::to_owned),
            )
        }
    };
    RuleSetOut {
        source: report.source.clone(),
        digest: pin.as_ref().map(|pin| pin.digest.clone()),
        version: pin.as_ref().and_then(|pin| pin.version.clone()),
        status,
        verified_by: pin.map(|pin| pin.verified_by).unwrap_or_default(),
        unsupported_rules: report
            .unsupported_rules
            .iter()
            .map(|(name, mark)| UnsupportedRuleOut {
                name: name.clone(),
                mark: mark.as_str().to_owned(),
            })
            .collect(),
        reason,
        detail,
    }
}

/// `ocx patch sync` in the rule-set world: every source is attempted, the first failure decides the exit code.
async fn sync_rule_sets(context: &crate::app::Context, platforms: Vec<ocx_oci::Platform>) -> anyhow::Result<ExitCode> {
    use ocx_package_manager::tasks::patch_sync::{SourceSyncStatus, SyncRequest};

    let sources = context
        .manager()
        .patch_v2()
        .map(|v2| v2.sources.clone())
        .unwrap_or_default();
    // Read before the sync overwrites the pin.
    let prior: Vec<_> = sources.iter().map(|source| read_source_pin(context, source)).collect();

    let outcome = context.manager().sync(&SyncRequest { platforms }).await?;

    let mut rows = Vec::with_capacity(outcome.sources.len());
    let mut first_failure = None;
    for (report, before) in outcome.sources.into_iter().zip(prior) {
        let row = rule_set_row(context, &report, before.as_ref());
        if let SourceSyncStatus::Failed(error) = report.status {
            context.ui().warn(format!(
                "rule source '{}' was not synced: {}",
                row.source,
                row.reason.as_deref().unwrap_or_default()
            ));
            first_failure.get_or_insert(error);
        }
        rows.push(row);
    }

    // A failed source keeps its last pin. The report carries its row and reason, so the exit code of the
    // first failure is the only thing left of the error (the `package sign --sweep` precedent).
    let exit_code = first_failure.map_or(ExitCode::SUCCESS, |error| {
        ExitCode::from(crate::exit::classify_error(anyhow::Error::new(*error).as_ref()))
    });
    context
        .api()
        .report(&PatchSyncReport::for_rule_sets(outcome.companions_installed, rows))?;
    Ok(exit_code)
}

/// Returns `[explicit]`, else the full concrete ship matrix, not the host: a synced set is team-shared like `ocx lock`.
///
/// This is the single-platform exception `adr_platform_model_unification.md` names.
fn platforms_or_concrete_matrix(explicit: Option<ocx_oci::Platform>) -> Vec<ocx_oci::Platform> {
    match explicit {
        Some(platform) => vec![platform],
        None => concrete_ship_platforms(),
    }
}

/// The six OS/architecture pairs OCX ships; keep in sync with `product-context.md` "Platform support".
fn concrete_ship_platforms() -> Vec<ocx_oci::Platform> {
    [
        "linux/amd64",
        "linux/arm64",
        "darwin/amd64",
        "darwin/arm64",
        "windows/amd64",
        "windows/arm64",
    ]
    .iter()
    .map(|platform| {
        platform
            .parse()
            .expect("literal ship-target platform strings are valid")
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An omitted `--platform` must expand to the full concrete ship matrix,
    /// not just the host platform — regression guard for a host-only default
    /// that would silently miss non-host companions.
    #[test]
    fn absent_platform_covers_full_concrete_matrix() {
        let resolved = platforms_or_concrete_matrix(None);
        assert_eq!(resolved.len(), 6, "must cover all six concrete platforms");
        let displayed: Vec<String> = resolved.iter().map(ToString::to_string).collect();
        for expected in ["darwin/arm64", "windows/amd64", "windows/arm64"] {
            assert!(
                displayed.iter().any(|p| p == expected),
                "resolved platform set must include non-host platform '{expected}'; got {displayed:?}"
            );
        }
    }

    /// The ship matrix is `SUPPORTED_PAIRS` minus the wasm labels (explicit `--platform` only), so a
    /// pair added there is a pair this fan-out must decide on.
    #[test]
    fn concrete_matrix_is_supported_pairs_minus_wasm() {
        let matrix: std::collections::BTreeSet<String> =
            concrete_ship_platforms().iter().map(ToString::to_string).collect();
        let expected: std::collections::BTreeSet<String> = ocx_oci::platform::SUPPORTED_PAIRS
            .iter()
            .filter(|(_, arch)| *arch != ocx_oci::Architecture::Wasm)
            .map(|(os, arch)| format!("{os}/{arch}"))
            .collect();
        assert_eq!(matrix, expected);
    }

    /// An explicit `--platform` value narrows the fan-out to that single
    /// platform (no expansion).
    #[test]
    fn explicit_platform_narrows_to_single_value() {
        let explicit: ocx_oci::Platform = "linux/amd64".parse().unwrap();
        let resolved = platforms_or_concrete_matrix(Some(explicit.clone()));
        assert_eq!(resolved, vec![explicit]);
    }
}
