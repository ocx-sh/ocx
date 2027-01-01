// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Resolution, install, environment composition, patches, launch and execution records.
//!
//! The `From` impls for `ocx_index` and `ocx_package` errors flatten by hand: a derived
//! `#[from]` wraps, so a `source()` walk skips the inner error and `downcast_ref::<ClientError>()`,
//! retries and the exit code silently break (`error.rs` `flattening_shape` holds this).

// The deepest async vendor test future overflows rustc's default query depth (128); lower it and the test build fails.
#![recursion_limit = "512"]

pub mod launch;
pub mod patch;
pub mod record;

pub mod activation;
pub mod activity;
pub mod composer;
pub mod concurrency;
pub mod error;
pub mod exec_env;
pub mod index_trust;
pub mod launcher;
pub mod managed_config;
pub mod mutate;
pub mod protection;
pub mod report;

pub mod tasks;

#[cfg(test)]
pub mod test_support;

#[cfg(test)]
mod resolve_env_package_root_tests {
    use std::path::Path;
    use tempfile::tempdir;

    /// Helper: construct a minimal offline PackageManager for unit testing.
    fn make_test_manager(ocx_home: &Path) -> super::PackageManager {
        crate::test_support::offline_manager(ocx_home, "localhost:5000")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_env_from_missing_package_root_errors() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());
        // Non-existent package root — PackageStore cannot read metadata.json.
        let result = manager
            .resolve_env_from_package_root(
                Path::new("/nonexistent/pkg"),
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(result.is_err(), "missing package root must return Err");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_env_from_package_root_with_missing_metadata_errors() {
        let tmp = tempdir().unwrap();
        let pkg_root = tmp.path().join("pkg");
        // Package root exists, but no metadata.json — must error.
        tokio::fs::create_dir_all(&pkg_root).await.unwrap();
        tokio::fs::create_dir_all(pkg_root.join("content")).await.unwrap();
        let manager = make_test_manager(tmp.path());
        let result = manager
            .resolve_env_from_package_root(
                &pkg_root,
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(result.is_err(), "missing metadata.json must return Err");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_env_from_package_root_with_missing_resolve_json_errors() {
        let tmp = tempdir().unwrap();
        let pkg_root = tmp.path().join("pkg");
        tokio::fs::create_dir_all(pkg_root.join("content")).await.unwrap();
        // Write metadata.json but no resolve.json.
        let meta = serde_json::json!({
            "type": "bundle",
            "version": 1,
            "env": [{"key": "PATH", "type": "path", "required": true, "value": "${installPath}/bin"}]
        });
        tokio::fs::write(pkg_root.join("metadata.json"), meta.to_string().as_bytes())
            .await
            .unwrap();
        let manager = make_test_manager(tmp.path());
        let result = manager
            .resolve_env_from_package_root(
                &pkg_root,
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(result.is_err(), "missing resolve.json must return Err");
    }
}

#[cfg(test)]
mod install_info_identifier_tests {
    use std::path::Path;
    use tempfile::tempdir;

    use ocx_index::IndexStore;

    fn make_test_manager(ocx_home: &Path) -> super::PackageManager {
        crate::test_support::offline_manager(ocx_home, "localhost:5000")
    }

    /// The guaranteed-local companion / site-patch lookups must read the
    /// `--index` / `OCX_INDEX` redirected index home when one is injected,
    /// and fall back to `$OCX_HOME/index` otherwise.
    #[test]
    fn effective_index_store_prefers_redirected_home_over_default() {
        let ocx_home = tempdir().unwrap();
        let index_home = tempdir().unwrap();
        let manager = make_test_manager(ocx_home.path());

        // Default: falls back to the file structure's index home.
        assert_eq!(
            manager.effective_index_store().root(),
            IndexStore::machine_local(manager.file_structure()).root(),
            "without a redirect the lookup reads $OCX_HOME/index"
        );

        // Redirected: the guaranteed-local lookups follow the redirect.
        let redirected = IndexStore::new(index_home.path().join("index"));
        let manager = manager.with_index(redirected.clone());
        assert_eq!(
            manager.effective_index_store().root(),
            redirected.root(),
            "with a redirect the lookup must read the redirected index home"
        );
    }

    /// Write the minimal set of files that make `install_info_from_package_root`
    /// succeed for a package rooted at `pkg_root` with the given SHA-256 hex.
    async fn write_minimal_package_root(pkg_root: &std::path::Path, hex: &str) {
        tokio::fs::create_dir_all(pkg_root.join("content")).await.unwrap();
        // metadata.json — bare Bundle with no env vars (passes ValidMetadata).
        let meta = serde_json::json!({"type": "bundle", "version": 1, "env": []});
        tokio::fs::write(pkg_root.join("metadata.json"), meta.to_string().as_bytes())
            .await
            .unwrap();
        // resolve.json — leaf package with no dependencies.
        let resolve = serde_json::json!({"dependencies": []});
        tokio::fs::write(pkg_root.join("resolve.json"), resolve.to_string().as_bytes())
            .await
            .unwrap();
        // digest file written in the same format as `write_digest_file`.
        tokio::fs::write(pkg_root.join("digest"), format!("sha256:{hex}").as_bytes())
            .await
            .unwrap();
    }

    /// Two distinct package roots (as passed to `install_info_from_package_root`)
    /// must produce distinct repository components so they do not collapse onto
    /// the same key in the `seen_repos` dedup map inside `resolve_env`.
    #[tokio::test(flavor = "multi_thread")]
    async fn distinct_package_roots_yield_distinct_identifiers() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());

        let root_a = tmp.path().join("pkg_a");
        let root_b = tmp.path().join("pkg_b");
        // Two distinct 64-char SHA-256 hex digests.
        let hex_a = "a".repeat(64);
        let hex_b = "b".repeat(64);

        write_minimal_package_root(&root_a, &hex_a).await;
        write_minimal_package_root(&root_b, &hex_b).await;

        let info_a = manager
            .install_info_from_package_root(&root_a, &[])
            .await
            .expect("package root A must succeed");
        let info_b = manager
            .install_info_from_package_root(&root_b, &[])
            .await
            .expect("package root B must succeed");

        assert_ne!(
            info_a.identifier().repository(),
            info_b.identifier().repository(),
            "distinct package roots must have distinct synthetic repository components"
        );
        assert!(
            info_a.identifier().repository().starts_with("file-url-mode/"),
            "synthetic repository must start with 'file-url-mode/'"
        );
        assert!(
            info_b.identifier().repository().starts_with("file-url-mode/"),
            "synthetic repository must start with 'file-url-mode/'"
        );
    }

    /// An explicit identity is pinned to the root's digest and keeps its tag.
    #[tokio::test(flavor = "multi_thread")]
    async fn explicit_identity_is_pinned_with_its_tag() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());
        let root = tmp.path().join("pkg");
        let hex = "d".repeat(64);
        write_minimal_package_root(&root, &hex).await;
        let identity = ocx_oci::PackageRef::parse("ocx.sh/acme/tool:1.2.3").expect("valid identifier");

        let info = manager
            .install_info_from_package_root(&root, std::slice::from_ref(&identity))
            .await
            .expect("package root must succeed");

        assert_eq!(info.identifier().repository(), "acme/tool");
        assert_eq!(info.identifier().tag(), Some("1.2.3"));
        assert_eq!(info.identifier().digest().hex(), hex);
    }

    /// Two distinct content digests that share the first 16 hex characters
    /// must still yield DISTINCT synthetic repository components.
    ///
    /// Regression guard: an earlier shape truncated to `digest.hex()[..16]`,
    /// which collapsed any pair of package roots whose digests collided in
    /// their first 64 bits onto the same `(registry, repository)` dedup key
    /// inside `resolve_env`. One side then surfaced as a "conflicting digest"
    /// warning and was silently dropped. Using the full digest hex makes such
    /// a collision probabilistically impossible (full SHA-256 keyspace).
    #[tokio::test(flavor = "multi_thread")]
    async fn pkg_roots_with_same_16char_digest_prefix_do_not_collapse() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());

        let root_a = tmp.path().join("pkg_a");
        let root_b = tmp.path().join("pkg_b");
        // Two 64-char SHA-256 hex digests sharing the first 16 hex chars
        // ("aaaaaaaaaaaaaaaa") but diverging from char 17 onwards.
        let prefix = "a".repeat(16);
        let hex_a = format!("{prefix}{}", "0".repeat(48));
        let hex_b = format!("{prefix}{}", "f".repeat(48));
        assert_eq!(&hex_a[..16], &hex_b[..16], "test fixture must share 16-char prefix");
        assert_ne!(hex_a, hex_b, "test fixture must diverge after the prefix");

        write_minimal_package_root(&root_a, &hex_a).await;
        write_minimal_package_root(&root_b, &hex_b).await;

        let info_a = manager
            .install_info_from_package_root(&root_a, &[])
            .await
            .expect("package root A must succeed");
        let info_b = manager
            .install_info_from_package_root(&root_b, &[])
            .await
            .expect("package root B must succeed");

        assert_ne!(
            info_a.identifier().repository(),
            info_b.identifier().repository(),
            "digests sharing the first 16 hex chars must still yield distinct synthetic repositories"
        );
        // Sanity: synthetic repo string must include the full 64-char digest hex,
        // not the truncated 16-char prefix that caused the original collision.
        assert!(
            info_a.identifier().repository().ends_with(&hex_a),
            "synthetic repo for A must embed the full 64-char digest hex"
        );
        assert!(
            info_b.identifier().repository().ends_with(&hex_b),
            "synthetic repo for B must embed the full 64-char digest hex"
        );
    }

    /// The first name is the identifier, pinned to the root's own digest; the rest are aliases.
    #[tokio::test(flavor = "multi_thread")]
    async fn further_names_become_aliases() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());
        let root = tmp.path().join("pkg");
        let hex = "d".repeat(64);
        write_minimal_package_root(&root, &hex).await;
        let names = ["example.com/mirror/plantuml:2", "ocx.sh/plantuml:1"]
            .map(|name| ocx_oci::PackageRef::parse(name).expect("valid identifier"));

        let info = manager.install_info_from_package_root(&root, &names).await.unwrap();

        assert_eq!(
            info.identifier().to_string(),
            format!("example.com/mirror/plantuml:2@sha256:{hex}")
        );
        let aliases: Vec<String> = info.aliases().iter().map(ToString::to_string).collect();
        assert_eq!(aliases, ["ocx.sh/plantuml:1"]);
    }

    /// A session names its packages for their launchers only under a patch tier.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_launch_identities_are_composed_only_under_a_patch_tier() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());
        let root = tmp.path().join("pkg");
        let hex = "c".repeat(64);
        write_minimal_package_root(&root, &hex).await;
        let infos = vec![std::sync::Arc::new(
            manager
                .install_info_from_package_root(&root, &[ocx_oci::PackageRef::parse("ocx.sh/plantuml:1").unwrap()])
                .await
                .unwrap(),
        )];
        let opt_out = std::collections::BTreeSet::from(["ocx.sh/plantuml".to_owned()]);

        assert!(manager.launch_identities(&infos, &opt_out).is_none());

        let patched = manager.with_patches(Some(ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: "patches.example.com".to_owned(),
            path_template: "{registry}/{repository}".to_owned(),
            required: false,
        }));
        let plain = patched
            .launch_identities(&infos, &std::collections::BTreeSet::new())
            .expect("a patch tier composes the names");
        let records = plain.to_records(ocx_config::exec_state::Owner::Inherited);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].digest, format!("sha256:{hex}"));
        assert_eq!(records[0].names, ["ocx.sh/plantuml:1"]);
        assert!(!records[0].no_patches);

        let marked = patched
            .launch_identities(&infos, &opt_out)
            .expect("a patch tier composes the names");
        assert!(marked.to_records(ocx_config::exec_state::Owner::Inherited)[0].no_patches);
    }

    /// An exported environment carries a fresh minimal state, and a shell export over a readable one carries none.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_exec_state_entry_is_fresh_and_withheld_from_a_shell_with_a_readable_state() {
        use crate::ExportDestination;
        use ocx_config::exec_state::{ExecState, Inherited, Owner, decode, encode};

        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());
        let root = tmp.path().join("pkg");
        let hex = "c".repeat(64);
        write_minimal_package_root(&root, &hex).await;
        let infos = vec![std::sync::Arc::new(
            manager
                .install_info_from_package_root(&root, &[ocx_oci::PackageRef::parse("ocx.sh/plantuml:1").unwrap()])
                .await
                .unwrap(),
        )];
        let no_patches = std::collections::BTreeSet::new();
        let absent = Inherited::Absent;
        assert!(
            manager
                .exec_state_entry(&infos, &no_patches, &absent, ExportDestination::Persisted)
                .is_none(),
            "no patch tier, no entry"
        );

        let patched = manager.with_patches(Some(ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: "patches.example.com".to_owned(),
            path_template: "{registry}/{repository}".to_owned(),
            required: false,
        }));
        let mut parent = ExecState::default();
        parent.narrowing.offline = true;
        parent.inherited_scopes.push(ocx_config::exec_state::Scope::Global);
        let readable = decode(encode(&parent).value.as_deref().map(std::ffi::OsStr::new));
        assert!(matches!(readable, Inherited::Readable(_)));

        for destination in [ExportDestination::RunningShell, ExportDestination::Persisted] {
            let entry = patched
                .exec_state_entry(&infos, &no_patches, &absent, destination)
                .unwrap();
            assert_eq!(entry.key, ocx_env::__OCX_ENV_STATE.name);
            let Inherited::Readable(state) = decode(Some(std::ffi::OsStr::new(&entry.value))) else {
                panic!("the exported state must decode");
            };
            assert_eq!(state.replay.launch_identities.len(), 1);
            assert_eq!(state.replay.launch_identities[0].owner, Owner::Inherited);
            assert!(state.applied.is_empty() && state.inherited_scopes.is_empty());
        }

        assert!(
            patched
                .exec_state_entry(&infos, &no_patches, &readable, ExportDestination::RunningShell)
                .is_none()
        );
        let entry = patched
            .exec_state_entry(&infos, &no_patches, &readable, ExportDestination::Persisted)
            .unwrap();
        let Inherited::Readable(state) = decode(Some(std::ffi::OsStr::new(&entry.value))) else {
            panic!("the exported state must decode");
        };
        assert!(state.narrowing.offline, "the inherited narrowing name survives");
        assert!(state.inherited_scopes.is_empty(), "the parent's scopes are not copied");
    }

    /// Calling `install_info_from_package_root` twice on the same root must
    /// yield the same repository component (idempotency).
    #[tokio::test(flavor = "multi_thread")]
    async fn same_package_root_yields_stable_identifier() {
        let tmp = tempdir().unwrap();
        let manager = make_test_manager(tmp.path());

        let root = tmp.path().join("pkg");
        write_minimal_package_root(&root, &"c".repeat(64)).await;

        let info_first = manager
            .install_info_from_package_root(&root, &[])
            .await
            .expect("first call must succeed");
        let info_second = manager
            .install_info_from_package_root(&root, &[])
            .await
            .expect("second call must succeed");

        assert_eq!(
            info_first.identifier().repository(),
            info_second.identifier().repository(),
            "repeated calls on the same root must produce a stable identifier"
        );
    }
}

// Re-export types needed by other modules and CLI commands.
pub use composer::{ToolchainLinks, pinned_for_project, pinned_ladder_for_project};
pub use concurrency::Concurrency;
pub use error::DependencyError;
pub use error::{Error, Result, file_error};
pub use mutate::{MutationOutcome, ToolchainRender, default_group_roots, skipped_render_warnings, unrendered_warning};
pub use tasks::attest::{AttestOptions, AttestReport};
pub use tasks::auto_verify::{AutoVerify, AutoVerifyInput, ReferrerSource};
pub use tasks::clean::{CleanResult, CleanedObject};
pub use tasks::closure::{ClosureEdge, ClosureEnvVar, ClosureNode};
pub use tasks::export::{
    ExportOutcome, ExportPlatformStatus, ExportRequest, ExportedPackage, ExportedPlatform, LockPin,
};
pub use tasks::find_or_install::{Arrival, FoundPackage};
pub use tasks::import::{
    ImportOutcome, ImportPlatformStatus, ImportRequest, ImportedPackage, ImportedPlatform, ProjectImportRequest,
};
pub use tasks::inspect::{
    ClosureConflicts, EntrypointConflict, InspectClosure, InspectOptions, InspectResult, RepositoryConflict, Surface,
};
pub use tasks::lazy_advisory::LazyAdvisory;
pub use tasks::managed_config::{ManagedConfigRefreshOutcome, ManagedConfigUpdateResult};
pub use tasks::patch_discovery::PatchDiscoveryMode;
pub use tasks::patch_sync::PatchSyncReport;
pub use tasks::purge::{PurgeUnrooted, RootSet};
pub use tasks::selection::WireSelectionOutcome;
// The request/report vocabulary `ocx_cli` needs to spell a `render_toolchain`
// call; without it `PackageManager::render_toolchain` is unreachable from
// outside the crate.
pub use tasks::render_toolchain::{RenderOutcome, RenderReport, RenderRequest, RenderedArtifact, RenderedItem};
pub use tasks::resolve::{
    AdmittedClaims, ChainBlob, ChainRole, CompanionProjection, EnvScope, NoTransport, PatchOverlay, PatchProvenance,
    PatchRootScope, ResolvedChain, SitePatchRoots,
};
pub use tasks::sbom::{SbomOptions, SbomReport};
pub use tasks::sign::{SignOptions, SignReport, SweptOutcome, SweptTag};
pub use tasks::signer_rounds::{
    Round, RoundKind, RoundsDecision, RoundsError, SignerRounds, SignerRoundsInput, signer_rounds,
};
pub use tasks::toolchain_drift::{DRIFT_DEADLINE, DriftedTool};
pub use tasks::update_check::{
    HandoffFailure, HandoffState, HandoffStdio, SelfUpdateResult, SkippedReason, TagProbe, UpdateCheckResult,
    handoff_argv,
};
pub use tasks::vendor::{
    VendorContent, VendorError, VendorOutcome, VendorPatches, VendorRequest, VendorSelection, VendoredPackage,
};
pub use tasks::verify::{VerifyOptions, VerifyReport};

use crate::patch::PatchSnapshot;
use ocx_config::patch::ResolvedPatchConfig;
use ocx_store::file_structure;

/// Where an exported environment is going, which decides whether it may carry a fresh execution state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportDestination {
    /// The shell evaluating the export (`--shell`, `direnv export`).
    RunningShell,
    /// A file or report read by a later process (`--ci`, the structured report).
    Persisted,
}

/// Central facade for package operations (find, install, uninstall, etc.): holds
/// what tasks need — file structure, index, OCI client — and is cheap to [`Clone`].
///
/// Environment resolution reads the `resolve.json` files written at install time
/// (see [`resolve_env`](Self::resolve_env)). Progress renders through a span-free
/// [`ProgressManager`], never the `tracing` span tree (ADR adr_progress_architecture).
/// The optional [`ResolvedPatchConfig`] enables patch discovery after a
/// user-requested base install; `None` makes patch discovery a no-op.
#[derive(Clone)]
pub struct PackageManager {
    file_structure: file_structure::FileStructure,
    index: ocx_index::Index,
    /// What can prove that a digest is an OCX; empty until the context attaches it.
    index_sources: tasks::use_version::IndexSources,
    client: Option<ocx_oci::Client>,
    default_registry: String,
    progress: ocx_console::progress::ProgressManager,
    /// Site-tier patch registry configuration.
    ///
    /// `None` = no patch tier configured (the `[patches]` section is absent
    /// from every loaded config tier). When `Some`, patch discovery
    /// runs after every user-requested base install (online only).
    patches: Option<ResolvedPatchConfig>,
    /// `[packages]`: which install loses its write permission.
    protection: protection::PackageProtection,
    /// Frozen companion pinning snapshot for opt-in determinism.
    ///
    /// When `Some`, the compose overlay prefers the snapshot's pinned
    /// companion digests over live tag lookups.  `None` = live lookups only.
    /// Set via `OCX_PATCH_SNAPSHOT` / `ocx patch freeze`.
    patch_snapshot: Option<PatchSnapshot>,
    /// Inputs of the rule-set (version 2) patch world; `None` composes no rule sets.
    patch_v2: Option<tasks::patch_discovery::PatchV2>,
    /// Dedicated OCI client for fetching the managed-config artifact itself.
    ///
    /// Built from the **local-only** mirror view (system/user/home/
    /// `OCX_CONFIG`/`--config`/`OCX_MIRRORS` — the managed payload's OWN
    /// `[mirrors]` excluded), so the tier can never redirect or hijack the
    /// route used to fetch itself (ADR "Mirror posture"). Deliberately
    /// separate from `client` (which routes through the FULL merged mirror
    /// map, managed payload included, for every other OCI operation).
    /// `None` when offline.
    managed_config_client: Option<ocx_oci::Client>,
    /// The effective index store home (`--index` / `OCX_INDEX` redirected),
    /// used by the guaranteed-local companion / site-patch lookups so they read
    /// the SAME store the main `index` resolves through. `None` (the default)
    /// falls back to the file structure's machine-local index home — correct for tests and for any
    /// invocation without a redirect. Set by `Context::try_init`.
    index_store: Option<ocx_index::IndexStore>,
    /// Policy-gated auto-verify configuration.
    ///
    /// `None` = no trust policy configured; the auto-verify hook in the pull
    /// pipeline is a no-op. When `Some`, [`check_before_install`](Self::check_before_install)
    /// runs before a package that is not in the store is downloaded. Attached
    /// once on the shared manager in `Context::try_init` via
    /// [`with_auto_verify`](Self::with_auto_verify), so every install surface
    /// (install, pull, exec, env, run, patch discovery) inherits it, not just
    /// install/pull.
    auto_verify: Option<AutoVerify>,
    /// What this command did to packages; `None` records nothing.
    activity: Option<activity::ActivityLog>,
    /// Set when a package was set up rather than reused; shared with every clone and view.
    installed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Blob directories and cache the CLI attached to the client and the index; empty by default.
    blob_lookup: std::sync::Arc<ocx_oci::blob_lookup::BlobLookup>,
    /// The seed, host-local trust view and running version the config-chain refresh runs against; `None` = no
    /// managed seed.
    chain_host: Option<std::sync::Arc<tasks::config_chain::ChainHost>>,
    /// Auto-verify built from the host-local config only; verifying a config or rule-set document reads it, never
    /// the merged view, so a chain-provided sigstore table, key, CA or mirror cannot vouch for a chain document.
    document_auto_verify: Option<AutoVerify>,
    /// Whether `resolve` may ask the index for a chain manifest's size when the home holds no blob; only a
    /// report that prints sizes (`inspect`, vendor) sets it, so an install or exec makes no extra request.
    reports_chain_sizes: bool,
}

impl PackageManager {
    /// Construct a new `PackageManager`.
    ///
    /// `patches` comes from `config_view.patches` — pass `None` when no
    /// `[patches]` section is configured. The patch tier is disabled when
    /// `None`; discovery is a no-op.
    pub fn new(
        file_structure: file_structure::FileStructure,
        index: ocx_index::Index,
        client: Option<ocx_oci::Client>,
        default_registry: impl Into<String>,
    ) -> Self {
        let default_registry = default_registry.into();
        Self {
            file_structure,
            index,
            index_sources: tasks::use_version::IndexSources::default(),
            client,
            default_registry,
            progress: ocx_console::progress::ProgressManager::disabled(),
            patches: None,
            protection: protection::PackageProtection::default(),
            patch_snapshot: None,
            patch_v2: None,
            managed_config_client: None,
            index_store: None,
            auto_verify: None,
            activity: None,
            installed: std::sync::Arc::default(),
            blob_lookup: std::sync::Arc::default(),
            chain_host: None,
            document_auto_verify: None,
            reports_chain_sizes: false,
        }
    }

    /// Attach what the config-chain refresh needs beyond the registry: the effective seed, the host-local trust
    /// view and the running version. Built by the CLI context.
    #[must_use]
    pub fn with_chain_host(mut self, host: Option<tasks::config_chain::ChainHost>) -> Self {
        self.chain_host = host.map(std::sync::Arc::new);
        self
    }

    /// The attached chain host, if the invocation has a managed seed.
    pub fn chain_host(&self) -> Option<&tasks::config_chain::ChainHost> {
        self.chain_host.as_deref()
    }

    /// Let `resolve` fill a chain size from the index when the home holds no blob, for a report that prints it.
    #[must_use]
    pub fn with_reported_chain_sizes(mut self) -> Self {
        self.reports_chain_sizes = true;
        self
    }

    /// Attach the configured index sources, which prove the origin of a chosen OCX version.
    #[must_use]
    pub fn with_index_sources(mut self, sources: tasks::use_version::IndexSources) -> Self {
        self.index_sources = sources;
        self
    }

    /// The attached index sources; none when the context attached none.
    pub fn index_sources(&self) -> &tasks::use_version::IndexSources {
        &self.index_sources
    }

    /// Replace the resolution index, for a run whose chain differs from the context's (a skipped catalog check).
    #[must_use]
    pub fn with_selected_index(mut self, index: ocx_index::Index) -> Self {
        self.index = index;
        self
    }

    /// Inject the effective index collection home (`--index` / `OCX_INDEX`
    /// redirected). Called from `Context::try_init` so the guaranteed-local
    /// companion / site-patch lookups read the same store the main `index`
    /// resolves through, not the default `$OCX_HOME/index`.
    pub fn with_index(mut self, index_store: ocx_index::IndexStore) -> Self {
        self.index_store = Some(index_store);
        self
    }

    /// The effective index store for guaranteed-local lookups: the
    /// `--index` / `OCX_INDEX` redirect when set, else the machine-local home.
    pub(crate) fn effective_index_store(&self) -> ocx_index::IndexStore {
        self.index_store
            .clone()
            .unwrap_or_else(|| ocx_index::IndexStore::machine_local(&self.file_structure))
    }

    /// Injects the dedicated managed-config-fetch client (built from the
    /// local-only mirror view). Called from `Context::try_init`. Returns
    /// `self` for builder-style chaining alongside `with_patches`.
    pub fn with_managed_config_client(mut self, client: Option<ocx_oci::Client>) -> Self {
        self.managed_config_client = client;
        self
    }

    /// The dedicated managed-config-fetch client, if one was injected — the
    /// client whose trust set must be the local-only view.
    pub fn managed_config_client(&self) -> Option<&ocx_oci::Client> {
        self.managed_config_client.as_ref()
    }

    /// Whether a managed-config fetch can even be attempted: `false` when the
    /// dedicated managed-config client is absent (offline).
    ///
    /// The single predicate for "would a managed-config fetch reach the
    /// network at all" — `ocx self setup` / `ocx config setup` consult it to
    /// skip the refresh of an already-adopted seed instead of attempting a
    /// fetch that can only fail. Whatever narrows the client's construction
    /// (offline today, `--frozen` later) narrows the refresh with it.
    pub fn can_fetch_managed_config(&self) -> bool {
        self.managed_config_client.is_some()
    }

    /// Inject the policy-gated auto-verify configuration.
    ///
    /// Called once from `Context::try_init` with `Some(..)` only when at
    /// least one operator trust policy is configured; `None` disables the hook
    /// (no-op). install/pull refine the opt-out from their `--verify`/
    /// `--no-verify` flag via `conventions::manager_with_verify_flag` — every
    /// other surface relies on `OCX_NO_VERIFY` alone. Returns `self` for
    /// builder-style chaining.
    #[must_use]
    pub fn with_auto_verify(mut self, auto_verify: Option<AutoVerify>) -> Self {
        self.auto_verify = auto_verify;
        self
    }

    /// Attach the host-local auto-verify that document verification uses. Built by the CLI context from the
    /// host-local config view.
    #[must_use]
    pub fn with_document_auto_verify(mut self, auto_verify: Option<AutoVerify>) -> Self {
        self.document_auto_verify = auto_verify;
        self
    }

    /// The auto-verify a document is verified with: the host-local one, falling back to [`Self::auto_verify`]
    /// only where none was attached (unit tests).
    pub fn document_auto_verify(&self) -> Option<&AutoVerify> {
        self.document_auto_verify.as_ref().or(self.auto_verify.as_ref())
    }

    /// The injected auto-verify configuration, if any.
    pub fn auto_verify(&self) -> Option<&AutoVerify> {
        self.auto_verify.as_ref()
    }

    /// Attach the blob lookup export and import read and write through; the CLI attaches the same one to the
    /// client and the index.
    #[must_use]
    pub fn with_blob_lookup(mut self, lookup: std::sync::Arc<ocx_oci::blob_lookup::BlobLookup>) -> Self {
        self.blob_lookup = lookup;
        self
    }

    /// The attached blob lookup; empty when none was configured.
    pub fn blob_lookup(&self) -> &ocx_oci::blob_lookup::BlobLookup {
        &self.blob_lookup
    }

    /// Attach the log every package set up by this manager (and its clones) is recorded in.
    #[must_use]
    pub fn with_activity_log(mut self, log: activity::ActivityLog) -> Self {
        self.activity = Some(log);
        self
    }

    /// The attached activity log, if any.
    pub fn activity_log(&self) -> Option<&activity::ActivityLog> {
        self.activity.as_ref()
    }

    /// Whether a package was set up, not merely found, since the last call; clears the answer.
    pub fn take_installed(&self) -> bool {
        self.installed.swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    /// Inject the resolved patch configuration into this manager.
    ///
    /// Called from `Context::try_init` after `config_view.patches` is resolved.
    /// Returns `self` for builder-style chaining alongside `with_progress`.
    pub fn with_patches(mut self, patches: Option<ResolvedPatchConfig>) -> Self {
        self.patches = patches;
        self
    }

    /// Returns the resolved patch configuration, if any.
    pub fn patches(&self) -> Option<&ResolvedPatchConfig> {
        self.patches.as_ref()
    }

    /// Inject the `[packages]` settings. Without it every install is protected.
    #[must_use]
    pub fn with_protection(mut self, protection: protection::PackageProtection) -> Self {
        self.protection = protection;
        self
    }

    /// The `[packages]` settings.
    pub fn protection(&self) -> &protection::PackageProtection {
        &self.protection
    }

    /// Inject the active patch snapshot for opt-in compose determinism.
    ///
    /// When `Some`, the compose overlay prefers the snapshot's pinned
    /// companion digests over live tag lookups. Called from
    /// `Context::try_init` after loading the snapshot from
    /// `OCX_PATCH_SNAPSHOT`. Returns `self` for builder-style chaining.
    pub fn with_patch_snapshot(mut self, patch_snapshot: Option<PatchSnapshot>) -> Self {
        self.patch_snapshot = patch_snapshot;
        self
    }

    /// Returns the active patch snapshot, if any.
    pub fn patch_snapshot(&self) -> Option<&PatchSnapshot> {
        self.patch_snapshot.as_ref()
    }

    /// Inject the rule-set world's inputs (ADR § 7.13); called from `Context::try_init`.
    #[must_use]
    pub fn with_patch_v2(mut self, patch_v2: Option<tasks::patch_discovery::PatchV2>) -> Self {
        self.patch_v2 = patch_v2;
        self
    }

    /// The rule-set world's inputs, set whatever world the decision selected.
    pub fn patch_v2(&self) -> Option<&tasks::patch_discovery::PatchV2> {
        self.patch_v2.as_ref()
    }

    /// Whether any patch tier applies: a version 1 registry or a rule-set world with something to compose.
    fn patch_tier_active(&self) -> bool {
        self.patches.is_some()
            || self
                .patch_v2
                .as_ref()
                .is_some_and(tasks::patch_discovery::PatchV2::composes)
    }

    /// Sets the shared span-free progress manager. The CLI injects its
    /// stderr manager here; library/test consumers keep the disabled
    /// no-op default from [`new`](Self::new).
    ///
    /// The client's transfer bars follow the same manager: a manager swapped
    /// in after construction (`materialize_deferred`'s `lazy-report` channel)
    /// would otherwise govern the task guards while the download bar kept
    /// rendering on whatever the process was built with.
    pub fn with_progress(mut self, progress: ocx_console::progress::ProgressManager) -> Self {
        self.client = self.client.map(|client| client.with_progress(progress.clone()));
        self.progress = progress;
        self
    }

    /// The shared progress manager. Task code calls
    /// [`spinner`](ocx_console::progress::ProgressManager::spinner) /
    /// [`bytes`](ocx_console::progress::ProgressManager::bytes) on it.
    pub fn progress(&self) -> &ocx_console::progress::ProgressManager {
        &self.progress
    }

    pub fn file_structure(&self) -> &file_structure::FileStructure {
        &self.file_structure
    }

    pub fn index(&self) -> &ocx_index::Index {
        &self.index
    }

    /// A read-only view of the default index that resolves identically but
    /// writes nothing into the permanent local index (no dispatch object, no
    /// tag pointer) — content-addressed blob writes still happen. Used by
    /// read-only commands (`ocx package inspect`) so merely looking at a
    /// package never grows the committed index. See
    /// [`ocx_index::Index::read_only_view`].
    pub fn read_only_index(&self) -> ocx_index::Index {
        self.index.read_only_view()
    }

    /// Returns the OCI client as an `Option`. `None` indicates offline mode.
    /// Callers that need to fail loudly when no client is available should use
    /// [`require_client`][Self::require_client] instead.
    pub fn client(&self) -> Option<&ocx_oci::Client> {
        self.client.as_ref()
    }

    /// Returns the OCI client, or `Err(OfflineMode)` when no client is
    /// configured. Use this at sites that genuinely need network access.
    pub fn require_client(&self) -> crate::Result<&ocx_oci::Client> {
        self.client.as_ref().ok_or(crate::Error::OfflineMode)
    }

    pub fn default_registry(&self) -> &str {
        &self.default_registry
    }

    pub fn is_offline(&self) -> bool {
        self.client.is_none()
    }

    /// The names `infos` were composed under, marked `no_patches`, so a launcher run from the
    /// composed environment matches patch rules by them.
    ///
    /// `None` without a patch tier: an environment without patches records no names.
    #[must_use]
    pub fn launch_identities(
        &self,
        infos: &[std::sync::Arc<ocx_package::install_info::InstallInfo>],
        no_patches: &std::collections::BTreeSet<String>,
    ) -> Option<ocx_package::launch::LaunchIdentities> {
        self.patch_tier_active().then_some(())?;
        Some(ocx_package::launch::LaunchIdentities::from_infos(infos).with_opt_out(no_patches))
    }

    /// The [`ocx_env::__OCX_ENV_STATE`] entry an exported environment carries, so a launcher run
    /// from it matches patch rules by the names `infos` composed under.
    ///
    /// The value is a fresh minimal state, never `inherited` itself: the inherited header's
    /// narrowing names, no home, empty policy, no applied records, empty scopes, this composition's
    /// identities owned [`ocx_config::exec_state::Owner::Inherited`], follow-cwd and a reset session.
    ///
    /// `None` without a patch tier, and for [`ExportDestination::RunningShell`] while `inherited`
    /// is readable: a fresh state would replace the hook's session records and claimed token.
    #[must_use]
    pub fn exec_state_entry(
        &self,
        infos: &[std::sync::Arc<ocx_package::install_info::InstallInfo>],
        no_patches: &std::collections::BTreeSet<String>,
        inherited: &ocx_config::exec_state::Inherited,
        destination: ExportDestination,
    ) -> Option<ocx_package::metadata::env::entry::Entry> {
        use ocx_config::exec_state::{ExecState, Inherited, Owner, Replay, encode};

        self.patch_tier_active().then_some(())?;
        if destination == ExportDestination::RunningShell && matches!(inherited, Inherited::Readable(_)) {
            return None;
        }
        let identities = ocx_package::launch::LaunchIdentities::from_infos(infos).with_opt_out(no_patches);
        let state = ExecState {
            narrowing: inherited.narrowing(),
            replay: Replay {
                launch_identities: identities.to_records(Owner::Inherited),
                ..Replay::default()
            },
            ..ExecState::default()
        };
        let encoded = encode(&state);
        if encoded.truncated != ocx_config::exec_state::Truncation::None {
            log::debug!("exported execution state shrank to {:?}", encoded.truncated);
        }
        Some(ocx_package::metadata::env::entry::Entry {
            key: ocx_env::__OCX_ENV_STATE.name.to_owned(),
            value: encoded.value?,
            kind: ocx_package::metadata::env::modifier::ModifierKind::Constant,
            separator: None,
            package: None,
        })
    }

    /// Builds an [`InstallInfo`] from a known **package root**, skipping identifier
    /// resolution (`ocx launcher exec <pkg-root>`, `ocx package test`). Reads
    /// `metadata.json`, `resolve.json` and `digest`; `${installPath}` resolves against
    /// `info.dir().content()`.
    ///
    /// `names` are what the package is known by: the first, pinned to the root's digest with
    /// its tag kept, is its identifier, the rest aliases patch rules also match. None mints a
    /// digest-only `file-url-mode/<hex>` placeholder.
    ///
    /// # Errors
    ///
    /// Returns an error if `pkg_root` does not exist or any of the required
    /// files are missing or malformed.
    pub async fn install_info_from_package_root(
        &self,
        pkg_root: &std::path::Path,
        names: &[ocx_oci::PackageRef],
    ) -> crate::Result<ocx_package::install_info::InstallInfo> {
        use ocx_package::install_info::InstallInfo;
        use ocx_store::file_structure::read_digest_file;

        let objects = &self.file_structure.packages;

        // `*_for_content` accepts either a `content/` path or a package root
        // (see `package_dir_for_content`), so the same helpers serve both the
        // install-symlink chase and the `launcher exec` pkg-root flow.
        let metadata_path = objects.metadata_for_content(pkg_root)?;
        let resolve_path = objects.resolve_for_content(pkg_root)?;
        // Centralize publish-time validation at consumption: every on-disk
        // metadata blob must clear `ValidMetadata::try_from` before flowing
        // into env resolution (see `tasks/common.rs::read_object_data`).
        // Catches stale or tampered metadata that predates current rules.
        let (metadata, resolved) = tasks::common::read_object_data(&metadata_path, &resolve_path).await?;

        // A PinnedIdentifier from the sibling `digest` file, used for dedup in
        // resolve_env. Without a name the synthetic repository is internal-only
        // (never persisted, never compared with real ones), so it carries the full digest
        // hex and two distinct pkg-roots can never collide on `(registry, repository)`.
        let digest_path = objects.digest_file_for_content(pkg_root)?;
        let digest = read_digest_file(&digest_path).await?;
        let base_id = match names.first() {
            Some(identity) => identity.clone_with_digest(digest),
            None => {
                let repo_name = format!("file-url-mode/{}", digest.hex());
                ocx_oci::PackageRef::new_registry(repo_name, &self.default_registry).clone_with_digest(digest)
            }
        };
        let pinned = ocx_oci::PinnedPackageRef::try_from(base_id)?;

        Ok(InstallInfo::new(
            pinned,
            metadata,
            resolved,
            ocx_store::file_structure::PackageDir {
                dir: pkg_root.to_path_buf(),
            },
        )
        .with_aliases(names.iter().skip(1).cloned().collect()))
    }

    /// Resolves environment entries for a package known only by its on-disk
    /// package-root path.
    ///
    /// Convenience wrapper around [`Self::install_info_from_package_root`] +
    /// [`Self::resolve_env`]. Returns the same `Vec<Entry>` shape as
    /// identifier mode so `ocx launcher exec <pkg-root>` has parity with
    /// `ocx exec <identifier>`.
    pub async fn resolve_env_from_package_root(
        &self,
        pkg_root: &std::path::Path,
        self_view: bool,
        scope: crate::tasks::resolve::EnvScope,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Vec<ocx_package::metadata::env::entry::Entry>> {
        let info = self.install_info_from_package_root(pkg_root, &[]).await?;
        self.resolve_env(&[std::sync::Arc::new(info)], self_view, scope, platform)
            .await
    }

    /// Boundary primitive for hook-style commands that must NOT contact any
    /// registry, regardless of the global `--remote` / `--offline` flags.
    ///
    /// The only index source is `local_index`, chain mode is forced to
    /// [`ocx_index::ChainMode::Offline`] and the client is `None`, so any use of it
    /// surfaces as `Error::OfflineMode` — the security boundary of
    /// `.claude/artifacts/adr_project_toolchain_config.md` §5B. The caller passes
    /// `local_index` because the manager's `Index` is type-erased, and reaching
    /// back through it would couple this primitive to `ChainedIndex` internals.
    pub fn offline_view(&self, local_index: ocx_index::LocalIndex) -> Self {
        // Attach the global blob store so a lock-pinned leaf manifest (cached in
        // `$OCX_HOME/blobs`, never the local index) resolves with zero network
        // (`adr_index_indirection.md` § "The object store holds dispatch objects
        // only"). Without it the global-toolchain and direnv exporters silently
        // omit every installed tool whose leaf is not in `o/`.
        let offline_index = ocx_index::Index::from_chained_with_content_store(
            local_index,
            Vec::new(),
            ocx_index::ChainMode::Offline,
            self.file_structure.blobs.clone(),
        )
        .with_blob_lookup(self.blob_lookup.clone());
        Self {
            file_structure: self.file_structure.clone(),
            index: offline_index,
            // A fetched root document is a network read, which this view never makes.
            index_sources: tasks::use_version::IndexSources::default(),
            client: None,
            default_registry: self.default_registry.clone(),
            progress: self.progress.clone(),
            // Kept: discovery already short-circuits on `is_offline()`, while the
            // local `build_site_patch_set` overlay MUST still run on offline
            // exporters (`ocx direnv export`, the global toolchain). Dropping it
            // silently skips required overlays there: an unavailable `required`
            // companion would fail open instead of closed.
            patches: self.patches.clone(),
            protection: self.protection.clone(),
            // Carry the snapshot through so offline env paths (direnv export,
            // global toolchain) still resolve frozen companion digests when a
            // snapshot is active.
            patch_snapshot: self.patch_snapshot.clone(),
            // The rule-set world composes offline from its pins just the same.
            patch_v2: self.patch_v2.clone(),
            // An offline view has no network route at all — the managed-config
            // fetch client is dropped along with the main client.
            managed_config_client: None,
            // Carry the effective index-store redirect so an offline view's
            // guaranteed-local lookups read the same home as the parent.
            index_store: self.index_store.clone(),
            // `offline_view` is a hook-command primitive (env export, global
            // toolchain) that never installs, so the auto-verify hook is never
            // reached; carry the config through unchanged for parity.
            auto_verify: self.auto_verify.clone(),
            activity: self.activity.clone(),
            installed: self.installed.clone(),
            blob_lookup: self.blob_lookup.clone(),
            chain_host: self.chain_host.clone(),
            document_auto_verify: self.document_auto_verify.clone(),
            reports_chain_sizes: self.reports_chain_sizes,
        }
    }

    /// A view of this manager whose resolution writes nothing into the
    /// permanent local index — every index lookup routes through
    /// [`ocx_index::Index::read_only_view`]. Content still warms the GC-able
    /// blob cache; the committed index is never grown. Used by
    /// `ocx package inspect` so a read-only look at a package leaves the index
    /// untouched. Everything else (client, blob store, patches) is shared with
    /// the parent unchanged.
    pub fn read_only_view(&self) -> Self {
        Self {
            index: self.index.read_only_view(),
            ..self.clone()
        }
    }
}
