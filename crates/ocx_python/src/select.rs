// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Wheel selection: marker evaluation + tag-compatibility ranking per target.

use std::collections::BTreeSet;
use std::str::FromStr;

use uv_distribution_filename::{BuildTag, WheelFilename};
use uv_pep508::{MarkerEnvironment as UvMarkerEnvironment, MarkerEnvironmentBuilder, MarkerTree};
use uv_platform_tags::{
    AbiTag, Arch, CPythonAbiVariants, Os, Platform as UvPlatform, TagCompatibility, TagPriority, Tags, TagsOptions,
};

use crate::lock::{LockedPackage, LockedWheel, Pylock};
use crate::platform::{
    Implementation, LibcFamily, PythonTarget, TargetArchitecture, TargetOperatingSystem, VariantConstraints,
    marker_environment,
};

const DEFAULT_MANYLINUX_FLOOR: &str = "2_28";
const DEFAULT_MUSLLINUX_FLOOR: &str = "1_2";

/// A resolved wheel chosen for a package under a target.
#[derive(Debug, Clone)]
pub struct WheelRef {
    /// The distribution name (e.g. `"numpy"`).
    pub name: String,
    /// The pinned version (e.g. `"2.1.3"`).
    pub version: String,
    /// The wheel filename.
    pub filename: String,
    /// The wheel download URL, when the lock provides one.
    pub url: Option<String>,
    /// The wheel `sha256` hash (hex, no prefix).
    pub sha256: String,
}

/// Selects one wheel per applicable package for `target`; packages whose marker excludes the target are dropped.
///
/// # Errors
///
/// [`SelectError::NoCompatibleWheel`] when an applicable package has no compatible wheel,
/// [`SelectError::AbiMismatch`] when a selected wheel's ABI contradicts the pin (`cp313` vs `cp313t`),
/// [`SelectError::MissingUrl`] when the chosen wheel has no URL, [`SelectError::MarkerSyntax`] for an unparsable
/// marker, and [`SelectError::TargetModel`] when the target's axes do not form a `uv` tag model.
pub fn select_wheels(lock: &Pylock, target: &PythonTarget) -> Result<Vec<WheelRef>, SelectError> {
    let marker_env = build_marker_environment(target)?;
    let tags = build_target_tags(target)?;

    let target_label = target_label(target);
    let variant_label = variant_label(&target.variant);
    let interpreter_abi = target.effective_abi().to_string();
    let free_threaded = is_free_threaded(target);
    let wheel_priority = target.variant.wheel_priority.as_deref().unwrap_or(&[]);

    let mut selected = Vec::new();
    for package in &lock.packages {
        if !package_applies(package, &marker_env)? {
            continue;
        }

        let wheel = pick_wheel(package, &tags, &target_label, &variant_label, wheel_priority)?;

        // `naming` derives the repository path from this URL's host.
        let Some(url) = wheel.url.clone() else {
            return Err(SelectError::MissingUrl {
                package: package.name.clone(),
                filename: wheel.filename.clone(),
            });
        };

        selected.push(WheelRef {
            name: package.name.clone(),
            version: package.version.clone(),
            filename: wheel.filename.clone(),
            url: Some(url),
            sha256: wheel.sha256.clone(),
        });
    }

    validate_abi_consistency(&selected, &interpreter_abi, free_threaded)?;

    Ok(selected)
}

fn build_marker_environment(target: &PythonTarget) -> Result<UvMarkerEnvironment, SelectError> {
    let env = marker_environment(&target.platform, &target.interpreter);
    UvMarkerEnvironment::try_from(MarkerEnvironmentBuilder {
        implementation_name: &env.implementation_name,
        // CPython reports its interpreter version as the implementation version.
        implementation_version: &env.python_full_version,
        os_name: &env.os_name,
        platform_machine: &env.platform_machine,
        platform_python_implementation: &env.platform_python_implementation,
        platform_release: "",
        platform_system: &env.platform_system,
        platform_version: "",
        python_full_version: &env.python_full_version,
        python_version: &env.python_version,
        sys_platform: &env.sys_platform,
    })
    .map_err(|error| model_error("marker environment", error))
}

/// `true` when the package's marker matches the environment, or it has none.
fn package_applies(package: &LockedPackage, env: &UvMarkerEnvironment) -> Result<bool, SelectError> {
    let Some(marker) = package.marker.as_deref() else {
        return Ok(true);
    };
    let tree = MarkerTree::from_str(marker).map_err(|source| SelectError::MarkerSyntax {
        package: package.name.clone(),
        source: Box::new(source),
    })?;
    // Platform filtering of base packages evaluates with no extras.
    Ok(tree.evaluate(env, &[]))
}

/// Builds the ordered priority tag set; compatibility, never string equality, decides a match.
fn build_target_tags(target: &PythonTarget) -> Result<Tags, SelectError> {
    let platform = build_uv_platform(target)?;
    let version = parse_python_version(&target.interpreter.python_version)?;
    let implementation_name = match target.interpreter.implementation {
        Implementation::CPython => "cpython",
    };
    Tags::from_env(
        platform,
        version,
        implementation_name,
        // CPython's implementation version tracks its Python version.
        version,
        TagsOptions {
            // Only consulted for a `manylinux` OS; harmless for musl/macOS/Windows.
            manylinux_compatible: true,
            gil_disabled: is_free_threaded(target),
            ..TagsOptions::default()
        },
    )
    .map_err(|error| model_error("platform tag set", error))
}

struct Candidate<'a> {
    class_rank: usize,
    priority: TagPriority,
    build_tag: Option<BuildTag>,
    wheel: &'a LockedWheel,
}

impl Candidate<'_> {
    /// The sort key, highest wins; the filename makes the final tiebreak deterministic.
    fn key(&self) -> (usize, TagPriority, &Option<BuildTag>, &str) {
        (
            self.class_rank,
            self.priority,
            &self.build_tag,
            self.wheel.filename.as_str(),
        )
    }
}

/// The `wheel_priority` rank of a wheel: first-listed prefix ranks highest, `0` means no prefix matched.
fn class_rank<'a>(platform_tags: impl Iterator<Item = &'a str>, priority: &[String]) -> usize {
    platform_tags
        .filter_map(|tag| priority.iter().position(|prefix| tag.starts_with(prefix.as_str())))
        .map(|position| priority.len() - position)
        .max()
        .unwrap_or(0)
}

/// Returns the best admissible tag-compatible wheel of a package.
fn pick_wheel<'a>(
    package: &'a LockedPackage,
    tags: &Tags,
    target_label: &str,
    variant_label: &str,
    wheel_priority: &[String],
) -> Result<&'a LockedWheel, SelectError> {
    let mut best: Option<Candidate<'a>> = None;
    let mut available: BTreeSet<String> = BTreeSet::new();

    for wheel in &package.wheels {
        let Ok(parsed) = WheelFilename::from_str(&wheel.filename) else {
            continue;
        };
        let wheel_tags: Vec<String> = parsed.platform_tags().iter().map(ToString::to_string).collect();
        available.extend(wheel_tags.iter().cloned());
        if let TagCompatibility::Compatible(priority) = parsed.compatibility(tags) {
            let class_rank = class_rank(wheel_tags.iter().map(String::as_str), wheel_priority);
            // Excluded wheels keep their tags in `available` for the NoCompatibleWheel diagnostic.
            if !wheel_priority.is_empty() && class_rank == 0 {
                continue;
            }
            let candidate = Candidate {
                class_rank,
                priority,
                build_tag: parsed.build_tag().cloned(),
                wheel,
            };
            if best.as_ref().is_none_or(|best| candidate.key() > best.key()) {
                best = Some(candidate);
            }
        }
    }

    match best {
        Some(Candidate { wheel, .. }) => Ok(wheel),
        None => Err(SelectError::NoCompatibleWheel {
            package: package.name.clone(),
            target: target_label.to_string(),
            variant: variant_label.to_string(),
            available_tags: available.into_iter().collect(),
            wheel_priority: wheel_priority.to_vec(),
        }),
    }
}

/// Rejects a selected wheel whose CPython free-threaded flag contradicts the target's (`cp313` vs `cp313t`).
fn validate_abi_consistency(
    selected: &[WheelRef],
    interpreter_abi: &str,
    free_threaded: bool,
) -> Result<(), SelectError> {
    for wheel in selected {
        let Ok(parsed) = WheelFilename::from_str(&wheel.filename) else {
            continue;
        };
        for abi in parsed.abi_tags() {
            if let AbiTag::CPython { variant, .. } = abi
                && variant.contains(CPythonAbiVariants::Freethreading) != free_threaded
            {
                return Err(SelectError::AbiMismatch {
                    filename: wheel.filename.clone(),
                    wheel_abi: abi.to_string(),
                    interpreter_abi: interpreter_abi.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Maps the target's os/arch and libc floor into a `uv` [`UvPlatform`].
fn build_uv_platform(target: &PythonTarget) -> Result<UvPlatform, SelectError> {
    let arch = match target.platform.architecture {
        TargetArchitecture::Amd64 => Arch::X86_64,
        TargetArchitecture::Arm64 => Arch::Aarch64,
    };
    let os = match target.platform.operating_system {
        TargetOperatingSystem::Linux => linux_os(&target.variant)?,
        // ponytail: fixed permissive macOS 15.0 floor; derive it per target when the darwin leg lands.
        TargetOperatingSystem::Darwin => Os::Macos { major: 15, minor: 0 },
        TargetOperatingSystem::Windows => Os::Windows,
    };
    Ok(UvPlatform::new(os, arch))
}

fn linux_os(variant: &VariantConstraints) -> Result<Os, SelectError> {
    if variant.libc == Some(LibcFamily::Musl) {
        let floor = variant.min_musllinux.as_deref().unwrap_or(DEFAULT_MUSLLINUX_FLOOR);
        let (major, minor) = parse_libc_floor(floor)?;
        Ok(Os::Musllinux { major, minor })
    } else {
        let floor = variant.min_manylinux.as_deref().unwrap_or(DEFAULT_MANYLINUX_FLOOR);
        let (major, minor) = parse_libc_floor(floor)?;
        Ok(Os::Manylinux { major, minor })
    }
}

/// Parses a `python_version` marker value (`"3.13"`) into `(major, minor)`.
fn parse_python_version(version: &str) -> Result<(u8, u8), SelectError> {
    parse_pair(version, '.', "python major version", "python minor version")
}

/// Parses a libc floor in wheel-tag spelling (`"2_28"`) into `(major, minor)`.
fn parse_libc_floor(floor: &str) -> Result<(u16, u16), SelectError> {
    parse_pair(floor, '_', "libc floor major", "libc floor minor")
}

/// Parses the first two `sep`-separated parts of `text` as integers; a missing part is an empty, hence invalid, number.
fn parse_pair<T: std::str::FromStr<Err = std::num::ParseIntError>>(
    text: &str,
    sep: char,
    major_label: &str,
    minor_label: &str,
) -> Result<(T, T), SelectError> {
    let mut parts = text.split(sep);
    let major = parts
        .next()
        .unwrap_or_default()
        .parse::<T>()
        .map_err(|error| model_error(major_label, error))?;
    let minor = parts
        .next()
        .unwrap_or_default()
        .parse::<T>()
        .map_err(|error| model_error(minor_label, error))?;
    Ok((major, minor))
}

/// `true` when the target is free-threaded CPython (`cp313t`-style ABI).
fn is_free_threaded(target: &PythonTarget) -> bool {
    target.effective_abi().ends_with('t')
}

/// A short `os/arch` triple label for error messages.
fn target_label(target: &PythonTarget) -> String {
    let os = match target.platform.operating_system {
        TargetOperatingSystem::Linux => "linux",
        TargetOperatingSystem::Darwin => "darwin",
        TargetOperatingSystem::Windows => "windows",
    };
    let arch = match target.platform.architecture {
        TargetArchitecture::Amd64 => "amd64",
        TargetArchitecture::Arm64 => "arm64",
    };
    format!("{os}/{arch}")
}

/// A short variant label for error messages (`"default"`, `"musl-cp313t"`).
fn variant_label(variant: &VariantConstraints) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if variant.libc == Some(LibcFamily::Musl) {
        parts.push("musl");
    }
    if let Some(abi) = &variant.abi {
        parts.push(abi);
    }
    if parts.is_empty() {
        "default".to_string()
    } else {
        parts.join("-")
    }
}

fn model_error(context: &str, source: impl std::error::Error + Send + Sync + 'static) -> SelectError {
    SelectError::TargetModel {
        context: context.to_string(),
        source: Box::new(source),
    }
}

/// The Display suffix naming an active wheel filter; empty when there is none.
fn wheel_filter_note(wheel_priority: &[String]) -> String {
    if wheel_priority.is_empty() {
        return String::new();
    }
    format!("; wheel filter {wheel_priority:?} is in effect and excludes every wheel that matches none of its prefixes")
}

/// Errors from wheel selection.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SelectError {
    /// No wheel for an applicable package intersects the target tag set.
    #[error(
        "no compatible wheel for package '{package}' on target '{target}' (variant '{variant}'); available tags: {available_tags:?}{}",
        wheel_filter_note(.wheel_priority)
    )]
    NoCompatibleWheel {
        /// The package with no compatible wheel.
        package: String,
        /// The target triple (os/arch/libc).
        target: String,
        /// The variant name/constraints.
        variant: String,
        /// The platform tags present on the package's candidate wheels.
        available_tags: Vec<String>,
        /// The variant's `wheel_priority` filter; empty when none is set.
        wheel_priority: Vec<String>,
    },
    /// A selected binary wheel's ABI is inconsistent with the interpreter pin.
    #[error("wheel '{filename}' ABI '{wheel_abi}' is incompatible with interpreter ABI '{interpreter_abi}'")]
    AbiMismatch {
        /// The offending wheel filename.
        filename: String,
        /// The wheel's ABI tag.
        wheel_abi: String,
        /// The interpreter's ABI tag.
        interpreter_abi: String,
    },
    /// The wheel selected for a package carries no download URL.
    #[error("selected wheel '{filename}' for package '{package}' has no download URL")]
    MissingUrl {
        /// The package whose selected wheel has no URL.
        package: String,
        /// The URL-less wheel filename.
        filename: String,
    },
    /// A package's PEP 508 environment marker failed to parse.
    #[error("invalid PEP 508 marker for package '{package}'")]
    MarkerSyntax {
        /// The package whose marker failed to parse.
        package: String,
        /// The underlying `uv-pep508` parse error.
        #[source]
        source: Box<uv_pep508::Pep508Error>,
    },
    /// The target's own axes could not be turned into a `uv` tag model or marker environment.
    #[error("cannot build the selection tag model ({context})")]
    TargetModel {
        /// Which part of the model construction failed.
        context: String,
        /// The underlying `uv`/parse error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{InterpreterPin, TargetPlatform};

    // ── Inline fixtures (self-contained; no on-disk fixtures) ───────────────

    fn linux_amd64() -> PythonTarget {
        PythonTarget {
            platform: TargetPlatform {
                operating_system: TargetOperatingSystem::Linux,
                architecture: TargetArchitecture::Amd64,
            },
            variant: VariantConstraints {
                libc: Some(LibcFamily::Gnu),
                min_manylinux: Some("2_28".to_string()),
                min_musllinux: None,
                wheel_priority: None,
                abi: None,
            },
            interpreter: InterpreterPin {
                python_version: "3.13".to_string(),
                python_full_version: "3.13.1".to_string(),
                abi: "cp313".to_string(),
                implementation: Implementation::CPython,
            },
        }
    }

    fn linux_amd64_free_threaded() -> PythonTarget {
        let mut target = linux_amd64();
        target.variant.abi = Some("cp313t".to_string());
        target.interpreter.abi = "cp313t".to_string();
        target
    }

    fn wheel(filename: &str, sha256: &str) -> LockedWheel {
        LockedWheel {
            filename: filename.to_string(),
            url: Some(format!("https://example.test/{filename}")),
            sha256: sha256.to_string(),
        }
    }

    fn package(name: &str, version: &str, marker: Option<&str>, wheels: Vec<LockedWheel>) -> LockedPackage {
        LockedPackage {
            name: name.to_string(),
            version: version.to_string(),
            marker: marker.map(str::to_string),
            wheels,
        }
    }

    fn lock_of(packages: Vec<LockedPackage>) -> Pylock {
        Pylock {
            lock_version: "1.0".to_string(),
            requires_python: None,
            extras: Vec::new(),
            packages,
        }
    }

    // ── Step 4: ranking ─────────────────────────────────────────────────────

    #[test]
    fn selects_highest_priority_wheel_from_multi_wheel_package() {
        // A pure `any` wheel and an exact `cp313` manylinux wheel are both
        // compatible; the exact platform match ranks strictly higher.
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![
                wheel("numpy-2.1.3-py3-none-any.whl", "aaaa"),
                wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb"),
            ],
        )]);

        let selected = select_wheels(&lock, &linux_amd64()).expect("selection succeeds");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "numpy");
        assert_eq!(
            selected[0].filename,
            "numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl"
        );
        assert_eq!(selected[0].sha256, "bbbb");
        assert_eq!(
            selected[0].url.as_deref(),
            Some("https://example.test/numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl")
        );
    }

    // ── Step 2: marker filtering ────────────────────────────────────────────

    #[test]
    fn drops_package_excluded_by_platform_marker() {
        // colorama is Windows-only; on a linux target it must be dropped, not
        // failed — while an unmarked sibling is kept.
        let lock = lock_of(vec![
            package(
                "colorama",
                "0.4.6",
                Some("sys_platform == \"win32\""),
                vec![wheel("colorama-0.4.6-py3-none-any.whl", "cccc")],
            ),
            package(
                "click",
                "8.1.7",
                None,
                vec![wheel("click-8.1.7-py3-none-any.whl", "dddd")],
            ),
        ]);

        let selected = select_wheels(&lock, &linux_amd64()).expect("selection succeeds");
        let names: Vec<&str> = selected.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, vec!["click"], "colorama must be filtered out on linux");
    }

    // ── Step 3/4: abi3 spanning + universal wheels via compat ───────────────

    #[test]
    fn selects_abi3_wheel_spanning_minor_versions() {
        // A cp39-abi3 wheel is compatible with a cp313 interpreter (abi3 spans
        // CPython minors) — resolved by compat, not tag equality.
        let lock = lock_of(vec![package(
            "cryptography",
            "43.0.0",
            None,
            vec![wheel("cryptography-43.0.0-cp39-abi3-manylinux_2_28_x86_64.whl", "eeee")],
        )]);

        let selected = select_wheels(&lock, &linux_amd64()).expect("selection succeeds");
        assert_eq!(selected.len(), 1);
        assert_eq!(
            selected[0].filename,
            "cryptography-43.0.0-cp39-abi3-manylinux_2_28_x86_64.whl"
        );
    }

    #[test]
    fn selects_universal_wheels_via_compat_not_equality() {
        // py2.py3-none-any and pure py3-none-any both match a cp313 linux target
        // through tag-compat semantics (an `any` wheel matches every target).
        let lock = lock_of(vec![
            package(
                "six",
                "1.16.0",
                None,
                vec![wheel("six-1.16.0-py2.py3-none-any.whl", "ffff")],
            ),
            package("idna", "3.10", None, vec![wheel("idna-3.10-py3-none-any.whl", "gggg")]),
        ]);

        let selected = select_wheels(&lock, &linux_amd64()).expect("selection succeeds");
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].filename, "six-1.16.0-py2.py3-none-any.whl");
        assert_eq!(selected[1].filename, "idna-3.10-py3-none-any.whl");
    }

    // ── Step 4: distinguishable no-wheel failures ───────────────────────────

    #[test]
    fn no_wheel_anywhere_reports_empty_available_tags() {
        // uwsgi-shaped: no platform wheel at all → NoCompatibleWheel with an
        // empty available-tags set ("no wheel anywhere").
        let lock = lock_of(vec![package("uwsgi", "2.0.24", None, Vec::new())]);

        let error = select_wheels(&lock, &linux_amd64()).expect_err("no wheels means no selection");
        match error {
            SelectError::NoCompatibleWheel {
                package,
                available_tags,
                ..
            } => {
                assert_eq!(package, "uwsgi");
                assert!(
                    available_tags.is_empty(),
                    "no-wheel-anywhere must carry no available tags, got {available_tags:?}"
                );
            }
            other => panic!("expected NoCompatibleWheel, got {other:?}"),
        }
    }

    #[test]
    fn no_wheel_for_triple_reports_available_non_matching_tags() {
        // psycopg2-shaped: wheels exist for other triples (macOS, Windows) but
        // not linux → NoCompatibleWheel whose available_tags shows those tags,
        // making it distinguishable from the no-wheel-anywhere case.
        let lock = lock_of(vec![package(
            "psycopg2",
            "2.9.9",
            None,
            vec![
                wheel("psycopg2-2.9.9-cp313-cp313-macosx_11_0_arm64.whl", "hhhh"),
                wheel("psycopg2-2.9.9-cp313-cp313-win_amd64.whl", "iiii"),
            ],
        )]);

        let error = select_wheels(&lock, &linux_amd64()).expect_err("no linux wheel means no selection");
        match error {
            SelectError::NoCompatibleWheel {
                package,
                target,
                available_tags,
                ..
            } => {
                assert_eq!(package, "psycopg2");
                assert_eq!(target, "linux/amd64");
                assert!(
                    available_tags.contains(&"macosx_11_0_arm64".to_string()),
                    "available tags must surface the macOS wheel, got {available_tags:?}"
                );
                assert!(
                    available_tags.contains(&"win_amd64".to_string()),
                    "available tags must surface the Windows wheel, got {available_tags:?}"
                );
            }
            other => panic!("expected NoCompatibleWheel, got {other:?}"),
        }
    }

    // ── URL-less rejection ──────────────────────────────────────────────────

    #[test]
    fn rejects_selected_wheel_without_url() {
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![LockedWheel {
                filename: "numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl".to_string(),
                url: None,
                sha256: "bbbb".to_string(),
            }],
        )]);

        let error = select_wheels(&lock, &linux_amd64()).expect_err("a URL-less wheel is not mirrorable");
        match error {
            SelectError::MissingUrl { package, filename } => {
                assert_eq!(package, "numpy");
                assert_eq!(filename, "numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl");
            }
            other => panic!("expected MissingUrl, got {other:?}"),
        }
    }

    // ── Free-threaded ABI axis ──────────────────────────────────────────────

    #[test]
    fn free_threaded_target_selects_free_threaded_wheel() {
        // A cp313t target must pick the cp313t wheel; the non-free-threaded
        // cp313 wheel is not even tag-compatible with it.
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![
                wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb"),
                wheel("numpy-2.1.3-cp313-cp313t-manylinux_2_28_x86_64.whl", "tttt"),
            ],
        )]);

        let selected = select_wheels(&lock, &linux_amd64_free_threaded()).expect("selection succeeds");
        assert_eq!(selected.len(), 1);
        assert_eq!(
            selected[0].filename,
            "numpy-2.1.3-cp313-cp313t-manylinux_2_28_x86_64.whl"
        );
        assert_eq!(selected[0].sha256, "tttt");
    }

    // ── Decision B: wheel_priority ranking ───────────────────────────────────

    #[test]
    fn wheel_priority_flips_the_default_tag_priority_order() {
        // Same fixture as `selects_highest_priority_wheel_from_multi_wheel_package`,
        // where the exact manylinux wheel normally outranks the pure `any`
        // wheel — `wheel_priority: ["any"]` must flip that (mandatory for a
        // fully-static interpreter, which cannot dlopen the compiled wheel).
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![
                wheel("numpy-2.1.3-py3-none-any.whl", "aaaa"),
                wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb"),
            ],
        )]);
        let mut target = linux_amd64();
        target.variant.wheel_priority = Some(vec!["any".to_string()]);

        let selected = select_wheels(&lock, &target).expect("selection succeeds");
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].filename, "numpy-2.1.3-py3-none-any.whl");
        assert_eq!(selected[0].sha256, "aaaa");
    }

    #[test]
    fn wheel_priority_absent_matches_default_tag_priority_order() {
        // Backcompat lock: no `wheel_priority` set is the same fixture as above,
        // asserting the class rank is uniform (0) for every candidate, so the
        // exact manylinux wheel still wins on tag priority alone — unchanged
        // from `selects_highest_priority_wheel_from_multi_wheel_package`.
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![
                wheel("numpy-2.1.3-py3-none-any.whl", "aaaa"),
                wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb"),
            ],
        )]);
        assert!(linux_amd64().variant.wheel_priority.is_none());

        let selected = select_wheels(&lock, &linux_amd64()).expect("selection succeeds");
        assert_eq!(
            selected[0].filename,
            "numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl"
        );
    }

    #[test]
    fn wheel_priority_excludes_wheels_matching_no_listed_prefix() {
        // Admissibility: `["any"]` on a package shipping ONLY a compiled
        // manylinux wheel must EXCLUDE it (fail closed: the maintainer's
        // filter admits no binary wheel), not silently fall back to it.
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb")],
        )]);
        let mut target = linux_amd64();
        target.variant.wheel_priority = Some(vec!["any".to_string()]);

        let error = select_wheels(&lock, &target).expect_err("filter admits no wheel of this package");
        match error {
            SelectError::NoCompatibleWheel {
                package,
                available_tags,
                ..
            } => {
                assert_eq!(package, "numpy");
                assert!(
                    available_tags.contains(&"manylinux_2_28_x86_64".to_string()),
                    "the excluded wheel's tags must stay in the diagnostic set, got {available_tags:?}"
                );
            }
            other => panic!("expected NoCompatibleWheel, got {other:?}"),
        }
    }

    #[test]
    fn no_compatible_wheel_display_names_the_wheel_filter_only_when_set() {
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb")],
        )]);

        let unfiltered = select_wheels(&lock, &linux_amd64()).expect("no filter admits the manylinux wheel");
        assert_eq!(unfiltered.len(), 1);
        let mut target = linux_amd64();
        target.variant.wheel_priority = Some(vec!["any".to_string()]);
        let filtered = select_wheels(&lock, &target).expect_err("filter excludes the only wheel");
        let text = filtered.to_string();
        assert!(
            text.ends_with(
                "; wheel filter [\"any\"] is in effect and excludes every wheel that matches none of its prefixes"
            ),
            "got {text}"
        );
        assert!(
            text.contains("available tags: [\"manylinux_2_28_x86_64\"]"),
            "got {text}"
        );

        let bare = SelectError::NoCompatibleWheel {
            package: "numpy".to_string(),
            target: "linux/amd64".to_string(),
            variant: "v".to_string(),
            available_tags: vec!["any".to_string()],
            wheel_priority: Vec::new(),
        };
        assert_eq!(
            bare.to_string(),
            "no compatible wheel for package 'numpy' on target 'linux/amd64' (variant 'v'); available tags: [\"any\"]"
        );
    }

    #[test]
    fn wheel_priority_ranks_within_admitted_set() {
        // `["manylinux", "any"]` admits both wheels; the first-listed prefix
        // (manylinux) outranks the pure wheel even though both are admitted.
        let lock = lock_of(vec![package(
            "numpy",
            "2.1.3",
            None,
            vec![
                wheel("numpy-2.1.3-py3-none-any.whl", "aaaa"),
                wheel("numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl", "bbbb"),
            ],
        )]);
        let mut target = linux_amd64();
        target.variant.wheel_priority = Some(vec!["manylinux".to_string(), "any".to_string()]);

        let selected = select_wheels(&lock, &target).expect("selection succeeds");
        assert_eq!(
            selected[0].filename,
            "numpy-2.1.3-cp313-cp313-manylinux_2_28_x86_64.whl"
        );
    }

    #[test]
    fn wheel_priority_cannot_readmit_a_floor_excluded_wheel() {
        // A gnu/manylinux target ranking `musllinux` first still can't select
        // a musllinux-only package — ranking only reorders wheels that already
        // passed tag-compatibility, it never re-admits a floor-excluded one.
        let lock = lock_of(vec![package(
            "cryptography",
            "43.0.0",
            None,
            vec![wheel(
                "cryptography-43.0.0-cp313-cp313-musllinux_1_2_x86_64.whl",
                "eeee",
            )],
        )]);
        let mut target = linux_amd64();
        target.variant.wheel_priority = Some(vec!["musllinux".to_string()]);

        let error = select_wheels(&lock, &target).expect_err("musllinux wheel is not gnu-compatible");
        assert!(
            matches!(error, SelectError::NoCompatibleWheel { .. }),
            "expected NoCompatibleWheel, got {error:?}"
        );
    }
}
