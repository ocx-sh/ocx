// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Test-only: the classification tests of the `ocx_package_manager` family. Its types declare their own codes with `#[derive(Classify)]`.

use ocx_package_manager::error::DependencyError;
use ocx_package_manager::error::Error as PackageManagerError;
use ocx_package_manager::error::PackageErrorKind;
use ocx_package_manager::launch::LaunchError;
use ocx_package_manager::patch::PatchError;
use ocx_package_manager::record::RecordsError;

#[cfg(test)]
mod tests {
    use ocx_exit::{ClassifyExitCode, ExitCode};

    /// The chain walk the binary performs, over one error.
    fn classify<E: std::error::Error + 'static>(err: E) -> ExitCode {
        crate::exit::classify_library_error(&err as &(dyn std::error::Error + 'static))
    }

    use super::*;
    use ocx_oci::client::error::ClientError;
    use ocx_oci::package_ref::PackageRef;

    use ocx_package_manager::patch::snapshot::PatchSnapshot;

    use std::path::PathBuf;
    use tempfile::TempDir;

    // ── moved from ocx_package_manager::launch with the impl ──

    #[test]
    fn an_incomplete_frame_takes_the_generic_exit_code() {
        let error = LaunchError::IncompleteRecordInputs {
            command: "ocx exec".to_string(),
        };

        // A wiring fault in ocx, not something an operator can configure their
        // way out of, so it must not take a diagnostic code that would send them
        // looking at their config.
        assert_eq!(error.classify(), Some(ExitCode::Failure));
    }

    #[test]
    fn a_spawn_failure_defers_its_exit_code_to_the_io_error() {
        let error = LaunchError::Spawn {
            resolved: PathBuf::from("/store/cmake/content/bin/cmake"),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };

        // `None` hands the decision to the chain walker, which reaches the
        // `io::Error` and its 77 — the behaviour the three exec sites had before
        // they were folded into this seam.
        assert_eq!(error.classify(), None);
    }

    // ── moved from ocx_package_manager::composer with the impl ──

    /// A bad `[packages] writable` entry exits 78.
    #[test]
    fn a_bad_writable_entry_is_a_config_error() {
        let error = PackageManagerError::from(ocx_package_manager::protection::WritablePackageInvalid {
            entry: "acme/flutter:3".to_owned(),
            reason: "has a tag, write the name only",
        });
        assert_eq!(classify(error), ExitCode::ConfigError);
    }

    // ── moved from ocx_package_manager::error with the impl ──

    // ── moved from ocx_package_manager::launcher::body with the impl ──

    /// The refusal is a `DataError` (65) at the CLI boundary — the same code its
    /// sibling `LauncherUnsafeCharacter` carries, because both are a
    /// well-formed request naming an unusable value.
    #[test]
    fn the_absoluteness_refusal_classifies_as_a_data_error() {
        let error = ocx_package_manager::Error::ToolchainHomeNotAbsolute {
            value: "rel/proj".to_string(),
        };
        assert_eq!(
            error.classify(),
            Some(ExitCode::DataError),
            "a relative toolchain home must exit 65, not fall through to the generic failure code"
        );
    }

    /// The refusal is a `DataError` (65), the same code both its siblings
    /// carry: a well-formed request naming a value that cannot be rendered.
    #[test]
    fn the_utf8_refusal_classifies_as_a_data_error() {
        assert_eq!(
            ocx_package_manager::Error::LauncherPathNotUtf8 {
                path: "/w/pro\u{fffd}j".to_string(),
            }
            .classify(),
            Some(ExitCode::DataError),
            "an unrenderable baked path must exit 65, not fall through to the generic code"
        );
    }

    // ── moved from ocx_package_manager::tasks::install with the impl ──

    /// An install that refuses a recorded layer link (`LinkUnresolved`) rides inside `AssembleError::File`, so it
    /// maps to `InternalFile` and exits 74; only an escape is a data error.
    ///
    /// Reds on: the variant gaining its own `Classify` arm or being wrapped as `Archive`.
    #[test]
    fn an_unresolved_recorded_link_flattens_to_internal_file_and_exits_74() {
        use ocx_store::file_structure::{AssembleError, AssemblyError};

        let refusal = AssembleError::File(ocx_util::error::FileError::new(
            "gone",
            std::io::Error::other(AssemblyError::LinkUnresolved {
                link: PathBuf::from("gone"),
                reason: "it does not resolve to anything".to_string(),
            }),
        ));
        let error = PackageManagerError::from(refusal);
        assert!(
            matches!(error, PackageManagerError::InternalFile(_, _)),
            "got {error:?}"
        );
        let boxed = anyhow::Error::from(PackageManagerError::InstallFailed(vec![PackageError::new(
            ocx_oci::PackageRef::new_registry("cmake", "example.com").clone_with_tag("1.1.0"),
            PackageErrorKind::Internal(error),
        )]));
        assert_eq!(crate::exit::classify_library_error(boxed.as_ref()), ExitCode::IoError);
    }

    // ── moved from ocx_package_manager::tasks::patch_discovery with the impl ──

    // ── moved from ocx_package_manager::tasks::sbom with the impl ──

    // ── moved from ocx_package_manager::patch::snapshot with the impl ──

    /// A snapshot file carrying a superseded `version` is refused with an error
    /// naming `ocx patch freeze`. There is no reader for the older shape: a
    /// snapshot is derived state, re-resolved offline in seconds.
    #[tokio::test(flavor = "multi_thread")]
    async fn superseded_snapshot_version_is_refused_with_a_freeze_remedy() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("patches.snapshot.json");
        std::fs::write(
            &path,
            r#"{"version":1,"companions":{"example.com/ca-bundle":"sha256:cc"},"descriptors":{}}"#,
        )
        .unwrap();

        let error = PatchSnapshot::read(&path)
            .await
            .expect_err("a superseded snapshot version must not be read");

        let message = format!("{error}");
        assert!(
            message.contains("ocx patch freeze"),
            "the refusal must name the command that rewrites the snapshot; got: {message}"
        );
        assert!(
            message.contains("version 1"),
            "the refusal must name the version it found; got: {message}"
        );
        assert_eq!(
            ClassifyExitCode::classify(&error),
            Some(ExitCode::DataError),
            "a stale persisted format is malformed input for this binary (65)"
        );
    }

    // ── moved from ocx_package_manager::record::policy with the impl ──

    /// `[records] required = true` with no sink is **78**, not 74.
    ///
    /// Recovered from the pin row `crates/ocx_lib/src/record/error.rs:98`
    /// (`| Self::RequiredWithoutSink => ExitCode::ConfigError`). The assertion moved out of
    /// `record/policy.rs::an_explicit_required_true_without_a_sink_is_refused`.
    ///
    /// A posture with nothing to write to is a fault in the config chain, fixed
    /// by adding a `dir` or dropping `required`; 74 would send the operator
    /// looking at disk permissions instead. Its `Io` sibling is asserted beside
    /// it so the split is what is pinned, not a constant.
    #[test]
    fn an_explicit_required_true_without_a_sink_is_refused() {
        assert_eq!(
            RecordsError::RequiredWithoutSink.classify(),
            Some(ExitCode::ConfigError)
        );
        assert_eq!(
            crate::exit::classify_library_error(&RecordsError::RequiredWithoutSink),
            ExitCode::ConfigError,
            "the remedy is an edit to the config chain, so it must not arrive as the sink's 74"
        );

        let unwritable = RecordsError::Io {
            path: PathBuf::from("/var/records/run.json"),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert_eq!(
            unwritable.classify(),
            Some(ExitCode::IoError),
            "the contrast is what makes the 78 above a statement rather than a constant"
        );
    }

    // ── moved from ocx_package_manager::tasks::attest with the impl ──

    // ── moved from ocx_package_manager::error with the impl ──

    use ocx_package_manager::error::PackageError;

    /// A digest handed to a tag-only command is a usage mistake, not malformed data.
    #[test]
    fn symlink_requires_tag_is_a_usage_error_alone_and_in_a_batch() {
        let entry = || {
            PackageError::new(
                ocx_oci::PackageRef::new_registry("a", "example.com"),
                PackageErrorKind::SymlinkRequiresTag,
            )
        };
        assert_eq!(
            PackageErrorKind::SymlinkRequiresTag.classify(),
            Some(ExitCode::UsageError)
        );
        assert_eq!(
            PackageManagerError::UninstallFailed(vec![entry()]).classify(),
            Some(ExitCode::UsageError)
        );
    }

    /// A batch classifies from its input-order-first entry, not from whichever
    /// task happened to finish first.
    #[test]
    fn inspect_failed_classifies_from_first_error() {
        let errors = vec![
            PackageError::new(
                ocx_oci::PackageRef::new_registry("a", "example.com"),
                PackageErrorKind::NotFound,
            ),
            PackageError::new(
                ocx_oci::PackageRef::new_registry("b", "example.com"),
                PackageErrorKind::SymlinkRequiresTag,
            ),
        ];
        assert_eq!(
            PackageManagerError::InspectFailed(errors).classify(),
            Some(ExitCode::NotFound)
        );
    }

    #[test]
    fn select_failed_classifies_from_first_error() {
        let errors = vec![PackageError::new(
            ocx_oci::PackageRef::new_registry("a", "example.com"),
            PackageErrorKind::SelectionAmbiguous(vec![]),
        )];
        assert_eq!(
            PackageManagerError::SelectFailed(errors).classify(),
            Some(ExitCode::DataError)
        );
    }

    /// A vanished required descriptor names discovery, not install, and exits 79.
    #[test]
    fn discover_failed_classifies_a_vanished_descriptor_as_not_found() {
        let descriptor = ocx_oci::PackageRef::new_registry("global", "patches.example.com");
        let errors = vec![PackageError::new(
            ocx_oci::PackageRef::new_registry("a", "example.com"),
            PackageErrorKind::PatchDiscovery(PatchError::DescriptorVanished {
                identifier: Box::new(descriptor),
            }),
        )];
        let error = PackageManagerError::DiscoverFailed(errors);
        assert!(
            error.to_string().starts_with("failed to discover patches for package"),
            "got: {error}"
        );
        assert_eq!(crate::exit::classify_library_error(&error), ExitCode::NotFound);
    }

    // ── moved from ocx_package_manager::error with the impl ──

    /// The install/`pull_layer` route's exit-code contract, end to end. A
    /// registry-served hostile layer refuses inside `pull_layer`; the archive
    /// traversal error surfaces wrapped as `ClientError::internal(...)`, is folded
    /// into a `PackageErrorKind` at the `?` site, then batched into `InstallFailed`.
    /// The batch must classify to `DataError` (65) — the same code the
    /// operator-chosen `--extract` route already returns. A hardcoded `Failure`
    /// in `ClientError::Internal`'s `classify` made `ocx package install` exit 1
    /// on this security refusal, which is what
    /// `test_a_registry_served_hostile_layer_is_refused_on_install` observed
    /// before the delegation fix. `classify_error` on the `anyhow`-boxed batch
    /// mirrors what `main.rs` runs.
    #[test]
    fn install_batch_with_a_client_wrapped_traversal_refusal_classifies_as_data_error() {
        // The bare archive refusal, exactly as `pull_layer_with_caps` now hands
        // it over: the archive tier raises its own error, so the wide
        // `ocx_lib::Error::Archive` wrapper is no longer on this route and a
        // test that still built one would stop pinning the real chain.
        let traversal = ocx_util::archive::Error::SymlinkEscape {
            link: std::path::PathBuf::from("escape"),
            target: std::path::PathBuf::from("../../../../etc"),
        };
        // The exact wrap the registry layer-pull route produces: the archive
        // refusal boxed under `ClientError::internal`, folded into a
        // `PackageErrorKind` the way `From<ClientError>` does at the `?` site.
        let kind = PackageErrorKind::from(ClientError::internal(traversal));
        let entry = PackageError::new(
            ocx_oci::PackageRef::new_registry("cmake", "example.com").clone_with_tag("1.1.0"),
            kind,
        );
        let boxed = anyhow::Error::from(PackageManagerError::InstallFailed(vec![entry]));
        assert_eq!(crate::exit::classify_library_error(boxed.as_ref()), ExitCode::DataError);
    }

    // ── moved from ocx_package_manager::tasks::patch_discovery with the impl ──

    /// Design § 5.2: every refusal `PackageManager::vendor` raises exits with the documented code and slug.
    ///
    /// Reds on: a vendor variant or a wrapped resolution, trust or I/O failure taking another code or slug
    /// than its table row.
    #[test]
    fn vendor_refusals_exit_with_their_documented_code_and_slug() {
        use crate::exit::tests::assert_detail;
        use ocx_package_manager::VendorError;
        use ocx_package_manager::tasks::signer_rounds::RoundsError;

        let rows: Vec<(VendorError, ExitCode, &str)> = vec![
            (
                VendorError::OutputNotEmpty {
                    path: PathBuf::from("/out"),
                },
                ExitCode::UsageError,
                "vendor_output_not_empty",
            ),
            (
                VendorError::PathUnrepresentable { path: "/x".into() },
                ExitCode::DataError,
                "vendor_path_unrepresentable",
            ),
            (
                VendorError::Package(PackageManagerError::InternalFile(
                    PathBuf::from("/out"),
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                )),
                ExitCode::PermissionDenied,
                "permission_denied",
            ),
            (
                VendorError::Package(PackageManagerError::from(ocx_project::Error::from(
                    ocx_project::ProjectError::new(
                        PathBuf::from("/work/ocx.lock"),
                        ocx_project::error::ProjectErrorKind::NoHostLeaf {
                            name: "pnpm".into(),
                            platform: "darwin/amd64".into(),
                        },
                    ),
                ))),
                ExitCode::ConfigError,
                "no_host_platform_manifest",
            ),
            (
                VendorError::Package(PackageManagerError::ResolveFailed(vec![PackageError::new(
                    ocx_oci::PackageRef::new_registry("tool", "example.com"),
                    PackageErrorKind::NotFound,
                )])),
                ExitCode::NotFound,
                "package_not_found",
            ),
            (
                VendorError::Package(PackageManagerError::ResolveFailed(vec![PackageError::new(
                    ocx_oci::PackageRef::new_registry("tool", "example.com"),
                    PackageErrorKind::Internal(PackageManagerError::Rounds(RoundsError::PublishersRequired {
                        package: "example.com/tool".into(),
                        registry: "example.com".into(),
                        root: "example.com".into(),
                    })),
                )])),
                ExitCode::PolicyBlocked,
                "publishers_required",
            ),
            (
                VendorError::Package(PackageManagerError::OfflineMode),
                ExitCode::PolicyBlocked,
                "offline_mode",
            ),
        ];
        for (error, code, slug) in &rows {
            assert_eq!(crate::exit::classify_error(error), *code, "{error:?}");
            assert_detail(error, slug);
        }
    }

    /// Reds on: a package-manager slug, batched, delegated or walked, naming another cause than the
    /// exit code does.
    #[test]
    fn package_manager_details_name_the_cause_that_decides_the_code() {
        use crate::exit::tests::assert_detail;
        use ocx_package::metadata::entrypoint::EntrypointName;
        use ocx_util::singleflight;

        let entry = |kind| PackageError::new(ocx_oci::PackageRef::new_registry("a", "example.com"), kind);
        let batch = vec![
            entry(PackageErrorKind::NotFound),
            entry(PackageErrorKind::SymlinkRequiresTag),
        ];
        assert_detail(&PackageManagerError::InspectFailed(batch), "package_not_found");
        let platform_miss = PackageManagerError::InstallFailed(vec![entry(PackageErrorKind::NoBuildForPlatform {
            platform: "linux/arm64+libc.glibc".into(),
            available: vec!["linux/arm64/v8".parse().unwrap()],
        })]);
        assert_eq!(platform_miss.classify(), Some(ExitCode::NotFound));
        assert_detail(&platform_miss, "package_not_found");
        let traversal = || ocx_util::archive::Error::SymlinkEscape {
            link: PathBuf::from("escape"),
            target: PathBuf::from("../../../../etc"),
        };
        assert_detail(
            &PackageErrorKind::from(ClientError::internal(traversal())),
            "archive_symlink_escape",
        );
        let wrapped = PackageErrorKind::from(ClientError::internal(traversal()));
        assert_detail(
            &PackageManagerError::InstallFailed(vec![entry(wrapped)]),
            "archive_symlink_escape",
        );
        let vanished = PackageErrorKind::PatchDiscovery(PatchError::DescriptorVanished {
            identifier: Box::new(ocx_oci::PackageRef::new_registry("global", "patches.example.com")),
        });
        assert_detail(
            &PackageManagerError::DiscoverFailed(vec![entry(vanished)]),
            "patch_descriptor_vanished",
        );
        assert_detail(&PackageManagerError::OfflineMode, "offline_mode");

        let spawn = LaunchError::Spawn {
            resolved: PathBuf::from("/store/cmake/content/bin/cmake"),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert_detail(&spawn, "permission_denied");
        let opaque = LaunchError::Spawn {
            resolved: PathBuf::from("/store/cmake/content/bin/cmake"),
            source: std::io::Error::other("exec format error"),
        };
        assert_detail(&opaque, "launch_spawn_failed");
        let incomplete = LaunchError::IncompleteRecordInputs {
            command: "ocx exec".to_string(),
        };
        assert_detail(&incomplete, "record_inputs_incomplete");

        let hex = "a".repeat(64);
        let owner = |name: &str| {
            let reference: ocx_oci::PackageRef = format!("ocx.sh/{name}:1.0@sha256:{hex}")
                .parse()
                .expect("a pinned reference");
            ocx_oci::PinnedPackageRef::try_from(reference).expect("the reference carries a digest")
        };
        let collision = PackageErrorKind::EntrypointCollision {
            name: EntrypointName::try_from("cmake").expect("a valid entrypoint name"),
            owners: vec![owner("foo"), owner("bar")],
        };
        let shared = singleflight::SharedError::for_test(collision);
        let setup = DependencyError::SetupFailed(singleflight::Error::Failed(shared));
        assert_detail(&setup, "entry_point_collision");
    }

    /// `PackageErrorKind::RequiredCompanionFailed` delegates exit-code
    /// classification to the inner `source` error.
    ///
    /// This ensures the exit code reflects the root cause (e.g. `NotFound`
    /// → exit 79) rather than a generic companion-failure code.
    ///
    /// Traces: STUB MANIFEST §3 classification arm delegates to `source.classify()`.
    #[test]
    fn required_companion_failed_exit_code_delegates_to_source() {
        use ocx_exit::ExitCode;
        use ocx_package_manager::error::PackageErrorKind;

        // Source = NotFound → should classify to NotFound (79).
        let kind = PackageErrorKind::RequiredCompanionFailed {
            companion: PackageRef::parse("patches.corp.com/ca:latest").expect("valid"),
            source: Box::new(PackageErrorKind::NotFound),
        };
        let code = kind.classify();
        assert_eq!(
            code,
            Some(ExitCode::NotFound),
            "RequiredCompanionFailed with NotFound source must classify as NotFound"
        );
    }

    /// A required companion refused for reaching a second digest of a repository the env already
    /// carries exits 65, the same as the conflict on a plain composition.
    #[test]
    fn required_companion_failed_on_a_digest_conflict_classifies_as_data_error() {
        use ocx_package_manager::error::PackageError;

        let conflict = DependencyError::Conflict {
            repository: ocx_oci::Repository::from(&PackageRef::new_registry("dep", "example.com")),
            identifiers: Vec::new(),
        };
        let kind = PackageErrorKind::RequiredCompanionFailed {
            companion: PackageRef::parse("patches.corp.com/ca:latest").expect("valid"),
            source: Box::new(PackageErrorKind::Internal(PackageManagerError::from(conflict))),
        };
        let entry = PackageError::new(PackageRef::new_registry("", ""), kind);
        let boxed = anyhow::Error::from(PackageManagerError::ResolveFailed(vec![entry]));
        assert_eq!(crate::exit::classify_library_error(boxed.as_ref()), ExitCode::DataError);
    }

    // recovered from crate::exit::classify
    /// `DependencyError::SetupFailed` itself returns `None` from `classify()` so the
    /// chain walker continues via `source()`. With `singleflight::Error::Failed` carrying
    /// `#[source]` and `SharedError::source()` exposing the wrapped error directly, the
    /// walker reaches the inner `PackageErrorKind::EntrypointCollision` and recovers
    /// `ExitCode::DataError`. Before the chain fix, the walker stopped at the wrapper
    /// and fell through to `ExitCode::Failure` — masking the typed discriminant.
    #[test]
    fn dependency_setup_failed_singleflight_collision_classifies_to_data_error() {
        use ocx_package::metadata::entrypoint::EntrypointName;
        use ocx_util::singleflight;

        let name = EntrypointName::try_from("cmake").unwrap();
        let hex = "a".repeat(64);
        let id_a: ocx_oci::PackageRef = format!("ocx.sh/foo:1.0@sha256:{hex}").parse().unwrap();
        let id_b: ocx_oci::PackageRef = format!("ocx.sh/bar:1.0@sha256:{hex}").parse().unwrap();
        let inner = PackageErrorKind::EntrypointCollision {
            name,
            owners: vec![
                ocx_oci::PinnedPackageRef::try_from(id_a).unwrap(),
                ocx_oci::PinnedPackageRef::try_from(id_b).unwrap(),
            ],
        };
        let shared = singleflight::SharedError::for_test(inner);
        let err = DependencyError::SetupFailed(singleflight::Error::Failed(shared));
        assert_eq!(classify(err), ExitCode::DataError);
    }

    // ── ADR § 9.7 rungs ──

    fn rung<K>(error: &K, slug: &str, code: ExitCode)
    where
        K: ocx_exit::ClassifyErrorKind + std::error::Error,
    {
        super::super::ocx_config::assert_rung(error, slug, code);
    }

    fn patch_fields() -> (String, String) {
        ("registry.example/rules:1".to_owned(), "detail".to_owned())
    }

    #[test]
    fn rule_set_invalid_rung_65() {
        let error = ocx_package_manager::patch::rule_set::RuleSetError::Invalid { detail: "d".to_owned() };
        rung(&error, "rule_set_invalid", ExitCode::DataError);
    }

    #[test]
    fn document_artifact_unexpected_rung_65() {
        let error = ocx_package_manager::tasks::config_chain::DocumentError::ArtifactUnexpected {
            reference: "registry.example/cfg:1".to_owned(),
            detail: "wrong type".to_owned(),
        };
        rung(&error, "document_artifact_unexpected", ExitCode::DataError);
    }

    #[test]
    fn artifact_not_a_package_rung_65() {
        rung(
            &PackageErrorKind::ArtifactNotAPackage { actual: None },
            "artifact_not_a_package",
            ExitCode::DataError,
        );
    }

    #[test]
    fn patch_rule_script_failed_rung_65() {
        let (source_name, detail) = patch_fields();
        let error = PatchError::RuleScriptFailed {
            rule: "r".to_owned(),
            source_name,
            detail,
        };
        rung(&error, "patch_rule_script_failed", ExitCode::DataError);
    }

    #[test]
    fn patch_subject_incomplete_rung_65() {
        let (source_name, detail) = patch_fields();
        let error = PatchError::SubjectIncomplete {
            rule: "r".to_owned(),
            source_name,
            detail,
        };
        rung(&error, "patch_subject_incomplete", ExitCode::DataError);
    }

    #[test]
    fn patch_source_unsynced_rung_78() {
        let (source_name, detail) = patch_fields();
        let error = PatchError::SourceUnsynced { source_name, detail };
        rung(&error, "patch_source_unsynced", ExitCode::ConfigError);
    }

    #[test]
    fn document_not_found_rung_79() {
        let error = ocx_package_manager::tasks::config_chain::DocumentError::NotFound {
            reference: "registry.example/cfg:1".to_owned(),
        };
        rung(&error, "document_not_found", ExitCode::NotFound);
    }

    #[test]
    fn patch_snapshot_descriptor_missing_rung_79() {
        let digest = ocx_oci::Digest::try_from(format!("sha256:{}", "a".repeat(64))).unwrap();
        let error = PatchError::SnapshotDescriptorMissing {
            identifier: Box::new(ocx_oci::PackageRef::new_registry("rules", "example.com")),
            digest,
        };
        rung(&error, "patch_snapshot_descriptor_missing", ExitCode::NotFound);
    }

    #[test]
    fn document_signature_required_rung_81() {
        let error = ocx_package_manager::tasks::document_trust::DocumentTrustError::SignatureRequired {
            target: "registry.example/cfg".to_owned(),
            detail: "no signature".to_owned(),
        };
        rung(&error, "document_signature_required", ExitCode::PolicyBlocked);
    }

    #[test]
    fn patch_rule_unsupported_rung_82() {
        let (source_name, detail) = patch_fields();
        let error = PatchError::RuleUnsupported {
            rule: "r".to_owned(),
            source_name,
            detail,
        };
        rung(&error, "patch_rule_unsupported", ExitCode::Unsupported);
    }
    // ── `self update` / `self update --check`: every skip reason is an error by its cause ──

    /// What a caller of `ocx self update` is told for `reason`: its exit code and detail slug.
    fn self_update_verdict(reason: ocx_package_manager::SkippedReason) -> (ExitCode, &'static str) {
        use ocx_exit::ClassifyErrorKind;
        let error = reason.into_error().expect("a skip with a cause becomes an error");
        let slug = crate::exit::detail_slug(error.kind_detail());
        crate::exit::tests::assert_detail(&error, slug);
        (crate::exit::classify_error(&error), slug)
    }

    #[test]
    fn self_update_offline_is_the_offline_refusal_81() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::Offline),
            (ExitCode::PolicyBlocked, "offline_mode")
        );
    }

    #[test]
    fn self_update_registry_probe_failure_keeps_the_registry_classification() {
        use ocx_package_manager::SkippedReason;
        let probe = |source: ClientError| {
            SkippedReason::RegistryProbeFailed(Box::new(ocx_index::error::Error::OciClient(source)))
        };
        let (auth, _) = self_update_verdict(probe(ClientError::Authentication(Box::new(std::io::Error::other(
            "denied",
        )))));
        assert_eq!(auth, ExitCode::AuthError);
        let (transient, _) = self_update_verdict(probe(ClientError::RegistryTransient(Box::new(
            std::io::Error::other("503"),
        ))));
        assert_eq!(transient, ExitCode::TempFail);
        let (down, _) = self_update_verdict(probe(ClientError::Registry(Box::new(std::io::Error::other("refused")))));
        assert_eq!(down, ExitCode::Unavailable);
    }

    #[test]
    fn self_update_missing_repository_is_not_found_79() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::NotFound),
            (ExitCode::NotFound, "repository_not_found")
        );
    }

    #[test]
    fn self_update_no_release_tag_is_not_found_79() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::NoReleaseTag),
            (ExitCode::NotFound, "self_update_no_release")
        );
    }

    #[test]
    fn self_update_unreadable_own_version_is_data_error_65() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::Bootstrap),
            (ExitCode::DataError, "self_version_unreadable")
        );
    }

    #[test]
    fn self_update_unparseable_own_version_is_data_error_65() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::UnparseableCurrent("dev-build".to_owned())),
            (ExitCode::DataError, "self_version_unparseable")
        );
    }

    #[test]
    fn self_update_unparseable_release_tag_is_data_error_65() {
        use ocx_package_manager::SkippedReason;
        assert_eq!(
            self_update_verdict(SkippedReason::UnparseableLatest),
            (ExitCode::DataError, "self_release_unparseable")
        );
    }

    /// A throttle is no failure: it has no error, and a zero interval never produces one.
    #[test]
    fn self_update_throttled_has_no_error() {
        assert!(ocx_package_manager::SkippedReason::Throttled.into_error().is_none());
    }
}
