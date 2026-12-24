// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx patch test` — compose a patch descriptor onto a base, without publishing.
//!
//! Reads a descriptor JSON file and composes its matched companions onto the
//! given base identifier in a scratch store, then either runs a Starlark test
//! script, runs a trailing command in the composed environment, or prints the
//! composed environment. Lets a maintainer verify a descriptor before publishing
//! it. Required companion packages must be resolvable (installed locally or
//! pulled from the registry); an unresolvable required companion fails.

use crate::command::package_test::{TestDir, clean_up_on_signal};
use ocx_oci::layer_ref::LayerRef;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use clap::Args;
use ocx_config::exec_state::{Owner, Selection};
use ocx_package_manager::exec_env::{self, ChildEnvInputs};
use ocx_package_manager::launch::{self, ExemptionReason, Launch};
use ocx_util::child_process;

use crate::error::UsageError;
use crate::{conventions, options};
use ocx_package::metadata::env::apply::reconcile_list_separators;

/// Splits a `NAME=VALUE` fact at the first `=`; the name follows the `[facts]` naming rule.
fn parse_fact(argument: &str) -> Result<(String, String), String> {
    match argument.split_once('=') {
        Some((name, value)) if ocx_config::facts::valid_name(name) => Ok((name.to_string(), value.to_string())),
        _ => Err(format!(
            "expected NAME=VALUE with a NAME of lowercase letters, digits and `_` starting with a letter, got '{}'",
            crate::api::data::sanitize_for_terminal(argument)
        )),
    }
}

/// Arguments for `ocx patch test`.
#[derive(Args)]
#[clap(group(clap::ArgGroup::new("patch_input").args(["descriptor", "rules"]).required(true)))]
pub struct PatchTestArgs {
    /// Path to the version 1 patch descriptor JSON file to compose.
    ///
    /// Exactly one of `--descriptor` and `--rules` is required.
    #[clap(long = "descriptor", value_name = "FILE")]
    descriptor: Option<PathBuf>,

    /// Path to the authored rule document (version 2) to evaluate.
    ///
    /// Exactly one of `--descriptor` and `--rules` is required. The report lists how each rule
    /// applied to the base.
    #[clap(long = "rules", value_name = "FILE")]
    rules: Option<PathBuf>,

    /// Fact to evaluate the rules with, as `NAME=VALUE`. Repeatable.
    ///
    /// Overrides a fact the configuration declares. Valid with `--rules` only.
    #[clap(long = "fact", value_name = "NAME=VALUE", value_parser = parse_fact, conflicts_with = "descriptor")]
    facts: Vec<(String, String)>,

    /// Target platform for composing the environment. Defaults to the host
    /// platform.
    #[clap(short, long)]
    platform: Option<ocx_oci::Platform>,

    /// Use the base's own surface, the one its launchers see, instead of its consumers'
    ///
    /// Without `--self`, the result is the interface surface a consumer of the base composes:
    /// `public` and `interface` variables. With `--self`, it is the surface the base's own
    /// launchers compose: `public` and `private` variables.
    #[clap(long = "self", default_value_t = false)]
    self_view: bool,

    /// Path to a local archive for a companion package, read without a registry round-trip; needs a `<archive-stem>-metadata.json` sidecar whose identifier names a companion the descriptor lists. Repeatable.
    ///
    /// The archive's sidecar metadata file, `<archive-stem>-metadata.json`,
    /// must carry an "identifier" field naming a companion the descriptor lists
    /// for this base, matching on registry, repository and tag. Anything else is
    /// a usage error.
    #[clap(long = "companion-archive", value_name = "PATH")]
    companion_archives: Vec<PathBuf>,

    /// Base identifier to compose the descriptor onto.
    #[clap(value_name = "BASE-ID", required = true)]
    base: options::Identifier,

    /// Patch registry to compose against, as `HOST/PATH`
    /// (e.g. registry.corp.example/ocx-patches).
    ///
    /// Overrides the configured `[patches]` tier for this command, so you can
    /// preview a descriptor against a new patch registry without first adding a
    /// `[patches]` config block. Defaults to the configured registry.
    #[clap(long = "registry", value_name = "HOST/PATH", conflicts_with = "rules")]
    registry: Option<String>,

    /// Path to a Starlark test script to run in the composed environment.
    /// Mutually exclusive with a trailing command.
    #[clap(long, value_name = "PATH", conflicts_with = "command")]
    script: Option<PathBuf>,

    #[clap(flatten)]
    mode: options::ExecModeOptions,

    #[clap(flatten)]
    env: crate::options::EnvOverride,

    /// Command to run in the composed environment, after `--`. Mutually
    /// exclusive with `--script`. When neither is given, the composed
    /// environment is printed.
    #[clap(allow_hyphen_values = true, last = true, num_args = 1..)]
    command: Vec<String>,
}

impl PatchTestArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let child_runs = AtomicBool::new(false);
        clean_up_on_signal(&child_runs, run_patch_test(self, context, &child_runs)).await
    }
}

/// Build a scratch `PackageManager` over a temporary `FileStructure` that shares
/// the running `Context`'s remote sources (index + client) and patch tier.
///
/// Companion pulls and seeded descriptor blobs land in the scratch CAS so the
/// real `$OCX_HOME`'s package/blob store is never mutated by `ocx patch test`.
/// The local index is a separate, self-contained store outside `FileStructure`
/// (`adr_index_indirection.md` Decision A) and is deliberately NOT
/// scratch-isolated: it reuses `context.local_index()`, so a companion pull
/// benefits from (and grows) the same resolved index home every other
/// command shares.
///
/// A `--companion-archive` companion never reaches that home at all: its
/// binding is a patch-tier pin written into the scratch `FileStructure`'s own
/// `state/patch-companions/`, which is where compose reads it back from.
fn build_scratch_manager(
    context: &crate::app::Context,
    scratch_root: &std::path::Path,
    patches: Option<&ocx_config::patch::ResolvedPatchConfig>,
) -> ocx_package_manager::PackageManager {
    use ocx_index::{ChainMode, Index};

    let file_structure = ocx_store::file_structure::FileStructure::with_root(scratch_root.to_path_buf());
    // Reuse the running context's already-resolved local index — same home
    // precedence `Context::try_init` applies (`--index` ▸ `OCX_INDEX` ▸
    // `$OCX_HOME/index`) — instead of constructing a fresh one bound to the
    // scratch root's own `index/` subdir. The scratch-bound construction
    // always started empty and silently ignored any `--index`/`OCX_INDEX`
    // override the rest of this same invocation honours.
    let local_index = context.local_index().clone();

    // Share the running context's resolution chain so companions are pulled
    // into the scratch CAS through the SAME sources the rest of this
    // invocation uses — every index-bearing namespace's source ahead of the
    // registry, not the registry alone. Resolving a companion as plain OCI
    // while `ocx pull` resolves the same identifier through its index can
    // reach a different physical repository (or miss it entirely, exit 79).
    // Offline → no source (the scratch manager is offline too, and
    // required-companion resolution fails closed).
    let (mode, sources): (ChainMode, Vec<Index>) = context.chain_sources();
    let client: Option<ocx_oci::Client> = context.remote_client().ok().cloned();
    let index = Index::from_chained_with_content_store(local_index, sources, mode, file_structure.blobs.clone());

    ocx_package_manager::PackageManager::new(file_structure, index, client, context.default_registry())
        .with_patches(patches.cloned())
        .with_protection(context.manager().protection().clone())
        // Route the guaranteed-local companion / site-patch lookups
        // (`effective_index_store`) through the SAME index home the reused
        // `local_index` (and thus `pull`) writes to. Without this the manager
        // falls back to the scratch root's empty `index/`, so the
        // digest-addressed dispatch object the pinned companion pull just
        // persisted into the context's real home is invisible to
        // `find_companion_local_at`'s platform-selection step, which then reports
        // the required companion as not found (exit 79).
        .with_index(context.local_index().index_store().clone())
}

/// Implementation of `ocx patch test`.
///
/// Materializes the base (and the descriptor's matched companions) into a
/// scratch store, then delegates to
/// [`ocx_package_manager::PackageManager::seed_and_compose_patch_test`] to
/// seed the local descriptor and compose the companion overlay onto the base.
/// Finally either runs a Starlark script, runs a trailing command, or prints the
/// composed environment.
async fn run_patch_test(
    args: &PatchTestArgs,
    context: crate::app::Context,
    child_runs: &AtomicBool,
) -> anyhow::Result<ExitCode> {
    // ── Step 0: Resolve the effective patch tier (honours --registry); `--rules` reads no registry tier. ──
    let patches = match args.rules {
        Some(_) => None,
        None => Some(crate::command::patch_common::effective_patches(
            args.registry.as_deref(),
            &context,
        )?),
    };

    let platform = args.platform.clone().unwrap_or_else(ocx_oci::Platform::host_or_any);
    let base_id = args.base.with_domain(context.default_registry())?;

    // Parse-level, before any file or registry work.
    let cwd = crate::conventions::current_dir()?;
    let mut env_overrides = args.env.entries(&cwd)?;

    // ── Step 1: Read + validate the descriptor file, or the rule document. ──
    let input = match (&args.descriptor, &args.rules) {
        (Some(descriptor_path), _) => {
            let descriptor_bytes = tokio::fs::read(descriptor_path)
                .await
                .map_err(|error| ocx_util::error::FileError::new(descriptor_path, error))
                .with_context(|| format!("reading descriptor file {}", descriptor_path.display()))?;
            let descriptor = ocx_package_manager::patch::PatchDescriptor::from_json_bytes(&descriptor_bytes)
                .with_context(|| format!("validating patch descriptor file {}", descriptor_path.display()))?;
            Input::Descriptor {
                descriptor,
                bytes: descriptor_bytes,
            }
        }
        (None, Some(rules_path)) => read_rules(rules_path, &context).await?,
        // The `patch_input` group makes this unreachable at parse time.
        (None, None) => {
            return Err(UsageError::new("exactly one of --descriptor and --rules is required").into());
        }
    };

    // ── Step 2: Provision a scratch FileStructure (tempdir). ──
    let temp_root = context.file_structure().temp.patch_test_root();
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|e| ocx_util::error::FileError::new(&temp_root, e))?;
    // Declared before every user of the directory, so it is removed last, on every way out.
    let scratch = TestDir::temporary(&temp_root, "patch-test-", false)
        .map_err(|e| ocx_util::error::FileError::new(&temp_root, e))?;
    let scratch_root = scratch.path().to_path_buf();

    let mut manager = build_scratch_manager(&context, &scratch_root, patches.as_ref());
    if matches!(input, Input::Rules { .. }) {
        // The host's facts and trust view ride along; the rule set itself is preloaded, never read from a pin.
        manager = manager.with_patch_v2(context.manager().patch_v2().cloned());
    }

    // ── Step 3: Materialize the base into the scratch store. ──
    //
    // `pull` materializes the base (and its transitive deps) WITHOUT triggering
    // patch discovery — discovery would hit the real patch registry and clobber
    // the seeded descriptor. The maintainer is testing online, so the base is
    // pulled from the shared registry source; offline → fail-closed.
    let base_info = manager
        .pull(&base_id, platform.clone())
        .await
        .map_err(|kind| ocx_package_manager::Error::package(base_id.clone(), kind))
        .with_context(|| format!("materializing base '{base_id}' into the scratch store"))?;
    let base_arc = Arc::new(base_info);

    // ── Step 4: Materialize the descriptor's matched companions into the scratch
    // store so the compose step finds them. Companions named for BASE-ID come from
    // a local archive (`--companion-archive`) when supplied, else are pulled from
    // the registry. Required companions fail closed via the compose step. ──
    let companions = match &input {
        Input::Descriptor { descriptor, .. } => {
            let required = patches.as_ref().is_some_and(|patches| patches.required);
            descriptor.collect_companions(&base_id, required)
        }
        // Optional for every rule: whether the rule matches is not known yet, and a companion that a
        // matched rule needs but cannot get fails the compose step, as in production.
        Input::Rules { rule_set, .. } => ocx_package_manager::patch::rule_set::named_companions(rule_set)
            .into_iter()
            .map(|identifier| ocx_package_manager::patch::CompanionEntry {
                identifier,
                required: false,
                rule_match: String::new(),
            })
            .collect(),
    };
    let rule_set = match &input {
        Input::Rules { rule_set, .. } => Some(rule_set),
        Input::Descriptor { .. } => None,
    };
    materialize_companions(
        &context,
        &manager,
        &companions,
        rule_set,
        &args.companion_archives,
        &platform,
    )
    .await?;

    // ── Step 5: Seed the local descriptor and compose the overlay onto the base. ──
    //
    // The overrides are cloned rather than moved: they are ALSO the forwarded
    // slice in step 6, and a handful of entries is cheaper than the machinery to
    // hand them back out of the composition.
    let mut composition = compose(
        &manager,
        &input,
        &base_arc,
        args,
        patches.as_ref(),
        env_overrides.clone(),
        &platform,
    )
    .await
    .map_err(|kind| ocx_package_manager::Error::package(base_id.clone(), kind))?;

    // `composition.entries` and `env_overrides` are disjoint `Vec`s holding
    // independent copies of the `--env` overrides (mirrors exec.rs /
    // package_test.rs) — reconcile them together, before any of the three
    // downstream branches (script, command, or the printed report) reads
    // either, so a package- or companion-established `list` separator reaches
    // the forwarded copy.
    reconcile_list_separators(composition.entries.iter_mut().chain(env_overrides.iter_mut()))?;

    // ── Step 6: Build the composed process env (mirrors package_test.rs). ──
    //
    // Composed entries, then the written policy, then the replayed overrides, in the
    // one order the projection fixes. A base that declares entrypoints resolves
    // through its generated launcher here too, so an unreplayed override would be
    // silently reverted at that hop.
    let mode = args.mode.mode();
    let child = exec_env::apply_child_env(
        context.inherited(),
        &ChildEnvInputs {
            mode,
            written: context.written_policy(mode.write_mode())?,
            binary_pin: context.binary_pin(),
            composed: &composition.entries,
            composed_owner: Owner::Inherited,
            composed_scope: None,
            invocation: &[],
            replay_env: &env_overrides,
            identities: None,
            selection: Selection::FollowCwd,
        },
    );
    crate::app::report_projection_warnings(&child.warnings);
    let process_env = child.env;

    // ── Step 7: Dispatch on --script / trailing command / print env. ──
    if let Some(script_path) = &args.script {
        // Same bound as the trailing-command branch below, applied before the
        // interpreter starts: the script host's `ocx.run` spawns outside
        // `Launch`, so a fail-closed policy would otherwise never see those
        // children. See `launch::exemption_allowed`.
        launch::exemption_allowed(
            &context.records(ocx_package_manager::record::RecordsOptions::default())?,
            ExemptionReason::PatchTest,
        )?;
        // Read the script source and provision the engine sandbox, then delegate
        // to the shared script runner (also used by `ocx package test`).
        let source = tokio::fs::read_to_string(script_path).await.map_err(|e| {
            anyhow::Error::from(UsageError::new(format!(
                "cannot read script '{}': {e}",
                script_path.display()
            )))
        })?;
        let label = script_path.display().to_string();

        // Engine sandbox: a sub-directory of the scratch root, distinct from the
        // base package root so the script cannot mutate the materialized package.
        let engine_scratch = scratch_root.join("script-scratch");
        tokio::fs::create_dir_all(&engine_scratch)
            .await
            .map_err(|e| ocx_util::error::FileError::new(&engine_scratch, e))?;
        let package_root = base_arc.dir().root();

        crate::command::script_runner::run_script_in_env(
            &context,
            &source,
            &label,
            package_root,
            &engine_scratch,
            &platform,
            process_env,
            // `--junit` sits on `package test` alone.
            None,
        )
        .await
    } else if !args.command.is_empty() {
        let (command, command_args) = args.command.split_first().expect("non-empty command checked above");
        let resolved = process_env.resolve_test_command(command)?;
        // A maintainer preview composing a local, unpublished descriptor onto a
        // base: nothing here has a published identity to record, so the launch
        // declares its exclusion rather than leaving it implicit — and the
        // resolved posture bounds it, since `Launch::exempt` grants no exemption
        // under `required = true`.
        let policy = context.records(ocx_package_manager::record::RecordsOptions::default())?;
        #[expect(
            clippy::disallowed_methods,
            reason = "`ocx patch test` is a maintainer preview over local artifacts; the resolved recording policy bounds the exemption"
        )]
        let launch = Launch::exempt(
            process_env,
            &resolved,
            command_args,
            ExemptionReason::PatchTest,
            &policy,
        )?;
        child_runs.store(true, Ordering::Relaxed);
        let status = launch::spawn_and_wait(launch).await.map_err(anyhow::Error::from)?;
        Ok(child_process::propagate_exit_code(status))
    } else {
        // Print the composed companion env entries, annotating each overlay entry
        // with its provenance — the rule glob + companion that produced it — so
        // the maintainer can trace every patched var. An `--env` override sits
        // PAST the overlay and is nobody's companion contribution, so the
        // bound-checked accessor reports it unattributed.
        let entries: Vec<crate::api::data::patch_test::PatchTestEntry> = composition
            .entries
            .iter()
            .zip(composition.sources)
            .map(|(entry, source)| crate::api::data::patch_test::PatchTestEntry {
                key: entry.key.clone(),
                value: entry.value.clone(),
                kind: entry.kind,
                separator: entry.separator.clone(),
                source,
            })
            .collect();
        let mut report = crate::api::data::patch_test::PatchTestReport::new(
            base_id.to_string(),
            composition.matched_companions,
            entries,
        );
        report.rules = composition.rules;
        report.unannotated = composition.unannotated;
        context.api().report(&report)?;
        Ok(ExitCode::SUCCESS)
    }
}

/// What `ocx patch test` composes: a version 1 descriptor, or a version 2 rule document.
enum Input {
    Descriptor {
        descriptor: ocx_package_manager::patch::PatchDescriptor,
        bytes: Vec<u8>,
    },
    Rules {
        /// The document in published form (scripts inlined), as the evaluator reads it.
        published: Vec<u8>,
        rule_set: ocx_package_manager::patch::rule_set::RuleSet,
    },
}

/// A composition in the shape the three output branches share, whichever input produced it.
struct Composed {
    entries: Vec<ocx_package::metadata::env::entry::Entry>,
    /// Aligned with `entries`: the rule and companion behind an overlay entry, `None` for the rest.
    sources: Vec<Option<ocx_package::report::EntrySource>>,
    matched_companions: Vec<String>,
    rules: Vec<crate::api::data::patch_why::RuleOut>,
    unannotated: Vec<String>,
}

/// Reads and validates a rule document; its lints are warned about, never fatal.
async fn read_rules(path: &std::path::Path, context: &crate::app::Context) -> anyhow::Result<Input> {
    use ocx_package_manager::patch::rule_set::{SUPPORTED_API, publish, read_published};

    let authored = tokio::fs::read(path)
        .await
        .map_err(|error| ocx_util::error::FileError::new(path, error))
        .with_context(|| format!("reading rule document {}", path.display()))?;
    // A bare file name has an empty parent; scripts then resolve against the working directory.
    let base_dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let (published, lints) =
        publish(&authored, &base_dir).with_context(|| format!("validating rule document {}", path.display()))?;
    for lint in lints {
        context.ui().warn(lint.message);
    }
    let rule_set = read_published(&published, SUPPORTED_API)?;
    Ok(Input::Rules { published, rule_set })
}

/// Composes `input` onto `base`: the descriptor is seeded as the global descriptor, the rule document is
/// evaluated in memory. Neither writes a registry.
async fn compose(
    manager: &ocx_package_manager::PackageManager,
    input: &Input,
    base: &Arc<ocx_package::install_info::InstallInfo>,
    args: &PatchTestArgs,
    patches: Option<&ocx_config::patch::ResolvedPatchConfig>,
    env_overrides: Vec<ocx_package::metadata::env::entry::Entry>,
    platform: &ocx_oci::Platform,
) -> Result<Composed, ocx_package_manager::error::PackageErrorKind> {
    use ocx_package::report::EntrySource;

    match (input, patches) {
        (Input::Descriptor { bytes, .. }, Some(patches)) => {
            let composition = manager
                .seed_and_compose_patch_test(base, bytes, patches, args.self_view, env_overrides, platform)
                .await?;
            let overlay = composition.overlay();
            let sources = (0..composition.entries.len())
                .map(|index| {
                    overlay.provenance_for(index).map(|provenance| EntrySource::Patch {
                        rule: provenance.rule_match.clone(),
                        companion: provenance.companion.to_string(),
                    })
                })
                .collect();
            Ok(Composed {
                sources,
                matched_companions: composition.matched_companions.iter().map(ToString::to_string).collect(),
                entries: composition.entries,
                rules: Vec::new(),
                unannotated: Vec::new(),
            })
        }
        (Input::Rules { published, rule_set }, _) => {
            let facts = args.facts.iter().cloned().collect();
            let composition = manager
                .compose_rules_test(base, published, facts, args.self_view, env_overrides, platform)
                .await?;
            let sources = (0..composition.entries.len())
                .map(|index| {
                    index
                        .checked_sub(composition.patch_start)
                        .and_then(|offset| composition.provenance.get(offset))
                        .map(|provenance| EntrySource::Patch {
                            rule: provenance.rule_match.clone(),
                            companion: provenance.companion.to_string(),
                        })
                })
                .collect();
            let rules = composition
                .rules
                .iter()
                .filter_map(|report| {
                    let rule = rule_set.rules.iter().find(|rule| rule.name == report.rule)?;
                    Some(crate::api::data::patch_why::RuleOut::from_evaluation(
                        &rule.name,
                        rule.mode,
                        &rule.packages,
                        &report.outcome,
                    ))
                })
                .collect();
            Ok(Composed {
                sources,
                matched_companions: composition.matched_companions.iter().map(ToString::to_string).collect(),
                entries: composition.entries,
                rules,
                unannotated: composition.unannotated.iter().map(ToString::to_string).collect(),
            })
        }
        // `--descriptor` always resolves a patch tier in step 0.
        (Input::Descriptor { .. }, None) => unreachable!("a descriptor input always carries a patch tier"),
    }
}

/// Materialize the descriptor's matched companions into the scratch store.
///
/// For each `--companion-archive`, materialize via `pull_local` (no registry
/// round-trip) using the archive's sibling metadata file, following the same
/// convention as `ocx package test`. Remaining companions are pulled from the
/// shared registry source.
///
/// Fail posture mirrors production composition (`build_site_patch_set`):
/// - A **required** companion (effective `required == true`) that cannot be
///   pulled is surfaced directly so the maintainer sees the unresolvable
///   companion (the compose step's required-companion check would also catch it).
/// - An **optional** companion (effective `required == false`) that cannot be
///   pulled is warned-and-skipped, leaving the subsequent compose step to
///   exercise the real fail-open path — so the dry-run preview matches what
///   production would do when an optional companion is not yet published.
async fn materialize_companions(
    context: &crate::app::Context,
    manager: &ocx_package_manager::PackageManager,
    companions: &[ocx_package_manager::patch::CompanionEntry],
    rule_set: Option<&ocx_package_manager::patch::rule_set::RuleSet>,
    companion_archives: &[PathBuf],
    platform: &ocx_oci::Platform,
) -> anyhow::Result<()> {
    // Materialize each supplied local archive via the package-test local path.
    // The archive's sibling metadata file names the identifier the maintainer
    // authored, so the local companion lands under its own identifier AND its
    // tag → digest is registered in the scratch tag store (so companion
    // resolution finds it without a registry round-trip). The returned
    // `registry/repository` key lets the registry-pull loop below skip it — an
    // UNPUBLISHED local companion must not trigger a failing registry pull.
    let mut local_companion_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    for archive in companion_archives {
        let layer = LayerRef::File {
            path: archive.clone(),
            layout: ocx_oci::LayerLayoutSpec::default(),
            mount_from: None,
        };
        let metadata_path = conventions::resolve_metadata_path(std::slice::from_ref(&layer), None)
            .with_context(|| format!("locating metadata sibling for companion archive {}", archive.display()))?;
        // Read the metadata sibling once; parse both the `Metadata` struct and
        // the maintainer-authored `identifier` field from the same bytes.
        let metadata_bytes = tokio::fs::read(&metadata_path)
            .await
            .map_err(|error| ocx_util::error::FileError::new(&metadata_path, error))
            .with_context(|| format!("reading companion metadata from {}", metadata_path.display()))?;
        let metadata = parse_companion_metadata(&metadata_path, &metadata_bytes)?;
        let identifier = ocx_oci::PackageRef::parse_with_default_registry(
            metadata_identifier_or_error(&metadata_path, &metadata_bytes)?.as_str(),
            manager.default_registry(),
        )
        .with_context(|| format!("parsing companion identifier from {}", metadata_path.display()))?;
        // An archive the descriptor does not name — or names under a different
        // tag — can never satisfy a companion, and the skip below would hide
        // that. Refuse before touching the store.
        let source = if rule_set.is_some() { "rule set" } else { "descriptor" };
        cross_check_companion_archive(archive, &identifier, companions, source)?;
        let info = ocx_package::info::Info {
            metadata: metadata.into(),
            platform: platform.clone(),
        };
        let key = manager
            .materialize_test_companion(&identifier, info, std::slice::from_ref(&layer))
            .await
            .map_err(|kind| ocx_package_manager::Error::package(identifier.clone(), kind))
            .with_context(|| format!("materializing companion archive {}", archive.display()))?;
        local_companion_keys.insert(key);
    }

    // Pull every descriptor-named companion from the registry, EXCEPT those
    // already materialized from a local archive above (skipped by their
    // `registry/repository` key). An unresolvable REQUIRED companion fails here so
    // the maintainer sees it; an unresolvable OPTIONAL companion is
    // warned-and-skipped so the compose step exercises the real fail-open path
    // (production parity).
    for companion in companions {
        let repo_key = format!(
            "{}/{}",
            companion.identifier.registry(),
            companion.identifier.repository()
        );
        if local_companion_keys.contains(&repo_key) {
            continue;
        }
        // `install_companion` — not a bare `pull` — so the preview resolves and
        // pins the companion exactly the way production discovery does: the tag
        // resolves through a view that never grows the local index, and the
        // digest lands in the SCRATCH store's patch state, which is where the
        // compose step reads it back from.
        let pull_result = manager
            .install_companion(
                &companion.identifier,
                platform.clone(),
                ocx_package_manager::PatchDiscoveryMode::Lazy,
            )
            .await
            .map_err(|kind| ocx_package_manager::Error::package(companion.identifier.clone(), kind));
        match pull_result {
            Ok(_) => {}
            Err(error) if !companion.required => {
                // Whether a rule matches this base is not known yet, so the pull cannot fail here;
                // the compose step fails if a stricter rule that names it matches.
                let strict = rule_set.map(|set| strict_rules_naming(set, &companion.identifier));
                let note = match strict.as_deref() {
                    Some(names) if !names.is_empty() => {
                        format!(
                            "; the test fails if a rule that requires it matches this base: {}",
                            names.join(", ")
                        )
                    }
                    _ => String::new(),
                };
                context.ui().warn(format!(
                    "skipping companion '{}' that could not be resolved: {error:#}{note}",
                    companion.identifier
                ));
            }
            Err(error) => {
                return Err(
                    anyhow::Error::from(error).context(format!("resolving companion '{}'", companion.identifier))
                );
            }
        }
    }
    Ok(())
}

/// Names of the rules that name `companion` and demand it (`required` or `strict`), in document order.
fn strict_rules_naming(
    set: &ocx_package_manager::patch::rule_set::RuleSet,
    companion: &ocx_oci::PackageRef,
) -> Vec<String> {
    use ocx_package_manager::patch::rule_set::Mode;
    set.rules
        .iter()
        .filter(|rule| rule.mode > Mode::Optional && rule.packages.contains(companion))
        .map(|rule| rule.name.clone())
        .collect()
}

/// Refuse a `--companion-archive` whose sidecar identifier is not exactly one
/// the descriptor names for this base.
///
/// The registry-pull skip above keys on `registry/repository`, but compose-time
/// companion resolution matches the TAG too. Without this check an archive
/// tagged `2.0.0` supplied against a descriptor entry naming `1.0.0` is
/// materialized, suppresses the pull for that repository, and then satisfies
/// nothing — the maintainer sees an unresolvable companion for a package they
/// just handed over, with no mention of the archive.
fn cross_check_companion_archive(
    archive: &std::path::Path,
    identifier: &ocx_oci::PackageRef,
    companions: &[ocx_package_manager::patch::CompanionEntry],
    source: &str,
) -> anyhow::Result<()> {
    let exact_match = companions.iter().any(|entry| {
        entry.identifier.registry() == identifier.registry()
            && entry.identifier.repository() == identifier.repository()
            && entry.identifier.tag_or_latest() == identifier.tag_or_latest()
    });
    if exact_match {
        return Ok(());
    }
    Err(anyhow::Error::from(UsageError::new(format!(
        "companion archive {} declares identifier '{identifier}', which is not a companion the {source} names for this base; {}",
        archive.display(),
        nearest_companion_hint(identifier, companions, source)
    ))))
}

/// Name the descriptor companion closest to `identifier` and the component that
/// differs, so a near-miss reads as a near-miss instead of a flat rejection.
fn nearest_companion_hint(
    identifier: &ocx_oci::PackageRef,
    companions: &[ocx_package_manager::patch::CompanionEntry],
    source: &str,
) -> String {
    let same_repository = companions.iter().find(|entry| {
        entry.identifier.registry() == identifier.registry() && entry.identifier.repository() == identifier.repository()
    });
    if let Some(entry) = same_repository {
        return format!("the {source} names '{}', differing in tag", entry.identifier);
    }
    if let Some(entry) = companions
        .iter()
        .find(|entry| entry.identifier.registry() == identifier.registry())
    {
        return format!("the {source} names '{}', differing in repository", entry.identifier);
    }
    match companions.first() {
        Some(entry) => format!(
            "the {source} names '{}', differing in registry (all entries for this base: {})",
            entry.identifier,
            listed_companions(companions)
        ),
        None => format!("the {source} names no companion for this base"),
    }
}

/// The descriptor's companion identifiers as one line, capped so a descriptor
/// with a long rule set does not bury its own error message.
fn listed_companions(companions: &[ocx_package_manager::patch::CompanionEntry]) -> String {
    const MAX_LISTED: usize = 5;

    let listed = companions
        .iter()
        .take(MAX_LISTED)
        .map(|entry| entry.identifier.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    match companions.len().checked_sub(MAX_LISTED) {
        Some(remaining) if remaining > 0 => format!("{listed}, and {remaining} more"),
        _ => listed,
    }
}

/// Parse the `Metadata` struct a companion archive's sibling file carries.
///
/// Sibling of [`metadata_identifier_or_error`] over the same bytes, and the one
/// the companion branch reaches **first** — so this, not the identifier
/// extraction, is where a maintainer's malformed JSON actually exits.
fn parse_companion_metadata(
    metadata_path: &std::path::Path,
    metadata_bytes: &[u8],
) -> anyhow::Result<ocx_package::metadata::ValidMetadata> {
    // Typed before `with_context`: a bare `serde_json::Error` is the chain tail,
    // and the classifier's downcast ladder has no rung for it — an operator's
    // trailing comma exits 1 `internal` and reads as an ocx bug. 65, the same
    // code the identical read gets through `SerdeExt::read_json` elsewhere.
    let metadata = serde_json::from_slice::<ocx_package::metadata::Metadata>(metadata_bytes)
        .map_err(ocx_util::error::SerializationError::from)
        .with_context(|| format!("parsing companion metadata from {}", metadata_path.display()))?;
    Ok(ocx_package::metadata::ValidMetadata::try_from(metadata)?)
}

/// Extract the `identifier` field a maintainer set in a companion metadata file.
///
/// The package-test convention requires the identifier on the CLI; for patch
/// test the companion archive carries it in its metadata sibling under an
/// `identifier` key. Absent → a clear usage error. Takes the already-read
/// metadata bytes so the sibling is read only once per companion.
fn metadata_identifier_or_error(metadata_path: &std::path::Path, metadata_bytes: &[u8]) -> anyhow::Result<String> {
    // Typed for the same reason as the `Metadata` parse of these same bytes:
    // an untyped `serde_json::Error` reaches the envelope as exit 1.
    let value: serde_json::Value = serde_json::from_slice(metadata_bytes)
        .map_err(ocx_util::error::SerializationError::from)
        .with_context(|| format!("parsing companion metadata {}", metadata_path.display()))?;
    value
        .get("identifier")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            anyhow::Error::from(UsageError::new(format!(
                "companion metadata {} must carry an \"identifier\" field naming the companion package",
                metadata_path.display()
            )))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_rules_naming_lists_only_demanding_rules_that_name_the_companion() {
        use ocx_package_manager::patch::rule_set::{Mode, Rule, RuleSet};
        let companion = ocx_oci::PackageRef::parse("registry.corp/c/a:1").unwrap();
        let other = ocx_oci::PackageRef::parse("registry.corp/c/b:1").unwrap();
        let rule = |name: &str, mode, packages: &[&ocx_oci::PackageRef]| Rule {
            name: name.to_owned(),
            mode,
            packages: packages.iter().map(|p| (*p).clone()).collect(),
            when: Vec::new(),
            unless: Vec::new(),
        };
        let set = RuleSet {
            api: 1,
            rules: vec![
                rule("soft", Mode::Optional, &[&companion]),
                rule("hard", Mode::Required, &[&companion]),
                rule("elsewhere", Mode::Strict, &[&other]),
                rule("strictest", Mode::Strict, &[&companion]),
            ],
        };
        assert_eq!(strict_rules_naming(&set, &companion), vec!["hard", "strictest"]);
    }

    /// A malformed companion metadata file is the operator's typo, not an ocx
    /// bug — so it must never reach the envelope as exit 1 `internal`.
    ///
    /// The read of these bytes is already typed to 74; the parse two lines
    /// later was not, and `with_context` leaves `serde_json::Error` as the
    /// chain tail. `classify_error`'s ladder has no rung for a foreign serde
    /// type, so the walker found nothing and landed on `Failure`.
    ///
    /// The second half is the discriminator: the well-formed-but-incomplete
    /// file must still be 64, or the typing has swallowed the usage error that
    /// tells an operator which field is missing.
    #[test]
    fn a_malformed_companion_metadata_file_is_65_not_1() {
        use ocx_exit::ExitCode;

        let path = std::path::Path::new("/tmp/companion.metadata.json");
        let malformed = metadata_identifier_or_error(path, b"{\"identifier\": \"a/b:1\",}")
            .expect_err("a trailing comma is not JSON");
        assert_eq!(
            crate::exit::classify_library_error(malformed.as_ref()),
            ExitCode::DataError,
            "an operator's malformed JSON is 65, the same code `SerdeExt::read_json` answers"
        );

        let no_identifier =
            metadata_identifier_or_error(path, b"{}").expect_err("metadata with no identifier is refused");
        assert_eq!(
            crate::exit::classify_library_error(no_identifier.as_ref()),
            ExitCode::UsageError,
            "a well-formed file missing the field stays the usage error that names it"
        );

        // The reachable half. `metadata_identifier_or_error` runs strictly
        // AFTER this parse and over the same bytes, so a trailing comma has
        // already failed here — the two assertions above can never observe
        // whether this site is still typed.
        let malformed_struct =
            parse_companion_metadata(path, b"{\"identifier\": \"a/b:1\",}").expect_err("a trailing comma is not JSON");
        assert_eq!(
            crate::exit::classify_library_error(malformed_struct.as_ref()),
            ExitCode::DataError,
            "the parse the companion branch actually exits through is 65, not 1"
        );
    }

    /// `ocx patch test` gained the mode flags: layer by default, `--isolate` and `--clean` each select theirs,
    /// never both.
    #[test]
    fn selects_its_mode_from_the_flags() {
        use clap::Parser as _;
        use ocx_package_manager::exec_env::ExecMode;

        let mode = |flags: &[&str]| {
            let argv = ["ocx", "patch", "test", "--descriptor", "p.json", "cmake:1.0"]
                .into_iter()
                .chain(flags.iter().copied());
            crate::app::Cli::try_parse_from(argv).map(|cli| match cli.command {
                Some(crate::command::Command::Patch(crate::command::patch::PatchGroup::Test(args))) => args.mode.mode(),
                _ => panic!("expected Patch(Test(..)) subcommand"),
            })
        };

        assert_eq!(mode(&[]).ok(), Some(ExecMode::Layer));
        assert_eq!(mode(&["--isolate"]).ok(), Some(ExecMode::Isolate));
        assert_eq!(mode(&["--clean"]).ok(), Some(ExecMode::Clean));
        assert!(mode(&["--isolate", "--clean"]).is_err());
    }

    // --- Clap surface: --descriptor rename ---

    /// `--descriptor` parses and is threaded through to the args struct.
    #[test]
    fn descriptor_flag_parses() {
        use clap::Parser as _;

        let cli = crate::app::Cli::try_parse_from(["ocx", "patch", "test", "--descriptor", "p.json", "cmake:1.0"])
            .expect("--descriptor must parse");
        let Some(crate::command::Command::Patch(crate::command::patch::PatchGroup::Test(args))) = cli.command else {
            panic!("expected Patch(Test(..)) subcommand");
        };
        assert_eq!(args.descriptor, Some(PathBuf::from("p.json")));
    }

    /// `--registry` overrides the target patch registry and threads through to
    /// the args struct — the ad-hoc bootstrap/preview path.
    #[test]
    fn registry_flag_parses() {
        use clap::Parser as _;

        let cli = crate::app::Cli::try_parse_from([
            "ocx",
            "patch",
            "test",
            "--descriptor",
            "p.json",
            "--registry",
            "registry.corp.example/ocx-patches",
            "cmake:1.0",
        ])
        .expect("--registry must parse");
        let Some(crate::command::Command::Patch(crate::command::patch::PatchGroup::Test(args))) = cli.command else {
            panic!("expected Patch(Test(..)) subcommand");
        };
        assert_eq!(args.registry.as_deref(), Some("registry.corp.example/ocx-patches"));
    }

    /// `--descriptor-file` is the OLD flag name — it must be an unknown flag
    /// now that `patch test` uses `--descriptor`.
    #[test]
    fn descriptor_file_flag_is_rejected() {
        use clap::Parser as _;

        let result =
            crate::app::Cli::try_parse_from(["ocx", "patch", "test", "--descriptor-file", "p.json", "cmake:1.0"]);
        assert!(
            result.is_err(),
            "--descriptor-file must be rejected; the flag was renamed to --descriptor"
        );
    }

    /// `--companion-archive` is unchanged by the `--descriptor` rename — still parses.
    #[test]
    fn companion_archive_flag_still_parses() {
        use clap::Parser as _;

        crate::app::Cli::try_parse_from([
            "ocx",
            "patch",
            "test",
            "--descriptor",
            "p.json",
            "--companion-archive",
            "companion.tar.gz",
            "cmake:1.0",
        ])
        .expect("--companion-archive must still parse unchanged");
    }

    /// `--descriptor` (version 1) and `--rules` (version 2) are one required, mutually exclusive group.
    #[test]
    fn patch_test_descriptor_and_rules_are_one_required_group() {
        use clap::Parser as _;
        let parse = |extra: &[&str]| {
            let mut words = vec!["ocx", "patch", "test"];
            words.extend_from_slice(extra);
            words.push("cmake:1.0");
            crate::app::Cli::try_parse_from(words)
        };
        assert!(parse(&[]).is_err(), "neither flag is a usage error");
        assert!(
            parse(&["--descriptor", "d.json", "--rules", "r.toml"]).is_err(),
            "both flags are a usage error"
        );
        assert!(parse(&["--descriptor", "d.json"]).is_ok());
        assert!(parse(&["--rules", "r.toml"]).is_ok());
        assert!(
            parse(&["--descriptor", "d.json", "--fact", "A=b"]).is_err(),
            "`--fact` belongs to `--rules`"
        );
    }

    #[test]
    fn parse_fact_applies_the_config_fact_name_rule() {
        assert_eq!(parse_fact("site=lab"), Ok(("site".to_owned(), "lab".to_owned())));
        for bad in ["BAD NAME=1", "x\x1b[31m=1", "=1", "noequals", "1a=b"] {
            assert!(parse_fact(bad).is_err(), "{bad:?} must be refused");
        }
        assert!(!parse_fact("x\x1b[31m=1").unwrap_err().contains('\x1b'));
    }
}
