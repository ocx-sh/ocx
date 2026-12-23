// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

#![recursion_limit = "512"]

//! Self-install: bootstrap, env shim files, managed RC blocks, profile detection.
//!
//! The install scripts and `ocx self update` (via [`SetupOptions::handoff`]) both hand off
//! to [`run`], so every surface is written by the new version's own code
//! (`.claude/artifacts/adr_self_setup.md`).

use std::path::{Path, PathBuf};

use crate::profiles::{DedicatedShell, HomeEnv, Host, ProfileKind, ProfileTarget, WindowsEnv};
use ocx_package_manager::PackageManager;
use ocx_store::file_structure::FileStructure;

pub mod bootstrap;
pub mod error;
pub mod profiles;
pub mod rc_block;
pub mod session_path;
pub mod shell_config;
pub mod shims;
#[cfg(test)]
mod tests_live_shell;
pub mod version_spec;

pub use bootstrap::{BootstrapOutcome, BootstrapStatus};
pub use session_path::{
    SessionPathError, SessionPathFormat, SessionPathOutcome, register_session_path, session_path_stores,
};
pub use version_spec::VersionSpec;

/// POSIX fence payload — sources the POSIX env shim.
// `${OCX_HOME:-…}`, never bare `$OCX_HOME`: `env.sh` is what exports it, so a fresh login
// shell would source `/env.sh` and fail on every start.
const POSIX_BODY: &str = r#"if [ -f "${OCX_HOME:-$HOME/.ocx}/env.sh" ]; then
    . "${OCX_HOME:-$HOME/.ocx}/env.sh"
fi"#;

/// POSIX fence payload on a Windows host — the store is `OCX_HOME`, else `$HOME/.ocx` when it holds
/// `env.sh`, else the profile's `.ocx`.
// `$HOME` is not the store under MSYS2 and Cygwin. Never exports `OCX_HOME`: a POSIX-form value
// would reach a native `ocx.exe` unconverted under Cygwin. Valid under `set -eu`: a missing
// `cygpath` leaves the store empty, and an empty store is never joined into a path.
const POSIX_BODY_WINDOWS: &str = r#"if [ -n "${OCX_HOME:-}" ]; then
    _ocx_home=$OCX_HOME
elif [ -n "${HOME:-}" ] && [ -f "$HOME/.ocx/env.sh" ]; then
    _ocx_home=$HOME/.ocx
elif [ -n "${USERPROFILE:-}" ]; then
    _ocx_home=$(cygpath -u "$USERPROFILE" 2>/dev/null) || _ocx_home=
    _ocx_home=${_ocx_home:+$_ocx_home/.ocx}
else
    _ocx_home=
fi
if [ -n "$_ocx_home" ] && [ -f "$_ocx_home/env.sh" ]; then
    . "$_ocx_home/env.sh"
fi
unset _ocx_home"#;

/// Elvish fence payload on a Windows host — no `HOME` and no external `test`.
// `path:is-regular` needs its own `use` here, which does not reach the `eval`-ed `env.elv`.
const ELVISH_BODY_WINDOWS: &str = r#"use path
var _ocx_home = (if (has-env OCX_HOME) { put $E:OCX_HOME } else { put $E:USERPROFILE/.ocx })
if (path:is-regular $_ocx_home/env.elv) {
    eval (slurp < $_ocx_home/env.elv)
}"#;

/// Elvish fence payload — slurps and evaluates the elvish env shim.
// Resolves the home without `OCX_HOME`, which `env.elv` sets; concatenation, not `path:join`,
// whose `use path` import does not reach the `eval`-ed scope.
const ELVISH_BODY: &str = r#"var _ocx_home = (if (has-env OCX_HOME) { put $E:OCX_HOME } else { put $E:HOME/.ocx })
if ?(test -f $_ocx_home/env.elv) {
    eval (slurp < $_ocx_home/env.elv)
}"#;

/// PowerShell fence payload.
// Resolves the home without `OCX_HOME`, which `env.ps1` sets; the `$HOME` fallback is needed
// because `$env:USERPROFILE` is null on non-Windows pwsh, which would never activate.
const POWERSHELL_BODY: &str = r#"$_ocxHome = if ($env:OCX_HOME) { $env:OCX_HOME } elseif ($env:USERPROFILE) { Join-Path $env:USERPROFILE '.ocx' } else { Join-Path $HOME '.ocx' }
$_ocxEnv = Join-Path $_ocxHome 'env.ps1'
if ([System.IO.File]::Exists($_ocxEnv)) { . $_ocxEnv }"#;

/// The POSIX fence payload for `host`.
fn posix_body(host: Host) -> &'static str {
    match host {
        Host::Unix | Host::MacOs => POSIX_BODY,
        Host::Windows => POSIX_BODY_WINDOWS,
    }
}

/// The elvish fence payload for `host`.
fn elvish_body(host: Host) -> &'static str {
    match host {
        Host::Unix | Host::MacOs => ELVISH_BODY,
        Host::Windows => ELVISH_BODY_WINDOWS,
    }
}

/// Options controlling a single `ocx self setup` run.
#[derive(Debug, Clone, Default)]
pub struct SetupOptions {
    /// Leave every shell profile and the session PATH alone; the shims are still written.
    pub no_modify_path: bool,
    /// Which shell profiles this run writes:
    ///
    /// - `None` — auto-detect the target set from the environment.
    /// - `Some(&[])` — write **no** profile block at all (`--no-profile`).
    /// - `Some(paths)` — write exactly those files.
    ///
    /// `Some(&[])` is not `no_modify_path`: the session-PATH arm still runs.
    pub profiles: Option<Vec<PathBuf>>,
    /// Report intended actions without writing any byte.
    pub dry_run: bool,
    /// Overwrite a managed RC block that carries user edits (dirty state).
    pub force: bool,
    /// This run is the child half of an `ocx self update` hand-off: it may heal a
    /// managed block but never introduce one. The parent states it, since a first-time
    /// setup is indistinguishable from inside [`run`].
    pub handoff: bool,
    /// Optional version spec — when `Some`, pins the bootstrap to a specific
    /// tag, digest, or `tag@digest` combination.
    pub version: Option<VersionSpec>,
    /// The already-resolved managed-config tier: `Some(ref)` adopts, `Some("")`
    /// clears, `None` leaves it untouched.
    pub managed_config: Option<String>,
}

impl SetupOptions {
    /// Whether the session-PATH arm (phases 0 and 3.5) runs; only `--no-modify-path` suppresses it.
    // The one decision site, or the preflight and the writer can disagree about which run writes.
    fn touches_session_path(&self) -> bool {
        !self.no_modify_path
    }
}

/// Per-profile result of applying the RC-block state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileOutcome {
    /// A fresh or upgraded managed block was written.
    Completed,
    /// The managed block was already current; nothing changed.
    NoOp,
    /// The managed block was edited by the user and left untouched (no `--force`).
    SkippedDirty,
    /// The profile could not be written (refused symlink or unwritable target) and was left untouched.
    SkippedUnwritable(Unwritable),
}

/// Why a profile was left untouched, and what ocx would have written, for the user to add by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwritable {
    /// Human-readable cause (permission denied, read-only filesystem, refused symlink).
    pub cause: String,
    /// The managed block for a fenced profile, the whole file content for a dedicated file.
    pub text: String,
}

/// True when a run wrote at least one managed block; feeds the reload hint.
pub fn profiles_changed(profiles: &[(PathBuf, ProfileOutcome)]) -> bool {
    profiles
        .iter()
        .any(|(_, outcome)| matches!(outcome, ProfileOutcome::Completed))
}

/// True when a session-PATH store was written this run; feeds the reload hint, since a
/// session PATH is read only at session start.
pub fn session_path_written(session_path: &[(PathBuf, SessionPathOutcome)]) -> bool {
    session_path
        .iter()
        .any(|(_, outcome)| *outcome == SessionPathOutcome::Written)
}

/// The macOS LaunchAgent plist when this run wrote it; feeds the note that macOS lists the agent as `sh`.
pub fn launch_agent_written(session_path: &[(PathBuf, SessionPathOutcome)]) -> Option<&Path> {
    session_path
        .iter()
        .find(|(path, outcome)| {
            *outcome == SessionPathOutcome::Written && path.ends_with(session_path::macos::PLIST_RELATIVE_PATH)
        })
        .map(|(path, _)| path.as_path())
}

/// True when a profile's managed fence carried user edits and was left untouched;
/// drives exit 81 and the `self update` `--force` advisory.
pub fn profiles_dirty(profiles: &[(PathBuf, ProfileOutcome)]) -> bool {
    profiles
        .iter()
        .any(|(_, outcome)| matches!(outcome, ProfileOutcome::SkippedDirty))
}

/// Aggregate result of an `ocx self setup` run.
#[derive(Debug, Clone)]
pub struct SetupOutcome {
    /// Self-install bootstrap outcome (the hard gate, run first).
    pub bootstrap: BootstrapOutcome,
    /// env.* shim files that were (re)written.
    pub shims_written: Vec<PathBuf>,
    /// Per-profile outcomes, in detection / override order.
    pub profiles: Vec<(PathBuf, ProfileOutcome)>,
    /// Windows execution-policy `Restricted` advisory, if applicable.
    pub exec_policy_warning: Option<String>,
    /// An `ocx` on `PATH` ahead of the directory the shim prepends.
    pub conflicting_ocx: Option<PathBuf>,
    /// Whether this run changed a shim, profile block or session-PATH store, so the
    /// CLI should say what to reload.
    pub reload_hint: bool,
    /// Result of adopting/clearing the `--managed-config` tier (phase 1.5).
    pub managed_config: ManagedConfigSetupOutcome,
    /// Per-store session-PATH outcomes; populated on every supported host, as
    /// [`SessionPathOutcome::SkippedOptOut`] under `--no-modify-path`.
    pub session_path: Vec<(PathBuf, SessionPathOutcome)>,
    /// Result of persisting an installer-exported `OCX_EXTRA_CA_CERTS` value
    /// into `config.toml` (phase 0.5).
    pub extra_ca_certs: ExtraCaCertsOutcome,
}

/// Outcome of phase 0.5: persisting an installer-exported `OCX_EXTRA_CA_CERTS` into home
/// `config.toml` as `extra_ca_certs_pem`, so it outlives the installer's temp file.
#[derive(Debug, Clone)]
pub enum ExtraCaCertsOutcome {
    /// `OCX_EXTRA_CA_CERTS` was unset or `""` — nothing to do, zero I/O.
    NotConfigured,
    /// The resolved value equals what `config.toml` already carries —
    /// compared as the parsed TOML string, not file bytes — so no write.
    Unchanged {
        /// Number of certificates the resolved bundle carries.
        certificates: usize,
    },
    /// The resolved, validated value was written.
    Persisted {
        /// Number of certificates the persisted bundle carries.
        certificates: usize,
    },
    /// `--dry-run`: a value resolved and validated, but nothing was written.
    WouldPersist {
        /// Number of certificates the resolved bundle carries.
        certificates: usize,
    },
    /// `OCX_EXTRA_CA_CERTS` was set but the pair is system-locked, so a home-tier value
    /// would be ignored; nothing was validated or written.
    SystemLocked,
}

/// Result of the managed-config adoption phase (1.5) inside `ocx self setup`.
#[derive(Debug, Clone)]
pub enum ManagedConfigSetupOutcome {
    /// No `--managed-config` flag/env/seed resolved — nothing to do.
    NotConfigured,
    /// The ref matches the existing seed and snapshot, and the re-sync produced no new
    /// content or was skipped (digest-pinned seed, no network, in-force pause).
    AlreadyAdopted {
        /// The existing snapshot's verified digest.
        digest: ocx_oci::Digest,
    },
    /// An already-adopted seed was re-synced and the registry served newer
    /// content: the snapshot was replaced in place, the fence untouched.
    Refreshed {
        /// The digest the snapshot carried before this run.
        from: ocx_oci::Digest,
        /// The newly persisted digest.
        to: ocx_oci::Digest,
    },
    /// The refresh of an adopted seed failed before any write; the snapshot is kept and
    /// the run exits 0. A snapshot-write failure is an error instead.
    RefreshUnavailable {
        /// The retained snapshot's digest — unchanged by the failed refresh.
        digest: ocx_oci::Digest,
        /// Why the refresh did not complete, with the error's whole `source()` chain.
        reason: String,
    },
    /// `--dry-run` against an already-adopted seed: a refresh would run, but
    /// nothing was fetched and nothing was written.
    WouldRefresh {
        /// The existing snapshot's digest.
        digest: ocx_oci::Digest,
    },
    /// A new or changed ref was adopted: synchronous fetch+persist succeeded
    /// before the fence was written.
    Adopted {
        /// The newly persisted manifest digest.
        digest: ocx_oci::Digest,
    },
    /// `--managed-config ""` cleared the fence and deleted the snapshot dir.
    Cleared,
    /// The `[managed]` fence carries user edits and `--force` was not passed (exit 81).
    Dirty,
    /// `--dry-run`: an adopt/re-adopt would run, but nothing was fetched or
    /// written.
    WouldAdopt,
}

/// Orchestrate a full `ocx self setup`: bootstrap, env shims, then the RC-block state machine per profile.
///
/// Phases 0 and 0.5 refuse before bootstrap, leaving the machine byte-identical. A failed
/// bootstrap writes no shim, since the shims would dangle without `current`.
///
/// # Errors
///
/// [`error::Error`] if bootstrap or a shim or profile write fails, or phase 0.5 refuses
/// `OCX_EXTRA_CA_CERTS`.
pub async fn run(
    options: &SetupOptions,
    config: &ocx_config::Config,
    manager: &PackageManager,
    file_structure: &FileStructure,
) -> Result<SetupOutcome, error::Error> {
    // ── Phase 0: session-PATH encoding preflight ──────────────────────────────
    // Ahead of every write, so a refused run leaves the machine byte-identical.
    if options.touches_session_path() {
        session_path::refuse_unencodable(&session_path_directories(file_structure))?;
    }

    // ── Phase 0.5: persist OCX_EXTRA_CA_CERTS ─────────────────────────────────
    // Before bootstrap, so a later fetch failure still leaves the CA persisted for the corp registry.
    let extra_ca_certs = persist_extra_ca_certs(
        &file_structure.locks,
        file_structure.root(),
        ocx_env::OCX_EXTRA_CA_CERTS.get().as_deref(),
        options.dry_run,
        config.extra_ca_certs_system_locked,
    )
    .await?;

    // ── Phase 1: bootstrap (hard gate, runs first) ────────────────────────────
    let bootstrap =
        bootstrap::ensure_self_installed(manager, file_structure, options.dry_run, options.version.as_ref()).await?;

    // ── Phase 1.5: managed-config adoption ────────────────────────────────────
    // Fetch and persist first, fence only on success (`adr_managed_config_tier.md` § Setup ordering).
    let managed_config = apply_managed_config(
        config,
        options.managed_config.as_deref(),
        options.dry_run,
        options.force,
        manager,
        file_structure,
    )
    .await
    .inspect_err(|_| {
        log::warn!(
            "ocx is installed in the home, but managed-config adoption failed; no shims or [managed] fence were \
             written; fix the source and run `ocx self setup` again"
        );
    })?;

    // ── Phase 1.6: refresh the global toolchain home ──────────────────────────
    // After phase 1 (the commit point): a failure here warns and never fails setup. Runs with and without
    // `--handoff`, since a render heals and never introduces (`adr_unified_launcher.md` § 8.1).
    if !options.dry_run
        && let Some(warning) = refresh_global_toolchain(manager).await
    {
        log::warn!("{warning}");
    }

    // ── Phase 2: env.* shims ─────────────────────────────────────────────────
    let ocx_home = file_structure.root();
    let shims_written = tokio::task::spawn_blocking({
        let ocx_home = ocx_home.to_path_buf();
        let dry_run = options.dry_run;
        move || shims::write_shims(&ocx_home, dry_run)
    })
    .await
    .map_err(|join| error::Error::Io {
        path: ocx_home.to_path_buf(),
        source: std::io::Error::other(join.to_string()),
    })??;

    // ── Phase 3: profile RC blocks (unless --no-modify-path) ──────────────────
    let profiles = apply_profile_phase(ocx_home, options).await?;

    // ── Phase 3.5: session PATH (unless --no-modify-path) ─────────────────────
    // The `?` is the encoding refusal only, already refused in phase 0; a write failure is `Failed` in `Ok`.
    let session_path = if !options.touches_session_path() {
        session_path::session_path_stores(ocx_home)
            .into_iter()
            .map(|store| (store, SessionPathOutcome::SkippedOptOut))
            .collect()
    } else {
        let directories = session_path_directories(file_structure);
        tokio::task::spawn_blocking({
            let ocx_home = ocx_home.to_path_buf();
            let dry_run = options.dry_run;
            move || session_path::register_session_path(&ocx_home, &directories, dry_run)
        })
        .await
        .map_err(|join| error::Error::Io {
            path: ocx_home.to_path_buf(),
            source: std::io::Error::other(join.to_string()),
        })??
    };

    // ── Phase 4: exec-policy probe (non-fatal advisory) ───────────────────────
    let exec_policy_warning = if profiles::execution_policy_is_restricted().await {
        Some(EXEC_POLICY_ADVISORY.to_string())
    } else {
        None
    };

    // ── Phase 5: best-effort conflicting-ocx scan (never fails setup) ─────────
    let conflicting_ocx = conflicting_ocx_on_path(file_structure).await;

    let reload_hint = !shims_written.is_empty() || profiles_changed(&profiles) || session_path_written(&session_path);

    Ok(SetupOutcome {
        bootstrap,
        shims_written,
        profiles,
        exec_policy_warning,
        conflicting_ocx,
        reload_hint,
        managed_config,
        session_path,
        extra_ca_certs,
    })
}

/// Phase 1.6 of [`run`]: render the global toolchain home when `$OCX_HOME/ocx.lock` exists, so a new
/// launcher generation reaches `active`. Returns the warning for a failed render, never an error.
async fn refresh_global_toolchain(manager: &PackageManager) -> Option<String> {
    match manager.render_global_home().await {
        Ok(_) => None,
        Err(error) => Some(format!("The global toolchain home was not refreshed: {error}")),
    }
}

/// Phase 0.5 of [`run`]: resolve `OCX_EXTRA_CA_CERTS` like the loader's env arm, validate it,
/// and persist it as root-level `extra_ca_certs_pem` in `<home>/config.toml`, dropping any
/// `extra_ca_certs` key. `home` is `file_structure.root()`, never `ConfigLoader::user_path()`.
///
/// # Errors
///
/// [`error::Error::ExtraCaCerts`] for a refused read or PEM; [`error::Error::ExtraCaCertsNotUtf8`]
/// for a non-UTF-8 bundle; [`error::Error::RenderedConfigTooLarge`] over the size ceiling;
/// [`error::Error::ConfigEdit`] for any other edit failure.
async fn persist_extra_ca_certs(
    locks_root: &Path,
    home: &Path,
    env_value: Option<&str>,
    dry_run: bool,
    system_locked: bool,
) -> Result<ExtraCaCertsOutcome, error::Error> {
    use ocx_config::edit::{self, EditError, EditOutcome};
    use ocx_config::tls::{from_env_value, parse_pem};

    const PEM_KEY: &str = "extra_ca_certs_pem";
    const PATH_KEY: &str = "extra_ca_certs";

    let Some(value) = env_value.filter(|value| !value.is_empty()) else {
        return Ok(ExtraCaCertsOutcome::NotConfigured);
    };
    // The loader ignores a home-tier pair when system-locked, so neither validate nor write.
    if system_locked {
        return Ok(ExtraCaCertsOutcome::SystemLocked);
    }
    let config_path = home.join("config.toml");
    let io_error = |source: std::io::Error| error::Error::Io {
        path: config_path.clone(),
        source,
    };

    // Read now, since the installer deletes its file on exit, and outside the edit so the config
    // lock is never held for it.
    let value = value.to_owned();
    let (pem, certificates) = tokio::task::spawn_blocking(move || -> Result<_, error::Error> {
        let (pem, origin) = from_env_value(&value)?;
        let certificates = parse_pem(&pem, &origin)?.len();
        // Validated before decoding: only persistence needs UTF-8, so it alone refuses a trusted bundle.
        let pem = String::from_utf8(pem).map_err(|error| error::Error::ExtraCaCertsNotUtf8 {
            bytes: error.as_bytes().len(),
        })?;
        Ok((pem, certificates))
    })
    .await
    .map_err(|join| io_error(std::io::Error::other(join.to_string())))??;

    let outcome = edit::edit(locks_root, &config_path, dry_run, move |document| {
        // Compares the parsed string, so a CRLF bundle whose `\r`s render escaped still matches.
        let already_persisted = document.get(PEM_KEY).and_then(toml_edit::Item::as_str) == Some(pem.as_str())
            && !document.contains_key(PATH_KEY);
        if already_persisted {
            return Ok(());
        }
        // Both keys at once make the file unloadable, so the path key goes.
        document.remove(PATH_KEY);
        document[PEM_KEY] = toml_edit::value(pem);
        Ok(())
    })
    .await
    .map_err(|error| match error {
        // Re-homed for its remedy; every other refusal reads best in the edit's own words.
        EditError::TooLarge { path, bytes } => error::Error::RenderedConfigTooLarge { path, bytes },
        other => error::Error::ConfigEdit(other),
    })?;

    Ok(match (outcome, dry_run) {
        (EditOutcome::Unchanged, _) => ExtraCaCertsOutcome::Unchanged { certificates },
        (EditOutcome::Written, true) => ExtraCaCertsOutcome::WouldPersist { certificates },
        (EditOutcome::Written, false) => ExtraCaCertsOutcome::Persisted { certificates },
    })
}

/// The two directories `ocx self setup` registers at session level, in PATH order.
pub fn session_path_directories(file_structure: &FileStructure) -> Vec<PathBuf> {
    // Toolchain bin first, or a global toolchain's pinned `ocx` renders but stays unreachable.
    // From `ToolchainStore::bin`, never a literal join, which would miss a layout move.
    vec![file_structure.toolchain.bin(), file_structure.ocx_install_bin_path()]
}

/// Adopt (or clear) the managed-config tier from an already-resolved value.
///
/// `Some("")` clears the fence and snapshot; `Some(ref)` fetches and persists, then writes the
/// fence. A refresh failing before any snapshot write keeps the snapshot
/// ([`ManagedConfigSetupOutcome::RefreshUnavailable`], exit 0). `dry_run` never writes or fetches.
///
/// # Errors
///
/// [`error::Error`] when the ref does not parse, a first fetch fails (no fence is written) or a
/// write fails; [`error::Error::ManagedConfigLocked`] (exit 78) to clear or redirect a locked tier.
pub async fn apply_managed_config(
    config: &ocx_config::Config,
    managed_config: Option<&str>,
    dry_run: bool,
    force: bool,
    manager: &PackageManager,
    file_structure: &FileStructure,
) -> Result<ManagedConfigSetupOutcome, error::Error> {
    use crate::rc_block;
    use ocx_config::managed::{ManagedConfig, check_locked_managed_override};
    use ocx_package_manager::ManagedConfigUpdateResult;

    let Some(flag_value) = managed_config else {
        return Ok(ManagedConfigSetupOutcome::NotConfigured);
    };

    // Re-checked here, or a direct library caller bypasses the system-tier lock the CLI enforces.
    check_locked_managed_override(config, flag_value)?;

    let config_path = file_structure.root().join("config.toml");
    // Decides the outcome only; the write re-reads under the edit lock, or an edit landing mid-fetch is lost.
    let content = read_to_string_or_empty(&config_path).await?;

    if flag_value.is_empty() {
        if dry_run {
            return Ok(ManagedConfigSetupOutcome::WouldAdopt);
        }
        return clear_managed_config(&config_path, file_structure).await;
    }

    let identifier = ocx_oci::OciIdentifier::parse_target(flag_value, ocx_oci::DEFAULT_REGISTRY).map_err(|source| {
        error::Error::InvalidManagedConfigSource {
            value: flag_value.to_string(),
            source,
        }
    })?;

    let managed = ManagedConfig {
        source: Some(identifier.to_string()),
        required: Some(ManagedConfig::DEFAULT_REQUIRED),
        refresh: Some(ManagedConfig::DEFAULT_REFRESH),
        interval: Some(ManagedConfig::DEFAULT_INTERVAL.to_string()),
        system_locked: false,
    };
    // Serialized, never `format!`-interpolated, or a crafted ref injects TOML (CWE-74).
    let body = format!(
        "[managed]\n{}",
        toml::to_string(&managed).expect("ManagedConfig has no float/map keys and always serializes")
    );

    let state = rc_block::classify(&content, &body, rc_block::MANAGED_LABEL);
    if state == rc_block::BlockState::Dirty && !force {
        return Ok(ManagedConfigSetupOutcome::Dirty);
    }
    // The only licence for the best-effort refresh below; `None` keeps first adopt and self-heal
    // hard-failing, or a `required = true` fence could be written with no snapshot behind it.
    let mut adopted: Option<ocx_config::managed::ManagedConfigSnapshot> = None;
    // A `config.v2` seed leaves no legacy snapshot: the stored chain is its proof of adoption.
    let mut chain_adopted: Option<ocx_oci::Digest> = None;
    if state == rc_block::BlockState::Current {
        // A `Current` fence alone is not proof: the snapshot may be gone or another source's.
        let snapshot =
            ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config()).await;
        match snapshot {
            Some(snapshot) if ocx_config::managed::snapshot_matches_source(&snapshot, &identifier) => {
                adopted = Some(snapshot);
            }
            _ => {
                chain_adopted = manager.adopted_chain_digest(&identifier.to_string()).await;
                if chain_adopted.is_none() {
                    log::info!("managed-config fence is current but the snapshot is absent or mismatched; re-syncing");
                }
            }
        }
    }

    if let Some(digest) = adopted.as_ref().map(|s| &s.digest).or(chain_adopted.as_ref()) {
        let paused = ocx_config::managed_config::read_pause(&file_structure.state.managed_config())
            .await
            .is_some();
        if let Some(reason) = refresh_skip_reason(&identifier, manager.can_fetch_managed_config(), paused) {
            log::debug!("managed-config refresh skipped ({reason})");
            return Ok(ManagedConfigSetupOutcome::AlreadyAdopted { digest: digest.clone() });
        }
        if dry_run {
            return Ok(ManagedConfigSetupOutcome::WouldRefresh { digest: digest.clone() });
        }
    }

    if dry_run {
        return Ok(ManagedConfigSetupOutcome::WouldAdopt);
    }

    // Fetch first, or a network blip leaves a `required = true` fence with no snapshot, bricking every command.
    let resolved = ocx_config::managed::ResolvedManagedConfig {
        source: identifier,
        required: ManagedConfig::DEFAULT_REQUIRED,
        refresh: ManagedConfig::DEFAULT_REFRESH,
        interval: ocx_config::refresh::parse_interval(ManagedConfig::DEFAULT_INTERVAL)
            .expect("DEFAULT_INTERVAL is always a valid interval"),
        system_required: false,
    };
    // A `config.v2` reference seeds the chain (a leaf, § 7.8); only a package reference takes the legacy fetch.
    // The host's own trust view when it has one: the fallback is the merged config, which holds no chain yet on first adopt.
    let (trust, running_version) = match manager.chain_host() {
        Some(host) => (host.trust.clone(), host.running_version.clone()),
        None => (
            ocx_package_manager::tasks::document_trust::TrustInputs::from_local_config(config.clone()),
            option_env!("__OCX_BUILD_VERSION")
                .unwrap_or(env!("CARGO_PKG_VERSION"))
                .to_owned(),
        ),
    };
    if let Some(digest) = manager
        .adopt_document_seed(resolved.clone(), trust, running_version)
        .await
        .map_err(error::Error::ManagedConfigSeed)?
    {
        write_managed_fence(&file_structure.locks, &config_path, &body, force).await?;
        return Ok(match chain_adopted {
            Some(from) if from == digest => ManagedConfigSetupOutcome::AlreadyAdopted { digest },
            Some(from) => ManagedConfigSetupOutcome::Refreshed { from, to: digest },
            None => ManagedConfigSetupOutcome::Adopted { digest },
        });
    }
    // The legacy fetch has no client offline; refuse like every other offline command rather than as a registry failure.
    if !manager.can_fetch_managed_config() {
        return Err(error::Error::ManagedConfigSeed(ocx_package_manager::Error::OfflineMode));
    }
    let result = match manager.update_managed_config(&resolved, None).await {
        Ok(result) => result,
        Err(error) => {
            // Best-effort only for errors proven to fire before any snapshot write.
            let pre_write_failure = matches!(
                &error,
                ocx_config::managed_config::ManagedConfigUpdateError::Fetch(_)
                    | ocx_config::managed_config::ManagedConfigUpdateError::SourceNotFound { .. }
                    | ocx_config::managed_config::ManagedConfigUpdateError::Persist(
                        ocx_config::managed_config::ManagedConfigPersistError::InvalidToml { .. }
                            | ocx_config::managed_config::ManagedConfigPersistError::ExtraCaCertsInvalid { .. }
                    )
            );
            // Never downgrade `SnapshotWriteFailed`: the new payload may already be live under the old provenance.
            let Some(previous) = adopted.filter(|_| pre_write_failure) else {
                return Err(error.into());
            };
            // The whole chain: this error never reaches `main`, and `Fetch` alone names no cause.
            let reason = ocx_util::error::render_chain(&error);
            log::warn!(
                "could not refresh the managed-config snapshot from '{}': {reason}; keeping the existing snapshot \
                 (run `ocx config update` to retry)",
                resolved.source
            );
            return Ok(ManagedConfigSetupOutcome::RefreshUnavailable {
                digest: previous.digest,
                reason,
            });
        }
    };

    write_managed_fence(&file_structure.locks, &config_path, &body, force).await?;

    Ok(match (adopted, result) {
        (Some(previous), ManagedConfigUpdateResult::Updated { digest }) => ManagedConfigSetupOutcome::Refreshed {
            from: previous.digest,
            to: digest,
        },
        (Some(_), ManagedConfigUpdateResult::AlreadyCurrent { digest }) => {
            ManagedConfigSetupOutcome::AlreadyAdopted { digest }
        }
        (
            None,
            ManagedConfigUpdateResult::Updated { digest } | ManagedConfigUpdateResult::AlreadyCurrent { digest },
        ) => ManagedConfigSetupOutcome::Adopted { digest },
    })
}

/// Writes the `[managed]` fence under the edit lock, never across a fetch, so a `[shell]` or extra-CA edit landing
/// meanwhile is kept.
async fn write_managed_fence(locks: &Path, config_path: &Path, body: &str, force: bool) -> Result<(), error::Error> {
    use crate::rc_block;
    let body = body.to_owned();
    ocx_config::edit::edit_text(locks, config_path, false, move |current| {
        let rewritten = rc_block::apply(current, &body, force, rc_block::MANAGED_LABEL)
            .map_err(|_| "the [managed] fence could not be rewritten")?;
        Ok(rewritten.unwrap_or_else(|| current.to_owned()))
    })
    .await?;
    Ok(())
}

/// Why a refresh of an **already-adopted** managed-config seed is skipped, or `None` if it must run.
// No `OCX_NO_CONFIG_REFRESH` (it gates only the background tick) and no `--frozen` (package tier only).
fn refresh_skip_reason(identifier: &ocx_oci::OciIdentifier, can_fetch: bool, paused: bool) -> Option<&'static str> {
    if identifier.digest().is_some() {
        return Some("digest-pinned");
    }
    if !can_fetch {
        return Some("cannot-fetch");
    }
    if paused {
        return Some("paused");
    }
    None
}

/// Clears the `--managed-config` tier: the `[managed]` fence and the whole snapshot directory.
async fn clear_managed_config(
    config_path: &Path,
    file_structure: &FileStructure,
) -> Result<ManagedConfigSetupOutcome, error::Error> {
    ocx_config::edit::edit_text(&file_structure.locks, config_path, false, |content| {
        Ok(crate::rc_block::remove_block(content, crate::rc_block::MANAGED_LABEL))
    })
    .await?;

    let managed_dir = file_structure.state.managed_config().dir();
    if ocx_util::fs::path_exists_lossy(&managed_dir).await {
        tokio::fs::remove_dir_all(&managed_dir)
            .await
            .map_err(|source| error::Error::Io {
                path: managed_dir,
                source,
            })?;
    }

    if ocx_env::OCX_MANAGED_CONFIG.get().is_some() {
        log::warn!(
            "OCX_MANAGED_CONFIG is still exported; it will re-activate the managed-config tier \
             on the next command unless unset"
        );
    }

    Ok(ManagedConfigSetupOutcome::Cleared)
}

/// Advisory for a `Restricted` execution policy, which leaves a `$PROFILE` fence inert.
const EXEC_POLICY_ADVISORY: &str =
    "run `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` to allow the profile to load";

/// Resolve the profile files this run should target, in write order.
///
/// `Some(overrides)`, including `Some(&[])` (no targets), skips detection; overrides are POSIX fences.
async fn resolve_targets(ocx_home: &Path, overrides: Option<&[PathBuf]>) -> Vec<ProfileTarget> {
    if overrides.is_some() {
        return compose_targets_on(Host::current(), &WindowsEnv::default(), ocx_home, overrides, None);
    }
    let windows = if Host::current() == Host::Windows {
        WindowsEnv::from_environment().await
    } else {
        WindowsEnv::default()
    };
    compose_targets_on(
        Host::current(),
        &windows,
        ocx_home,
        None,
        profiles::detect_powershell_profile().await,
    )
}

/// [`resolve_targets`] with the host snapshot and the PowerShell probe's answer (`None` when no host
/// answered) in hand.
fn compose_targets_on(
    host: Host,
    windows: &WindowsEnv,
    ocx_home: &Path,
    overrides: Option<&[PathBuf]>,
    powershell: Option<PathBuf>,
) -> Vec<ProfileTarget> {
    if let Some(overrides) = overrides {
        return overrides
            .iter()
            .map(|path| ProfileTarget {
                path: path.clone(),
                kind: ProfileKind::PosixFence,
            })
            .collect();
    }

    let home_env = home_env_from_environment(ocx_home);
    if host == Host::Windows {
        for home in profiles::unreached_posix_homes(&home_env, windows) {
            log::warn!(
                "{} is an MSYS2 or Cygwin home this run writes no rc file under; if that shell uses it as HOME, run `ocx self setup` inside it",
                home.display()
            );
        }
    }
    let mut targets = profiles::detect_targets_on(host, &home_env, windows);
    if let Some(profile) = powershell {
        targets.push(ProfileTarget {
            path: profile,
            kind: ProfileKind::PowerShellFence,
        });
    }
    targets
}

/// Apply the activation payload to one profile target.
///
/// `heal_only` heals an existing ocx-owned block or file but never introduces one, so an
/// update respects an original `--no-modify-path` install.
async fn apply_target(
    host: Host,
    ocx_home: &Path,
    target: &ProfileTarget,
    force: bool,
    heal_only: bool,
    dry_run: bool,
) -> Result<ProfileOutcome, error::Error> {
    match target.kind {
        ProfileKind::PosixFence => apply_fence(&target.path, posix_body(host), force, heal_only, dry_run).await,
        ProfileKind::ElvishFence => apply_fence(&target.path, elvish_body(host), force, heal_only, dry_run).await,
        ProfileKind::PowerShellFence => apply_fence(&target.path, POWERSHELL_BODY, force, heal_only, dry_run).await,
        ProfileKind::DedicatedFile(DedicatedShell::Fish) => {
            rewrite_dedicated(&target.path, &shims::fish_conf_body_on(host), heal_only, dry_run).await
        }
        ProfileKind::DedicatedFile(DedicatedShell::Nushell) => {
            let superseded = profiles::superseded_nushell_file(host, &home_env_from_environment(ocx_home));
            rewrite_nushell(&target.path, superseded.as_deref(), heal_only, dry_run).await
        }
    }
}

/// Phase 3 of [`run`]: apply the managed block to each profile target, in write order.
///
/// # Errors
///
/// Returns [`error::Error`] if a profile read or write fails.
async fn apply_profile_phase(
    ocx_home: &Path,
    options: &SetupOptions,
) -> Result<Vec<(PathBuf, ProfileOutcome)>, error::Error> {
    let targets = if options.no_modify_path {
        Vec::new()
    } else {
        resolve_targets(ocx_home, options.profiles.as_deref()).await
    };

    let mut profiles = Vec::with_capacity(targets.len());
    for target in targets {
        let outcome = apply_target(
            Host::current(),
            ocx_home,
            &target,
            options.force,
            options.handoff,
            options.dry_run,
        )
        .await?;
        profiles.push((target.path, outcome));
    }
    Ok(profiles)
}

/// Run the fence state machine against one profile file.
async fn apply_fence(
    path: &Path,
    body: &str,
    force: bool,
    heal_only: bool,
    dry_run: bool,
) -> Result<ProfileOutcome, error::Error> {
    let content = match read_to_string_or_empty(path).await {
        Ok(content) => content,
        Err(err) => {
            return Ok(ProfileOutcome::SkippedUnwritable(unwritable_or_error(
                err,
                &block_text(body)?,
            )?));
        }
    };
    let state = rc_block::classify(&content, body, rc_block::OCX_LABEL);

    if state == rc_block::BlockState::Dirty && !force {
        return Ok(ProfileOutcome::SkippedDirty);
    }

    if heal_only && state == rc_block::BlockState::Fresh {
        return Ok(ProfileOutcome::NoOp);
    }

    match rc_block::apply(&content, body, force, rc_block::OCX_LABEL)? {
        Some(new_content) => {
            if !dry_run && let Some(skipped) = publish_profile(path, &new_content, &block_text(body)?).await? {
                return Ok(ProfileOutcome::SkippedUnwritable(skipped));
            }
            Ok(ProfileOutcome::Completed)
        }
        None => Ok(ProfileOutcome::NoOp),
    }
}

/// Fully rewrite an ocx-owned dedicated-file target (fish/nushell) unless already current;
/// no `--force` bar, unlike the managed block inside a user's own RC file.
async fn rewrite_dedicated(
    path: &Path,
    body: &str,
    heal_only: bool,
    dry_run: bool,
) -> Result<ProfileOutcome, error::Error> {
    if heal_only && !ocx_util::fs::path_exists_lossy(path).await {
        return Ok(ProfileOutcome::NoOp);
    }
    let content = match read_to_string_or_empty(path).await {
        Ok(content) => content,
        Err(err) => return Ok(ProfileOutcome::SkippedUnwritable(unwritable_or_error(err, body)?)),
    };
    if content == body {
        return Ok(ProfileOutcome::NoOp);
    }
    if !dry_run && let Some(skipped) = publish_profile(path, body, body).await? {
        return Ok(ProfileOutcome::SkippedUnwritable(skipped));
    }
    Ok(ProfileOutcome::Completed)
}

/// Write the nushell file at `path` and remove the ocx-written one at `superseded`.
///
/// A file at `superseded` is an earlier opt-in, so a `heal_only` run writes the new one too.
async fn rewrite_nushell(
    path: &Path,
    superseded: Option<&Path>,
    heal_only: bool,
    dry_run: bool,
) -> Result<ProfileOutcome, error::Error> {
    let mut written_earlier = None;
    if let Some(file) = superseded {
        let content = tokio::fs::read_to_string(file).await.unwrap_or_default();
        let header = content.lines().next().unwrap_or_default().to_ascii_lowercase();
        written_earlier = header.contains("managed by ocx installer").then_some(file);
    }
    let heal_only = heal_only && written_earlier.is_none();
    let outcome = rewrite_dedicated(path, shims::nu_autoload_body(), heal_only, dry_run).await?;
    // The old file goes last: a refused write must leave the setup an older nushell still reads.
    if let Some(file) = written_earlier
        && !dry_run
        && !matches!(outcome, ProfileOutcome::SkippedUnwritable(_))
        && let Err(err) = tokio::fs::remove_file(file).await
    {
        log::warn!(
            "could not remove {}, which nushell no longer reads: {err}",
            file.display()
        );
    }
    Ok(outcome)
}

/// Read a profile file to a `String`; a missing file reads as empty.
async fn read_to_string_or_empty(path: &Path) -> Result<String, error::Error> {
    match tokio::fs::read_to_string(path).await {
        Ok(content) => Ok(content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(error::Error::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Publish `content` to a profile; a write the user's setup refuses comes back as the [`Unwritable`] to
/// report, any other failure as an error. `by_hand` is what the user would add themselves.
async fn publish_profile(path: &Path, content: &str, by_hand: &str) -> Result<Option<Unwritable>, error::Error> {
    match write_profile(path, content).await {
        Ok(()) => Ok(None),
        Err(err) => unwritable_or_error(err, by_hand).map(Some),
    }
}

/// The [`Unwritable`] to report for an I/O failure on a profile (read or write) the user's setup refuses,
/// any other failure as is.
fn unwritable_or_error(err: error::Error, by_hand: &str) -> Result<Unwritable, error::Error> {
    match err {
        error::Error::Io { source, path } => match unwritable_cause(&source) {
            Some(cause) => Ok(Unwritable {
                cause,
                text: by_hand.to_string(),
            }),
            None => Err(error::Error::Io { path, source }),
        },
        other => Err(other),
    }
}

/// The managed block for `body`, as it would sit in a profile.
fn block_text(body: &str) -> Result<String, error::Error> {
    Ok(rc_block::apply("", body, false, rc_block::OCX_LABEL)?.unwrap_or_else(|| body.to_string()))
}

/// Why a write failed in a way that leaves the profile for the user to edit, or `None` for a real failure.
fn unwritable_cause(err: &std::io::Error) -> Option<String> {
    if let Some(refusal) = ocx_util::fs::user_file_refusal(err) {
        return Some(refusal.to_string());
    }
    match err.kind() {
        std::io::ErrorKind::PermissionDenied => Some("permission denied".to_string()),
        std::io::ErrorKind::ReadOnlyFilesystem => Some("read-only filesystem".to_string()),
        _ => None,
    }
}

/// Atomically write `content` to a profile file, creating its parent directory.
async fn write_profile(path: &Path, content: &str) -> Result<(), error::Error> {
    let path = path.to_path_buf();
    let content = content.to_string();
    let join_path = path.clone();
    tokio::task::spawn_blocking(move || write_profile_blocking(&path, &content))
        .await
        .map_err(|join| error::Error::Io {
            path: join_path,
            source: std::io::Error::other(join.to_string()),
        })?
}

/// Blocking body of [`write_profile`].
fn write_profile_blocking(path: &Path, content: &str) -> Result<(), error::Error> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|source| error::Error::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    ocx_util::fs::replace_user_file(path, content.as_bytes(), ocx_util::fs::NewFileMode::UmaskDefault).map_err(
        |source| error::Error::Io {
            path: path.to_path_buf(),
            source,
        },
    )
}

/// Build a [`HomeEnv`] from the real process environment for profile detection.
fn home_env_from_environment(ocx_home: &Path) -> HomeEnv {
    let home = ocx_env::HOME
        .get()
        .map(PathBuf::from)
        .or_else(ocx_env::home_dir)
        .unwrap_or_else(|| ocx_home.to_path_buf());
    HomeEnv {
        home,
        zdotdir: ocx_env::ZDOTDIR.get().map(PathBuf::from),
        xdg_config_home: ocx_env::XDG_CONFIG_HOME.get().map(PathBuf::from),
        xdg_data_home: ocx_env::XDG_DATA_HOME.get().map(PathBuf::from),
        ocx_home: ocx_home.to_path_buf(),
        shell: ocx_env::SHELL.get(),
    }
}

/// Best-effort scan of `$PATH` for an `ocx` ahead of the shim's bin directory; `None` on any failure.
async fn conflicting_ocx_on_path(file_structure: &FileStructure) -> Option<PathBuf> {
    let shim_bin_dir = file_structure.ocx_install_bin_path();

    let path_var = ocx_env::PATH.get_raw()?;
    let executable = if cfg!(windows) { "ocx.exe" } else { "ocx" };

    for dir in std::env::split_paths(&path_var) {
        if dir == shim_bin_dir {
            return None;
        }
        let candidate = dir.join(executable);
        if ocx_util::fs::path_exists_lossy(&candidate).await {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`compose_targets_on`] for a unix host, as every unix run composes.
    fn compose_targets(
        ocx_home: &Path,
        overrides: Option<&[PathBuf]>,
        powershell: Option<PathBuf>,
    ) -> Vec<ProfileTarget> {
        compose_targets_on(Host::Unix, &WindowsEnv::default(), ocx_home, overrides, powershell)
    }

    /// Only the listed kinds and every refusal leave a profile for the user; anything else propagates.
    #[test]
    fn unwritable_cause_skips_only_refusals_and_permission_kinds() {
        use ocx_util::fs::UserFileRefusal;
        use std::io::{Error, ErrorKind};

        let skipped = [
            Error::from(ErrorKind::PermissionDenied),
            Error::from(ErrorKind::ReadOnlyFilesystem),
            Error::other(UserFileRefusal::DanglingSymlink),
            Error::other(UserFileRefusal::NotRegularFile),
            Error::other(UserFileRefusal::ForeignSymlink),
        ];
        for err in &skipped {
            assert!(unwritable_cause(err).is_some(), "{err:?} must skip");
        }
        for err in [Error::from(ErrorKind::StorageFull), Error::other("boom")] {
            assert_eq!(unwritable_cause(&err), None, "{err:?} must propagate");
        }
    }

    /// `Test-Path` globs `[`/`]` in `OCX_HOME`, so the profile block probes with .NET.
    #[test]
    fn the_powershell_profile_block_uses_no_test_path() {
        assert!(!POWERSHELL_BODY.contains("Test-Path"), "{POWERSHELL_BODY}");
        assert!(
            POWERSHELL_BODY.contains("[System.IO.File]::Exists($_ocxEnv)"),
            "{POWERSHELL_BODY}"
        );
    }

    /// Read a profile file back, for write-side assertions.
    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).expect("profile file present after write")
    }

    // ── the LaunchAgent note ─────────────────────────────────────────────────

    #[test]
    fn launch_agent_written_names_the_plist_a_run_wrote() {
        let plist = PathBuf::from("/Users/u/Library/LaunchAgents/sh.ocx.path.plist");
        let session_path = vec![(plist.clone(), SessionPathOutcome::Written)];

        assert_eq!(launch_agent_written(&session_path), Some(plist.as_path()));
    }

    #[test]
    fn launch_agent_written_is_none_for_an_unchanged_plist() {
        let session_path = vec![(
            PathBuf::from("/Users/u/Library/LaunchAgents/sh.ocx.path.plist"),
            SessionPathOutcome::Unchanged,
        )];

        assert_eq!(launch_agent_written(&session_path), None);
    }

    #[test]
    fn launch_agent_written_is_none_for_the_file_name_outside_launch_agents() {
        let session_path = vec![(PathBuf::from("/tmp/sh.ocx.path.plist"), SessionPathOutcome::Written)];

        assert_eq!(launch_agent_written(&session_path), None);
    }

    #[test]
    fn launch_agent_written_is_none_for_a_written_linux_store() {
        let session_path = vec![(
            PathBuf::from("/home/u/.config/environment.d/ocx.conf"),
            SessionPathOutcome::Written,
        )];

        assert_eq!(launch_agent_written(&session_path), None);
    }

    // ── C-060: the session-PATH directory order ──────────────────────────────

    /// C-060: `$OCX_HOME/toolchain/active/bin` leads, the install bin directory
    /// follows, and there are exactly those two.
    ///
    /// This is the **one** site that decides the order — the writers prepend
    /// the slice verbatim, so a swap here silently reorders the registry value,
    /// the `environment.d` line and the LaunchAgent script together. The
    /// per-writer tests assert their own file carries the slice in the order it
    /// was handed; none of them can see that the order handed over is wrong,
    /// which is why this assertion lives beside the decision rather than
    /// inside a writer.
    ///
    /// Asserted by index and by identity against
    /// [`FileStructure::ocx_install_bin_path`] — not by a spelled-out literal, which on
    /// Windows would drive-join and stop matching (`quality-rust.md`,
    /// "Cross-Platform Path Handling").
    #[test]
    fn the_session_path_directories_put_the_toolchain_bin_dir_ahead_of_the_install_one() {
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let directories = session_path_directories(&file_structure);

        assert_eq!(
            directories.len(),
            2,
            "exactly two directories are registered: {directories:?}"
        );
        assert_eq!(
            directories[0],
            home.path().join("toolchain").join("active").join("bin"),
            "the PATH-facing trampoline directory must lead, so a pinned `ocx` can win"
        );
        assert_eq!(
            directories[1],
            file_structure.ocx_install_bin_path(),
            "the installed ocx's own bin directory is the floor beneath it"
        );
        assert_ne!(
            directories[0], directories[1],
            "the two entries must be distinct, or the ordering assertion above is vacuous"
        );
    }

    // ── phase 1.6: global toolchain refresh ──────────────────────────────────

    fn plain_manager(root: &Path) -> PackageManager {
        let fs = FileStructure::with_root(root.to_path_buf());
        let local_index = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = ocx_index::Index::from_chained(local_index, vec![], ocx_index::ChainMode::Offline);
        PackageManager::new(fs, index, None, "localhost:5000")
    }

    const EMPTY_LOCK: &str = "[metadata]\nlock_version = 3\ndeclaration_hash_version = 1\ndeclaration_hash = \"sha256:0000000000000000000000000000000000000000000000000000000000000000\"\ngenerated_by = \"test\"\ngenerated_at = \"2026-01-01T00:00:00Z\"\n";

    /// With a lock present the global home is rendered: the v2 stamp exists and `active` names a
    /// `default-<16 hex>` directory. Dropping the phase call (mutation) reds the `run` path; this
    /// pins the step itself.
    #[tokio::test]
    async fn refresh_global_toolchain_renders_when_the_lock_exists() {
        let home = tempfile::TempDir::new().unwrap();
        std::fs::write(home.path().join("ocx.toml"), "").unwrap();
        std::fs::write(home.path().join("ocx.lock"), EMPTY_LOCK).unwrap();
        let manager = plain_manager(home.path());

        assert_eq!(refresh_global_toolchain(&manager).await, None);

        let stamp = manager.file_structure().state.global_render_stamp_v2_file();
        assert!(stamp.is_file(), "no v2 stamp at {}", stamp.display());
    }

    #[tokio::test]
    async fn refresh_global_toolchain_does_nothing_without_a_lock() {
        let home = tempfile::TempDir::new().unwrap();
        let manager = plain_manager(home.path());

        assert_eq!(refresh_global_toolchain(&manager).await, None);

        assert!(!manager.file_structure().state.global_render_stamp_v2_file().exists());
        assert!(!home.path().join("toolchain").exists());
    }

    #[tokio::test]
    async fn refresh_global_toolchain_turns_a_failed_render_into_a_warning() {
        let home = tempfile::TempDir::new().unwrap();
        // A lock with no `ocx.toml` beside it cannot render.
        std::fs::write(home.path().join("ocx.lock"), EMPTY_LOCK).unwrap();
        let manager = plain_manager(home.path());

        let warning = refresh_global_toolchain(&manager).await.expect("a warning");
        assert!(
            warning.starts_with("The global toolchain home was not refreshed"),
            "{warning}"
        );
    }

    // ── W3: `--managed-config <ref>` Current-fence snapshot gate ─────────────

    /// Builds a manager whose managed-config client serves the v2 package
    /// shape for `identifier` (stub transport, no network).
    fn manager_with_stub(root: &Path, identifier: &ocx_oci::PackageRef, config_toml: &str) -> PackageManager {
        let physical = ocx_oci::OciIdentifier::passthrough(identifier);
        let (client, _) = ocx_config::managed_config::test_support::stub_client_with_package(&physical, config_toml);
        let fs = FileStructure::with_root(root.to_path_buf());
        let local_index = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = ocx_index::Index::from_chained(local_index, vec![], ocx_index::ChainMode::Offline);
        PackageManager::new(fs, index, None, "localhost:5000").with_managed_config_client(Some(client))
    }

    /// W3 matrix — `Current` fence + missing snapshot: self-heals by
    /// re-fetching (outcome `Adopted`), fence untouched.
    #[tokio::test]
    async fn apply_managed_config_current_fence_missing_snapshot_self_heals() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let manager = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"healed\"\n");

        // First adopt writes fence + snapshot.
        let first = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &manager,
            &file_structure,
        )
        .await
        .expect("first adopt must succeed");
        assert!(matches!(first, ManagedConfigSetupOutcome::Adopted { .. }));
        let fence_before = read(&home.path().join("config.toml"));

        // Wipe the snapshot dir (restored $OCX_HOME scenario).
        std::fs::remove_dir_all(file_structure.state.managed_config().dir()).unwrap();

        let healed = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &manager,
            &file_structure,
        )
        .await
        .expect("re-run with a wiped snapshot must self-heal");
        assert!(
            matches!(healed, ManagedConfigSetupOutcome::Adopted { .. }),
            "a Current fence with a missing snapshot must re-fetch, got {healed:?}"
        );
        assert!(
            file_structure.state.managed_config().snapshot_file().exists(),
            "the snapshot must be re-persisted"
        );
        assert_eq!(
            read(&home.path().join("config.toml")),
            fence_before,
            "the fence itself is never rewritten by the self-heal"
        );
    }

    /// A system-locked tier rejects an explicit redirect or clear at the
    /// library boundary — a direct `apply_managed_config` caller cannot bypass
    /// the lock the CLI seam also enforces (swarm-review W2). The check fires
    /// before any store or filesystem access, so no fence is written.
    #[tokio::test]
    async fn apply_managed_config_rejects_locked_tier_override() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let locked_ref = "corp.example.com/ocx-config:user";
        let manager = manager_with_stub(
            home.path(),
            &ocx_oci::PackageRef::parse(locked_ref).unwrap(),
            "[registry]\ndefault = \"x\"\n",
        );
        let locked = ocx_config::Config {
            managed: Some(ocx_config::managed::ManagedConfig {
                source: Some(locked_ref.to_string()),
                system_locked: true,
                ..Default::default()
            }),
            ..Default::default()
        };

        // Redirect to a different source → rejected.
        let redirect = apply_managed_config(
            &locked,
            Some("corp.example.com/evil:v9"),
            false,
            false,
            &manager,
            &file_structure,
        )
        .await;
        assert!(
            matches!(redirect, Err(error::Error::ManagedConfigLocked(_))),
            "a locked tier must reject a redirect, got {redirect:?}"
        );

        // Clearing a locked tier → rejected.
        let clear = apply_managed_config(&locked, Some(""), false, false, &manager, &file_structure).await;
        assert!(
            matches!(clear, Err(error::Error::ManagedConfigLocked(_))),
            "a locked tier must reject a clear, got {clear:?}"
        );

        // Neither rejected call touched config.toml.
        assert!(
            !home.path().join("config.toml").exists(),
            "a rejected locked-tier override must not write the fence"
        );
    }

    /// W3 matrix — `Current` fence + cross-repository snapshot: gate treats it
    /// as absent, self-heals by re-fetching.
    #[tokio::test]
    async fn apply_managed_config_current_fence_mismatched_snapshot_self_heals() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let manager = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"healed\"\n");

        apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &manager,
            &file_structure,
        )
        .await
        .expect("first adopt must succeed");

        // Overwrite the snapshot with one recorded under a different repo
        // (metadata + payload sibling, so the gate sees a present-but-mismatched
        // snapshot rather than an absent one).
        let poisoned = serde_json::json!({
            "source": "other.example.com/poisoned-config:user",
            "digest": format!("sha256:{}", "d".repeat(64)),
            "fetched_at": "old",
        });
        std::fs::write(
            file_structure.state.managed_config().snapshot_file(),
            serde_json::to_vec(&poisoned).unwrap(),
        )
        .unwrap();
        std::fs::write(
            file_structure.state.managed_config().toml_file(),
            "[registry]\ndefault = \"poisoned\"\n",
        )
        .unwrap();

        let healed = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &manager,
            &file_structure,
        )
        .await
        .expect("re-run with a mismatched snapshot must self-heal");
        assert!(
            matches!(healed, ManagedConfigSetupOutcome::Adopted { .. }),
            "a Current fence with a cross-repo snapshot must re-fetch, got {healed:?}"
        );
        let snapshot = ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
            .await
            .expect("snapshot must exist after heal");
        assert_eq!(
            snapshot.source, reference,
            "the healed snapshot belongs to the seed source"
        );
    }

    // ── setup refresh: a Current fence + matching snapshot re-syncs ──────────

    /// Adopt `reference` against a stub serving `payload`, asserting the first
    /// run wrote the fence and the snapshot. Returns the persisted digest.
    async fn adopt(home: &Path, file_structure: &FileStructure, reference: &str, payload: &str) -> ocx_oci::Digest {
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let manager = manager_with_stub(home, &identifier, payload);
        let outcome = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &manager,
            file_structure,
        )
        .await
        .expect("first adopt must succeed");
        match outcome {
            ManagedConfigSetupOutcome::Adopted { digest } => digest,
            other => panic!("expected Adopted, got {other:?}"),
        }
    }

    /// A manager whose managed-config client serves a DIFFERENT repository, so
    /// every fetch for the seed under test resolves to `SourceNotFound` — the
    /// unit-test stand-in for an unreachable registry.
    fn manager_with_failing_fetch(root: &Path) -> PackageManager {
        let elsewhere = ocx_oci::PackageRef::parse("other.example.com/unrelated-config:v1").unwrap();
        manager_with_stub(root, &elsewhere, "[registry]\ndefault = \"unrelated\"\n")
    }

    /// The `Current` fence + matching snapshot path RE-SYNCS: setup reconciles
    /// the managed tier on every run, so a newer payload published under the
    /// same tag is picked up here (`Refreshed`, from != to) and the snapshot on
    /// disk carries the new content. Restoring the old early return reds this.
    #[tokio::test]
    async fn apply_managed_config_current_fence_matching_snapshot_refreshes() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;
        let fence_before = read(&home.path().join("config.toml"));

        // The operator republishes the same tag with new content.
        let republished = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"republished\"\n");
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &republished,
            &file_structure,
        )
        .await
        .expect("a re-run against newer content must succeed");

        match second {
            ManagedConfigSetupOutcome::Refreshed { from, to } => {
                assert_eq!(from, first_digest, "`from` is the digest the snapshot carried");
                assert_ne!(from, to, "a refresh to newer content must change the digest");
            }
            other => panic!("expected Refreshed, got {other:?}"),
        }

        let snapshot = ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
            .await
            .expect("the refreshed snapshot must be readable");
        assert!(
            snapshot.config.contains("republished"),
            "the persisted payload must be the newly published one, got {:?}",
            snapshot.config
        );
        assert_eq!(
            read(&home.path().join("config.toml")),
            fence_before,
            "the fence itself is never rewritten by a refresh"
        );
    }

    /// A re-run whose registry content is unchanged persists nothing and
    /// reports `AlreadyAdopted` with the same verified digest — now proven by
    /// a fetch rather than assumed from the fence.
    #[tokio::test]
    async fn apply_managed_config_rerun_same_content_stays_already_adopted() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let payload = "[registry]\ndefault = \"adopted\"\n";

        let first_digest = adopt(home.path(), &file_structure, reference, payload).await;
        let fetched_at_before =
            ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
                .await
                .expect("snapshot must exist after adopt")
                .fetched_at;

        let unchanged = manager_with_stub(home.path(), &identifier, payload);
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &unchanged,
            &file_structure,
        )
        .await
        .expect("re-run must succeed");
        match second {
            ManagedConfigSetupOutcome::AlreadyAdopted { digest } => {
                assert_eq!(digest, first_digest, "AlreadyAdopted carries the verified digest");
            }
            other => panic!("expected AlreadyAdopted, got {other:?}"),
        }

        assert_eq!(
            ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
                .await
                .expect("snapshot must survive")
                .fetched_at,
            fetched_at_before,
            "unchanged content must not re-persist the snapshot"
        );
    }

    /// A failed refresh BEHIND an identity-matching snapshot is best-effort:
    /// the snapshot is kept at its original digest, the fence is untouched, and
    /// the run succeeds with `RefreshUnavailable` (never `AlreadyAdopted` — a
    /// refresh that did not run must not look healthy).
    #[tokio::test]
    async fn apply_managed_config_refresh_failure_keeps_snapshot() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;

        let broken = manager_with_failing_fetch(home.path());
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &broken,
            &file_structure,
        )
        .await
        .expect("a failed refresh behind a matching snapshot must not fail the run");

        match second {
            ManagedConfigSetupOutcome::RefreshUnavailable { digest, reason } => {
                assert_eq!(digest, first_digest, "the retained snapshot's digest is reported");
                assert!(!reason.is_empty(), "the cause must be carried, got {reason:?}");
            }
            other => panic!("expected RefreshUnavailable, got {other:?}"),
        }

        let snapshot = ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
            .await
            .expect("the snapshot must survive a failed refresh");
        assert_eq!(snapshot.digest, first_digest, "the snapshot is kept, not replaced");
        assert!(snapshot.config.contains("adopted"), "the payload is kept verbatim");
    }

    /// A published payload that fails validation (`Persist(InvalidToml)`, or
    /// `Persist(ExtraCaCertsInvalid)` — a CA bundle this host cannot load,
    /// DX-20) is a pre-write fault — nothing on disk has moved — so behind a
    /// matching snapshot it stays best-effort, exactly like a fetch fault.
    #[tokio::test]
    async fn apply_managed_config_refresh_invalid_payload_stays_best_effort() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let unusable_pem = format!(
            "extra_ca_certs_pem = '''\n{}'''\n",
            ocx_test_support::pki::pem_block("CERTIFICATE", b"this is not DER at all")
        );
        for payload in ["not = [valid toml", unusable_pem.as_str()] {
            let home = tempfile::TempDir::new().unwrap();
            let reference = "corp.example.com/ocx-config:user";
            let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
            let file_structure = FileStructure::with_root(home.path().to_path_buf());

            let first_digest = adopt(
                home.path(),
                &file_structure,
                reference,
                "[registry]\ndefault = \"adopted\"\n",
            )
            .await;

            let invalid = manager_with_stub(home.path(), &identifier, payload);
            let second = apply_managed_config(
                &ocx_config::Config::default(),
                Some(reference),
                false,
                false,
                &invalid,
                &file_structure,
            )
            .await
            .expect("an invalid published payload must not fail a re-run behind a matching snapshot");
            assert!(
                matches!(second, ManagedConfigSetupOutcome::RefreshUnavailable { .. }),
                "expected RefreshUnavailable for {payload:?}, got {second:?}"
            );
            let snapshot =
                ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
                    .await
                    .expect("the snapshot must survive");
            assert_eq!(snapshot.digest, first_digest, "the snapshot is kept, not replaced");
        }
    }

    /// A snapshot-WRITE failure is never downgraded to `RefreshUnavailable`:
    /// the metadata write is a separate atomic rename after the payload
    /// rename, so a failure there can strand the new payload under the old
    /// provenance — claiming "kept the existing snapshot" would be false. The
    /// error propagates even behind a matching snapshot.
    #[cfg(unix)]
    #[tokio::test]
    async fn apply_managed_config_refresh_snapshot_write_failure_propagates() {
        use std::os::unix::fs::PermissionsExt as _;

        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;

        // Newer content forces a persist; a read-only snapshot dir makes the
        // write fail deterministically before anything moves.
        let newer = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"newer\"\n");
        let dir = file_structure.state.managed_config().dir();
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        perms.set_mode(0o555);
        std::fs::set_permissions(&dir, perms).unwrap();

        let result = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &newer,
            &file_structure,
        )
        .await;

        let mut restore = std::fs::metadata(&dir).unwrap().permissions();
        restore.set_mode(0o755);
        std::fs::set_permissions(&dir, restore).unwrap();

        assert!(
            result.is_err(),
            "a snapshot-write failure must propagate, got {result:?}"
        );
        let snapshot = ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
            .await
            .expect("the original snapshot is still present");
        assert_eq!(snapshot.digest, first_digest, "the original snapshot is untouched");
    }

    /// ADR "Setup ordering" invariant, guarded against an over-broad
    /// best-effort arm: a FIRST adopt whose fetch fails still hard-fails, and
    /// no `[managed]` fence is written — a `required = true` fence must never
    /// exist with no snapshot behind it.
    #[tokio::test]
    async fn apply_managed_config_first_adopt_fetch_failure_hard_fails_without_fence() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let broken = manager_with_failing_fetch(home.path());

        let result = apply_managed_config(
            &ocx_config::Config::default(),
            Some("corp.example.com/ocx-config:user"),
            false,
            false,
            &broken,
            &file_structure,
        )
        .await;

        assert!(
            result.is_err(),
            "a first adopt with no snapshot to fall back on must hard-fail, got {result:?}"
        );
        assert!(
            !home.path().join("config.toml").exists(),
            "a failed first adopt must not write the [managed] fence"
        );
        assert!(
            !file_structure.state.managed_config().snapshot_file().exists(),
            "a failed first adopt must not leave a snapshot"
        );
    }

    /// Self-heal sibling of the invariant above: a `Current` fence whose
    /// snapshot was wiped has no fallback either, so a failing fetch propagates
    /// instead of reporting `RefreshUnavailable`.
    #[tokio::test]
    async fn apply_managed_config_self_heal_fetch_failure_hard_fails() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;
        // Restored $OCX_HOME: fence current, snapshot gone.
        std::fs::remove_dir_all(file_structure.state.managed_config().dir()).unwrap();

        let broken = manager_with_failing_fetch(home.path());
        let result = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &broken,
            &file_structure,
        )
        .await;
        assert!(
            result.is_err(),
            "a self-heal with a wiped snapshot has no fallback and must hard-fail, got {result:?}"
        );
    }

    /// Offline (no managed-config client): the refresh is a deliberate skip,
    /// not a failure — `AlreadyAdopted`, never `RefreshUnavailable`, and no
    /// stderr warning.
    #[tokio::test]
    async fn apply_managed_config_offline_rerun_is_already_adopted() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;

        let offline = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"newer\"\n")
            .with_managed_config_client(None);
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &offline,
            &file_structure,
        )
        .await
        .expect("an offline re-run must succeed");
        match second {
            ManagedConfigSetupOutcome::AlreadyAdopted { digest } => assert_eq!(digest, first_digest),
            other => panic!("expected AlreadyAdopted, got {other:?}"),
        }
    }

    /// A digest-pinned seed is content-addressed and cannot drift, so the
    /// refresh is skipped even with a client present — proved by using a client
    /// that could only fail the fetch.
    #[tokio::test]
    async fn apply_managed_config_digest_pinned_seed_skips_refresh() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let payload = "[registry]\ndefault = \"pinned\"\n";
        // The stub's index digest does not depend on the identifier, so it can
        // be computed first and then baked into the pinned reference.
        let (_, index_digest) = ocx_config::managed_config::test_support::stub_client_with_package(
            &ocx_oci::OciIdentifier::parse_target("corp.example.com/ocx-config:user", ocx_oci::DEFAULT_REGISTRY)
                .unwrap(),
            payload,
        );
        let reference = format!("corp.example.com/ocx-config:user@{index_digest}");
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(home.path(), &file_structure, &reference, payload).await;

        let broken = manager_with_failing_fetch(home.path());
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(&reference),
            false,
            false,
            &broken,
            &file_structure,
        )
        .await
        .expect("a digest-pinned re-run must not fetch, so it cannot fail");
        match second {
            ManagedConfigSetupOutcome::AlreadyAdopted { digest } => assert_eq!(digest, first_digest),
            other => panic!("expected AlreadyAdopted, got {other:?}"),
        }
    }

    /// An in-force `ocx config update --pause` freezes the setup refresh too,
    /// and setup does NOT clear the pause (unlike `ocx config update`, setup is
    /// not an explicit fetch request).
    #[tokio::test]
    async fn apply_managed_config_pause_skips_refresh_and_keeps_pause() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;

        let pause =
            ocx_config::managed_config::ManagedConfigPause::for_duration(std::time::Duration::from_secs(3600), None);
        ocx_config::managed_config::write_pause(&file_structure.state.managed_config(), &pause)
            .await
            .unwrap();

        let republished = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"republished\"\n");
        let second = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            false,
            false,
            &republished,
            &file_structure,
        )
        .await
        .expect("a paused re-run must succeed");
        match second {
            ManagedConfigSetupOutcome::AlreadyAdopted { digest } => assert_eq!(digest, first_digest),
            other => panic!("expected AlreadyAdopted while paused, got {other:?}"),
        }
        assert!(
            ocx_config::managed_config::read_pause(&file_structure.state.managed_config())
                .await
                .is_some(),
            "setup must not clear the pause"
        );
    }

    /// `--dry-run` against an adopted seed never fetches: it reports
    /// `WouldRefresh` and leaves the snapshot exactly as it was.
    #[tokio::test]
    async fn apply_managed_config_dry_run_on_adopted_seed_would_refresh() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let reference = "corp.example.com/ocx-config:user";
        let identifier = ocx_oci::PackageRef::parse(reference).unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        let first_digest = adopt(
            home.path(),
            &file_structure,
            reference,
            "[registry]\ndefault = \"adopted\"\n",
        )
        .await;

        let republished = manager_with_stub(home.path(), &identifier, "[registry]\ndefault = \"republished\"\n");
        let outcome = apply_managed_config(
            &ocx_config::Config::default(),
            Some(reference),
            true,
            false,
            &republished,
            &file_structure,
        )
        .await
        .expect("a dry-run re-run must succeed");
        match outcome {
            ManagedConfigSetupOutcome::WouldRefresh { digest } => assert_eq!(digest, first_digest),
            other => panic!("expected WouldRefresh, got {other:?}"),
        }

        let snapshot = ocx_config::managed_config::read_managed_config_snapshot(&file_structure.state.managed_config())
            .await
            .expect("the snapshot must survive a dry run");
        assert_eq!(snapshot.digest, first_digest, "dry-run must not persist anything");
        assert!(
            snapshot.config.contains("adopted"),
            "dry-run must not fetch the new payload"
        );
    }

    /// Full 2^3 matrix of the pure skip decision, including its precedence:
    /// a digest pin outranks a missing client, which outranks a pause.
    #[test]
    fn refresh_skip_reason_matrix() {
        let floating =
            ocx_oci::OciIdentifier::parse_target("corp.example.com/ocx-config:user", ocx_oci::DEFAULT_REGISTRY)
                .unwrap();
        let pinned = ocx_oci::OciIdentifier::parse_target(
            &format!("corp.example.com/ocx-config:user@sha256:{}", "a".repeat(64)),
            ocx_oci::DEFAULT_REGISTRY,
        )
        .unwrap();

        // Not pinned.
        assert_eq!(refresh_skip_reason(&floating, true, false), None, "the refresh runs");
        assert_eq!(refresh_skip_reason(&floating, true, true), Some("paused"));
        assert_eq!(refresh_skip_reason(&floating, false, false), Some("cannot-fetch"));
        assert_eq!(
            refresh_skip_reason(&floating, false, true),
            Some("cannot-fetch"),
            "a missing client outranks a pause"
        );

        // Pinned — content-addressed, so it wins in every combination.
        for can_fetch in [true, false] {
            for paused in [true, false] {
                assert_eq!(
                    refresh_skip_reason(&pinned, can_fetch, paused),
                    Some("digest-pinned"),
                    "a digest pin outranks can_fetch={can_fetch} paused={paused}"
                );
            }
        }
    }

    // ── W5: `--managed-config ""` clear path ─────────────────────────────────

    /// The clear path removes both the `[managed]` fence from config.toml and
    /// the snapshot directory — no ghost tier survives.
    #[tokio::test]
    async fn clear_managed_config_removes_fence_and_snapshot_dir() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let config_path = home.path().join("config.toml");

        // A fenced [managed] block plus a user section outside the fence.
        let body = "[managed]\nsource = \"corp.example.com/ocx-config:user\"\n";
        let content = rc_block::apply(
            "[registry]\ndefault = \"keep.me\"\n\n",
            body,
            false,
            rc_block::MANAGED_LABEL,
        )
        .expect("apply infallible")
        .expect("fresh append produces content");
        std::fs::write(&config_path, &content).unwrap();

        // A snapshot dir with content.
        let managed_dir = file_structure.state.managed_config().dir();
        std::fs::create_dir_all(&managed_dir).unwrap();
        std::fs::write(managed_dir.join("snapshot.json"), b"{}").unwrap();

        let outcome = clear_managed_config(&config_path, &file_structure)
            .await
            .expect("clear must succeed");
        assert!(matches!(outcome, ManagedConfigSetupOutcome::Cleared));

        let after = read(&config_path);
        assert!(!after.contains("[managed]"), "the fence must be removed: {after:?}");
        assert!(after.contains("keep.me"), "content outside the fence survives");
        assert!(!managed_dir.exists(), "the snapshot directory must be deleted");
    }

    /// ocx#468 (review D1): the fence writers take the same `config-edit`
    /// lock the surgical writers do — a clear waits behind a held lock and
    /// lands once it is released. Same shape as `edit.rs`'s own proof.
    ///
    /// **Red-state**: write the fence through `write_profile` again (or key
    /// the lock differently) and the clear finishes inside the 50 ms.
    #[tokio::test(flavor = "multi_thread")]
    async fn clear_managed_config_waits_behind_the_config_edit_lock() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let config_path = home.path().join("config.toml");
        let content = rc_block::apply(
            "",
            "[managed]\nsource = \"corp.example.com/ocx-config:user\"\n",
            false,
            rc_block::MANAGED_LABEL,
        )
        .expect("apply infallible")
        .expect("fresh append produces content");
        std::fs::write(&config_path, &content).unwrap();
        let held = ocx_util::fs::lock_scoped(
            &file_structure.locks,
            "config-edit",
            home.path(),
            "config.toml",
            std::time::Duration::from_secs(5),
        )
        .await
        .unwrap();

        let task = tokio::spawn({
            let (config_path, file_structure) = (config_path.clone(), file_structure.clone());
            async move { clear_managed_config(&config_path, &file_structure).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            !task.is_finished(),
            "the clear must wait behind a held config-edit lock"
        );

        drop(held);
        let outcome = task.await.unwrap().expect("the clear lands once the lock is released");
        assert!(matches!(outcome, ManagedConfigSetupOutcome::Cleared));
        assert!(!read(&config_path).contains("[managed]"), "the fence must be removed");
    }

    /// Clearing when nothing exists (no fence, no dir) is a no-op success —
    /// idempotent clears never error.
    #[tokio::test]
    async fn clear_managed_config_is_idempotent_when_nothing_exists() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_MANAGED_CONFIG);
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let config_path = home.path().join("config.toml");

        let outcome = clear_managed_config(&config_path, &file_structure)
            .await
            .expect("an empty clear must succeed");
        assert!(matches!(outcome, ManagedConfigSetupOutcome::Cleared));
        assert!(!config_path.exists(), "no config.toml is created by a no-op clear");
    }

    /// W5: clearing while `OCX_MANAGED_CONFIG` is still exported succeeds and
    /// still removes the local state (the warn about the lingering env var is
    /// advisory, not a failure).
    #[tokio::test]
    async fn clear_managed_config_with_env_still_set_clears_and_succeeds() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::OCX_MANAGED_CONFIG, "corp.example.com/ocx-config:user");
        let home = tempfile::TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(home.path().to_path_buf());
        let config_path = home.path().join("config.toml");

        let managed_dir = file_structure.state.managed_config().dir();
        std::fs::create_dir_all(&managed_dir).unwrap();
        std::fs::write(managed_dir.join("snapshot.json"), b"{}").unwrap();

        let outcome = clear_managed_config(&config_path, &file_structure)
            .await
            .expect("clear with a lingering env override must still succeed");
        assert!(matches!(outcome, ManagedConfigSetupOutcome::Cleared));
        assert!(!managed_dir.exists(), "the snapshot directory must be deleted");
    }

    // ── fence body constants round-trip through rc_block ─────────────────────

    #[test]
    fn fence_bodies_round_trip_through_rc_block_apply() {
        // Each fence body, appended to a fresh file, must classify as Current on
        // a re-run — the orchestrator relies on this for idempotency (NoOp).
        for body in [POSIX_BODY, ELVISH_BODY, POWERSHELL_BODY] {
            let appended = rc_block::apply("", body, false, rc_block::OCX_LABEL)
                .expect("apply infallible")
                .expect("fresh append produces content");
            assert_eq!(
                rc_block::classify(&appended, body, rc_block::OCX_LABEL),
                rc_block::BlockState::Current,
                "re-classifying the freshly written block must be Current for body {body:?}"
            );
        }
    }

    // ── apply_fence state-machine outcomes ───────────────────────────────────

    #[tokio::test]
    async fn apply_fence_fresh_file_completes_and_writes_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);

        let written = read(&path);
        assert!(written.contains("# >>> ocx v1"));
        assert!(written.contains(POSIX_BODY));
    }

    #[tokio::test]
    async fn apply_fence_idempotent_rerun_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
        let first = read(&path);

        let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::NoOp);
        assert_eq!(read(&path), first, "an idempotent re-run must not change the file");
    }

    #[tokio::test]
    async fn apply_fence_dirty_block_without_force_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        // Seed a fence whose marker disagrees with the (user-edited) body.
        let marker = rc_block::canonical_hash(POSIX_BODY);
        let dirty = format!("# >>> ocx v1 {marker} >>>\n. \"$OCX_HOME/EDITED.sh\"\n# <<< ocx <<<\n");
        std::fs::write(&path, &dirty).unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::SkippedDirty);
        assert_eq!(
            read(&path),
            dirty,
            "a dirty block without --force must be left untouched"
        );
    }

    #[tokio::test]
    async fn apply_fence_dirty_block_with_force_is_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        let marker = rc_block::canonical_hash(POSIX_BODY);
        let dirty = format!("# >>> ocx v1 {marker} >>>\n. \"$OCX_HOME/EDITED.sh\"\n# <<< ocx <<<\n");
        std::fs::write(&path, &dirty).unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, true, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        let written = read(&path);
        assert!(
            written.contains(POSIX_BODY),
            "--force must rewrite the body to canonical"
        );
        assert!(!written.contains("EDITED.sh"), "the user edit must be replaced");
    }

    #[tokio::test]
    async fn apply_fence_leaves_an_old_begin_end_block_alone_and_appends_the_fence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        let old = "# BEGIN ocx\n. \"$HOME/.ocx/env.sh\"\n# END ocx\n";
        std::fs::write(&path, old).unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();

        assert_eq!(outcome, ProfileOutcome::Completed);
        let written = read(&path);
        assert!(written.starts_with(old), "the old block must stay byte-for-byte");
        assert!(written.contains("# >>> ocx v1"), "the current fence is appended");
    }

    #[tokio::test]
    async fn apply_fence_dry_run_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        let outcome = apply_fence(&path, POSIX_BODY, false, false, true).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert!(!path.exists(), "dry-run must not create the profile file");
    }

    // ── user-owned profile publish: symlinks, modes, unwritable targets ──────

    #[cfg(unix)]
    fn is_unwritable(outcome: &ProfileOutcome) -> bool {
        matches!(outcome, ProfileOutcome::SkippedUnwritable(_))
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_symlinked_profile_keeps_link_and_target_mode() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("dotfiles-bashrc");
        std::fs::write(&target, "export A=1\n").unwrap();
        set_mode(&target, 0o644);
        let link = dir.path().join(".bashrc");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let outcome = apply_fence(&link, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert_eq!(std::fs::read_link(&link).unwrap(), target, "the link must survive");
        assert!(read(&target).contains(POSIX_BODY), "the block lands in the target");
        assert_eq!(mode_of(&target), 0o644);

        let again = apply_fence(&link, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(again, ProfileOutcome::NoOp);
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_keeps_regular_profile_mode() {
        for mode in [0o644, 0o640, 0o755] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(".bashrc");
            std::fs::write(&path, "export A=1\n").unwrap();
            set_mode(&path, mode);

            let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
            assert_eq!(outcome, ProfileOutcome::Completed);
            assert_eq!(mode_of(&path), mode, "mode {mode:o} must be kept");
            assert!(read(&path).contains(POSIX_BODY));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_absent_profile_is_created_with_the_umask_default() {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("probe");
        std::fs::File::create(&probe).unwrap();
        let path = dir.path().join(".bashrc");

        apply_fence(&path, POSIX_BODY, false, false, false).await.unwrap();
        assert_eq!(mode_of(&path), mode_of(&probe));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_dangling_symlink_is_skipped_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("missing");
        let link = dir.path().join(".bashrc");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let outcome = apply_fence(&link, POSIX_BODY, false, false, false).await.unwrap();
        assert!(is_unwritable(&outcome), "got {outcome:?}");
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert!(!target.exists());
    }

    /// A symlink into a read-only directory; `None` when this process can write there anyway.
    #[cfg(unix)]
    fn link_into_read_only_dir(root: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let directory = root.join("locked");
        std::fs::create_dir(&directory).unwrap();
        let target = directory.join("bashrc");
        std::fs::write(&target, "export A=1\n").unwrap();
        let link = root.join(".bashrc");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        set_mode(&directory, 0o555);
        // The atomic publish creates a sibling temp file, so a writable directory defeats the fixture.
        if std::fs::File::create(directory.join(".probe")).is_ok() {
            set_mode(&directory, 0o755);
            eprintln!("skipped: this process can create files inside a 0o555 directory");
            return None;
        }
        Some((directory, target, link))
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_read_only_target_directory_is_skipped_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let Some((directory, target, link)) = link_into_read_only_dir(dir.path()) else {
            return;
        };
        let before = std::fs::read(&target).unwrap();

        let outcome = apply_fence(&link, POSIX_BODY, false, false, false).await;
        set_mode(&directory, 0o755);
        let outcome = outcome.unwrap();

        assert!(is_unwritable(&outcome), "got {outcome:?}");
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert_eq!(std::fs::read(&target).unwrap(), before);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_unreadable_profile_is_skipped_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        std::fs::write(&path, "export A=1\n").unwrap();
        set_mode(&path, 0o000);
        if std::fs::File::open(&path).is_ok() {
            eprintln!("skipped: this process can read a 0o000 file");
            return;
        }

        let outcome = apply_fence(&path, POSIX_BODY, false, false, false).await;
        set_mode(&path, 0o644);

        let ProfileOutcome::SkippedUnwritable(skipped) = outcome.unwrap() else {
            panic!("expected SkippedUnwritable");
        };
        assert!(skipped.text.contains(POSIX_BODY));
        assert_eq!(read(&path), "export A=1\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_skip_carries_the_block_to_add_by_hand() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".bashrc");
        std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();

        let ProfileOutcome::SkippedUnwritable(skipped) =
            apply_fence(&link, POSIX_BODY, false, false, false).await.unwrap()
        else {
            panic!("expected SkippedUnwritable");
        };
        assert!(skipped.text.contains("# >>> ocx v1"));
        assert!(skipped.text.contains(POSIX_BODY));
        assert!(!skipped.cause.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_dry_run_never_reports_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".bashrc");
        std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();

        let outcome = apply_fence(&link, POSIX_BODY, false, false, true).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
    }

    // Windows reports a directory at the path as access denied, so it is skipped there, not an error.
    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_directory_at_the_profile_path_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        std::fs::create_dir(&path).unwrap();

        assert!(apply_fence(&path, POSIX_BODY, false, false, false).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_fence_link_to_a_directory_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a-dir");
        std::fs::create_dir(&target).unwrap();
        let link = dir.path().join(".bashrc");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert!(apply_fence(&link, POSIX_BODY, false, false, false).await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rewrite_dedicated_symlinked_file_keeps_link() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("managed-ocx.fish");
        std::fs::write(&target, "stale\n").unwrap();
        set_mode(&target, 0o644);
        let link = dir.path().join("ocx.fish");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let body = shims::fish_conf_body();

        let outcome = rewrite_dedicated(&link, body, false, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert_eq!(read(&target), body);
        assert_eq!(mode_of(&target), 0o644);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rewrite_dedicated_dangling_symlink_is_skipped_with_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("ocx.fish");
        std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();
        let body = shims::fish_conf_body();

        let ProfileOutcome::SkippedUnwritable(skipped) = rewrite_dedicated(&link, body, false, false).await.unwrap()
        else {
            panic!("expected SkippedUnwritable");
        };
        assert_eq!(skipped.text, body);
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    }

    // ── heal-only mode (self update post-swap, Decision 4C) ──────────────────

    #[tokio::test]
    async fn apply_fence_heal_only_fresh_profile_is_noop() {
        // self update must never INTRODUCE a managed block: a profile with no ocx
        // footprint is left exactly as-is, so an original --no-modify-path install
        // stays untouched on update.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        std::fs::write(&path, "export PATH=/bin\n").unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, false, true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::NoOp);
        assert_eq!(
            read(&path),
            "export PATH=/bin\n",
            "heal-only must not add a block to a fresh profile"
        );
    }

    #[tokio::test]
    async fn apply_fence_heal_only_absent_profile_is_noop_and_uncreated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");

        let outcome = apply_fence(&path, POSIX_BODY, false, true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::NoOp);
        assert!(!path.exists(), "heal-only must not create an absent profile");
    }

    #[tokio::test]
    async fn apply_fence_heal_only_heals_drifted_block() {
        // A present, ocx-authored block whose body drifted from canonical (the
        // old pre-fix fence, marker matches its own stale body) is the
        // FormatUpgraded state — heal-only rewrites it to the guarded body. This
        // is the 0.3.7+ self-update heal path.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        let old_body = ". \"$OCX_HOME/env.sh\"";
        let marker = rc_block::canonical_hash(old_body);
        std::fs::write(&path, format!("# >>> ocx v1 {marker} >>>\n{old_body}\n# <<< ocx <<<\n")).unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, false, true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        let written = read(&path);
        assert!(
            written.contains(POSIX_BODY),
            "heal-only must rewrite a drifted block to the guarded body"
        );
        assert!(
            !written.contains(". \"$OCX_HOME/env.sh\""),
            "the old unguarded body must be replaced"
        );
    }

    #[tokio::test]
    async fn apply_fence_heal_only_dirty_block_stays_skipped() {
        // A user-edited block is never clobbered, even under heal-only (no force).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        let marker = rc_block::canonical_hash(POSIX_BODY);
        let dirty = format!("# >>> ocx v1 {marker} >>>\n{POSIX_BODY}\necho injected\n# <<< ocx <<<\n");
        std::fs::write(&path, &dirty).unwrap();

        let outcome = apply_fence(&path, POSIX_BODY, false, true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::SkippedDirty);
        assert_eq!(read(&path), dirty, "heal-only must not clobber a user-edited block");
    }

    #[tokio::test]
    async fn rewrite_dedicated_heal_only_absent_file_is_noop_and_uncreated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("conf.d").join("ocx.fish");

        let outcome = rewrite_dedicated(&path, shims::fish_conf_body(), true, false)
            .await
            .unwrap();
        assert_eq!(outcome, ProfileOutcome::NoOp);
        assert!(!path.exists(), "heal-only must not create an absent dedicated file");
    }

    #[tokio::test]
    async fn rewrite_dedicated_heal_only_refreshes_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ocx.fish");
        std::fs::write(&path, "# stale\n").unwrap();

        let outcome = rewrite_dedicated(&path, shims::fish_conf_body(), true, false)
            .await
            .unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert_eq!(
            read(&path),
            shims::fish_conf_body(),
            "heal-only refreshes a present, ocx-owned dedicated file"
        );
    }

    // ── phase 3: the profile tri-state and the hand-off guard ────────────────

    #[tokio::test]
    async fn empty_profile_list_writes_no_block_but_still_writes_shims() {
        // `--no-profile` is the narrow opt-out: no profile block anywhere, but
        // the env shims (phase 2) and the session PATH (phases 0 + 3.5) still
        // run. Routing it through the `--no-modify-path` arm would silently
        // widen it into "touch no PATH surface at all".
        let dir = tempfile::tempdir().unwrap();
        let options = SetupOptions {
            profiles: Some(Vec::new()),
            ..SetupOptions::default()
        };

        let outcomes = apply_profile_phase(dir.path(), &options).await.unwrap();
        assert!(
            outcomes.is_empty(),
            "an empty profile list resolves zero targets: {outcomes:?}"
        );

        assert!(
            options.touches_session_path(),
            "an empty profile list must not suppress the session-PATH arm — that is --no-modify-path's job"
        );
        let opted_out = SetupOptions {
            no_modify_path: true,
            ..SetupOptions::default()
        };
        assert!(
            !opted_out.touches_session_path(),
            "--no-modify-path does suppress it, or the assertion above is vacuous"
        );

        // Phase 2 reads no option at all, so the same home still gets its shims.
        let shims_written = shims::write_shims(dir.path(), false).unwrap();
        assert!(
            !shims_written.is_empty(),
            "the env shims are written whatever the profile list says"
        );
    }

    /// `None` is the third state: no overrides at all, so detection runs —
    /// exactly what an empty `Vec` used to mean before the list could say
    /// "none".
    ///
    /// Driven through [`compose_targets`] with the probe's answer supplied,
    /// rather than [`resolve_targets`] with a real one: spawning a PowerShell
    /// host cost a second of wall clock and made the appended target depend on
    /// whether the machine had `pwsh` — so on this one the append was asserted
    /// and on CI it was not. Supplying it pins the append everywhere.
    #[test]
    fn absent_profile_list_auto_detects() {
        let dir = tempfile::tempdir().unwrap();
        let probed = dir.path().join("Microsoft.PowerShell_profile.ps1");

        let detected = compose_targets(dir.path(), None, Some(probed.clone()));
        let expected = profiles::detect_targets(&home_env_from_environment(dir.path()));
        assert!(
            !expected.is_empty(),
            "detection always yields at least one target, or the comparison below is vacuous"
        );
        assert_eq!(
            detected.get(..expected.len()),
            Some(&expected[..]),
            "`None` must take the auto-detection path"
        );
        assert_eq!(
            detected.get(expected.len()..),
            Some(
                &[ProfileTarget {
                    path: probed.clone(),
                    kind: ProfileKind::PowerShellFence,
                }][..]
            ),
            "…and a PowerShell host that answered is appended to it, as a fence target"
        );
        assert_eq!(
            compose_targets(dir.path(), None, None),
            expected,
            "…while a host that did not answer appends nothing"
        );

        let none: Vec<PathBuf> = Vec::new();
        assert!(
            compose_targets(dir.path(), Some(none.as_slice()), Some(probed)).is_empty(),
            "…and `Some(&[])` must not, or the two states are indistinguishable — not even the \
             probed profile survives an explicit empty list"
        );
    }

    /// The probe runs for `None` and **only** for `None`: an override list is
    /// not a question about which shells are installed, and
    /// [`absent_profile_list_auto_detects`] drives the composition below the
    /// branch that decides it.
    #[tokio::test]
    async fn an_override_list_resolves_without_probing_for_a_shell_host() {
        let dir = tempfile::tempdir().unwrap();
        let named = dir.path().join("profile.sh");

        assert_eq!(
            resolve_targets(dir.path(), Some(std::slice::from_ref(&named))).await,
            vec![ProfileTarget {
                path: named,
                kind: ProfileKind::PosixFence,
            }],
            "an override list is taken verbatim, with no probed target appended"
        );
    }

    #[tokio::test]
    async fn handoff_heals_but_never_introduces() {
        // The Decision 4C guard, wired end-to-end through phase 3: an update
        // may repair the shell integration a user already opted into, and may
        // not hand shell integration to a machine that never asked (a CI runner
        // where ocx came from a package manager and was never set up).
        let dir = tempfile::tempdir().unwrap();

        let drifted = dir.path().join("drifted.sh");
        let old_body = ". \"$OCX_HOME/env.sh\"";
        let marker = rc_block::canonical_hash(old_body);
        std::fs::write(
            &drifted,
            format!("# >>> ocx v1 {marker} >>>\n{old_body}\n# <<< ocx <<<\n"),
        )
        .unwrap();

        let untouched = dir.path().join("untouched.sh");
        std::fs::write(&untouched, "export PATH=/bin\n").unwrap();

        let options = SetupOptions {
            profiles: Some(vec![drifted.clone(), untouched.clone()]),
            handoff: true,
            ..SetupOptions::default()
        };
        let outcomes = apply_profile_phase(dir.path(), &options).await.unwrap();

        assert_eq!(
            outcomes,
            vec![
                (drifted.clone(), ProfileOutcome::Completed),
                (untouched.clone(), ProfileOutcome::NoOp),
            ]
        );
        assert!(
            read(&drifted).contains(posix_body(Host::current())),
            "a present-but-drifted block still heals under --handoff"
        );
        assert_eq!(
            read(&untouched),
            "export PATH=/bin\n",
            "--handoff must leave a profile with no ocx footprint byte-identical"
        );
    }

    #[tokio::test]
    async fn handoff_false_still_introduces() {
        // The other half of the guard: an ordinary first-time `ocx self setup`
        // is what actually introduces the block, and the flag did not break it.
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("first-time.sh");
        std::fs::write(&profile, "export PATH=/bin\n").unwrap();

        let options = SetupOptions {
            profiles: Some(vec![profile.clone()]),
            handoff: false,
            ..SetupOptions::default()
        };
        let outcomes = apply_profile_phase(dir.path(), &options).await.unwrap();

        assert_eq!(outcomes, vec![(profile.clone(), ProfileOutcome::Completed)]);
        let written = read(&profile);
        assert!(
            written.starts_with("export PATH=/bin\n"),
            "the user's existing content is preserved"
        );
        assert!(written.contains("# >>> ocx v1"), "a first-time setup writes the fence");
        assert!(
            written.contains(posix_body(Host::current())),
            "…carrying the canonical body"
        );
    }

    // ── rewrite_dedicated (fish/nushell full-rewrite) ────────────────────────

    #[tokio::test]
    async fn rewrite_dedicated_writes_then_diff_gates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("conf.d").join("ocx.fish");
        let body = shims::fish_conf_body();

        let first = rewrite_dedicated(&path, body, false, false).await.unwrap();
        assert_eq!(first, ProfileOutcome::Completed);
        assert_eq!(
            read(&path),
            body,
            "the dedicated file is fully written with the canonical body"
        );

        let second = rewrite_dedicated(&path, body, false, false).await.unwrap();
        assert_eq!(second, ProfileOutcome::NoOp, "a byte-identical file is a no-op");
    }

    #[tokio::test]
    async fn rewrite_dedicated_dry_run_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ocx.nu");

        let outcome = rewrite_dedicated(&path, shims::nu_autoload_body(), false, true)
            .await
            .unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert!(!path.exists(), "dry-run must not create the dedicated file");
    }

    // ── rewrite_nushell (the file moves on macOS) ────────────────────────────

    /// An old and a new nushell file path under `dir`, the old one holding `content`.
    fn nushell_files(dir: &Path, content: &str) -> (PathBuf, PathBuf) {
        let old = dir.join("old").join("ocx.nu");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, content).unwrap();
        (old, dir.join("new").join("ocx.nu"))
    }

    #[tokio::test]
    async fn an_update_moves_the_nushell_file_an_earlier_setup_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = nushell_files(dir.path(), "# OCX shell environment - managed by ocx installer.\n");

        let planned = rewrite_nushell(&new, Some(&old), true, true).await.unwrap();
        assert_eq!(planned, ProfileOutcome::Completed);
        assert!(old.exists() && !new.exists(), "a dry run moves nothing");

        let outcome = rewrite_nushell(&new, Some(&old), true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::Completed);
        assert_eq!(read(&new), shims::nu_autoload_body());
        assert!(!old.exists(), "the file nushell no longer reads is gone");
    }

    #[tokio::test]
    async fn a_nushell_file_ocx_did_not_write_is_neither_moved_nor_an_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = nushell_files(dir.path(), "# mine\n");

        let outcome = rewrite_nushell(&new, Some(&old), true, false).await.unwrap();
        assert_eq!(outcome, ProfileOutcome::NoOp);
        assert!(!new.exists(), "an update must not introduce the file");

        rewrite_nushell(&new, Some(&old), false, false).await.unwrap();
        assert!(new.exists());
        assert_eq!(read(&old), "# mine\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refused_nushell_write_keeps_the_earlier_file() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = nushell_files(dir.path(), shims::nu_autoload_body());
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(dir.path().join("missing"), &new).unwrap();

        let outcome = rewrite_nushell(&new, Some(&old), false, false).await.unwrap();
        assert!(matches!(outcome, ProfileOutcome::SkippedUnwritable(_)), "{outcome:?}");
        assert!(old.exists());
    }

    // ── profiles_changed / profiles_dirty predicates ────────────────────────

    fn profile(outcome: ProfileOutcome) -> (PathBuf, ProfileOutcome) {
        (PathBuf::from("/home/u/.bashrc"), outcome)
    }

    #[test]
    fn profiles_changed_only_for_completed() {
        assert!(profiles_changed(&[profile(ProfileOutcome::Completed)]));
        assert!(!profiles_changed(&[profile(ProfileOutcome::NoOp)]));
        assert!(!profiles_changed(&[profile(ProfileOutcome::SkippedDirty)]));
        assert!(!profiles_changed(&[]));
    }

    #[test]
    fn profiles_dirty_only_for_skipped_dirty() {
        assert!(profiles_dirty(&[profile(ProfileOutcome::SkippedDirty)]));
        assert!(!profiles_dirty(&[profile(ProfileOutcome::Completed)]));
        assert!(!profiles_dirty(&[profile(ProfileOutcome::NoOp)]));
        assert!(!profiles_dirty(&[]));
    }

    #[test]
    fn profiles_predicates_scan_all_entries() {
        let mixed = [
            profile(ProfileOutcome::NoOp),
            profile(ProfileOutcome::Completed),
            profile(ProfileOutcome::SkippedDirty),
        ];
        assert!(profiles_changed(&mixed), "a Completed anywhere counts as changed");
        assert!(profiles_dirty(&mixed), "a SkippedDirty anywhere counts as dirty");
    }

    // ── home_env_from_environment ────────────────────────────────────────────

    #[test]
    fn home_env_falls_back_to_ocx_home_when_home_unset() {
        // We cannot mutate the process env safely under parallel tests, so this
        // only asserts the non-environment-derived field is wired correctly.
        let ocx_home = Path::new("/tmp/ocx-home");
        let env = home_env_from_environment(ocx_home);
        assert_eq!(env.ocx_home, ocx_home);
    }

    // ── persist_extra_ca_certs (phase 0.5, C-008, ocx#448) ──────────────────

    mod extra_ca {
        use super::*;
        use ocx_test_support::pki::{TestPki, mint_root, pem_block};

        /// Parsed root-level `extra_ca_certs_pem` of `<home>/config.toml`, or
        /// `None` when the file or the key is absent.
        fn persisted_pem(home: &Path) -> Option<String> {
            let text = std::fs::read_to_string(home.join("config.toml")).ok()?;
            let doc: toml::Value = toml::from_str(&text).expect("config.toml must stay parseable");
            doc.get("extra_ca_certs_pem")?.as_str().map(str::to_owned)
        }

        fn config_text(home: &Path) -> String {
            std::fs::read_to_string(home.join("config.toml")).expect("config.toml exists")
        }

        /// A pre-existing table, so "renders above the first `[table]`" is a
        /// real position and a surgical edit has something to preserve.
        const PRESEEDED: &str = "[registries.\"corp.example\"]\nindex = \"https://index.corp.example\"\n";

        /// C-008: env unset (`None`) and `""` are both "not configured" — a
        /// no-op with no file created.
        #[tokio::test]
        async fn extra_ca_persist_unset_or_empty_is_not_configured() {
            let dir = tempfile::tempdir().unwrap();
            for value in [None, Some("")] {
                let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), value, false, false)
                    .await
                    .expect("no-op");
                assert!(
                    matches!(outcome, ExtraCaCertsOutcome::NotConfigured),
                    "{value:?}: {outcome:?}"
                );
            }
            assert!(
                !dir.path().join("config.toml").exists(),
                "a no-op must not create config.toml"
            );
        }

        /// C-008 / D-5: a path value is read now and persisted INLINE as the
        /// root `extra_ca_certs_pem`, above a pre-existing table which survives.
        #[tokio::test]
        async fn extra_ca_persist_path_value_writes_inline_pem_at_root() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("config.toml"), PRESEEDED).unwrap();
            let pki = TestPki::mint();
            let ca_path = dir.path().join("corp-ca.pem");
            std::fs::write(&ca_path, pki.root_pem()).unwrap();

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), ca_path.to_str(), false, false)
                .await
                .expect("persists");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Persisted { certificates: 1 }),
                "{outcome:?}"
            );

            assert_eq!(persisted_pem(dir.path()).as_deref(), Some(pki.root_pem().as_str()));
            let text = config_text(dir.path());
            assert!(
                text.find("extra_ca_certs_pem").unwrap() < text.find("[registries").unwrap(),
                "root key must render above the first table:\n{text}"
            );
            assert!(
                !text.contains(ca_path.to_str().unwrap()),
                "the path is never persisted (D-5)"
            );
            let doc: toml::Value = toml::from_str(&text).unwrap();
            assert_eq!(
                doc["registries"]["corp.example"]["index"].as_str(),
                Some("https://index.corp.example"),
                "the pre-existing table survives the surgical edit"
            );
        }

        /// C-008 / D-4: inline PEM text (a value containing `-----BEGIN`) persists the
        /// same way; the file is created when absent.
        #[tokio::test]
        async fn extra_ca_persist_inline_value_creates_config_when_absent() {
            let dir = tempfile::tempdir().unwrap();
            let pki = TestPki::mint();
            let pem = pki.root_pem();

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), false, false)
                .await
                .expect("persists");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Persisted { certificates: 1 }),
                "{outcome:?}"
            );
            assert_eq!(persisted_pem(dir.path()).as_deref(), Some(pem.as_str()));
        }

        /// C-008: an identical re-run is `Unchanged` and rewrites nothing —
        /// byte-identical file.
        #[tokio::test]
        async fn extra_ca_persist_rerun_is_unchanged_and_byte_identical() {
            let dir = tempfile::tempdir().unwrap();
            let pem = TestPki::mint().root_pem();
            persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), false, false)
                .await
                .expect("first run persists");
            let first = std::fs::read(dir.path().join("config.toml")).unwrap();

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), false, false)
                .await
                .expect("re-run");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Unchanged { certificates: 1 }),
                "{outcome:?}"
            );
            assert_eq!(std::fs::read(dir.path().join("config.toml")).unwrap(), first);
        }

        /// C-008 edge case: a CRLF bundle persists (the TOML string carries
        /// escaped `\r`), and the second run compares PARSED strings, not file
        /// bytes — so the same CRLF value is `Unchanged`, not re-persisted.
        #[tokio::test]
        async fn extra_ca_persist_crlf_pem_rerun_compares_parsed_strings() {
            let dir = tempfile::tempdir().unwrap();
            let (_, root) = mint_root("CN=ocx-test-ca");
            let crlf = pem::encode_config(
                &pem::Pem::new("CERTIFICATE", root.as_slice()),
                pem::EncodeConfig::new().set_line_ending(pem::LineEnding::CRLF),
            );
            assert!(crlf.contains("\r\n"), "fixture must carry CRLF");

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&crlf), false, false)
                .await
                .expect("CRLF persists");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Persisted { certificates: 1 }),
                "{outcome:?}"
            );
            assert_eq!(
                persisted_pem(dir.path()).as_deref(),
                Some(crlf.as_str()),
                "CRLF round-trips"
            );
            let first = std::fs::read(dir.path().join("config.toml")).unwrap();

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&crlf), false, false)
                .await
                .expect("re-run");
            assert!(matches!(outcome, ExtraCaCertsOutcome::Unchanged { .. }), "{outcome:?}");
            assert_eq!(std::fs::read(dir.path().join("config.toml")).unwrap(), first);
        }

        /// ocx#469 (review D2): a value set under the system lock is reported
        /// `SystemLocked` and nothing is validated or written — not even the
        /// lock file — in either mode. The value is a private key on purpose:
        /// a validating path would refuse it, so the `Ok` proves the skip.
        #[tokio::test]
        async fn a_value_under_the_system_lock_is_reported_and_not_persisted() {
            let dir = tempfile::tempdir().unwrap();
            let key = pem_block("PRIVATE KEY", &TestPki::mint().leaf_key_pkcs8);

            for dry_run in [false, true] {
                let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&key), dry_run, true)
                    .await
                    .expect("a locked pair is an outcome, not a refusal");
                assert!(matches!(outcome, ExtraCaCertsOutcome::SystemLocked), "{outcome:?}");
            }
            assert!(
                !dir.path().join("config.toml").exists(),
                "nothing is written under the lock"
            );
            assert!(!dir.path().join("locks").exists(), "nothing is locked under the lock");
        }

        /// C-008 / C-009: `dry_run` reports `WouldPersist` and writes nothing;
        /// over an already-persisted identical value it reports `Unchanged`.
        #[tokio::test]
        async fn extra_ca_persist_dry_run_writes_nothing() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("config.toml"), PRESEEDED).unwrap();
            let pem = TestPki::mint().root_pem();

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), true, false)
                .await
                .expect("dry run");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::WouldPersist { certificates: 1 }),
                "{outcome:?}"
            );
            assert_eq!(
                config_text(dir.path()),
                PRESEEDED,
                "dry-run must leave config.toml byte-identical"
            );

            persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), false, false)
                .await
                .expect("real run");
            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), true, false)
                .await
                .expect("dry run over persisted");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Unchanged { certificates: 1 }),
                "{outcome:?}"
            );
        }

        /// C-008 (XOR): a root `extra_ca_certs` path key is removed when
        /// `extra_ca_certs_pem` is written — the loader refuses both together.
        #[tokio::test]
        async fn extra_ca_persist_removes_root_path_key() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(
                dir.path().join("config.toml"),
                format!("extra_ca_certs = \"/etc/ssl/old-corp.pem\"\n{PRESEEDED}"),
            )
            .unwrap();
            let pem = TestPki::mint().root_pem();

            persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&pem), false, false)
                .await
                .expect("persists");

            let doc: toml::Value = toml::from_str(&config_text(dir.path())).unwrap();
            assert!(
                doc.get("extra_ca_certs").is_none(),
                "the path key must be removed: {doc}"
            );
            assert_eq!(doc["extra_ca_certs_pem"].as_str(), Some(pem.as_str()));
        }

        /// C-008 / edge case: a two-root bundle persists whole, `certificates: 2`.
        #[tokio::test]
        async fn extra_ca_persist_two_root_bundle_counts_two() {
            let dir = tempfile::tempdir().unwrap();
            let (_, first) = mint_root("CN=ocx-test-ca-1");
            let (_, second) = mint_root("CN=ocx-test-ca-2");
            let bundle = format!(
                "{}{}",
                pem_block("CERTIFICATE", &first),
                pem_block("CERTIFICATE", &second)
            );

            let outcome = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&bundle), false, false)
                .await
                .expect("persists");
            assert!(
                matches!(outcome, ExtraCaCertsOutcome::Persisted { certificates: 2 }),
                "{outcome:?}"
            );
            assert_eq!(persisted_pem(dir.path()).as_deref(), Some(bundle.as_str()));
        }

        /// C-004 / C-008: a refused value (a `PRIVATE KEY` block) surfaces as
        /// `Error::ExtraCaCerts` BEFORE any write — the file is untouched.
        #[tokio::test]
        async fn extra_ca_persist_refused_value_writes_nothing() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("config.toml"), PRESEEDED).unwrap();
            let pki = TestPki::mint();
            let key = pem_block("PRIVATE KEY", &pki.leaf_key_pkcs8);

            match persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&key), false, false).await {
                Err(error::Error::ExtraCaCerts(ocx_config::tls::TlsError::NotACertificate { tag, .. })) => {
                    assert_eq!(tag, "PRIVATE KEY");
                }
                other => panic!("expected ExtraCaCerts(NotACertificate), got {other:?}"),
            }
            assert_eq!(
                config_text(dir.path()),
                PRESEEDED,
                "a refusal must leave config.toml byte-identical"
            );
        }

        /// C-008: a bundle that validates but is not UTF-8 (a Latin-1
        /// `subject=` label ahead of the block) cannot be a TOML string —
        /// refused as data (65) after validation, nothing written, and the
        /// message carries the byte count only (D-11).
        #[tokio::test]
        async fn extra_ca_persist_non_utf8_bundle_is_a_data_refusal_before_write() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("config.toml"), PRESEEDED).unwrap();
            let mut on_disk = b"subject=CN=corp caf\xe9\n".to_vec();
            on_disk.extend_from_slice(TestPki::mint().root_pem().as_bytes());
            let ca_path = dir.path().join("latin1-ca.pem");
            std::fs::write(&ca_path, &on_disk).unwrap();

            let error = persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), ca_path.to_str(), false, false)
                .await
                .expect_err("not UTF-8");
            match &error {
                error::Error::ExtraCaCertsNotUtf8 { bytes } => assert_eq!(*bytes, on_disk.len()),
                other => panic!("expected ExtraCaCertsNotUtf8, got {other:?}"),
            }
            assert!(
                !error.to_string().contains("caf"),
                "the bytes are never echoed: {error}"
            );
            assert!(
                error.to_string().contains("strip the non-UTF-8 label lines"),
                "the message names the remedy: {error}"
            );
            assert_eq!(
                config_text(dir.path()),
                PRESEEDED,
                "a refusal must leave config.toml byte-identical"
            );
        }

        /// C-008 / D-10: a path to a non-regular file is refused through the
        /// bounded read — `Unreadable`, nothing written, no hang.
        #[cfg(unix)]
        #[tokio::test]
        async fn extra_ca_persist_dev_zero_path_is_unreadable() {
            let dir = tempfile::tempdir().unwrap();
            match persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some("/dev/zero"), false, false).await {
                Err(error::Error::ExtraCaCerts(ocx_config::tls::TlsError::Unreadable { .. })) => {}
                other => panic!("expected ExtraCaCerts(Unreadable), got {other:?}"),
            }
            assert!(!dir.path().join("config.toml").exists());
        }

        /// C-008: a rendered document over `MAX_CONFIG_SIZE` is refused before
        /// any write. Positive control first — the same bundle persists into a
        /// small file — so the refusal is the rendered size, not the bundle's.
        #[tokio::test]
        async fn extra_ca_persist_oversize_rendered_config_is_refused_before_write() {
            use ocx_util::tls::MAX_EXTRA_CA_CERTS_BYTES;

            const MAX_CONFIG_SIZE: usize = ocx_config::loader::MAX_CONFIG_SIZE as usize;

            let mut bundle = String::new();
            let mut index = 0;
            while bundle.len() < MAX_EXTRA_CA_CERTS_BYTES - 2048 {
                let (_, root) = mint_root(&format!("CN=ocx-test-ca-{index}"));
                bundle.push_str(&pem_block("CERTIFICATE", &root));
                index += 1;
            }
            assert!(
                bundle.len() < MAX_EXTRA_CA_CERTS_BYTES,
                "fixture must sit under the value cap"
            );

            let control = tempfile::tempdir().unwrap();
            let outcome = persist_extra_ca_certs(
                &control.path().join("locks"),
                control.path(),
                Some(&bundle),
                false,
                false,
            )
            .await
            .expect("control persists");
            assert!(matches!(outcome, ExtraCaCertsOutcome::Persisted { .. }), "{outcome:?}");

            let dir = tempfile::tempdir().unwrap();
            let padding: String = std::iter::repeat_n(format!("# {}\n", "x".repeat(98)), 410).collect();
            let seeded = format!("{padding}{PRESEEDED}");
            assert!(
                seeded.len() < MAX_CONFIG_SIZE,
                "the seeded file must itself be loadable"
            );
            assert!(
                seeded.len() + bundle.len() > MAX_CONFIG_SIZE,
                "seeded + bundle must exceed the ceiling"
            );
            std::fs::write(dir.path().join("config.toml"), &seeded).unwrap();

            match persist_extra_ca_certs(&dir.path().join("locks"), dir.path(), Some(&bundle), false, false).await {
                Err(error @ error::Error::RenderedConfigTooLarge { .. }) => {
                    let error::Error::RenderedConfigTooLarge { path, bytes } = &error else {
                        unreachable!()
                    };
                    assert_eq!(*path, dir.path().join("config.toml"));
                    assert!(
                        *bytes > MAX_CONFIG_SIZE,
                        "reported size {bytes} must exceed the ceiling"
                    );
                    // The message names the bound and a remedy (review r1).
                    let rendered = error.to_string();
                    assert!(
                        rendered.contains(&format!("would leave {} at {bytes} bytes", path.display())),
                        "{rendered}"
                    );
                    assert!(
                        rendered.contains(&format!("over the {MAX_CONFIG_SIZE}-byte config limit")),
                        "{rendered}"
                    );
                    assert!(rendered.contains("extra_ca_certs = \"<path>\""), "{rendered}");
                }
                other => panic!("expected RenderedConfigTooLarge, got {other:?}"),
            }
            assert_eq!(
                config_text(dir.path()),
                seeded,
                "a refusal must leave config.toml byte-identical"
            );
        }
    }

    // ── Windows host fences ──────────────────────────────────────────────────

    /// A user's own rc files carry these bytes; a unix run must never rewrite them.
    #[test]
    fn unix_fence_bodies_are_byte_identical_to_the_historical_text() {
        assert_eq!(
            posix_body(Host::Unix),
            "if [ -f \"${OCX_HOME:-$HOME/.ocx}/env.sh\" ]; then\n    . \"${OCX_HOME:-$HOME/.ocx}/env.sh\"\nfi"
        );
        assert_eq!(
            elvish_body(Host::Unix),
            "var _ocx_home = (if (has-env OCX_HOME) { put $E:OCX_HOME } else { put $E:HOME/.ocx })\n\
             if ?(test -f $_ocx_home/env.elv) {\n    eval (slurp < $_ocx_home/env.elv)\n}"
        );
    }

    #[test]
    fn windows_posix_fence_resolves_the_store_in_three_steps_without_exporting_it() {
        let body = posix_body(Host::Windows);
        let positions: Vec<usize> = [
            r#"[ -n "${OCX_HOME:-}" ]"#,
            r#"[ -f "$HOME/.ocx/env.sh" ]"#,
            r#"cygpath -u "$USERPROFILE""#,
        ]
        .iter()
        .map(|step| body.find(step).unwrap_or_else(|| panic!("{step} missing in {body}")))
        .collect();
        assert!(positions.is_sorted(), "steps out of order: {body}");
        assert!(!body.contains("export"), "{body}");
        assert!(
            body.ends_with("unset _ocx_home"),
            "the private variable must not leak into the user's shell"
        );
    }

    #[test]
    fn windows_elvish_fence_needs_no_home_and_no_external_test() {
        let body = elvish_body(Host::Windows);
        assert!(
            body.contains("$E:USERPROFILE/.ocx") && body.contains("path:is-regular"),
            "{body}"
        );
        assert!(!body.contains("test -f") && !body.contains("$E:HOME"), "{body}");
    }

    /// A block an older ocx wrote is ocx-authored, so a Windows run rewrites it once and then leaves it.
    #[tokio::test]
    async fn an_old_fence_heals_to_the_windows_body_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".bashrc");
        let marker = rc_block::canonical_hash(POSIX_BODY);
        std::fs::write(
            &path,
            format!("export A=1\n# >>> ocx v1 {marker} >>>\n{POSIX_BODY}\n# <<< ocx <<<\n"),
        )
        .unwrap();
        let windows = posix_body(Host::Windows);

        let first = apply_fence(&path, windows, false, false, false).await.unwrap();
        assert_eq!(first, ProfileOutcome::Completed);
        let healed = read(&path);
        assert!(healed.contains(windows) && !healed.contains(POSIX_BODY), "{healed}");
        assert!(healed.starts_with("export A=1\n"), "user lines stay: {healed}");

        let second = apply_fence(&path, windows, false, false, false).await.unwrap();
        assert_eq!(second, ProfileOutcome::NoOp);
        assert_eq!(read(&path), healed);
    }

    #[tokio::test]
    async fn an_old_fish_conf_heals_to_the_windows_body_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ocx.fish");
        std::fs::write(&path, shims::fish_conf_body()).unwrap();
        let windows = shims::fish_conf_body_on(Host::Windows);

        assert_eq!(
            rewrite_dedicated(&path, &windows, false, false).await.unwrap(),
            ProfileOutcome::Completed
        );
        assert_eq!(read(&path), windows);
        assert_eq!(
            rewrite_dedicated(&path, &windows, false, false).await.unwrap(),
            ProfileOutcome::NoOp
        );
    }

    // ── live: the Windows fence and shim find the store ──────────────────────

    /// How the stand-in `cygpath` behaves.
    #[cfg(unix)]
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Cygpath {
        Absent,
        Answers,
        PrintsNothing,
    }

    /// One run of the Windows fence under `set -eu`, with a stand-in `ocx` at `store`.
    #[cfg(unix)]
    struct FenceCase<'a> {
        store: &'a Path,
        profile: &'a Path,
        home: Option<&'a Path>,
        ocx_home: Option<&'a Path>,
        userprofile: bool,
        cygpath: Cygpath,
        /// Source `env.sh` itself (from the store) instead of the profile fence.
        direct: bool,
    }

    #[cfg(unix)]
    struct FenceRun {
        store_found: bool,
        exported_ocx_home: usize,
        leaked: String,
        trace: String,
    }

    /// Source the Windows fence in `shell -eu` with a stand-in `cygpath` and a stand-in `ocx`.
    #[cfg(unix)]
    fn run_windows_fence(shell: &str, case: &FenceCase<'_>) -> Option<FenceRun> {
        let bin_dir = case.store.join("symlinks/ocx.sh/ocx/cli/current/content/bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let fake_ocx = bin_dir.join("ocx");
        std::fs::write(&fake_ocx, "#!/bin/sh\necho STORE_FOUND=1\n").unwrap();
        ocx_test_support::fs::make_executable(&fake_ocx);
        shims::write_shims_for(Host::Windows, case.store, false).unwrap();

        let tools = tempfile::tempdir().unwrap();
        let answer = match case.cygpath {
            Cygpath::Absent => None,
            Cygpath::Answers => Some(format!("printf '%s' '{}'", case.profile.display())),
            Cygpath::PrintsNothing => Some("exit 0".to_string()),
        };
        if let Some(answer) = answer {
            let cygpath = tools.path().join("cygpath");
            std::fs::write(&cygpath, format!("#!/bin/sh\n{answer}\n")).unwrap();
            ocx_test_support::fs::make_executable(&cygpath);
        }

        let sourced = if case.direct {
            format!(". '{}'", case.store.join("env.sh").display())
        } else {
            posix_body(Host::Windows).to_string()
        };
        let script = format!(
            "{sourced}\nprintf '%s|%s|%s' \"${{STORE_FOUND:-no}}\" \"$(env | grep -c '^OCX_HOME=')\" \
             \"${{_ocx_home+h}}${{_ocx_bin+b}}${{_ocx_shell+s}}${{_ocx_interactive+i}}\""
        );
        let path = format!("{}:/usr/bin:/bin", tools.path().display());
        let mut env: Vec<(&str, &std::ffi::OsStr)> = vec![("PATH", path.as_ref())];
        if case.userprofile {
            env.push(("USERPROFILE", r"C:\Users\u".as_ref()));
        }
        // An absent HOME makes zsh read the real one from passwd, so "no home" is spelled empty.
        env.push(("HOME", case.home.map_or(std::ffi::OsStr::new(""), Path::as_os_str)));
        if let Some(ocx_home) = case.ocx_home {
            env.push(("OCX_HOME", ocx_home.as_os_str()));
        }
        // `-x` traces every test and source, so a path under `/` shows up in `stderr`.
        let ran = tests_live_shell::run(
            shell,
            &["-eux".as_ref(), "-c".as_ref(), script.as_ref()],
            &env,
            tools.path(),
        )?;
        let allowed: Vec<String> = [Some(case.store), Some(case.profile), case.home, case.ocx_home]
            .into_iter()
            .flatten()
            .map(|path| path.display().to_string())
            .collect();
        for line in ran.stderr.lines().filter(|line| line.contains("env.sh")) {
            assert!(
                allowed.iter().any(|prefix| line.contains(prefix.as_str())),
                "{shell} sourced a file outside the test directories: {line}"
            );
        }
        let mut fields = ran.stdout.splitn(3, '|');
        let found = fields.next().expect("marker");
        let exported = fields.next().expect("count");
        let leaked = fields.next().expect("leak").to_string();
        Some(FenceRun {
            store_found: found == "1",
            exported_ocx_home: exported.trim().parse().expect("count"),
            leaked,
            trace: ran.stderr,
        })
    }

    /// Run `case` under `sh`, `bash` and `zsh`, whichever are installed; `sh` always is.
    #[cfg(unix)]
    fn for_each_fence_shell(case: &FenceCase<'_>, expect: impl Fn(&str, &FenceRun)) {
        let mut ran_sh = false;
        for shell in ["sh", "bash", "zsh"] {
            if let Some(run) = run_windows_fence(shell, case) {
                ran_sh |= shell == "sh";
                expect(shell, &run);
            }
        }
        assert!(ran_sh, "sh must exist on a unix host");
    }

    #[cfg(unix)]
    fn assert_nothing_under_root(shell: &str, run: &FenceRun) {
        for line in run.trace.lines() {
            assert!(
                !line.contains(" /env.sh") && !line.contains(" /symlinks") && !line.contains("'/env.sh'"),
                "{shell} touched a path under `/`: {line}"
            );
        }
        assert_eq!(run.leaked, "", "{shell} leaked a variable");
    }

    #[cfg(unix)]
    #[test]
    fn the_windows_fence_finds_the_profile_store_through_cygpath_when_home_has_none() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("msys-home");
        let profile = root.path().join("profile");
        std::fs::create_dir_all(&home).unwrap();

        for_each_fence_shell(
            &FenceCase {
                store: &profile.join(".ocx"),
                profile: &profile,
                home: Some(&home),
                ocx_home: None,
                userprofile: true,
                cygpath: Cygpath::Answers,
                direct: false,
            },
            |shell, run| {
                assert!(run.store_found, "{shell}: the profile store was not found");
                assert_eq!(run.exported_ocx_home, 0, "{shell}: OCX_HOME must stay private");
                assert_eq!(run.leaked, "", "{shell} leaked a variable");
            },
        );
    }

    /// A `$HOME/.ocx` directory with no shim in it (a stale MSYS2 or Cygwin home) must not hide the real store.
    #[cfg(unix)]
    #[test]
    fn a_stale_home_store_directory_does_not_hide_the_profile_store() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("msys-home");
        let profile = root.path().join("profile");
        std::fs::create_dir_all(home.join(".ocx")).unwrap();

        for_each_fence_shell(
            &FenceCase {
                store: &profile.join(".ocx"),
                profile: &profile,
                home: Some(&home),
                ocx_home: None,
                userprofile: true,
                cygpath: Cygpath::Answers,
                direct: false,
            },
            |shell, run| assert!(run.store_found, "{shell}: the stale $HOME/.ocx hid the real store"),
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_windows_fence_prefers_a_home_store_that_holds_the_shim_and_an_explicit_ocx_home() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let explicit = root.path().join("explicit-store");
        let profile = root.path().join("profile-without-store");

        for_each_fence_shell(
            &FenceCase {
                store: &home.join(".ocx"),
                profile: &profile,
                home: Some(&home),
                ocx_home: None,
                userprofile: true,
                cygpath: Cygpath::Answers,
                direct: false,
            },
            |shell, run| assert!(run.store_found, "{shell}: $HOME/.ocx was not used"),
        );
        for_each_fence_shell(
            &FenceCase {
                store: &explicit,
                profile: &profile,
                home: Some(root.path()),
                ocx_home: Some(&explicit),
                userprofile: true,
                cygpath: Cygpath::Absent,
                direct: false,
            },
            |shell, run| assert!(run.store_found, "{shell}: OCX_HOME was not used"),
        );
    }

    /// Under `set -eu`, with no way to locate the store: the shell survives, finds nothing, touches nothing under `/`.
    #[cfg(unix)]
    #[test]
    fn the_windows_fence_survives_set_eu_when_the_store_cannot_be_located() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let profile = root.path().join("profile");

        for (cygpath, userprofile) in [
            (Cygpath::Absent, true),
            (Cygpath::PrintsNothing, true),
            (Cygpath::Answers, false),
        ] {
            for_each_fence_shell(
                &FenceCase {
                    // The store exists, so a wrong join into it would be found.
                    store: &profile.join(".ocx"),
                    profile: &profile,
                    home: Some(&home),
                    ocx_home: None,
                    userprofile,
                    cygpath,
                    direct: false,
                },
                |shell, run| {
                    assert!(!run.store_found, "{shell}: located a store it cannot have found");
                    assert_nothing_under_root(shell, run);
                },
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_windows_fence_survives_set_eu_with_no_home_at_all() {
        let root = tempfile::tempdir().unwrap();
        for_each_fence_shell(
            &FenceCase {
                store: &root.path().join("profile/.ocx"),
                profile: &root.path().join("profile"),
                home: None,
                ocx_home: None,
                userprofile: false,
                cygpath: Cygpath::Absent,
                direct: false,
            },
            |shell, run| {
                assert!(!run.store_found, "{shell}");
                assert_nothing_under_root(shell, run);
            },
        );
    }

    /// `env.sh` has its own store lookup; an empty store must never become `/symlinks/...`.
    #[cfg(unix)]
    #[test]
    fn the_windows_env_sh_survives_set_eu_when_the_store_cannot_be_located() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let profile = root.path().join("profile");

        for (cygpath, userprofile) in [
            (Cygpath::Absent, true),
            (Cygpath::PrintsNothing, true),
            (Cygpath::Answers, false),
        ] {
            for_each_fence_shell(
                &FenceCase {
                    store: &profile.join(".ocx"),
                    profile: &profile,
                    home: Some(&home),
                    ocx_home: None,
                    userprofile,
                    cygpath,
                    direct: true,
                },
                |shell, run| {
                    assert!(!run.store_found, "{shell}");
                    assert_nothing_under_root(shell, run);
                },
            );
        }
        for_each_fence_shell(
            &FenceCase {
                store: &profile.join(".ocx"),
                profile: &profile,
                home: Some(&home),
                ocx_home: None,
                userprofile: true,
                cygpath: Cygpath::Answers,
                direct: true,
            },
            |shell, run| {
                assert!(
                    run.store_found,
                    "{shell}: env.sh did not locate the profile store itself"
                )
            },
        );
    }
}
