// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Create-time interface-binaries auto-scan: the `ocx package create` compile
//! step that fills or verifies the `binaries` claim against the content tree.
//! See `adr_declared_binaries_metadata.md` § 2.

use crate::error::Error as PackageError;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::metadata::authoring::AuthoringMetadata;
use crate::metadata::binary::{Binaries, BinaryError, BinaryName};
use crate::metadata::env::modifier::Modifier;
use crate::metadata::template::classify_install_path_rooted_dir;
use ocx_oci::{OperatingSystem, Platform};
use ocx_util::fs::path::{RelativePath, join_under_root};
use ocx_util::fs::{DirWalker, WalkDecision};

mod program;

/// Windows extension allowlist the scan strips from a filename stem; frozen, never
/// read from `%PATHEXT%`, or a scan's result depends on the build host.
pub const BIN_SCAN_WINDOWS_EXTENSIONS: [&str; 4] = [".exe", ".com", ".bat", ".cmd"];

/// Scans `content_root` for programs under `platform`'s convention in the
/// directories `metadata`'s install-path-rooted, interface-visible `PATH` vars name;
/// shared libraries in them are not programs.
///
/// # Errors
///
/// Directory-walk I/O failures; a missing scan target contributes nothing.
pub async fn scan_interface_binaries(
    content_root: &Path,
    metadata: &AuthoringMetadata,
    platform: &Platform,
) -> Result<BTreeSet<BinaryName>, PackageError> {
    let candidates = collect_candidates(content_root, metadata, platform).await?;
    Ok(candidates
        .into_iter()
        .filter_map(|(name, candidate)| candidate.executable.then_some(name))
        .collect())
}

/// A scanned name; non-executable ones are kept so verify can tell "not
/// executable" from "absent".
struct Candidate {
    path: PathBuf,
    executable: bool,
}

async fn collect_candidates(
    content_root: &Path,
    metadata: &AuthoringMetadata,
    platform: &Platform,
) -> Result<BTreeMap<BinaryName, Candidate>, PackageError> {
    let AuthoringMetadata::Bundle(bundle) = metadata;
    let strip = usize::from(bundle.strip_components.unwrap_or(0));
    let wildcard_dirs = wildcard_target_dirs(content_root, strip).await?;

    let mut candidates: BTreeMap<BinaryName, Candidate> = BTreeMap::new();
    for rel in scan_scope(metadata, platform) {
        for wildcard_dir in &wildcard_dirs {
            let Ok(scan_dir) = join_under_root(wildcard_dir, rel.as_path()) else {
                continue;
            };
            collect_directory_candidates(&scan_dir, platform, &mut candidates).await?;
        }
    }
    Ok(candidates)
}

/// The `${installPath}`-relative directories `metadata`'s interface-visible `PATH` vars name under
/// `platform`; empty when the package names no program directory to scan.
fn scan_scope(metadata: &AuthoringMetadata, platform: &Platform) -> Vec<RelativePath> {
    let AuthoringMetadata::Bundle(bundle) = metadata;
    let mut scope = Vec::new();
    for var in &bundle.env {
        if !var.visibility.has_interface() || !is_path_key(&var.key, platform) {
            continue;
        }
        let Modifier::Path(path_var) = &var.modifier else {
            continue;
        };
        scope.extend(classify_install_path_rooted_dir(&path_var.value));
    }
    scope
}

/// Every existing directory `strip` levels below `content_root`, the ones
/// `${installPath}` maps onto after extraction.
pub async fn wildcard_target_dirs(content_root: &Path, strip: usize) -> Result<Vec<PathBuf>, PackageError> {
    let classify = move |dir: &Path, depth: usize| -> WalkDecision<PathBuf> {
        if depth < strip {
            WalkDecision::descend()
        } else {
            WalkDecision::leaf(dir.to_path_buf())
        }
    };
    DirWalker::new(content_root, classify)
        .max_depth(strip)
        .walk()
        .await
        .map_err(Into::into)
}

/// Every regular file directly under `dir`, with its symlink-followed metadata.
///
/// Applies no filter: [`super::libc_lint`] needs every file, so a filter here narrows it.
///
/// # Errors
///
/// Any I/O failure but a missing `dir` or a dangling symlink, which yield nothing;
/// swallowing one would bake `binaries: []` or pass Verify unread.
pub async fn scan_directory_files(dir: &Path) -> Result<Vec<(PathBuf, std::fs::Metadata)>, PackageError> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(super::error::file_error(dir, e)),
    };
    let mut files = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|e| super::error::file_error(dir, e))?
    {
        let path = entry.path();
        let file_metadata = match tokio::fs::metadata(&path).await {
            Ok(file_metadata) => file_metadata,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(super::error::file_error(&path, e)),
        };
        if !file_metadata.is_file() {
            continue;
        }
        files.push((path, file_metadata));
    }
    Ok(files)
}

/// Merges into `candidates` each file under `dir` that `platform`'s convention
/// claims and whose stem is a valid [`BinaryName`].
async fn collect_directory_candidates(
    dir: &Path,
    platform: &Platform,
    candidates: &mut BTreeMap<BinaryName, Candidate>,
) -> Result<(), PackageError> {
    for (path, file_metadata) in scan_directory_files(dir).await? {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((claim, executable)) = claim_name(file_name, &file_metadata, platform) else {
            continue;
        };
        let Ok(name) = BinaryName::try_from(claim) else {
            continue;
        };
        // Only the exec-bit convention is blind to shared libraries: GNU ld writes `.so` at 0755.
        if executable && !is_windows_target(platform) && !is_program_file(&path).await? {
            continue;
        }
        candidates
            .entry(name)
            .and_modify(|existing| existing.executable |= executable)
            .or_insert(Candidate { path, executable });
    }
    Ok(())
}

/// Whether the file at `path` is a program rather than a shared library; see [`program::is_program`].
async fn is_program_file(path: &Path) -> Result<bool, PackageError> {
    let probe = path.to_path_buf();
    tokio::task::spawn_blocking(move || program::is_program(&probe))
        .await
        .expect("bin scan program-sniff task panicked")
        .map_err(|e| super::error::file_error(path, e))
}

/// Whether `key` names the variable the platform's shell resolves programs through:
/// exactly `PATH` on Unix, any ASCII case on Windows.
fn is_path_key(key: &str, platform: &Platform) -> bool {
    if is_windows_target(platform) {
        key.eq_ignore_ascii_case("PATH")
    } else {
        key == "PATH"
    }
}

/// Claims `file_name` as `(name, executable)` under `platform`'s convention:
/// nothing for wasm, the extension allowlist for Windows, the exec-bit otherwise.
fn claim_name(file_name: &str, metadata: &std::fs::Metadata, platform: &Platform) -> Option<(String, bool)> {
    if is_wasm_target(platform) {
        None
    } else if is_windows_target(platform) {
        windows_claim_name(file_name).map(|stem| (stem.to_string(), true))
    } else {
        Some((file_name.to_string(), unix_is_executable(metadata)))
    }
}

fn is_windows_target(platform: &Platform) -> bool {
    matches!(
        platform,
        Platform::Specific {
            os: OperatingSystem::Windows,
            ..
        }
    )
}

fn is_wasm_target(platform: &Platform) -> bool {
    matches!(
        platform,
        Platform::Specific {
            os: OperatingSystem::Wasip1 | OperatingSystem::Wasip2,
            ..
        }
    )
}

/// Whether this host can evaluate `platform`'s convention; the exec-bit one needs
/// a Unix host, where [`unix_is_executable`] otherwise reads every file as non-executable.
fn host_can_scan(platform: &Platform) -> bool {
    is_windows_target(platform) || is_wasm_target(platform) || cfg!(unix)
}

/// Strips the first allowlisted extension, matched ASCII case-insensitively as
/// Windows does, keeping the stem's case.
fn windows_claim_name(file_name: &str) -> Option<&str> {
    let lower = file_name.to_ascii_lowercase();
    let ext = BIN_SCAN_WINDOWS_EXTENSIONS.iter().find(|ext| lower.ends_with(*ext))?;
    Some(&file_name[..file_name.len() - ext.len()])
}

/// Whether a regular file's mode carries an execute bit; always `false` where the host has no such bit.
// Duplicated by `ocx_config::env`'s `executable_verdict`: change the bit test in both.
#[cfg(unix)]
pub fn unix_is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    // Callers filter to `is_file()` first: a directory's `x` bit means traversable.
    metadata.permissions().mode() & 0o111 != 0
}

// ponytail: no host API for the exec bit on a non-Unix build, so every
// candidate reads as non-executable rather than erroring. Upgrade if
// cross-host Unix-convention scanning becomes a real requirement.
#[cfg(not(unix))]
pub fn unix_is_executable(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// The `--bin-scan` Verify-mode check: every scanned executable must be declared;
/// a declared name absent from disk is legal.
///
/// # Errors
///
/// [`BinScanError::UndeclaredBinary`], [`BinScanError::DeclaredNotExecutable`], or
/// [`BinScanError::Scan`] on a directory-walk I/O failure.
pub async fn verify_declared_binaries(
    content_root: &Path,
    metadata: &AuthoringMetadata,
    platform: &Platform,
    declared: &Binaries,
) -> Result<(), BinScanError> {
    let candidates = collect_candidates(content_root, metadata, platform).await?;
    let declared_names: BTreeSet<&BinaryName> = declared.iter().collect();

    for (name, candidate) in &candidates {
        if candidate.executable && !declared_names.contains(name) {
            return Err(BinScanError::UndeclaredBinary {
                name: name.clone(),
                path: candidate.path.clone(),
            });
        }
    }
    for name in declared.iter() {
        if let Some(candidate) = candidates.get(name)
            && !candidate.executable
        {
            return Err(BinScanError::DeclaredNotExecutable {
                name: name.clone(),
                path: candidate.path.clone(),
            });
        }
    }
    Ok(())
}

/// The `--bin-scan`/`--no-bin-scan` tri-state [`resolve_binaries`] acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    /// Neither flag: fill an absent claim, pass a declared one through.
    Auto,
    /// `--bin-scan`: verify a declared claim, or fill an absent one like `Auto`.
    Verify,
    /// `--no-bin-scan`: never scan.
    Off,
}

/// Fills or verifies `metadata`'s `binaries` claim per `mode`.
///
/// # Errors
///
/// A Verify disagreement, a case-fold collision in a scanned set
/// ([`BinScanError::Binary`]), a walk I/O failure, or
/// [`BinScanError::UnsupportedHostScan`] when a required scan over a non-empty scope cannot run on this host.
pub async fn resolve_binaries(
    content_root: &Path,
    metadata: AuthoringMetadata,
    platform: &Platform,
    mode: ScanMode,
) -> Result<AuthoringMetadata, BinScanError> {
    resolve_binaries_on_host(content_root, metadata, platform, mode, host_can_scan(platform)).await
}

/// [`resolve_binaries`] with the host verdict injected, so a Unix build can test the "cannot scan" arms.
async fn resolve_binaries_on_host(
    content_root: &Path,
    metadata: AuthoringMetadata,
    platform: &Platform,
    mode: ScanMode,
    host_can_scan: bool,
) -> Result<AuthoringMetadata, BinScanError> {
    let declared = metadata.binaries().cloned();

    match (mode, declared) {
        (ScanMode::Off, _) => Ok(metadata),
        // Refuse, never degrade: Auto would publish a silently absent `binaries`. An empty scope
        // scans nothing on any host, so only a non-empty one makes the host's blind spot matter.
        (ScanMode::Verify, _) | (ScanMode::Auto, None)
            if !host_can_scan && !scan_scope(&metadata, platform).is_empty() =>
        {
            Err(BinScanError::UnsupportedHostScan {
                platform: platform.clone(),
            })
        }
        (_, None) => {
            let scanned = scan_interface_binaries(content_root, &metadata, platform).await?;
            let binaries = Binaries::try_from(scanned)?;
            Ok(metadata.with_binaries(binaries))
        }
        (ScanMode::Verify, Some(declared)) => {
            verify_declared_binaries(content_root, &metadata, platform, &declared).await?;
            Ok(metadata)
        }
        (ScanMode::Auto, Some(_)) => Ok(metadata),
    }
}

/// Errors from [`resolve_binaries`].
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum BinScanError {
    /// A scanned executable is absent from the declared `binaries`.
    #[error("scanned binary '{name}' at '{}' is not declared in binaries", path.display())]
    #[exit(
        DataError,
        slug = "undeclared_binary",
        summary = "A scanned executable is not declared in binaries"
    )]
    UndeclaredBinary { name: BinaryName, path: std::path::PathBuf },
    /// A declared name is on disk but not executable under the platform's convention.
    #[error("declared binary '{name}' at '{}' is not executable", path.display())]
    #[exit(
        DataError,
        slug = "declared_binary_not_executable",
        summary = "A declared binary is not executable"
    )]
    DeclaredNotExecutable { name: BinaryName, path: std::path::PathBuf },
    /// A scanned set fails [`Binaries`]' case-fold-collision check.
    #[error(transparent)]
    #[exit(DataError, slug = "invalid_binary_name", summary = "A binary name is not valid")]
    Binary(#[from] BinaryError),
    /// The directory walk failed.
    #[error("interface-binaries scan failed")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "bin_scan_failed",
            summary = "Scanning for interface binaries failed with an unclassified cause"
        )
    )]
    Scan(#[from] PackageError),
    /// A required scan cannot evaluate `platform`'s convention on this host.
    #[error("cannot scan for '{platform}' executables on this host; hand-author binaries or pass --no-bin-scan")]
    #[exit(
        DataError,
        slug = "bin_scan_unsupported_host",
        summary = "This host cannot scan for the target platform's executables"
    )]
    UnsupportedHostScan { platform: Platform },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linux_platform() -> Platform {
        "linux/amd64".parse().expect("linux/amd64 parses")
    }

    fn windows_platform() -> Platform {
        "windows/amd64".parse().expect("windows/amd64 parses")
    }

    // Both callers are `#[cfg(unix)]` (the wasm scans assert on unix file
    // modes), so without the same gate this helper is dead code on Windows and
    // `-D warnings` turns that into a build failure.
    #[cfg(unix)]
    fn wasm_platform() -> Platform {
        "wasip1/wasm".parse().expect("wasip1/wasm parses")
    }

    /// Builds `AuthoringMetadata` declaring one interface-visible `Path` var
    /// at `${installPath}/<rel>` — the exact scan-scope shape from ADR §2
    /// step 1. `visibility` is the wire value (`"interface"`, `"public"`,
    /// `"private"`); `strip_components` mirrors `AuthoringBundle.strip_components`.
    fn interface_path_metadata(rel: &str, visibility: &str, strip_components: Option<u8>) -> AuthoringMetadata {
        let strip = strip_components
            .map(|n| format!(r#","strip_components":{n}"#))
            .unwrap_or_default();
        let json = format!(
            r#"{{"type":"bundle","version":1{strip},
                "env":[{{"key":"PATH","type":"path","value":"${{installPath}}/{rel}","required":false,"visibility":"{visibility}"}}]}}"#
        );
        serde_json::from_str(&json).expect("fixture metadata parses")
    }

    /// Builds `AuthoringMetadata` whose one interface-visible `PATH` var is `value` verbatim,
    /// for shapes `interface_path_metadata` cannot spell (the bare `${installPath}`).
    fn interface_path_value_metadata(value: &str) -> AuthoringMetadata {
        let json = format!(
            r#"{{"type":"bundle","version":1,
                "env":[{{"key":"PATH","type":"path","value":"{value}","required":false,"visibility":"interface"}}]}}"#
        );
        serde_json::from_str(&json).expect("fixture metadata parses")
    }

    #[cfg(unix)]
    fn write_exec_file(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, b"").expect("write fixture file");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod fixture file");
    }

    #[cfg(unix)]
    fn write_nonexec_file(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, b"").expect("write fixture file");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).expect("chmod fixture file");
    }

    fn names(set: &BTreeSet<BinaryName>) -> Vec<&str> {
        set.iter().map(BinaryName::as_str).collect()
    }

    // ── Regular-file + exec-bit filter (is_file() conjunction) ──────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_admits_executable_files_excludes_nonexec_files_and_subdirectories() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("cmake"));
        write_nonexec_file(&bin.join("README"));
        // A subdirectory carries the traversable exec bit by default (0o755)
        // but must still be excluded — the scan requires `is_file()`, not
        // just the exec bit (ADR §2 step 3 / edge case table).
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(bin.join("vendor")).unwrap();
        std::fs::set_permissions(bin.join("vendor"), std::fs::Permissions::from_mode(0o755)).unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");

        assert_eq!(
            names(&found),
            vec!["cmake"],
            "only the executable regular file must be claimed; non-exec file and subdirectory excluded"
        );
    }

    // ── Bare `${installPath}` names the content root ────────────────────

    /// A bare `${installPath}` (and its `${self.installPath}` alias) scans the content
    /// root's immediate entries: a root-level executable is claimed, one under `bin/` is not.
    #[cfg(unix)]
    #[tokio::test]
    async fn scan_scans_the_content_root_for_a_bare_install_path_and_does_not_recurse() {
        let dir = tempfile::tempdir().unwrap();
        write_exec_file(&dir.path().join("tool"));
        write_nonexec_file(&dir.path().join("README"));
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("nested"));

        for value in ["${installPath}", "${self.installPath}"] {
            let metadata = interface_path_value_metadata(value);
            let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
                .await
                .expect("scan succeeds");
            assert_eq!(
                names(&found),
                vec!["tool"],
                "{value}: only the root-level executable is claimed; `bin/` is not descended into"
            );
        }
    }

    /// The bare token puts the root in scope, so a host that cannot scan refuses `Auto`
    /// exactly as it does for `${installPath}/bin`.
    #[tokio::test]
    async fn resolve_binaries_auto_fails_closed_for_a_bare_install_path_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = interface_path_value_metadata("${installPath}");

        let err = resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Auto, false)
            .await
            .expect_err("a bare ${installPath} is a non-empty scope, so Auto must refuse");
        assert!(
            matches!(err, BinScanError::UnsupportedHostScan { .. }),
            "unexpected: {err}"
        );
    }

    // ── Wasm targets claim nothing ──────────────────────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_claims_nothing_for_a_wasm_target() {
        // A wasm artifact is data, not a host executable: neither the Unix
        // exec bit nor a Windows extension says anything about it. The scan
        // is skipped by convention, so the claim is deterministically empty
        // even on a tree carrying exec-bit files and `.wasm` modules.
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("build-helper"));
        write_nonexec_file(&bin.join("tool.wasm"));
        write_exec_file(&bin.join("other.wasm"));

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &wasm_platform())
            .await
            .expect("scan succeeds");

        assert!(
            found.is_empty(),
            "a wasm target claims no binaries, got {:?}",
            names(&found)
        );

        // The same tree under a native target still claims — proving the
        // empty result above is the wasm rule, not an unreadable fixture.
        let native = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(names(&native), vec!["build-helper", "other.wasm"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn resolve_binaries_fills_an_empty_claim_for_a_wasm_target() {
        // Auto mode with no declared claim must FILL (an empty list), not
        // refuse: skipping the scan is a convention, not a host limitation,
        // so `UnsupportedHostScan` must not fire.
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("build-helper"));

        let metadata = interface_path_metadata("bin", "interface", None);
        let resolved = resolve_binaries(dir.path(), metadata, &wasm_platform(), ScanMode::Auto)
            .await
            .expect("auto fill succeeds for a wasm target");

        let binaries = resolved.binaries().expect("claim is filled, not left absent");
        assert_eq!(binaries.iter().count(), 0, "the filled claim is empty");
    }

    /// The claim `ocx package create -p <platform>` fills for the acceptance
    /// suite's default package tree (`bin/hello`, executable, reached through
    /// a `public` `PATH` entry): empty for a wasm target, `["hello"]` for the
    /// identical tree under `linux/amd64`. The native leg is what makes the
    /// empty wasm claim evidence of the no-scan rule rather than of a tree the
    /// scan could not read.
    #[cfg(unix)]
    #[tokio::test]
    // ported-from: test/tests/test_platform_pairs.py::test_wasm_target_claims_no_binaries
    async fn wasm_target_claims_no_binaries_where_the_same_tree_under_linux_claims_hello() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("hello"));
        let metadata = || -> AuthoringMetadata {
            serde_json::from_str(
                r#"{"type":"bundle","version":1,"env":[
                    {"key":"PATH","type":"path","required":true,"value":"${installPath}/bin","visibility":"public"},
                    {"key":"HELLO_HOME","type":"constant","value":"${installPath}","visibility":"public"}]}"#,
            )
            .expect("fixture metadata parses")
        };
        let claimed = |resolved: &AuthoringMetadata| -> Vec<String> {
            resolved
                .binaries()
                .expect("an auto scan fills the claim rather than leaving it absent")
                .iter()
                .map(|name| name.as_str().to_owned())
                .collect()
        };

        let wasm = resolve_binaries(dir.path(), metadata(), &"wasip1/wasm".parse().unwrap(), ScanMode::Auto)
            .await
            .expect("a wasm target resolves");
        assert_eq!(
            claimed(&wasm),
            Vec::<String>::new(),
            "a wasm target must claim no binaries"
        );

        let native = resolve_binaries(dir.path(), metadata(), &linux_platform(), ScanMode::Auto)
            .await
            .expect("a linux target resolves");
        assert_eq!(
            claimed(&native),
            vec!["hello"],
            "control: the identical tree under linux/amd64 must claim its executable"
        );
    }

    // ── Symlink follow + dangling symlink exclude ───────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_follows_symlink_to_executable_and_excludes_dangling_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("gcc-13"));
        std::os::unix::fs::symlink(bin.join("gcc-13"), bin.join("gcc")).unwrap();
        std::os::unix::fs::symlink(bin.join("does-not-exist"), bin.join("broken")).unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds despite a dangling symlink present");

        assert_eq!(
            names(&found),
            vec!["gcc", "gcc-13"],
            "a symlink to an executable target is a claim named after the LINK; the dangling symlink is excluded"
        );
    }

    // ── strip_components wildcard mapping (0 / 1 / multi-top-dir union) ──

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_strip_components_zero_scans_content_root_directly() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("tool"));

        let metadata = interface_path_metadata("bin", "interface", None); // strip_components absent => 0
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(names(&found), vec!["tool"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_strip_components_one_scans_under_single_wildcard_top_dir() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("project-1.0").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("tool"));

        let metadata = interface_path_metadata("bin", "interface", Some(1));
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(names(&found), vec!["tool"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_strip_components_one_unions_across_multiple_top_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let bin_a = dir.path().join("linux-amd64").join("bin");
        let bin_b = dir.path().join("linux-arm64").join("bin");
        std::fs::create_dir_all(&bin_a).unwrap();
        std::fs::create_dir_all(&bin_b).unwrap();
        write_exec_file(&bin_a.join("tool-a"));
        write_exec_file(&bin_b.join("tool-b"));

        let metadata = interface_path_metadata("bin", "interface", Some(1));
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(
            names(&found),
            vec!["tool-a", "tool-b"],
            "two top-level dirs both containing <rel> must union, not just the first match"
        );
    }

    // ── Interface-only var selection ──────────────────────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_excludes_private_visibility_path_var_dir() {
        let dir = tempfile::tempdir().unwrap();
        let libexec = dir.path().join("libexec");
        std::fs::create_dir_all(&libexec).unwrap();
        write_exec_file(&libexec.join("helper"));

        // Private visibility (`has_interface() == false`) — never a scan
        // candidate, ADR §1 "Scope — interface-surface, own-package only".
        let metadata = interface_path_metadata("libexec", "private", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert!(
            found.is_empty(),
            "a private-visibility PATH var's directory must never be scanned: {found:?}"
        );
    }

    // ── Combined-path var exclusion ───────────────────────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_excludes_combined_path_var_from_scan_scope() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("tool"));

        // Combined with a `${deps.*}` segment — not the exact
        // `${installPath}/<rel>` shape, so it is excluded from scan scope
        // entirely (best-effort, not an error) per ADR §2 step 1.
        let json = r#"{"type":"bundle","version":1,
            "env":[{"key":"PATH","type":"path","value":"${installPath}/bin:${deps.other.installPath}/bin","required":false,"visibility":"interface"}]}"#;
        let metadata: AuthoringMetadata = serde_json::from_str(json).expect("fixture metadata parses");

        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert!(
            found.is_empty(),
            "a combined ${{installPath}}+${{deps.*}} var must not be treated as a scan target: {found:?}"
        );
    }

    // ── Windows extension allowlist ─────────────────────────────────────

    /// Pins the allowlist contract cross-platform, independent of host OS —
    /// pure data assertion, no filesystem access.
    #[test]
    fn windows_extension_allowlist_is_fixed() {
        assert_eq!(BIN_SCAN_WINDOWS_EXTENSIONS, [".exe", ".com", ".bat", ".cmd"]);
    }

    #[tokio::test]
    async fn scan_windows_allowlist_claims_bare_name_for_allowed_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["foo.exe", "foo.com", "foo.bat", "foo.cmd"] {
            std::fs::write(bin.join(name), b"").unwrap();
        }

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &windows_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(
            names(&found),
            vec!["foo"],
            "every allowlisted extension must claim the same bare stem, deduped: {found:?}"
        );
    }

    #[tokio::test]
    async fn scan_windows_allowlist_excludes_non_allowlisted_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["lib.dll", "script.ps1", "readme.txt"] {
            std::fs::write(bin.join(name), b"").unwrap();
        }

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &windows_platform())
            .await
            .expect("scan succeeds");
        assert!(
            found.is_empty(),
            "non-allowlisted extensions must never be claimed: {found:?}"
        );
    }

    /// Regression (Codex gate): Windows resolves `.exe`/`.EXE`/`.Exe`
    /// identically, so the allowlist match must be ASCII case-insensitive —
    /// a `strip_suffix` against the lowercase literals alone silently missed
    /// `foo.EXE`/`Foo.CoM`, producing zero claims for executables that
    /// resolve under default Windows/PATHEXT convention.
    #[tokio::test]
    async fn scan_windows_allowlist_matches_extension_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("foo.EXE"), b"").unwrap();
        std::fs::write(bin.join("Foo.CoM"), b"").unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &windows_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(
            names(&found),
            vec!["Foo", "foo"],
            "a mixed/upper-case allowlisted extension must still claim the case-preserved stem: {found:?}"
        );
    }

    /// Regression (Codex gate): exclusion of a non-allowlisted extension must
    /// also be case-insensitive, not just the positive-match path.
    #[tokio::test]
    async fn scan_windows_allowlist_excludes_non_allowlisted_extensions_case_insensitively() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("foo.DLL"), b"").unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &windows_platform())
            .await
            .expect("scan succeeds");
        assert!(
            found.is_empty(),
            "a non-allowlisted extension must be excluded regardless of case: {found:?}"
        );
    }

    /// Regression (Codex gate): `--bin-scan` Verify-mode must catch a
    /// case-varied allowlisted extension too — an undeclared `bar.EXE` must
    /// be flagged, not silently missed because the extension match failed.
    #[tokio::test]
    async fn verify_flags_undeclared_case_varied_windows_extension() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("bar.EXE"), b"").unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let declared = Binaries::try_from(BTreeSet::new()).unwrap();
        let err = verify_declared_binaries(dir.path(), &metadata, &windows_platform(), &declared)
            .await
            .expect_err("an undeclared executable must be flagged even with a case-varied extension");
        assert!(
            matches!(&err, BinScanError::UndeclaredBinary { name, .. } if name.as_str() == "bar"),
            "unexpected: {err}"
        );
    }

    // ── Non-grammar filename exclusion ────────────────────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_excludes_filenames_failing_binary_name_grammar() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("cmake"));
        // `.DS_Store`-style stray file: executable, but its stem starts
        // with `.` — fails BinaryName::try_from, silently excluded (not an
        // error) per ADR §2 step 3 / edge case table.
        write_exec_file(&bin.join(".DS_Store"));

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds despite a non-grammar filename present");
        assert_eq!(
            names(&found),
            vec!["cmake"],
            "a filename failing the BinaryName grammar must be silently excluded: {found:?}"
        );
    }

    // ── Self-referential symlink (ELOOP, not NotFound) ──────────────────

    /// Regression: a self-referential symlink yields `FilesystemLoop`/`ELOOP`
    /// from `tokio::fs::metadata`, not `NotFound` — the dangling-symlink
    /// exclusion in `collect_directory_candidates` matches only `NotFound`,
    /// so this must propagate as an error rather than be silently skipped
    /// like a dangling symlink (ADR §2 step 3 fail-closed rationale).
    #[cfg(unix)]
    #[tokio::test]
    async fn scan_propagates_metadata_error_for_self_referential_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("tool"));
        std::os::unix::fs::symlink("loop", bin.join("loop")).unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let scan_err = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect_err("a self-referential symlink must propagate as an error, not be silently skipped");
        assert!(matches!(scan_err, PackageError::File(_)), "unexpected: {scan_err:?}");

        let auto_err = resolve_binaries(dir.path(), metadata, &linux_platform(), ScanMode::Auto)
            .await
            .expect_err("Auto mode must propagate the metadata error too, not silently fill binaries");
        assert!(matches!(auto_err, BinScanError::Scan(_)), "unexpected: {auto_err}");
    }

    // ── Wildcard target is a regular file (NotADirectory) ───────────────

    /// A regular file sitting where the wildcard-mapped scan target would be
    /// a directory hits `NotADirectory` on `read_dir`, matched alongside
    /// `NotFound` in `collect_directory_candidates` — zero candidates, not an
    /// error (same "existence probed before walk" rationale as a missing
    /// target dir).
    #[tokio::test]
    async fn scan_target_dir_is_a_regular_file_returns_zero_candidates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bin"), b"").unwrap();

        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("a scan target that is a regular file must not be an error");
        assert!(found.is_empty());
    }

    // ── Empty / nonexistent PATH-target dir ─────────────────────────────

    #[tokio::test]
    async fn scan_missing_target_dir_returns_zero_candidates_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // No "bin" directory created at all.
        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("a missing scan target must not be an error");
        assert!(found.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_empty_target_dir_returns_zero_candidates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        let metadata = interface_path_metadata("bin", "interface", None);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert!(found.is_empty());
    }

    // ── Fail-closed scan I/O (unreadable target dir must error, not zero) ──

    /// Regression (max-tier review Cluster 1): a permission error reading the
    /// scan target must propagate, not collapse to zero candidates — the
    /// old behavior let `binaries: []` (a positive "publisher asserts zero"
    /// claim) get baked into the sidecar despite never actually reading the
    /// target, and let `--bin-scan` Verify pass green the same way.
    ///
    /// Root ignores DAC permission bits, so the unreadable condition cannot
    /// be constructed as root — detect via probe (same pattern as
    /// `project::registry` tests) and skip rather than false-failing.
    ///
    /// Restores `bin`'s permissions via an RAII guard rather than a trailing
    /// statement — a panicking assertion partway through must not strand a
    /// root-unreadable directory `tempfile::TempDir`'s own `Drop` then fails
    /// to remove.
    #[cfg(unix)]
    #[tokio::test]
    async fn scan_propagates_permission_denied_reading_target_dir() {
        use std::os::unix::fs::PermissionsExt;

        /// Restores `path` to `0o755` on drop, unconditionally — cleanup that
        /// runs even when the test body panics on an assertion.
        struct RestorePermsOnDrop<'a>(&'a std::path::Path);
        impl Drop for RestorePermsOnDrop<'_> {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o755));
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_exec_file(&bin.join("tool"));
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o000)).unwrap();
        let _restore_perms = RestorePermsOnDrop(&bin);

        if std::fs::read_dir(&bin).is_ok() {
            eprintln!("skipping scan_propagates_permission_denied_reading_target_dir: running as root");
            return;
        }

        let metadata = interface_path_metadata("bin", "interface", None);

        let scan_err = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect_err("a permission-denied scan target must propagate as an error, not zero candidates");
        assert!(matches!(scan_err, PackageError::File(_)), "unexpected: {scan_err:?}");

        let auto_err = resolve_binaries(dir.path(), metadata.clone(), &linux_platform(), ScanMode::Auto)
            .await
            .expect_err("Auto mode must propagate the scan I/O error too, not silently fill binaries: []");
        assert!(matches!(auto_err, BinScanError::Scan(_)), "unexpected: {auto_err}");

        let verify_err = resolve_binaries(dir.path(), metadata, &linux_platform(), ScanMode::Verify)
            .await
            .expect_err("Verify mode must propagate the scan I/O error too");
        assert!(matches!(verify_err, BinScanError::Scan(_)), "unexpected: {verify_err}");
    }

    // ── Per-invocation independence ─────────────────────────────────────

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_invocations_share_no_state_across_calls() {
        let dir_a = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir_a.path().join("bin")).unwrap();
        write_exec_file(&dir_a.path().join("bin").join("alpha"));

        let dir_b = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir_b.path().join("bin")).unwrap();
        write_exec_file(&dir_b.path().join("bin").join("beta"));

        let metadata = interface_path_metadata("bin", "interface", None);

        let found_a = scan_interface_binaries(dir_a.path(), &metadata, &linux_platform())
            .await
            .expect("first scan succeeds");
        let found_b = scan_interface_binaries(dir_b.path(), &metadata, &linux_platform())
            .await
            .expect("second scan succeeds");

        assert_eq!(
            names(&found_a),
            vec!["alpha"],
            "first invocation must see only its own tree"
        );
        assert_eq!(
            names(&found_b),
            vec!["beta"],
            "second invocation must see only its own tree, no leakage from the first"
        );
    }

    // ── Cross-host scan capability (host cannot evaluate the target
    // platform's executable convention) ─────────────────────────────────

    /// Compile-time-trivial pass-through: on a Unix host, `host_can_scan`
    /// must never refuse — both conventions are evaluable (regression Codex
    /// #3: guards against accidentally narrowing the check to reject a
    /// valid combination).
    #[cfg(unix)]
    #[test]
    fn host_can_scan_passes_every_platform_on_a_unix_host() {
        assert!(host_can_scan(&linux_platform()));
        assert!(host_can_scan(&windows_platform()));
    }

    // The four arms below run on **every** host, Unix included, by calling
    // `resolve_binaries_on_host` with the verdict injected. Through the public
    // `resolve_binaries`, `host_can_scan` folds `cfg!(unix)` to a compile-time
    // `true` here, so a `#[cfg(not(unix))]` test of these arms would never
    // compile on this host and its green would be indistinguishable from never
    // having run — the exact shape `quality-core.md` "Unchecked Green" names.

    /// A host that cannot evaluate the target's executable convention must
    /// refuse `Auto` with an absent claim, not publish it silently.
    ///
    /// Leaving `binaries` undeclared reads downstream as "this publisher
    /// declared none" — indistinguishable from a deliberate omission, so the
    /// artifact ships with an unchecked claim and nothing said so.
    #[tokio::test]
    async fn resolve_binaries_auto_fails_closed_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = interface_path_metadata("bin", "interface", None);

        let err = resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Auto, false)
            .await
            .expect_err("Auto with an absent claim must refuse rather than publish unchecked");
        assert!(
            matches!(err, BinScanError::UnsupportedHostScan { .. }),
            "unexpected: {err}"
        );
        assert!(
            err.to_string().contains("--no-bin-scan"),
            "the refusal must name the way through, or it costs a docs lookup: {err}"
        );
    }

    /// `--bin-scan` Verify mode must fail closed rather than pass green on an
    /// untrustworthy scan (every candidate would otherwise report as
    /// non-executable, which either hides real undeclared binaries or falsely
    /// flags a genuinely executable declared name as `DeclaredNotExecutable`).
    #[tokio::test]
    async fn resolve_binaries_verify_fails_closed_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = interface_path_metadata("bin", "interface", None);

        let err = resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Verify, false)
            .await
            .expect_err("Verify must fail closed instead of silently trusting an unevaluable scan");
        assert!(
            matches!(err, BinScanError::UnsupportedHostScan { .. }),
            "unexpected: {err}"
        );
        assert!(err.to_string().contains("--no-bin-scan"), "unexpected: {err}");
    }

    /// The control that keeps the refusal narrow: `Auto` with a claim already
    /// declared never scans by design, so an unscannable host has nothing to
    /// refuse. Without this, widening the guard to every `Auto` would pass.
    #[tokio::test]
    async fn resolve_binaries_auto_passes_a_declared_claim_through_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = interface_path_metadata("bin", "interface", None)
            .with_binaries(Binaries::try_from(BTreeSet::from([BinaryName::try_from("tool").unwrap()])).unwrap());

        let resolved = resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Auto, false)
            .await
            .expect("a declared claim needs no scan, so an unscannable host is irrelevant");
        assert_eq!(
            resolved.binaries().map(|binaries| binaries.iter().count()),
            Some(1),
            "the declared claim must pass through verbatim: {:?}",
            resolved.binaries()
        );
    }

    /// Metadata whose scan scope is empty: a constant, and a `Path` var that is
    /// private, so nothing names a directory to scan.
    fn empty_scope_metadata() -> AuthoringMetadata {
        serde_json::from_str(
            r#"{"type":"bundle","version":1,"env":[
                {"key":"MARKER","type":"constant","value":"v","visibility":"interface"},
                {"key":"PATH","type":"path","value":"${installPath}/bin","required":false,"visibility":"private"}]}"#,
        )
        .expect("fixture metadata parses")
    }

    /// An env-only package names no directory to scan, so an unscannable host
    /// has nothing to refuse: the scan would find nothing on any host.
    #[tokio::test]
    async fn resolve_binaries_auto_proceeds_on_an_empty_scope_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();

        let resolved = resolve_binaries_on_host(
            dir.path(),
            empty_scope_metadata(),
            &linux_platform(),
            ScanMode::Auto,
            false,
        )
        .await
        .expect("an empty scan scope must not refuse on an unscannable host");
        assert_eq!(
            resolved.binaries().map(|binaries| binaries.iter().count()),
            Some(0),
            "an empty scope fills the claim with the empty list: {:?}",
            resolved.binaries()
        );
    }

    /// `--bin-scan` over an empty scope verifies nothing, so it proceeds too.
    #[tokio::test]
    async fn resolve_binaries_verify_proceeds_on_an_empty_scope_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = empty_scope_metadata().with_binaries(Binaries::try_from(BTreeSet::new()).unwrap());

        resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Verify, false)
            .await
            .expect("an empty scan scope must not refuse a Verify on an unscannable host");
    }

    /// The scope is the `PATH` var alone, so a package whose only interface
    /// `${installPath}` var is `LD_LIBRARY_PATH` scans nothing and has nothing for an
    /// unscannable host to refuse.
    #[tokio::test]
    async fn resolve_binaries_auto_proceeds_when_only_a_non_path_var_names_a_directory() {
        let dir = tempfile::tempdir().unwrap();

        let resolved = resolve_binaries_on_host(
            dir.path(),
            keyed_path_metadata(&[("LD_LIBRARY_PATH", "lib")]),
            &linux_platform(),
            ScanMode::Auto,
            false,
        )
        .await
        .expect("a non-PATH var is outside the scan scope, so it must not refuse");
        assert_eq!(resolved.binaries().map(|binaries| binaries.iter().count()), Some(0));
    }

    /// The other control: `--no-bin-scan` never scans, so it stays a way
    /// through on exactly the host that cannot scan. This is the remedy the
    /// two refusals above name, so it must actually work.
    #[tokio::test]
    async fn resolve_binaries_off_still_passes_through_when_the_host_cannot_scan() {
        let dir = tempfile::tempdir().unwrap();
        let metadata = interface_path_metadata("bin", "interface", None);

        let resolved = resolve_binaries_on_host(dir.path(), metadata, &linux_platform(), ScanMode::Off, false)
            .await
            .expect("--no-bin-scan is the documented way past an unscannable host");
        assert!(
            resolved.binaries().is_none(),
            "Off passes the field through verbatim, undeclared included: {:?}",
            resolved.binaries()
        );
    }

    // ── PATH-key restriction ────────────────────────────────────────────

    /// Builds `AuthoringMetadata` with one interface-visible `${installPath}`-rooted
    /// `Path` var per `(key, rel)` pair.
    fn keyed_path_metadata(vars: &[(&str, &str)]) -> AuthoringMetadata {
        let env: Vec<String> = vars
            .iter()
            .map(|(key, rel)| {
                format!(
                    r#"{{"key":"{key}","type":"path","value":"${{installPath}}/{rel}","required":false,"visibility":"public"}}"#
                )
            })
            .collect();
        let json = format!(r#"{{"type":"bundle","version":1,"env":[{}]}}"#, env.join(","));
        serde_json::from_str(&json).expect("fixture metadata parses")
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_ignores_non_path_keyed_path_var() {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["bin", "lib"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        write_exec_file(&dir.path().join("bin").join("hello"));
        write_exec_file(&dir.path().join("lib").join("libfoo.so.1"));

        let metadata = keyed_path_metadata(&[("PATH", "bin"), ("LD_LIBRARY_PATH", "lib")]);
        let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");

        assert_eq!(
            names(&found),
            vec!["hello"],
            "only the PATH var's directory is scanned; LD_LIBRARY_PATH's lib/ is not a binary directory"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn scan_matches_path_key_case_insensitively_for_windows_target_only() {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["bin", "tools"] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        std::fs::write(dir.path().join("bin").join("foo.exe"), b"").unwrap();
        std::fs::write(dir.path().join("tools").join("other.exe"), b"").unwrap();
        write_exec_file(&dir.path().join("bin").join("unix-tool"));

        let metadata = keyed_path_metadata(&[("Path", "bin"), ("TOOLS_PATH", "tools")]);
        let windows = scan_interface_binaries(dir.path(), &metadata, &windows_platform())
            .await
            .expect("scan succeeds");
        assert_eq!(
            names(&windows),
            vec!["foo"],
            "Windows env keys are case-insensitive: `Path` is scanned, `TOOLS_PATH` is not"
        );

        let linux = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
            .await
            .expect("scan succeeds");
        assert!(
            linux.is_empty(),
            "a Unix target matches `PATH` exactly, so `Path` is not scanned: {:?}",
            names(&linux)
        );
    }

    // ── Shared-library filter over real ELF objects ─────────────────────
    //
    // Compiled by the host C toolchain, never hand-written bytes: the filter's whole
    // job is reading a binary format, and a fixture the parser never faced proves nothing.
    #[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
    mod elf_fixtures {
        use super::*;

        /// Compiles one ELF fixture with `cc` into `dir`.
        ///
        /// A missing `cc` is a hard failure, never a skip: linking this very test
        /// binary already went through a C linker driver, so a skip would be a green
        /// that never ran.
        #[expect(
            clippy::disallowed_types,
            reason = "test-only `cc` invocation building the ELF fixtures the shared-library filter classifies"
        )]
        fn compile(dir: &std::path::Path, name: &str, source: &str, args: &[&str]) -> PathBuf {
            let source_path = dir.join(format!("{name}.c"));
            std::fs::write(&source_path, source).expect("write fixture source");
            let output_path = dir.join(name);
            let result = std::process::Command::new("cc")
                .arg("-o")
                .arg(&output_path)
                .arg(&source_path)
                .args(args)
                .output()
                .expect("cc must be present: linking this test binary already required a C linker driver");
            assert!(
                result.status.success(),
                "cc failed to build fixture {name}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            std::fs::remove_file(&source_path).expect("remove fixture source");
            output_path
        }

        const MAIN: &str = "int main(void) { return 0; }\n";

        /// Scans `bin/` of a fresh package root after `populate` fills it. The control
        /// `hello` program is always present, so an empty verdict cannot be a scan that read nothing.
        async fn scan_bin(populate: impl FnOnce(&std::path::Path)) -> Vec<String> {
            let dir = tempfile::tempdir().unwrap();
            let bin = dir.path().join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            compile(&bin, "hello", MAIN, &["-pie", "-fPIE"]);
            populate(&bin);
            let metadata = interface_path_metadata("bin", "interface", None);
            let found = scan_interface_binaries(dir.path(), &metadata, &linux_platform())
                .await
                .expect("scan succeeds");
            found.iter().map(|name| name.as_str().to_owned()).collect()
        }

        #[tokio::test]
        async fn shared_object_and_its_symlink_are_dropped() {
            let claimed = scan_bin(|bin| {
                compile(
                    bin,
                    "libfoo.so.1",
                    "int foo(void) { return 1; }\n",
                    &["-shared", "-fPIC"],
                );
                std::os::unix::fs::symlink("libfoo.so.1", bin.join("libfoo.so")).unwrap();
            })
            .await;
            assert_eq!(claimed, vec!["hello"], "a 0755 .so is a library, not a binary");
        }

        #[tokio::test]
        async fn loader_shaped_library_with_interp_and_soname_is_dropped() {
            // libc.so.6 shape: PT_INTERP and DT_SONAME together. Without the SONAME step
            // the INTERP check alone would claim it.
            let source = "const char interp[] __attribute__((section(\".interp\"))) = \"/lib/ld.so.1\";\n\
                          void entry(void) {}\n";
            let claimed = scan_bin(|bin| {
                compile(
                    bin,
                    "libc.so.6",
                    source,
                    &["-shared", "-fPIC", "-Wl,-soname,libc.so.6", "-Wl,-e,entry"],
                );
            })
            .await;
            assert_eq!(claimed, vec!["hello"]);
        }

        #[tokio::test]
        async fn relocatable_object_with_exec_bit_is_dropped() {
            let claimed = scan_bin(|bin| {
                let object = compile(bin, "helper.o", "int helper(void) { return 2; }\n", &["-c"]);
                make_executable(&object);
            })
            .await;
            assert_eq!(claimed, vec!["hello"]);
        }

        #[tokio::test]
        async fn pie_no_pie_and_static_pie_programs_are_claimed() {
            let claimed = scan_bin(|bin| {
                compile(bin, "nopie", MAIN, &["-no-pie"]);
                compile(
                    bin,
                    "staticpie",
                    "void _start(void) { __builtin_trap(); }\n",
                    &["-static-pie", "-nostdlib", "-fPIE"],
                );
            })
            .await;
            assert_eq!(claimed, vec!["hello", "nopie", "staticpie"]);
        }

        #[tokio::test]
        async fn static_non_pie_executable_is_claimed() {
            // ET_EXEC with no PT_INTERP and no dynamic section (Go, musl-static): only the
            // ET_EXEC rule keeps it.
            let claimed = scan_bin(|bin| {
                compile(
                    bin,
                    "staticexec",
                    "void _start(void) { __builtin_trap(); }\n",
                    &["-static", "-nostdlib", "-no-pie"],
                );
            })
            .await;
            assert_eq!(claimed, vec!["hello", "staticexec"]);
        }

        // The patches below edit a compiled ELF64 little-endian header table in place:
        // every target this module is gated to is that shape.
        const ELF_E_PHOFF: usize = 0x20;
        const ELF_E_SHOFF: usize = 0x28;
        const ELF_E_PHENTSIZE: usize = 0x36;
        const ELF_E_PHNUM: usize = 0x38;
        const ELF_E_SHENTSIZE: usize = 0x3a;
        const ELF_E_SHNUM: usize = 0x3c;
        const ELF_E_SHSTRNDX: usize = 0x3e;
        const PT_DYNAMIC: u32 = 2;

        fn patch_elf(path: &std::path::Path, patch: impl FnOnce(&mut Vec<u8>)) {
            let mut bytes = std::fs::read(path).expect("read fixture");
            patch(&mut bytes);
            std::fs::write(path, bytes).expect("write patched fixture");
        }

        fn set_u16(bytes: &mut [u8], offset: usize, value: u16) {
            bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }

        fn u64_at(bytes: &[u8], offset: usize) -> u64 {
            u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
        }

        /// Drops every section header, or leaves only the null one at the end of the file.
        fn replace_section_table(bytes: &mut Vec<u8>, keep_null_section: bool) {
            let (offset, count) = if keep_null_section {
                bytes.resize(bytes.len().next_multiple_of(8), 0);
                let offset = bytes.len() as u64;
                bytes.extend_from_slice(&[0u8; 64]);
                (offset, 1)
            } else {
                (0, 0)
            };
            bytes[ELF_E_SHOFF..ELF_E_SHOFF + 8].copy_from_slice(&offset.to_le_bytes());
            set_u16(bytes, ELF_E_SHENTSIZE, 64);
            set_u16(bytes, ELF_E_SHNUM, count);
            set_u16(bytes, ELF_E_SHSTRNDX, 0);
        }

        /// Rewrites `p_filesz` of the PT_DYNAMIC program header.
        fn set_dynamic_segment_size(bytes: &mut [u8], size: u64) {
            let table = u64_at(bytes, ELF_E_PHOFF) as usize;
            let entry_size = usize::from(u16::from_le_bytes([bytes[ELF_E_PHENTSIZE], bytes[ELF_E_PHENTSIZE + 1]]));
            let count = usize::from(u16::from_le_bytes([bytes[ELF_E_PHNUM], bytes[ELF_E_PHNUM + 1]]));
            let header = (0..count)
                .map(|index| table + index * entry_size)
                .find(|&header| u32::from_le_bytes(bytes[header..header + 4].try_into().unwrap()) == PT_DYNAMIC)
                .expect("a static-pie carries PT_DYNAMIC");
            bytes[header + 32..header + 40].copy_from_slice(&size.to_le_bytes());
        }

        const STATIC_PIE_SOURCE: &str = "void _start(void) { __builtin_trap(); }\n";
        const STATIC_PIE_ARGS: [&str; 3] = ["-static-pie", "-nostdlib", "-fPIE"];

        #[tokio::test]
        async fn static_pie_without_a_dynamic_section_is_still_claimed() {
            // A section table holding only the null entry has no SHT_DYNAMIC, but the loader
            // still runs the file from PT_DYNAMIC: the dropped verdict would lose a real program.
            let claimed = scan_bin(|bin| {
                let none = compile(bin, "nosections", STATIC_PIE_SOURCE, &STATIC_PIE_ARGS);
                patch_elf(&none, |bytes| replace_section_table(bytes, false));
                let null_only = compile(bin, "nullsection", STATIC_PIE_SOURCE, &STATIC_PIE_ARGS);
                patch_elf(&null_only, |bytes| replace_section_table(bytes, true));
            })
            .await;
            assert_eq!(claimed, vec!["hello", "nosections", "nullsection"]);
        }

        #[tokio::test]
        async fn malformed_dynamic_segment_is_kept() {
            // No section table, so only PT_DYNAMIC speaks; a table cut short is malformed,
            // not proof of a library.
            let claimed = scan_bin(|bin| {
                for (name, size) in [("cut_mid_entry", 8), ("cut_before_terminator", 16)] {
                    let path = compile(bin, name, STATIC_PIE_SOURCE, &STATIC_PIE_ARGS);
                    patch_elf(&path, |bytes| {
                        replace_section_table(bytes, false);
                        set_dynamic_segment_size(bytes, size);
                    });
                }
            })
            .await;
            assert_eq!(claimed, vec!["cut_before_terminator", "cut_mid_entry", "hello"]);
        }

        #[tokio::test]
        async fn shebang_script_is_claimed() {
            let claimed = scan_bin(|bin| {
                let script = bin.join("run.sh");
                std::fs::write(&script, b"#!/bin/sh\nexit 0\n").unwrap();
                make_executable(&script);
            })
            .await;
            assert_eq!(claimed, vec!["hello", "run.sh"]);
        }

        fn make_executable(path: &std::path::Path) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod fixture");
        }
    }
    /// A Windows host has no execute bit, so every file reads as not executable. This pins that value: the
    /// `executable` answer for a file no tool declares depends on the host that asks.
    #[cfg(windows)]
    #[test]
    fn a_windows_host_reads_every_file_as_not_executable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tool.sh");
        std::fs::write(&file, b"#!/bin/sh\nexit 0\n").unwrap();
        assert!(!unix_is_executable(&std::fs::metadata(&file).unwrap()));
    }
}
