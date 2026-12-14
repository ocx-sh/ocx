// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use crate::{api, options};
use clap::Parser;

/// Remove the installed candidate for one or more packages.
///
/// Removes the candidate symlink and its back-reference. Only the reference
/// goes; `ocx clean`, or `--purge` right away, deletes a package nothing else
/// references.
///
/// To remove the current-version symlink as well, pass `-d`/`--deselect`.
#[derive(Parser)]
pub struct Uninstall {
    /// Also remove the current symlink (equivalent to also running `ocx package deselect`).
    #[clap(short = 'd', long = "deselect")]
    deselect: bool,

    #[clap(flatten)]
    purge: options::Purge,

    /// Package identifiers to uninstall.
    #[arg(required = true, num_args = 1.., value_name = "PACKAGES")]
    packages: Vec<options::Identifier>,
}

impl Uninstall {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifiers = options::Identifier::transform_all(&self.packages, context.default_registry())?;

        let results = context
            .manager()
            .uninstall_all(&identifiers, self.deselect, self.purge.enabled())
            .await?;

        let mut entries = Vec::new();
        for (name, result) in identifiers.iter().zip(results) {
            match result {
                Some(r) => {
                    // The pin is absent only when the package directory held no readable digest.
                    let row =
                        |status, path| api::data::removed::RemovedEntry::removal(name, r.pinned.as_ref(), status, path);
                    entries.push(row(
                        api::data::removed::RemovedStatus::Removed,
                        Some(r.candidate.clone()),
                    ));
                    if let Some(obj_dir) = r.purged.clone() {
                        entries.push(row(api::data::removed::RemovedStatus::Purged, Some(obj_dir)));
                    }
                }
                None => {
                    entries.push(api::data::removed::RemovedEntry::new(
                        name,
                        api::data::removed::RemovedStatus::Unchanged,
                        None,
                    ));
                }
            }
        }

        context.api().report(&api::data::removed::Removed::new(entries))?;

        Ok(ExitCode::SUCCESS)
    }
}
