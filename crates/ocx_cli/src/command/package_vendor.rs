// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_package_manager::{VendorPatches, VendorRequest, VendorSelection};

use crate::api::data::vendor::VendorReport;
use crate::{conventions, options};

/// Writes packages, launchers and a manifest to a relocatable directory.
#[derive(Parser, Clone)]
pub struct PackageVendor {
    #[clap(flatten)]
    platform: options::PlatformOption,

    #[clap(flatten)]
    output: options::VendorOutput,

    #[clap(flatten)]
    patches: options::VendorPatches,

    /// Packages to vendor, as `registry/repository:tag` or `registry/repository@sha256:<hex>`.
    #[arg(required = true, num_args = 1.., value_name = "PACKAGES")]
    packages: Vec<options::Identifier>,
}

impl PackageVendor {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let packages = options::Identifier::transform_all(&self.packages, context.default_registry())?;
        options::Identifier::reject_duplicate_references(&packages)?;
        // The report names each package as typed, as `ocx package inspect` does.
        let packages = self
            .packages
            .iter()
            .map(|typed| typed.raw().to_string())
            .zip(packages)
            .collect();
        // The package tier reads no `ocx.toml`, so no repository is opted out.
        let patches = if self.patches.enabled()? {
            VendorPatches::Baked {
                no_patches: Default::default(),
            }
        } else {
            VendorPatches::Off
        };
        let outcome = context
            .manager()
            .vendor(VendorRequest {
                output: conventions::absolute_dir(&self.output.output)?,
                platform: conventions::platform_or_default(self.platform.platform.clone()),
                env: Vec::new(),
                selection: VendorSelection::Packages(packages),
                manifest_only: self.output.manifest_only,
                link_modes: self.output.link_modes(),
                patches,
            })
            .await?;
        context.api().report(&VendorReport::from_outcome(outcome)?)?;
        Ok(ExitCode::SUCCESS)
    }
}
