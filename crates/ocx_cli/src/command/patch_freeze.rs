// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx [--global] patch freeze` — pin companion digests to a snapshot.

use std::process::ExitCode;

use clap::Args;
use ocx_package_manager::patch::PATCH_SNAPSHOT_FILE;
use ocx_package_manager::patch::snapshot::{SnapshotDocument, freeze_snapshot};

use crate::api::data::patch_why::PatchWorld;

/// Arguments for `ocx [--global] patch freeze`.
#[derive(Args)]
pub struct PatchFreezeArgs {
    // No arguments: freeze targets the in-scope project, or `$OCX_HOME` under `--global`.
}

impl PatchFreezeArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let snapshot_dir = resolve_snapshot_dir(&context).await?;
        let snapshot_path = snapshot_dir.join(PATCH_SNAPSHOT_FILE);

        let host = ocx_oci::Platform::host_or_any();
        let project_bases = context
            .manager()
            .project_patch_bases(&host)
            .await
            .map_err(anyhow::Error::new)?;
        // `Recorded`, or an already-active snapshot re-freezes its own output.
        let mut roots = context
            .manager()
            .resolve_site_patch_roots(&host, ocx_package_manager::PatchRootScope::Recorded, &project_bases)
            .await
            .map_err(anyhow::Error::new)?;

        // A rule-set world has no descriptors, so the companions come from the rule sets' own rules.
        if context.manager().patch_v2().is_some_and(|v2| v2.is_v2_world()) {
            let companions = context
                .manager()
                .resolve_rule_set_companions(&host)
                .await
                .map_err(anyhow::Error::new)?;
            roots.companions.extend(companions);
            roots.companions.sort_by_key(ToString::to_string);
            roots.companions.dedup_by_key(|pinned| pinned.to_string());
        }

        // The rule sources the host names, or the ones an active version 3 snapshot already lists.
        let v2 = context.manager().patch_v2().filter(|v2| v2.is_v2_world());
        let rule_sources: Vec<String> = match v2 {
            Some(v2) => match &v2.snapshot {
                Some(frozen) => frozen.rule_sets.iter().map(|entry| entry.source.clone()).collect(),
                None => v2.sources.clone(),
            },
            None => Vec::new(),
        };
        let signatures_required =
            |repository: &ocx_oci::PackageRef| v2.is_some_and(|v2| v2.requires_signatures_for(repository));

        // Nothing is written unless every named source has a pin that counts.
        let snapshot = freeze_snapshot(
            context.file_structure(),
            &roots,
            &rule_sources,
            context.default_registry(),
            &signatures_required,
        )
        .map_err(anyhow::Error::new)?;
        let descriptor_count = match &snapshot {
            SnapshotDocument::V2(_) => roots.descriptors.len(),
            SnapshotDocument::V3(_) => 0,
        };
        snapshot.write(&snapshot_path).await.map_err(anyhow::Error::new)?;

        let mut report = crate::api::data::patch_freeze::PatchFreezeReport::new(
            roots.companions.len(),
            descriptor_count,
            snapshot_path,
        );
        report.format_version = Some(snapshot.version() as u32);
        report.world = Some(if v2.is_some() { PatchWorld::V2 } else { PatchWorld::V1 });
        context.api().report(&report)?;

        Ok(ExitCode::SUCCESS)
    }
}

/// The directory for `patches.snapshot.json`: `$OCX_HOME` under `--global`, else the project directory.
async fn resolve_snapshot_dir(context: &crate::app::Context) -> anyhow::Result<std::path::PathBuf> {
    if context.global() {
        Ok(context.file_structure().root().to_path_buf())
    } else {
        use crate::app::project_context::load_project_with_lock;
        let ctx = load_project_with_lock(context).await?;
        let dir = match ctx.lock_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            // A bare `ocx.lock` falls back to ".", never the lock path, or the snapshot lands under a file.
            _ => std::path::PathBuf::from("."),
        };
        Ok(dir)
    }
}
