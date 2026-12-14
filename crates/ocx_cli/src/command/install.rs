// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// No `--global`: `ocx package install --global` is a deliberate usage error (64); the toolchain-tier
// form is `ocx --global add` (`handshake_toolchain_cli.md`).

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

use crate::{api, conventions, options};

#[derive(Parser, Clone)]
pub struct Install {
    /// Also set the installed version as current (creates the current symlink)
    #[clap(short = 's', long = "select")]
    select: bool,

    /// Also link the installed package at PATH, which keeps it from `ocx clean`. PATH must be absent or an earlier `--link`, else exit 65; takes one package
    ///
    /// PATH must be absent or a link an earlier `--link` wrote. A file, a directory, a foreign link
    /// or a path inside `OCX_HOME` exits 65 and is left untouched. Delete the link to release the
    /// package. Read it back with `--link` on `package which`, `package env` or `package exec`.
    #[clap(long = "link", value_name = "PATH")]
    link: Option<PathBuf>,

    #[clap(flatten)]
    platform: options::PlatformOption,

    #[clap(flatten)]
    verify: options::SignatureVerify,

    /// Package identifiers to install.
    #[arg(required = true, num_args = 1..)]
    packages: Vec<options::Identifier>,
}

impl Install {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        // Before any registry work, so a bad invocation installs nothing.
        let link = match &self.link {
            Some(_) if self.packages.len() != 1 => {
                return Err(crate::error::UsageError::new("--link takes exactly one package").into());
            }
            Some(path) => Some(options::absolute_link(path)?),
            None => None,
        };
        let oci_packages = options::Identifier::transform_all(&self.packages, context.default_registry())?;
        log::info!(
            "Installing packages: {}",
            oci_packages
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        let manager = crate::conventions::manager_with_verify_flag(&context, &self.verify);
        let install_infos = manager
            .install_all(
                oci_packages.clone(),
                conventions::platform_or_default(self.platform.platform.clone()),
                true,
                self.select,
                context.concurrency(),
                false, // user-requested install — run patch discovery
            )
            .await?;
        if let (Some(link), [info]) = (&link, install_infos.as_slice()) {
            manager.link_install(info, link).await.map_err(|kind| {
                ocx_package_manager::error::Error::InstallFailed(vec![ocx_package_manager::error::PackageError::new(
                    oci_packages[0].clone(),
                    kind,
                )])
            })?;
        }

        let fs = context.file_structure();
        let packages = self
            .packages
            .iter()
            .zip(oci_packages.iter())
            .zip(install_infos.iter())
            .map(|((raw, oci_pkg), info)| {
                // The link actually written: `--link` when given, none for a foreign-platform install
                // (the `wire_selection` gate), `current` under `--select`, else the candidate.
                let path = if let Some(link) = &link {
                    Some(link.clone())
                } else if !info.is_host_runnable() {
                    None
                } else if self.select {
                    Some(fs.symlinks.current(oci_pkg))
                } else {
                    Some(fs.symlinks.candidate(oci_pkg))
                };
                let pinned = info.identifier().clone();
                let resolved: ocx_oci::PackageRef = pinned.clone().into();
                api::data::install::InstallEntry {
                    identity: ocx_oci::PinnedIdentity::new(oci_pkg.clone(), pinned.digest()),
                    metadata: info.metadata().clone(),
                    path,
                    requested: raw.raw().to_string(),
                    resolved: resolved.without_digest(),
                }
            })
            .collect();
        let install_data = api::data::install::Installs::new(packages);
        context.api().report(&install_data)?;

        Ok(ExitCode::SUCCESS)
    }
}
