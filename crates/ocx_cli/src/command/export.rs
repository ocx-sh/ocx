// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use ocx_package_manager::{ExportRequest, LockPin};
use ocx_project::{LockedTool, ProjectConfig};

use crate::api::data::export::ExportReport;
use crate::app::project_context::{ensure_group_segments_nonempty, load_project_with_lock};
use crate::{conventions, options};

/// Writes every package the project lock pins to a directory.
///
/// Pinned patch rule sets and their signature referrers are carried along; `ocx import`
/// admits them under the receiving host's policy.
#[derive(Parser, Clone)]
pub struct Export {
    /// Where to write the export: a directory, or the archive file with --archive; created when absent
    #[arg(short = 'o', long = "output", value_name = "PATH", required = true)]
    output: PathBuf,

    /// Write one archive file instead of a directory
    ///
    /// The format follows the file name: `.zip`, `.tar.gz`, `.tar.xz` or `.tar.zst`, and a plain tar for any
    /// other name. An existing file is replaced; an existing directory at the path is refused.
    #[arg(long)]
    archive: bool,

    /// Export only the named group(s); repeatable and comma-separated. Defaults to every group.
    #[clap(flatten)]
    groups: options::GroupSelection,

    /// Export only this platform; repeat for several. Defaults to every platform the lock records.
    #[arg(short = 'p', long = "platform", value_name = "PLATFORM")]
    platforms: Vec<ocx_oci::Platform>,

    #[clap(flatten)]
    referrers: options::ExportReferrers,
}

impl Export {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        ensure_group_segments_nonempty(self.groups.names())?;
        let project = load_project_with_lock(&context).await?;
        // Unlike `pull`, no `-g` is every group: the export is for a machine that cannot ask for more later.
        let groups = if self.groups.names().is_empty() {
            ocx_project::expand_all_keyword(&["all".to_owned()], &project.config)
        } else {
            self.groups.effective(&project.config)?
        };
        let lock_pins = lock_pins(&project.config, &project.lock.tools, &groups, &self.platforms)?;
        conventions::warn_archive_name_without_flag(context.ui(), &self.output, self.archive);
        // Export walks the active snapshot only (ADR 7.12.6); without one the patches would silently stay behind.
        let manager = context.manager();
        let patched = manager.patches().is_some() || manager.patch_v2().is_some_and(|v2| v2.composes());
        if patched && context.patch_snapshot_digest().is_none() {
            context.ui().warn(
                "patches are configured but no patch snapshot is active, so no rule set or companion is exported; \
                 run `ocx patch freeze` and set OCX_PATCH_SNAPSHOT to the file before exporting",
            );
        }
        let outcome = context
            .manager()
            .export(ExportRequest {
                output: conventions::absolute_dir(&self.output)?,
                packages: Vec::new(),
                lock_pins,
                platforms: self.platforms.clone(),
                referrers: self.referrers.enabled(),
                archive: self.archive,
            })
            .await?;
        context.api().report(&ExportReport::from_outcome(outcome)?)?;
        Ok(ExitCode::SUCCESS)
    }
}

/// The platform leaves of `tools` in `groups`, one pin each: every leaf the lock records without `platforms`,
/// else the best leaf for each named platform. A leaf two groups share is pinned once, and a tool its `platforms`
/// list skips on a named platform is left out of it, so the result can be empty.
///
/// # Errors
///
/// [`ocx_project::ProjectErrorKind::NoHostLeaf`] (exit 78) when a selected tool has no leaf for a named platform;
/// a usage error (exit 64) when the selection names nothing.
pub(super) fn lock_pins(
    config: &ProjectConfig,
    tools: &[LockedTool],
    groups: &[String],
    platforms: &[ocx_oci::Platform],
) -> anyhow::Result<Vec<LockPin>> {
    let mut pins: Vec<LockPin> = Vec::new();
    let mut push = |pin: LockPin| {
        if !pins.contains(&pin) {
            pins.push(pin);
        }
    };
    let mut skipped = false;
    for tool in tools.iter().filter(|tool| groups.contains(&tool.group)) {
        if platforms.is_empty() {
            for (key, digest) in &tool.platforms {
                if let Ok(platform) = key.parse() {
                    push(LockPin {
                        identifier: tool.repository.pin_untagged(digest.clone()),
                        platform,
                    });
                }
            }
            continue;
        }
        for wanted in platforms {
            if !config.needs(&tool.group, &tool.name, wanted) {
                skipped = true;
                continue;
            }
            let digest = tool.host_leaf(wanted)?;
            let platform = tool
                .platforms
                .iter()
                .filter(|(_, candidate)| **candidate == digest)
                .find_map(|(key, _)| key.parse().ok())
                .unwrap_or_else(|| wanted.clone());
            push(LockPin {
                identifier: tool.repository.pin_untagged(digest),
                platform,
            });
        }
    }
    if pins.is_empty() && !skipped {
        return Err(crate::error::UsageError::new(
            "the project lock pins nothing for the selected groups and platforms",
        )
        .into());
    }
    Ok(pins)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use ocx_oci::{Digest, PackageRef, Platform};

    use super::*;

    fn digest(fill: char) -> Digest {
        Digest::Sha256(fill.to_string().repeat(64))
    }

    fn tool(name: &str, group: &str, leaves: &[(&str, char)]) -> LockedTool {
        LockedTool {
            name: name.to_owned(),
            group: group.to_owned(),
            repository: (&PackageRef::new_registry(format!("team/{name}"), "registry.test")).into(),
            declared: None,
            platforms: leaves
                .iter()
                .map(|(platform, fill)| ((*platform).to_owned(), digest(*fill)))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    fn groups(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn lock_pins_cover_selected_groups_and_platforms() {
        let tools = [
            tool("cmake", "default", &[("linux/amd64", 'a'), ("linux/arm64", 'b')]),
            tool("lint", "ci", &[("linux/amd64", 'c'), ("linux/arm64", 'd')]),
            tool("docs", "docs", &[("linux/amd64", 'e')]),
        ];

        let every = lock_pins(
            &ProjectConfig::default(),
            &tools,
            &groups(&["default", "ci", "docs"]),
            &[],
        )
        .expect("pins");
        assert_eq!(every.len(), 5, "every group, every platform");

        let ci_only = lock_pins(&ProjectConfig::default(), &tools, &groups(&["ci"]), &[]).expect("pins");
        assert_eq!(ci_only.len(), 2, "only the selected group");
        assert!(ci_only.iter().all(|pin| pin.identifier.repository() == "team/lint"));

        let arm: Platform = "linux/arm64".parse().expect("platform");
        let narrowed = lock_pins(
            &ProjectConfig::default(),
            &tools,
            &groups(&["default", "ci"]),
            std::slice::from_ref(&arm),
        )
        .expect("pins");
        assert_eq!(narrowed.len(), 2, "one leaf per tool for the named platform");
        assert!(narrowed.iter().all(|pin| pin.platform == arm));
        assert_eq!(narrowed[0].identifier.digest(), digest('b'));
    }

    #[test]
    fn lock_pins_share_one_leaf_across_groups() {
        let shared = [
            tool("cmake", "default", &[("linux/amd64", 'a')]),
            tool("cmake", "ci", &[("linux/amd64", 'a')]),
        ];
        let pins = lock_pins(&ProjectConfig::default(), &shared, &groups(&["default", "ci"]), &[]).expect("pins");
        assert_eq!(pins.len(), 1, "a leaf two groups share is exported once");
    }

    #[test]
    fn lock_pins_refuse_an_empty_selection() {
        let tools = [tool("cmake", "default", &[("linux/amd64", 'a')])];
        let err = lock_pins(&ProjectConfig::default(), &tools, &groups(&["ci"]), &[])
            .expect_err("no tool is in the selected group");
        assert!(err.downcast_ref::<crate::error::UsageError>().is_some(), "{err}");
    }

    #[test]
    fn lock_pins_leave_out_a_skipped_tool_and_accept_an_empty_result() {
        let config = ProjectConfig::from_toml_str(
            "[tools]\ncmake = { package = \"ocx.sh/cmake:1\", platforms = [\"darwin\"] }\n",
        )
        .expect("parse ocx.toml");
        let tools = [tool("cmake", "default", &[("linux/amd64", 'a')])];
        let host: Platform = "linux/amd64".parse().expect("platform");
        let pins = lock_pins(&config, &tools, &groups(&["default"]), std::slice::from_ref(&host)).expect("empty is ok");
        assert!(pins.is_empty());
    }
}
