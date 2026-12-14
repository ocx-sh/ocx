// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_config::loader::LoadedConfig;
use ocx_config::managed::ManagedSnapshotState;

use crate::api::data::config_why::{ConfigSourceKind, ConfigWhyReport, WhyContext};

/// Arguments for `ocx config why`.
#[derive(Parser)]
pub struct ConfigWhyArgs {
    /// Dotted configuration key to explain (e.g. `registry.default`)
    ///
    /// Without a key, every effective key is listed.
    #[clap(value_name = "CONFIG-KEY")]
    key: Option<String>,
}

impl ConfigWhyArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        context
            .api()
            .report(&report(context.loaded_config(), self.key.as_deref()))?;
        Ok(ExitCode::SUCCESS)
    }
}

fn report(loaded: &LoadedConfig, key: Option<&str>) -> ConfigWhyReport {
    let source_kind = if loaded.chain.is_some() {
        ConfigSourceKind::Chain
    } else if loaded.managed_snapshot_state == ManagedSnapshotState::Applied {
        ConfigSourceKind::Legacy
    } else if loaded.chain_unusable.is_some() {
        ConfigSourceKind::Unusable
    } else {
        ConfigSourceKind::None
    };
    ConfigWhyReport::from_explanation(
        ocx_config::why::explain(loaded, key),
        WhyContext {
            source_kind,
            seed: loaded
                .resolved_managed_config
                .as_ref()
                .map(|managed| managed.source.to_string()),
            chain: loaded.chain.as_ref().map(|chain| &chain.state),
            fallback: loaded.chain_unusable.as_ref().map(ToString::to_string),
        },
    )
}
