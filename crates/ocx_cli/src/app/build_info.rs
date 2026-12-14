// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Build provenance baked by `build.rs`; every field is optional and omitted from JSON when absent.
//!
//! Every value is `option_env!()`, never the runtime env, or the update check's
//! `env_clear()` spawn of `ocx version` loses them.

use ocx_util::time::Timestamp;
use serde::Serialize;

const SHORT_SHA_LEN: usize = 8;

/// Full build provenance for the running binary.
///
/// JSON shape (all sub-objects optional; absent in JSON when source data
/// was unavailable at build time):
///
/// ```json
/// {
///   "channel": "dev",
///   "commit": { "sha": "…", "short": "…", "describe": "…",
///               "dirty": false, "committed_at": "…", "branch": "…" },
///   "build":  { "built_at":  "…", "profile": "release",
///               "target_triple": "…", "rustc": "…" },
///   "ci":     { "provider":   "github-actions",
///               "run_url":    "…", "workflow": "…",
///               "ref":        "…", "sha":      "…" }
/// }
/// ```
#[derive(Serialize, schemars::JsonSchema)]
pub struct Provenance {
    /// The release channel the binary was built for (`dev`, `stable`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<&'static str>,
    /// The git commit the binary was built from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitInfo>,
    /// The build environment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// The CI run that built the binary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiInfo>,
}

/// Git commit metadata baked at build time.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CommitInfo {
    /// Full 40-character SHA-1.
    pub sha: String,
    /// 8-character abbreviated SHA — convenience for humans.
    pub short: String,
    /// `git describe --tags --dirty` output, including any `-dirty` suffix.
    pub describe: String,
    /// `true` if the working tree had uncommitted changes when built.
    pub dirty: bool,
    /// Commit time (author date), whole seconds, UTC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committed_at: Option<Timestamp>,
    /// The branch the binary was built from, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// Build environment metadata (timestamp, profile, target, rustc).
#[derive(Serialize, schemars::JsonSchema)]
pub struct BuildInfo {
    /// Build time, whole seconds, UTC.
    pub built_at: Timestamp,
    /// `"release"` or `"debug"` — derived from the `CARGO_DEBUG` flag.
    pub profile: &'static str,
    /// Target triple the binary was compiled for.
    pub target_triple: String,
    /// `rustc` version that compiled the binary.
    pub rustc: String,
}

/// GitHub Actions context. Present only when built under a GitHub
/// workflow that exported the standard `GITHUB_*` env vars.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CiInfo {
    /// The CI system (`github-actions`).
    pub provider: &'static str,
    /// Direct link to the run that produced this binary.
    /// Composed as `{server_url}/{repository}/actions/runs/{run_id}`.
    pub run_url: String,
    /// The workflow name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The git ref the run built (`refs/tags/v1.2.3`).
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    /// The commit SHA the run built.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
}

impl Provenance {
    /// Provenance baked into the running binary.
    pub fn current() -> Self {
        Self {
            channel: option_env!("__OCX_BUILD_CHANNEL"),
            commit: commit_info(),
            build: build_info(),
            ci: ci_info(),
        }
    }
}

fn commit_info() -> Option<CommitInfo> {
    let sha = option_env!("VERGEN_GIT_SHA")?;
    let describe = option_env!("VERGEN_GIT_DESCRIBE").unwrap_or(sha);
    let dirty = matches!(option_env!("VERGEN_GIT_DIRTY"), Some("true"));
    let short = sha.get(..SHORT_SHA_LEN).unwrap_or(sha).to_owned();
    Some(CommitInfo {
        sha: sha.to_owned(),
        short,
        describe: describe.to_owned(),
        dirty,
        committed_at: option_env!("VERGEN_GIT_COMMIT_TIMESTAMP").and_then(|raw| raw.parse().ok()),
        branch: branch_from(option_env!("__OCX_BUILD_BRANCH")),
    })
}

/// An empty value is unknown, the same as unset: a build that cannot name its branch says nothing.
fn branch_from(value: Option<&str>) -> Option<String> {
    value.filter(|name| !name.is_empty()).map(str::to_owned)
}

fn build_info() -> Option<BuildInfo> {
    let built_at = option_env!("VERGEN_BUILD_TIMESTAMP")?.parse().ok()?;
    let target_triple = option_env!("VERGEN_CARGO_TARGET_TRIPLE")?.to_owned();
    let rustc = option_env!("VERGEN_RUSTC_SEMVER")?.to_owned();
    let profile = match option_env!("VERGEN_CARGO_DEBUG") {
        Some("true") => "debug",
        _ => "release",
    };
    Some(BuildInfo {
        built_at,
        profile,
        target_triple,
        rustc,
    })
}

fn ci_info() -> Option<CiInfo> {
    let server_url = option_env!("GITHUB_SERVER_URL")?;
    let repository = option_env!("GITHUB_REPOSITORY")?;
    let run_id = option_env!("GITHUB_RUN_ID")?;
    let run_url = format!("{server_url}/{repository}/actions/runs/{run_id}");
    Some(CiInfo {
        provider: "github-actions",
        run_url,
        workflow: option_env!("GITHUB_WORKFLOW").map(str::to_owned),
        git_ref: option_env!("GITHUB_REF").map(str::to_owned),
        sha: option_env!("GITHUB_SHA").map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Provenance::current()` is callable in unit tests. Each optional
    /// block is populated when its backing env vars happen to be exported
    /// at test-binary build time (`option_env!` is compile-time):
    ///
    /// - `build` — present when vergen-gix is active (CI + most dev builds),
    ///   absent only in stripped/offline builds.
    /// - `ci` — present when the test binary is compiled inside CI itself
    ///   (GitHub Actions exports `GITHUB_*`); absent locally.
    /// - `channel` — present only when `__OCX_BUILD_CHANNEL` is set at
    ///   compile time (stamped release builds).
    ///
    /// Assert structural invariants on each populated block instead of
    /// presence, so the test passes in every build environment.
    #[test]
    fn current_is_callable() {
        let info = Provenance::current();
        if let Some(build) = &info.build {
            assert!(!build.target_triple.is_empty(), "target triple must be non-empty");
            assert!(!build.rustc.is_empty(), "rustc semver must be non-empty");
        }
        if let Some(ci) = &info.ci {
            assert!(!ci.provider.is_empty(), "CI provider must be non-empty");
            assert!(!ci.run_url.is_empty(), "CI run URL must be non-empty");
        }
        if let Some(channel) = info.channel {
            assert!(!channel.is_empty(), "channel must be non-empty when present");
        }
    }

    /// `commit.branch` is whatever `__OCX_BUILD_BRANCH` baked, alongside the commit it names:
    /// the `__testing` placeholder in a test build, the real branch in a stamped one.
    #[test]
    fn commit_branch_follows_the_baked_env() {
        let expected = option_env!("VERGEN_GIT_SHA").and(branch_from(option_env!("__OCX_BUILD_BRANCH")));
        assert_eq!(Provenance::current().commit.and_then(|commit| commit.branch), expected);
    }

    /// An unset or empty `__OCX_BUILD_BRANCH` leaves `commit.branch` out of the JSON.
    #[test]
    fn unknown_branch_is_absent_from_the_report() {
        assert_eq!(branch_from(None), None);
        assert_eq!(branch_from(Some("")), None);
        let commit = CommitInfo {
            sha: "0".repeat(40),
            short: "0".repeat(8),
            describe: "x".into(),
            dirty: false,
            committed_at: None,
            branch: branch_from(None),
        };
        let value = serde_json::to_value(&commit).unwrap();
        assert!(value.get("branch").is_none(), "absent branch must not serialise");
        assert_eq!(branch_from(Some("hex/x")).as_deref(), Some("hex/x"));
    }

    /// JSON output skips empty blocks rather than emitting `null` —
    /// matches the `#[serde(skip_serializing_if = "Option::is_none")]`
    /// contract documented on `Provenance`.
    #[test]
    fn empty_provenance_serializes_to_empty_object() {
        let info = Provenance {
            channel: None,
            commit: None,
            build: None,
            ci: None,
        };
        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value, serde_json::json!({}));
    }

    /// Provenance times are whole-second `Timestamp`s under `committed_at` / `built_at`, the triple is `target_triple`.
    #[test]
    fn build_provenance_uses_timestamp_type_and_new_keys() {
        let info = Provenance {
            channel: None,
            commit: Some(CommitInfo {
                sha: "0".repeat(40),
                short: "0".repeat(8),
                describe: "x".into(),
                dirty: false,
                committed_at: "2026-10-04T15:37:02.123456789Z".parse().ok(),
                branch: None,
            }),
            build: Some(BuildInfo {
                built_at: "2026-10-04T15:40:00Z".parse().unwrap(),
                profile: "debug",
                target_triple: "x86_64-unknown-linux-gnu".into(),
                rustc: "1.90.0".into(),
            }),
            ci: None,
        };
        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value["commit"]["committed_at"], "2026-10-04T15:37:02Z");
        assert_eq!(value["build"]["built_at"], "2026-10-04T15:40:00Z");
        assert_eq!(value["build"]["target_triple"], "x86_64-unknown-linux-gnu");
        assert!(value["commit"].get("timestamp").is_none());
        assert!(value["build"].get("timestamp").is_none());
        assert!(value["build"].get("target").is_none());
    }

    /// A populated `CiInfo` round-trips with the `ref` field renamed
    /// (Rust keyword) — `git_ref` field in struct, `"ref"` key in JSON.
    #[test]
    fn ci_info_renames_ref_field() {
        let ci = CiInfo {
            provider: "github-actions",
            run_url: "https://example/run".into(),
            workflow: None,
            git_ref: Some("refs/heads/main".into()),
            sha: None,
        };
        let value = serde_json::to_value(&ci).unwrap();
        assert_eq!(value.get("ref").and_then(|v| v.as_str()), Some("refs/heads/main"));
        assert!(value.get("git_ref").is_none(), "Rust field name must not leak");
    }
}
