// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;

use crate::{api, conventions, options};

/// Mark the current version of one or more packages.
///
/// Resolves each package via the index and verifies that its content is present
/// in the local object store, then updates the per-repo `current` symlink to
/// point at the package root (consumers traverse `<current>/content/`,
/// `<current>/launchers/`, or `<current>/metadata.json`). The same per-repo
/// `.select.lock` that `install --select` acquires is held here as well, and
/// closure-scoped entrypoint name collisions surface at consumption time
/// (`ocx env`, `ocx exec`) rather than at select. No downloading is performed.
#[derive(Parser)]
pub struct Select {
    #[clap(flatten)]
    platform: options::PlatformOption,

    /// Package identifiers to select.
    #[arg(required = true, num_args = 1.., value_name = "PACKAGES")]
    packages: Vec<options::Identifier>,
}

impl Select {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifiers = options::Identifier::transform_all(&self.packages, context.default_registry())?;

        let platform = conventions::platform_or_default(self.platform.platform.clone());

        // The zip below relies on `select_all` returning results in input order.
        let results = context.manager().select_all(identifiers.clone(), platform).await?;

        let packages = identifiers
            .iter()
            .zip(self.packages.iter())
            .zip(results.iter())
            .map(|((oci_pkg, raw), (info, outcome))| {
                let pinned = info.identifier().clone();
                let resolved: ocx_oci::PackageRef = pinned.clone().into();
                api::data::install::InstallEntry {
                    identity: ocx_oci::PinnedIdentity::new(oci_pkg.clone(), pinned.digest()),
                    metadata: info.metadata().clone(),
                    path: outcome.current.clone(),
                    requested: raw.raw().to_string(),
                    resolved: resolved.without_digest(),
                }
            })
            .collect();

        context.api().report(&api::data::install::Installs::new(packages))?;

        Ok(ExitCode::SUCCESS)
    }
}
