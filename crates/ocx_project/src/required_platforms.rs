// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `required-platforms` coverage check: `ocx.lock` must record a build of
//! every declared tool for every required platform its `platforms` list admits.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ocx_oci::platform::Selection;
use ocx_oci::{Digest, PackageRef, Platform};

use super::config::ProjectConfig;
use super::error::{ProjectError, ProjectErrorKind};
use super::lock::ProjectLock;
use super::resolve::lookup_host_leaf;
use super::{DEFAULT_GROUP, Error};

/// Refuse a lock that misses a build for a required platform. A declared tool
/// with no lock entry has no build; an entry no longer declared is ignored.
///
/// # Errors
///
/// [`ProjectErrorKind::RequiredPlatformMissing`], listing every gap.
pub fn ensure_required_builds(config_path: &Path, config: &ProjectConfig, lock: &ProjectLock) -> Result<(), Error> {
    let default_tools = config.tools.iter().map(|tool| (DEFAULT_GROUP, tool));
    let group_tools = config
        .groups
        .iter()
        .flat_map(|(group, body)| body.tools.iter().map(move |tool| (group.as_str(), tool)));
    let gaps: Vec<String> = default_tools
        .chain(group_tools)
        .filter_map(|(group, (name, declared))| {
            let locked = lock.tools.iter().find(|tool| tool.group == group && &tool.name == name);
            gap(config, group, name, declared, locked.map(|tool| &tool.platforms))
        })
        .collect();
    if gaps.is_empty() {
        Ok(())
    } else {
        Err(ProjectError::new(config_path, ProjectErrorKind::RequiredPlatformMissing { gaps }).into())
    }
}

/// The message line for one declared tool, or `None` when nothing is missing.
fn gap(
    config: &ProjectConfig,
    group: &str,
    name: &str,
    declared: &PackageRef,
    locked: Option<&BTreeMap<String, Digest>>,
) -> Option<String> {
    let mut missing: Vec<String> = Vec::new();
    let mut near = BTreeSet::new();
    for required in &config.required_platforms {
        if !config.needs(group, name, required) || missing.contains(&required.to_string()) {
            continue;
        }
        // The lookup `ocx pull -p` uses, so a covered platform is one it can pull.
        match locked.map(|builds| (builds, lookup_host_leaf(builds, required))) {
            Some((_, Selection::Found(_))) => continue,
            Some((_, Selection::Ambiguous(tied))) => near.extend(tied.into_iter().map(|(_, key)| key.to_string())),
            Some((builds, Selection::None)) => near.extend(with_libc(required, builds)),
            None => {}
        }
        missing.push(required.to_string());
    }
    if missing.is_empty() {
        return None;
    }

    let group = if group == DEFAULT_GROUP {
        String::new()
    } else {
        format!(" in group '{group}'")
    };
    let mut line = format!("{name} ({declared}){group} has none for {}", missing.join(", "));
    if !near.is_empty() {
        let near: Vec<String> = near.into_iter().collect();
        line.push_str(&format!(" (a build exists for {})", near.join(", ")));
    }
    Some(line)
}

/// `required` with a libc added, for each libc that would give it a build.
fn with_libc(required: &Platform, builds: &BTreeMap<String, Digest>) -> Vec<String> {
    if required
        .os_features()
        .iter()
        .any(|feature| feature.starts_with("libc."))
    {
        return Vec::new();
    }
    ["libc.glibc", "libc.musl"]
        .into_iter()
        .map(|libc| required.with_os_feature(libc))
        .filter(|candidate| matches!(lookup_host_leaf(builds, candidate), Selection::Found(_)))
        .map(|candidate| candidate.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use ocx_oci::Repository;

    use super::*;
    use crate::lock::{LockMetadata, LockVersion, LockedTool};

    fn config(toml: &str) -> ProjectConfig {
        ProjectConfig::from_toml_str(toml).expect("fixture parses")
    }

    fn tool(name: &str, group: &str, platforms: &[&str]) -> LockedTool {
        LockedTool {
            name: name.to_string(),
            group: group.to_string(),
            repository: Repository::new("ocx.sh", name),
            declared: None,
            platforms: platforms
                .iter()
                .map(|key| (key.to_string(), Digest::Sha256("a".repeat(64))))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    fn check(toml: &str, tools: Vec<LockedTool>) -> Option<String> {
        let lock = ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V3,
                declaration_hash_version: crate::DECLARATION_HASH_VERSION,
                declaration_hash: String::new(),
                generated_by: "test".to_string(),
                generated_at: "2026-01-01T00:00:00Z".to_string(),
            },
            tools,
            locked_self: None,
        };
        ensure_required_builds(Path::new("ocx.toml"), &config(toml), &lock)
            .err()
            .map(|error| {
                error
                    .to_string()
                    .strip_prefix("ocx.toml: ")
                    .expect("names the file")
                    .strip_suffix(REMEDY)
                    .expect("names the remedy")
                    .to_owned()
            })
    }

    const HEADER: &str = "no locked build for a required platform:";
    const REMEDY: &str = "; pin a version that has the build, give the tool a `platforms` list, \
                          or shorten `required-platforms`";

    #[test]
    fn every_group_is_checked_and_every_gap_is_listed_once() {
        let message = check(
            r#"
required-platforms = ["linux/amd64", "windows/amd64", "linux/amd64"]
[tools]
cmake = "ocx.sh/cmake:3"
[group.ci.tools]
ninja = "ocx.sh/ninja:1"
"#,
            vec![
                tool("cmake", "default", &["darwin/arm64"]),
                tool("ninja", "ci", &["linux/amd64"]),
            ],
        )
        .expect("gaps");
        assert_eq!(
            message,
            format!(
                "{HEADER} cmake (ocx.sh/cmake:3) has none for linux/amd64, windows/amd64; \
                 ninja (ocx.sh/ninja:1) in group 'ci' has none for windows/amd64"
            )
        );
    }

    #[test]
    fn the_tools_own_list_narrows_what_is_required() {
        let toml = r#"
required-platforms = ["linux/amd64", "windows/amd64"]
[tools]
cmake = { package = "ocx.sh/cmake:3", platforms = ["linux"] }
"#;
        assert_eq!(check(toml, vec![tool("cmake", "default", &["linux/amd64"])]), None);
        let message = check(toml, vec![tool("cmake", "default", &["darwin/arm64"])]).expect("gap");
        assert!(message.ends_with("has none for linux/amd64"), "{message}");
    }

    #[test]
    fn an_any_build_and_a_build_without_libc_cover() {
        let toml = r#"
required-platforms = ["linux/amd64+libc.glibc", "windows/amd64"]
[tools]
cmake = "ocx.sh/cmake:3"
jar = "ocx.sh/jar:1"
"#;
        let tools = vec![
            tool("cmake", "default", &["linux/amd64", "windows/amd64"]),
            tool("jar", "default", &["any"]),
        ];
        assert_eq!(check(toml, tools), None);
    }

    #[test]
    fn a_libc_build_does_not_cover_a_plain_value_and_is_proposed() {
        let message = check(
            "required-platforms = [\"linux/amd64\"]\n[tools]\nbazel = \"ocx.sh/bazel:9\"\n",
            vec![tool(
                "bazel",
                "default",
                &["linux/amd64+libc.glibc", "linux/arm64+libc.musl"],
            )],
        )
        .expect("gap");
        assert_eq!(
            message,
            format!(
                "{HEADER} bazel (ocx.sh/bazel:9) has none for linux/amd64 (a build exists for linux/amd64+libc.glibc)"
            )
        );
    }

    #[test]
    fn a_tool_no_longer_declared_is_not_reported() {
        let toml = "required-platforms = [\"linux/amd64\"]\n[tools]\n";
        let tools = vec![
            tool("cmake", "default", &["darwin/arm64"]),
            tool("ninja", "gone", &["darwin/arm64"]),
        ];
        assert_eq!(check(toml, tools), None);
    }

    #[test]
    fn a_declared_tool_without_a_lock_entry_is_a_gap() {
        let toml = r#"
required-platforms = ["linux/amd64", "windows/amd64"]
[tools]
cmake = { package = "ocx.sh/cmake:3", platforms = ["linux"] }
[group.ci.tools]
ninja = { package = "ocx.sh/ninja:1", platforms = ["darwin"] }
"#;
        assert_eq!(
            check(toml, Vec::new()),
            Some(format!("{HEADER} cmake (ocx.sh/cmake:3) has none for linux/amd64"))
        );
    }

    /// `ocx pull -p` refuses this value as ambiguous, so the check must not pass it.
    #[test]
    fn a_value_two_builds_tie_for_is_a_gap_that_names_both() {
        let toml = "required-platforms = [\"linux/amd64+libc.glibc,libc.musl\"]\n[tools]\nuv = \"ocx.sh/uv:1\"\n";
        let builds = &["linux/amd64+libc.glibc", "linux/amd64+libc.musl"];
        assert_eq!(
            check(toml, vec![tool("uv", "default", builds)]),
            Some(format!(
                "{HEADER} uv (ocx.sh/uv:1) has none for linux/amd64+libc.glibc,libc.musl \
                 (a build exists for linux/amd64+libc.glibc, linux/amd64+libc.musl)"
            ))
        );
    }
}
