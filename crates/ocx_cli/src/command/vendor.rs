// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_package_manager::{VendorPatches, VendorRequest, VendorSelection};
use ocx_project::{check_duplicate_selection, select_tool_set};

use crate::api::data::vendor::VendorReport;
use crate::app::project_context::{
    ensure_group_segments_nonempty, filter_by_names, load_project_with_lock, refuse_skipped_names,
};
use crate::{conventions, options};

/// Writes the project's tools, entry points and a manifest to a relocatable directory.
#[derive(Parser, Clone)]
pub struct Vendor {
    #[clap(flatten)]
    platform: options::PlatformOption,

    /// Vendor only the named group(s); repeatable and comma-separated. Defaults to the default group.
    #[clap(flatten)]
    groups: options::GroupSelection,

    #[clap(flatten)]
    output: options::VendorOutput,

    #[clap(flatten)]
    patches: options::VendorPatches,

    /// Tool names to vendor; every tool of the selected groups when omitted.
    #[arg(value_name = "NAMES")]
    names: Vec<String>,
}

impl Vendor {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        ensure_group_segments_nonempty(self.groups.names())?;
        let project = load_project_with_lock(&context).await?;
        let groups = self.groups.effective(&project.config)?;
        // The selection `ocx exec` makes, to the letter: select, narrow by name, then refuse a conflict.
        let platform = conventions::platform_or_default(self.platform.platform.clone());
        let selection = select_tool_set(&project.config, Some(&project.lock), &groups, &[], Some(&platform))?;
        refuse_skipped_names(&self.names, &selection.skipped, &project.config, &platform)?;
        let selected = filter_by_names(selection.tools, &groups, &self.names)?;
        check_duplicate_selection(&selected)?;
        // Reported in the manifest as `ocx inspect` reports it; no vendored launcher applies it.
        let env = ocx_project::project_env_entries(&project.config, &project.config_path, &groups);
        let patches = if self.patches.enabled()? {
            VendorPatches::Baked {
                no_patches: project.config.no_patches_repositories(),
            }
        } else {
            VendorPatches::Off
        };
        let outcome = context
            .manager()
            .vendor(VendorRequest {
                output: conventions::absolute_dir(&self.output.output)?,
                platform,
                env,
                selection: VendorSelection::Project { selected, groups },
                manifest_only: self.output.manifest_only,
                link_modes: self.output.link_modes(),
                patches,
            })
            .await?;
        context.api().report(&VendorReport::from_outcome(outcome)?)?;
        Ok(ExitCode::SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use clap::error::ErrorKind;
    use ocx_package::vendor::LinkMode;

    use super::Vendor;
    use crate::command::package_vendor::PackageVendor;

    fn link_modes(flags: &[&str]) -> (LinkMode, LinkMode) {
        let vendor = Vendor::try_parse_from(["vendor", "-o", "dir"].iter().chain(flags)).expect("parses");
        let modes = vendor.output.link_modes();
        (modes.symlink, modes.hardlink)
    }

    #[test]
    fn both_link_kinds_default_to_keep() {
        assert_eq!(link_modes(&[]), (LinkMode::Keep, LinkMode::Keep));
    }

    #[test]
    fn link_mode_sets_both_kinds_and_a_kind_flag_overrides_it() {
        assert_eq!(link_modes(&["--link-mode", "copy"]), (LinkMode::Copy, LinkMode::Copy));
        assert_eq!(
            link_modes(&["--link-mode", "copy", "--symlink-mode", "skip"]),
            (LinkMode::Skip, LinkMode::Copy)
        );
        assert_eq!(
            link_modes(&["--symlink-mode", "skip", "--hardlink-mode", "copy"]),
            (LinkMode::Skip, LinkMode::Copy)
        );
    }

    /// A clap refusal exits 64; both commands flatten the same flags.
    #[test]
    fn manifest_only_conflicts_with_every_link_flag_on_both_commands() {
        for flag in ["--link-mode", "--symlink-mode", "--hardlink-mode"] {
            let project = Vendor::try_parse_from(["vendor", "-o", "dir", "--manifest-only", flag, "copy"]);
            assert_eq!(
                project.err().map(|error| error.kind()),
                Some(ErrorKind::ArgumentConflict),
                "{flag}"
            );
            let package =
                PackageVendor::try_parse_from(["vendor", "-o", "dir", "--manifest-only", flag, "copy", "a/b:1"]);
            assert_eq!(
                package.err().map(|error| error.kind()),
                Some(ErrorKind::ArgumentConflict),
                "{flag}"
            );
        }
        assert!(Vendor::try_parse_from(["vendor", "-o", "dir", "--manifest-only"]).is_ok());
    }

    #[test]
    fn both_commands_accept_both_vendor_patches_flags() {
        for flag in ["--vendor-patches", "--no-vendor-patches"] {
            assert!(Vendor::try_parse_from(["vendor", "-o", "dir", flag]).is_ok(), "{flag}");
            assert!(
                PackageVendor::try_parse_from(["vendor", "-o", "dir", flag, "a/b:1"]).is_ok(),
                "{flag}"
            );
        }
        let last =
            Vendor::try_parse_from(["vendor", "-o", "dir", "--vendor-patches", "--no-vendor-patches"]).expect("parses");
        assert_eq!(last.patches.explicit(), Some(false));
    }

    #[test]
    fn omit_links_is_not_a_flag() {
        let error = Vendor::try_parse_from(["vendor", "-o", "dir", "--omit-links"]).err();
        assert_eq!(error.map(|error| error.kind()), Some(ErrorKind::UnknownArgument));
    }
}
