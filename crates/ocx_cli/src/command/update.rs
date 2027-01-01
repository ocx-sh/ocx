// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::{BTreeMap, HashSet};
use std::process::ExitCode;

use clap::Parser;
use futures::StreamExt;
use ocx_oci::OcxVersionSpec;
use ocx_package_manager::tasks::use_version::{ChoiceSource, Lookup, SelectedOcx, refuse_too_old};
use ocx_project::{
    ALL_GROUP, DEFAULT_GROUP, ProjectConfig, ProjectLock, ResolveLockOptions, expand_touched, resolve_lock,
    resolve_lock_reconcile, resolve_lock_touched,
};

use crate::api::data::lock::pinned_ocx;
use crate::api::data::update::{OcxChange, UpdateReport, VerboseUpdateReport, VersionKey};
use crate::app::CliRefusal;
use crate::app::project_context::{
    load_project_for_mutate, locked_self, materialize_lock, purge_unpinned, record_activation_consent, warn_unrendered,
};
use crate::app::use_version::choose::hand_over_resolved;
use crate::app::use_version::{DecisionError, Running};
use crate::conventions;
use crate::options;

/// Arguments for `ocx update`; its help text lives on `Command::Update`.
#[derive(Parser, Clone)]
pub struct Update {
    /// Verify the candidate lock would match the predecessor and exit; exits 88 when a pin would change.
    ///
    /// Re-resolves the selected scope (the default group, or the bindings
    /// named by `-g`/positional names), prints the bindings that
    /// would move, and exits 0 (nothing would move) or 88 (`PendingWork`, a pin
    /// or the OCX version would change). No writes, no installs, no commit. Exits 78 (`ConfigError`) when
    /// the predecessor lock is absent, or when the candidate lock misses a build for one of the
    /// `required-platforms`.
    #[arg(long = "check", default_value_t = false)]
    pub check: bool,

    /// List the bindings that did not move as well as the ones that did.
    ///
    /// Affects the plain rendering only. The structured report
    /// (`ocx --format json update`) carries every field either way.
    #[arg(short, long)]
    pub verbose: bool,

    /// Move only the OCX version that `use-version` names.
    ///
    /// No tool moves unless `-g` or a binding name selects it. Needs `use-version`
    /// (exit 64 without it, and with `--global`) and an existing `ocx.lock` (exit 78).
    #[arg(long = "self", overrides_with = "no_self")]
    pub update_self: bool,

    /// Move the tools only; the OCX version stays.
    #[arg(long = "no-self", overrides_with = "update_self")]
    pub no_self: bool,

    #[clap(flatten)]
    pub pull: options::Pull,

    #[clap(flatten)]
    pub purge: options::Purge,

    #[clap(flatten)]
    pub platform: options::PlatformOption,

    /// Advance every binding in the named group(s); freeze the rest.
    ///
    /// Repeatable and comma-separated: `-g ci,lint -g release`. The reserved
    /// name `default` selects the top-level `[tools]` table; `all` expands to
    /// `default` plus every declared `[group.*]`. Combine with binding names
    /// to advance only those bindings within the named groups. When omitted,
    /// scope is exactly the default group; a group tool declared
    /// `{ from = "default" }` shares its source's pin and advances with it.
    #[arg(short = 'g', long = "group", value_name = "GROUP", value_delimiter = ',')]
    pub groups: Vec<String>,

    /// Binding names to advance; freeze every other pin.
    ///
    /// Each name is the `ocx.toml` binding key and is advanced in the default
    /// group, or in every group `-g` names (`-g all` for every group). Advancing moves the declared tag to
    /// today's resolution - it does not change the declaration; edit `ocx.toml`
    /// to pin a new explicit version. Scoped mode needs an existing `ocx.lock`
    /// (exit 78 when absent) and refuses a drifted `ocx.toml` (exit 65). An
    /// unknown name exits 64.
    #[arg(num_args = 0..)]
    pub names: Vec<String>,
}

impl Update {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        // Before the load: the global file may be missing or broken, and `--self` never applies to it.
        if self.update_self && context.global() {
            return Err(DecisionError::UpdateSelfGlobal.into());
        }
        let guard = load_project_for_mutate(&context).await?;
        let key = guard.config().use_version.clone();
        if self.update_self && key.is_none() {
            let manifest = guard.config_path().to_path_buf();
            return Err(DecisionError::NotDeclared { manifest }.into());
        }
        // A command that names tools or groups leaves the OCX version alone, unless `--self` asks.
        let unscoped = self.groups.is_empty() && self.names.is_empty();
        let moves_ocx = key.is_some() && !self.no_self && (self.update_self || unscoped);
        // Only the OCX the project chose moves on: a resolved one, a call choice and the installed one stay.
        if moves_ocx
            && !self.check
            && matches!(context.running(), Running::Project(None))
            && let Some(key) = &key
        {
            let next = newer_ocx(&context, guard.config_path(), key, guard.previous_lock()).await?;
            if let Some((choice, selected)) = next {
                let manifest = guard.config_path().to_path_buf();
                // Released before the handover: Windows waits for the child, which takes this lock.
                drop(guard);
                return Err(hand_over_resolved(&context, &choice, &selected, manifest).await);
            }
        }

        let staged = guard.stage(|_cfg| Ok(()))?.lock_only();

        // Cloned up front: `commit_and_render` consumes the guard, and the report needs both locks.
        let previous = guard.previous_lock().cloned();

        // Resolves live and never commits tag pointers to the shared local index (`adr_toolchain_update_family.md`).
        let update_index = context.update_index();
        let resolve_index = &update_index;

        // A bare update on a missing or drifted lock takes the unscoped path: drift reconciles, a missing lock resolves all.
        let scoped = self.update_self
            || !unscoped
            || previous
                .as_ref()
                .is_some_and(|lock| lock.tools_are_current(staged.config()));

        // `examined` narrows the report's `unchanged` list, so a carried-forward pin is never reported as checked.
        let (mut new_lock, examined) = if scoped {
            // Checked before any resolve, or a registry failure masks the exit 78.
            let Some(previous) = previous.as_ref() else {
                return Err(missing_lock(guard.lock_path()).into());
            };

            let touched = if self.update_self && unscoped {
                Vec::new()
            } else {
                select_touched(guard.config(), &self.groups, &self.names)?
            };
            // A `{ from = "default" }` follower and its source are one pin, so they move together.
            let touched = expand_touched(staged.config(), Some(previous), &touched);
            if unscoped && !self.update_self && touched.is_empty() {
                context
                    .ui()
                    .warn("the default group is empty; pass -g <group> or -g all");
            }

            let mut anchor = guard.config().clone();
            // `[self]` is written below, so a stale one is no refusal here.
            if self.update_self || unscoped {
                anchor.use_version = previous.locked_self.as_ref().map(|table| table.declared.clone());
            }
            let lock = resolve_lock_touched(
                staged.config(),
                &anchor,
                previous,
                resolve_index,
                &touched,
                ResolveLockOptions::default(),
            )
            .await?;
            (lock, Some(touched))
        } else {
            // Before the re-resolve, or a registry failure masks the exit 78.
            if self.check && previous.is_none() {
                return Err(missing_lock(guard.lock_path()).into());
            }

            match previous.as_ref() {
                // Drifted: the default group and the bindings `ocx.toml` changed re-resolve; other groups keep their pins.
                Some(previous) if !previous.is_current(staged.config()) => {
                    crate::command::lock::warn_v3_re_resolve(&context, Some(previous), staged.config());
                    let forced = select_touched(staged.config(), &[DEFAULT_GROUP.to_string()], &[])?;
                    let (lock, touched) = resolve_lock_reconcile(
                        staged.config(),
                        Some(previous),
                        resolve_index,
                        &forced,
                        ResolveLockOptions::default(),
                    )
                    .await?;
                    (lock, Some(touched))
                }
                _ => {
                    let lock = resolve_lock(staged.config(), resolve_index, &[], ResolveLockOptions::default()).await?;
                    (lock, None)
                }
            }
        };

        // Built while the guard still holds the declaration the tag column reads; the commit consumes it.
        let mut report = UpdateReport::diff(previous.as_ref(), &new_lock, guard.config(), examined.as_deref())?;
        // Offline and frozen runs read a snapshot that may lag the registry, so they report no version.
        if !context.is_offline() && !context.frozen() {
            report.fill_versions(&concrete_versions(resolve_index, report.version_lookups()).await);
        }

        let guard_path = guard.config_path().to_path_buf();
        // Reported before the exit-88 diagnostic, so a refusal names what moved.
        if self.check {
            guard.ensure_required_builds(&staged, &new_lock)?;
            if let Some(key) = key.as_deref().filter(|_| moves_ocx) {
                report.ocx = Some(checked_ocx(&context, resolve_index, &guard_path, key, previous.as_ref()).await?);
            }
            let verdict = report.summary(true).or_else(|| {
                let stale = previous
                    .as_ref()
                    .is_some_and(|lock| !lock.self_is_current(staged.config()));
                stale.then(|| "ocx.lock would change to match ocx.toml; run `ocx update` to apply".to_owned())
            });
            self.emit(&context, report)?;
            return Ok(match verdict {
                Some(line) => print_verdict(&line),
                None => ExitCode::SUCCESS,
            });
        }
        new_lock.locked_self = locked_self(
            &context,
            guard.config_path(),
            staged.config(),
            previous.as_ref(),
            Lookup::Live,
            moves_ocx,
        )
        .await?;
        // A command that leaves the version alone still reports a table that `--no-self` had to write.
        let was = previous.as_ref().and_then(|lock| lock.locked_self.as_ref());
        report.ocx = new_lock
            .locked_self
            .as_ref()
            .filter(|&table| moves_ocx || (self.no_self && unscoped && Some(table) != was))
            .map(|table| OcxChange::new(&table.declared, was, &table.digest, Some(table.version.clone())));
        // After `report.ocx`, or the line leaves OCX out.
        let summary = report.summary(false);

        // `-g`/NAME scope only the resolution, never the re-render; `--no-pull` renders from the offline view.
        let eager = self.pull.enabled(true);
        let render_manager = if eager {
            context.manager().clone()
        } else {
            context.manager().offline_view(context.local_index().clone())
        };
        let scope = context.toolchain_render_scope(guard.config_path()).await?;
        let platform = conventions::platform_or_default(self.platform.platform.clone());
        // Cloned before the commit consumes `staged`; the eager pull binds the new lock to it.
        let config = staged.config().clone();
        let outcome = render_manager
            .commit_and_render(
                guard,
                staged,
                new_lock.clone(),
                ocx_package_manager::ToolchainRender {
                    scope: &scope,
                    toolchain_root: context.toolchain_root(),
                },
            )
            .await?;
        warn_unrendered(&context, &outcome);
        let commit = outcome.commit;

        // After the commit, so the stamp records the new source set.
        record_activation_consent(&commit.config_path, &new_lock, &commit.lock_digests, None).await;

        if self.purge.enabled() {
            purge_unpinned(&context, previous.as_ref(), &new_lock).await;
        }

        // After the commit, so a failure here never rolls back the lock.
        materialize_lock(&context, &new_lock, &config, eager, previous.as_ref(), platform).await?;

        self.emit(&context, report)?;
        if let Some(line) = summary {
            context.ui().success(line);
        }

        Ok(ExitCode::SUCCESS)
    }

    /// One report, two renderings: `--verbose` appends the unmoved pins to plain output only.
    fn emit(&self, context: &crate::app::Context, report: UpdateReport) -> anyhow::Result<()> {
        context
            .api()
            .report_verbose_or(self.verbose, report, VerboseUpdateReport)
    }
}

/// What `--check` reports for OCX: the version that `key` names now, looked up and never installed.
pub(crate) async fn checked_ocx(
    context: &crate::app::Context,
    index: &ocx_index::Index,
    config_path: &std::path::Path,
    key: &str,
    previous: Option<&ProjectLock>,
) -> anyhow::Result<OcxChange> {
    let choice: OcxVersionSpec = key.parse()?;
    let digest = context
        .manager()
        .ocx_digest(&choice, Lookup::Live)
        .await
        .map_err(|error| error.chosen_by(ChoiceSource::File(config_path.to_path_buf())))?;
    let locked = previous.and_then(|lock| lock.locked_self.as_ref());
    let to_version = match locked.filter(|table| table.digest == digest) {
        Some(table) => Some(table.version.clone()),
        None if !context.is_offline() && !context.frozen() => release_of_ocx(index, &choice, &digest).await,
        None => None,
    };
    Ok(OcxChange::new(key, locked, &digest, to_version))
}

/// The version that `key` names now, when it is not the one `[self]` holds and this process runs as.
pub(crate) async fn newer_ocx(
    context: &crate::app::Context,
    config_path: &std::path::Path,
    key: &str,
    previous: Option<&ProjectLock>,
) -> anyhow::Result<Option<(OcxVersionSpec, SelectedOcx)>> {
    let choice: OcxVersionSpec = key.parse()?;
    let chosen_by = || ChoiceSource::File(config_path.to_path_buf());
    let selected = context
        .manager()
        .ensure_ocx(&choice, Lookup::Live, None)
        .await
        .map_err(|error| error.chosen_by(chosen_by()))?;
    let locked = previous.and_then(|lock| lock.locked_self.as_ref());
    if locked.is_none_or(|table| table.digest == selected.digest) {
        return Ok(None);
    }
    refuse_too_old(&selected.version).map_err(|error| error.chosen_by(chosen_by()))?;
    let choice = match choice {
        OcxVersionSpec::Tag(tag) => OcxVersionSpec::TagAndDigest {
            tag,
            digest: selected.digest.clone(),
        },
        pinned => pinned,
    };
    Ok(Some((choice, selected)))
}

/// The release that `digest` is, found under the tag of `choice` as for a tool; absent when that does not know it.
async fn release_of_ocx(index: &ocx_index::Index, choice: &OcxVersionSpec, digest: &ocx_oci::Digest) -> Option<String> {
    let (OcxVersionSpec::Tag(tag) | OcxVersionSpec::TagAndDigest { tag, .. }) = choice else {
        return None;
    };
    // By tag: the index of an update does not answer for a digest that nothing installed.
    let tagged = ocx_oci::ocx_cli_identifier().clone_with_tag(tag.as_str());
    let manifests = index
        .fetch_candidates(&tagged, ocx_index::IndexOperation::Query)
        .await
        .inspect_err(|error| tracing::debug!("platforms of {tagged} are unknown: {error}"))
        .ok()??;
    let leaves = manifests
        .into_iter()
        .filter_map(|(manifest, platform)| Some((platform.to_string(), manifest.digest()?)))
        .collect();
    let key = (pinned_ocx(digest).as_identifier().clone(), tag.clone());
    concrete_versions(index, BTreeMap::from([(key.clone(), leaves)]))
        .await
        .remove(&key)
}

/// A `--check` that found drift: `line` on stderr, then exit 88.
///
/// Printed, not raised as an error: drift is the answer `--check` was asked for, so it gets no log line.
// Unconditional, unlike `ui()`: in CI (non-interactive) this line is the only explanation of the 88.
pub(crate) fn print_verdict(line: &str) -> ExitCode {
    ocx_console::Printer::new(false, false).cerr().plain(line).end_line();
    ocx_exit::ExitCode::PendingWork.into()
}

/// Most releases one advisory tag lookup probes before it reports no version.
const VERSION_PROBES: usize = 8;

/// Most version lookups in flight at once.
const VERSION_LOOKUP_CONCURRENCY: usize = 8;

/// The concrete release behind each lookup ([`UpdateReport::version_lookups`]); a miss or a failed lookup is absent.
pub(crate) async fn concrete_versions(
    index: &ocx_index::Index,
    lookups: BTreeMap<VersionKey, BTreeMap<String, ocx_oci::Digest>>,
) -> BTreeMap<VersionKey, String> {
    futures::stream::iter(lookups)
        .map(|((pull, tag), leaves)| async move {
            let advisory = pull.clone_with_tag(tag.as_str());
            let found =
                ocx_package::concrete_version::resolve_concrete_version(index, &advisory, &leaves, VERSION_PROBES)
                    .await
                    // Best effort: a failed lookup reports no version and never changes the exit code.
                    .inspect_err(|error| tracing::debug!("version lookup for {advisory} failed: {error}"))
                    .ok()
                    .flatten();
            found.map(|version| ((pull, tag), version.to_string()))
        })
        .buffer_unordered(VERSION_LOOKUP_CONCURRENCY)
        .filter_map(std::future::ready)
        .collect()
        .await
}

/// The exit-78 error for a missing predecessor `ocx.lock`.
pub(crate) fn missing_lock(lock_path: &std::path::Path) -> CliRefusal {
    CliRefusal::LockMissing(format!(
        "ocx.lock not found at {}; run `ocx lock` to create it",
        lock_path.display()
    ))
}

/// Resolve the `-g` and name selection into the `(group, binding)` pairs a scoped `ocx update` re-resolves.
///
/// An empty `groups` selects the default group only. A name in several in-scope groups advances in each, unlike `ocx exec`'s ambiguity error.
///
/// # Errors
///
/// [`ocx_exit::ExitCode::UsageError`] for an unknown group or a name matching no binding in scope.
pub(crate) fn select_touched(
    config: &ProjectConfig,
    groups: &[String],
    names: &[String],
) -> Result<Vec<(String, String)>, CliRefusal> {
    for raw in groups {
        if raw.is_empty() {
            return Err(CliRefusal::EmptyGroupFilter(
                "empty group segment in --group value; check for stray commas".to_string(),
            ));
        }
        if raw != DEFAULT_GROUP && raw != ALL_GROUP && !config.groups.contains_key(raw) {
            return Err(CliRefusal::UnknownGroup(format!(
                "unknown group '{raw}' in --group filter"
            )));
        }
    }
    let scope = crate::options::group_selection::expand_with_default(groups, config);

    let in_scope = |group: &str| scope.iter().any(|g| g == group);
    let name_filter: Option<HashSet<&str>> = (!names.is_empty()).then(|| names.iter().map(String::as_str).collect());
    let selected = |binding: &str| name_filter.as_ref().is_none_or(|f| f.contains(binding));

    // Each group visited once, so a duplicate `-g` never double-counts a binding.
    let mut touched: Vec<(String, String)> = Vec::new();
    let mut matched: HashSet<String> = HashSet::new();

    if in_scope(DEFAULT_GROUP) {
        for binding in config.tools.keys() {
            if selected(binding) {
                touched.push((DEFAULT_GROUP.to_string(), binding.clone()));
                matched.insert(binding.clone());
            }
        }
    }
    for (group, body) in &config.groups {
        if !in_scope(group) {
            continue;
        }
        for binding in body.tools.keys() {
            if selected(binding) {
                touched.push((group.clone(), binding.clone()));
                matched.insert(binding.clone());
            }
        }
    }

    for name in names {
        if !matched.contains(name) {
            return Err(CliRefusal::BindingNotSelected(format!(
                "binding '{name}' not found in the selected groups"
            )));
        }
    }

    Ok(touched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    // ── helpers ──────────────────────────────────────────────────────────────

    fn parse(args: &[&str]) -> Update {
        Update::try_parse_from(args).unwrap()
    }

    // ── cases ─────────────────────────────────────────────────────────────────

    /// `--pull`/`--no-pull` wire through the shared `options::Pull` flatten;
    /// `update` defaults to eager. The full flag matrix is tested on the
    /// flatten struct itself (`options/pull.rs`).
    #[test]
    fn pull_flags_flatten_with_eager_default() {
        assert!(parse(&["update"]).pull.enabled(true), "default must be eager");
        assert!(
            !parse(&["update", "--no-pull"]).pull.enabled(true),
            "--no-pull must defer"
        );
    }

    // ── Scoped surface: `-g` and positional names now parse ─────────────

    /// `ocx update --group ci` / `-g ci,lint` parse into `groups` (the flag
    /// is comma-splittable and repeatable).
    #[test]
    fn parses_group_flag() {
        let long = parse(&["update", "--group", "ci"]);
        assert_eq!(long.groups, vec!["ci".to_string()]);
        let short = parse(&["update", "-g", "ci,lint"]);
        assert_eq!(
            short.groups,
            vec!["ci".to_string(), "lint".to_string()],
            "comma-separated -g must split"
        );
    }

    /// `ocx update [NAMES]...` parses positional binding names.
    #[test]
    fn parses_positional_names() {
        let update = parse(&["update", "cmake", "ninja"]);
        assert_eq!(update.names, vec!["cmake".to_string(), "ninja".to_string()]);
        assert!(update.groups.is_empty());
    }

    /// `-g` and names combine (advance named bindings within named groups).
    #[test]
    fn parses_group_and_names() {
        let update = parse(&["update", "-g", "ci", "ripgrep"]);
        assert_eq!(update.groups, vec!["ci".to_string()]);
        assert_eq!(update.names, vec!["ripgrep".to_string()]);
    }

    // ── select_touched ──────────────────────────────────────────────────

    /// `ripgrep` in both `[tools]` (default) and `[group.ci]`; `fd` only in
    /// default; `cmake` only in `ci`.
    fn sample_config() -> ProjectConfig {
        use ocx_oci::PackageRef;
        use std::collections::BTreeMap;
        let id = |repo: &str| PackageRef::new_registry(repo, "ocx.sh");
        let tools = BTreeMap::from([("ripgrep".to_string(), id("ripgrep")), ("fd".to_string(), id("fd"))]);
        let ci = BTreeMap::from([
            ("ripgrep".to_string(), id("ripgrep")),
            ("cmake".to_string(), id("cmake")),
        ]);
        let groups = BTreeMap::from([("ci".to_string(), ci)]);
        ProjectConfig::from_parts(tools, groups)
    }

    fn pair(group: &str, name: &str) -> (String, String) {
        (group.to_string(), name.to_string())
    }

    fn exit_code(err: &CliRefusal) -> Option<ocx_exit::ExitCode> {
        use ocx_exit::ClassifyExitCode as _;
        err.classify()
    }

    /// With no `-g`, only the default group is in scope, so a bare name reaches its default entry alone.
    #[test]
    fn select_touched_without_group_is_the_default_group_only() {
        let touched = select_touched(&sample_config(), &[], &["ripgrep".to_string()]).expect("known name");
        assert_eq!(touched, vec![pair("default", "ripgrep")]);
        let all_default = select_touched(&sample_config(), &[], &[]).expect("no names");
        assert!(
            all_default.iter().all(|(group, _)| group == "default"),
            "{all_default:?}"
        );
        assert_eq!(all_default.len(), 2, "ripgrep and fd");
    }

    /// `-g all` spans every group, so a bare name advances in each group it appears in.
    #[test]
    fn select_touched_by_name_with_all_spans_every_group() {
        let touched =
            select_touched(&sample_config(), &["all".to_string()], &["ripgrep".to_string()]).expect("known name");
        assert_eq!(touched.len(), 2, "ripgrep is declared in default + ci");
        assert!(touched.contains(&pair("default", "ripgrep")));
        assert!(touched.contains(&pair("ci", "ripgrep")));
        assert!(!touched.iter().any(|(_, n)| n == "fd"), "fd must be frozen");
    }

    /// `-g ci` advances every binding in the `ci` group and nothing else.
    #[test]
    fn select_touched_by_group_selects_whole_group() {
        let touched = select_touched(&sample_config(), &["ci".to_string()], &[]).expect("known group");
        assert_eq!(touched.len(), 2);
        assert!(touched.contains(&pair("ci", "cmake")));
        assert!(touched.contains(&pair("ci", "ripgrep")));
        assert!(
            !touched.iter().any(|(g, _)| g == "default"),
            "default tools must be frozen when scoped to ci"
        );
    }

    /// `-g ci ripgrep` intersects: only `ripgrep` within `ci`, not the
    /// default-group `ripgrep`.
    #[test]
    fn select_touched_name_within_group_intersects() {
        let touched =
            select_touched(&sample_config(), &["ci".to_string()], &["ripgrep".to_string()]).expect("known in group");
        assert_eq!(touched, vec![pair("ci", "ripgrep")]);
    }

    /// An unknown binding name is a usage error (exit 64).
    #[test]
    fn select_touched_unknown_name_errors() {
        let err = select_touched(&sample_config(), &[], &["nope".to_string()]).expect_err("unknown name");
        assert_eq!(exit_code(&err), Some(ocx_exit::ExitCode::UsageError));
    }

    /// A name outside the `-g` scope is unknown (exit 64): `fd` exists in the
    /// default group but not in `ci`.
    #[test]
    fn select_touched_name_outside_scope_errors() {
        let err = select_touched(&sample_config(), &["ci".to_string()], &["fd".to_string()]).expect_err("out of scope");
        assert_eq!(exit_code(&err), Some(ocx_exit::ExitCode::UsageError));
    }

    /// An unknown group is a usage error (exit 64).
    #[test]
    fn select_touched_unknown_group_errors() {
        let err = select_touched(&sample_config(), &["ghost".to_string()], &[]).expect_err("unknown group");
        assert_eq!(exit_code(&err), Some(ocx_exit::ExitCode::UsageError));
    }

    /// `--platform` accepts a single value.
    #[test]
    fn parses_platform_flag() {
        let update = parse(&["update", "--platform", "linux/arm64"]);
        assert_eq!(
            update.platform.platform.map(|p| p.to_string()),
            Some("linux/arm64".to_owned())
        );
    }

    /// A second `--platform` occurrence is a usage error, per the
    /// single-platform-authoring decision in `adr_platform_model_unification.md`.
    #[test]
    fn rejects_repeated_platform_flag() {
        assert!(
            Update::try_parse_from(["update", "--platform", "linux/arm64", "-p", "linux/amd64"]).is_err(),
            "repeated --platform must be rejected"
        );
    }
}
