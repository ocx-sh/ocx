// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_package_manager::tasks::patch_sync::PatchRuleSourceSync;

use crate::api::data::config_history_undo::ConfigHistoryUndoReport;

/// Arguments for `ocx config history undo`.
#[derive(Parser)]
pub struct ConfigHistoryUndoArgs {}

impl ConfigHistoryUndoArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let manager = context.manager();
        let sync = PatchRuleSourceSync::new(manager.clone(), super::config_update::sync_platforms());
        let status = manager.undo(&sync).await?.into();
        context.api().report(&ConfigHistoryUndoReport { status })?;
        Ok(ExitCode::SUCCESS)
    }
}
