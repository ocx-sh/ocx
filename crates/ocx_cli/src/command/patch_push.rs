// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::Parser;
use ocx_package::publisher::{Publisher, PushOutcome};
use ocx_package_manager::tasks::patch_discovery::{global_descriptor_id, patch_descriptor_id};

use crate::api::data::push::{LintOut, PushKind, PushReport};
use crate::options;
use crate::options::key::KeyOpt;
use crate::options::rekor_upload::RekorUploadOpt;
use crate::options::sign_endpoints::SignEndpointsOpt;
use crate::options::signature_format::SignatureFormatOpt;

/// Signing flags shared by `ocx config push` and `ocx patch push`.
///
/// The modifiers are refused without `--sign`, so a flag never silently does nothing.
#[derive(clap::Args)]
#[clap(group(
    clap::ArgGroup::new("signing_modifier")
        .args(["signature_format", "key", "rekor_upload", "no_rekor_upload", "fulcio_url", "rekor_url", "identity_token_file", "identity_token_stdin", "no_tty"])
        .multiple(true)
        .requires("sign")
))]
pub struct DocumentSigningArgs {
    /// Sign the pushed document before any tag is written
    #[arg(long_help = "\
        Sign the pushed document before any tag is written.\n\n\
        Opt-in: a push without it signs nothing. Keyless by default; `--key` selects a key pair. \
        Every tag is written after the signature, so a push that fails to sign writes no tag and \
        exits with the signing failure; the unsigned manifest stays in the registry, reachable by \
        digest only.")]
    #[clap(long = "sign")]
    pub(crate) sign: bool,

    #[clap(flatten)]
    pub(crate) endpoints: SignEndpointsOpt,

    #[clap(flatten)]
    pub(crate) signature_format: SignatureFormatOpt,

    #[clap(flatten)]
    pub(crate) key: KeyOpt,

    #[clap(flatten)]
    pub(crate) rekor_upload: RekorUploadOpt,
}

impl DocumentSigningArgs {
    /// The options a document push signs under; `None` without `--sign`.
    ///
    /// # Errors
    ///
    /// An offline run (a signature needs the registry and the signer), a forbidden endpoint URL, a malformed `--key` (exit 64), an unimplemented key backend (exit 82)
    /// or a keyless `--no-rekor-upload` (exit 64), each a `SignError` carrying the identifier.
    pub(crate) async fn resolve(
        &self,
        context: &crate::app::Context,
        identifier: &ocx_oci::PackageRef,
    ) -> anyhow::Result<Option<ocx_package_manager::SignOptions>> {
        use super::package_sign_common as common;
        use ocx_sign::sign::{SignError, SignErrorKind};

        if !self.sign {
            return Ok(None);
        }
        common::refuse_when_offline(context, identifier, SignErrorKind::OfflineSignRefused)?;
        let target = common::resolve_sigstore_pair(
            context.config_trust_sigstore(),
            identifier,
            self.key.is_key_mode(),
            self.endpoints.fulcio_url(),
            self.endpoints.rekor_url(),
        )?;
        // Wrapped in `SignError`, or the exit classification misses the kind and the envelope loses the identifier.
        let key = self
            .key
            .reference()
            .map_err(|kind| SignError::new(identifier.clone(), SignErrorKind::from(kind)))?;
        let rekor_upload = self
            .rekor_upload
            .enabled(self.key.is_key_mode(), target.configured_rekor_upload)
            .map_err(|kind| SignError::new(identifier.clone(), kind))?;
        let (fulcio_url, rekor_url) = target.endpoints(rekor_upload)?;
        let identity_token = common::resolve_override_token(
            self.endpoints.identity_token_file(),
            self.endpoints.identity_token_stdin(),
            identifier,
        )
        .await?;
        Ok(Some(ocx_package_manager::SignOptions {
            fulcio_url,
            rekor_url,
            identity_token,
            no_cache: false,
            no_tty: self.endpoints.no_tty(),
            key,
            rekor_upload,
            format: self.signature_format.write_format(),
        }))
    }
}

/// Arguments for `ocx patch push`.
// The derived usage line shows only `[OPTIONS] <FILE>`, because no flag is required in both forms.
#[derive(Parser)]
#[clap(
    override_usage = "ocx patch push [OPTIONS] --identifier <IDENTIFIER> <FILE>\n       \
                      ocx patch push [OPTIONS] --legacy <--global|--base <BASE-ID>> <FILE>",
    group(clap::ArgGroup::new("legacy_target").args(["global", "base"]))
)]
pub struct PatchPushArgs {
    /// Identifier under which the rule document is published (e.g. `corp/patches/java:1.2.0`)
    // Conflicts with each flag of the older format by name: clap drops a `requires` on an argument that
    // conflicts with a present one, so `-i ID --global` would parse and ignore `--global`.
    #[clap(
        short = 'i',
        long = "identifier",
        required_unless_present = "legacy",
        conflicts_with_all = ["legacy", "global", "base", "registry"]
    )]
    identifier: Option<options::Identifier>,

    /// Update rolling tags derived from the version tag
    ///
    /// Pushing `1.2.0` also updates `1.2`, `1`, and `latest`.
    #[clap(long = "cascade")]
    cascade: bool,

    #[clap(flatten)]
    signing: DocumentSigningArgs,

    /// (deprecated) Publish the older JSON descriptor, not a rule document
    ///
    /// Read by hosts still on the previous patch system. A descriptor has one fixed place per base in
    /// the patch registry, so it takes `--global` or `--base` instead of `--identifier`, and neither
    /// `--cascade` nor `--sign`. Removed in 1.0.0.
    // `signing_modifier` is named beside `sign` for the reason given on `identifier`.
    #[clap(
        long = "legacy",
        requires = "legacy_target",
        conflicts_with_all = ["cascade", "sign", "signing_modifier"]
    )]
    legacy: bool,

    /// Publish the descriptor that applies to every base
    ///
    /// Valid only with `--legacy`. Stored at the reserved `global` repository in the patch
    /// registry.
    #[clap(long = "global", requires = "legacy", conflicts_with = "base")]
    global: bool,

    /// Publish the descriptor that applies to this base
    ///
    /// Valid only with `--legacy`.
    #[clap(long = "base", value_name = "BASE-ID", requires = "legacy")]
    base: Option<options::Identifier>,

    /// Patch registry the descriptor goes to, as `HOST/PATH`
    /// (e.g. registry.corp.example/ocx-patches)
    ///
    /// Valid only with `--legacy`. Overrides the configured `[patches]` tier for this
    /// command, so you can publish to a new patch registry without first adding a `[patches]` config
    /// block. Defaults to the configured registry.
    #[clap(long = "registry", value_name = "HOST/PATH", requires = "legacy")]
    registry: Option<String>,

    /// The authored rule document to publish
    ///
    /// Scripts it names are read from plain file names beside it. With `--legacy`, the
    /// descriptor JSON file.
    #[arg(value_name = "FILE")]
    rules: PathBuf,
}

impl PatchPushArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        use ocx_package_manager::tasks::patch_publish::RuleSetPushRequest;

        // clap requires `--identifier` unless `--legacy` is given, so its absence selects the older format.
        let Some(named) = &self.identifier else {
            return self.push_legacy_descriptor(context).await;
        };
        let identifier = named.with_domain(context.default_registry())?;

        // Read before any registry contact, so an unreadable file fails with its path named.
        let authored = tokio::fs::read(&self.rules)
            .await
            .map_err(|error| ocx_util::error::FileError::new(&self.rules, error))
            .with_context(|| format!("reading rule document {}", self.rules.display()))?;
        // A bare file name has an empty parent; scripts then resolve against the working directory.
        let base_dir = match self.rules.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };

        let sign = self.signing.resolve(&context, &identifier).await?;
        let target = named.as_target(context.default_registry())?;
        Publisher::new(context.remote_client()?.clone())
            .ensure_auth(&target)
            .await?;

        let report = context
            .manager()
            .push_rule_set(&RuleSetPushRequest {
                identifier: identifier.clone(),
                authored,
                base_dir,
                cascade: self.cascade,
                sign: sign.as_ref(),
            })
            .await
            .map_err(anyhow::Error::new)?;

        for companion in &report.unresolvable_companions {
            context
                .ui()
                .warn(format!("companion '{companion}' does not resolve in its registry"));
        }
        context.api().report(&push_report(identifier, report))?;
        Ok(ExitCode::SUCCESS)
    }

    /// `--legacy`: pushes the version 1 descriptor to the place its readers look in.
    async fn push_legacy_descriptor(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let patches = super::patch_common::effective_patches(self.registry.as_deref(), &context)?;

        let descriptor = tokio::fs::read(&self.rules)
            .await
            .map_err(|error| ocx_util::error::FileError::new(&self.rules, error))
            .with_context(|| format!("reading descriptor file {}", self.rules.display()))?;
        // Validated before any network work, so a malformed file fails with its path named.
        ocx_package_manager::patch::PatchDescriptor::from_json_bytes(&descriptor)
            .with_context(|| format!("validating patch descriptor file {}", self.rules.display()))?;

        let base = match &self.base {
            Some(base) => Some(base.with_domain(context.default_registry())?),
            None => None,
        };
        let pushed = context
            .manager()
            .publish_patch_descriptor(&legacy_descriptor_target(&patches, base.as_ref()), &descriptor)
            .await
            .map_err(anyhow::Error::new)?;

        context.api().report(&legacy_descriptor_report(&pushed))?;
        Ok(ExitCode::SUCCESS)
    }
}

/// The repository a descriptor is stored in; without a base (`--global`) the reserved `global` one.
fn legacy_descriptor_target(
    patches: &ocx_config::patch::ResolvedPatchConfig,
    base: Option<&ocx_oci::PackageRef>,
) -> ocx_oci::PackageRef {
    match base {
        Some(base) => patch_descriptor_id(patches, base),
        None => global_descriptor_id(patches),
    }
}

/// The shared `PushReport`, marked `patch_descriptor`; its one tag is the reserved descriptor tag.
fn legacy_descriptor_report(pushed: &ocx_oci::PinnedIdentity) -> PushReport {
    let tag = ocx_oci::tag::InternalTag::PATCH_TAG.to_owned();
    let mut report = PushReport::from_outcome(
        pushed.identifier().clone(),
        PushOutcome::new(
            tag.clone(),
            pushed.digest().clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            ocx_oci::LayerCounts::default(),
        ),
    );
    report.kind = Some(PushKind::PatchDescriptor);
    report.tags_written = vec![tag];
    report
}

/// The shared `PushReport`, marked `patch_v2`, carrying the tags written and the authoring lints.
fn push_report(
    identifier: ocx_oci::PackageRef,
    report: ocx_package_manager::tasks::patch_publish::RuleSetPushReport,
) -> PushReport {
    // Primary first, so the rolling tags are everything after it.
    let cascade_tags = report.tags_written.iter().skip(1).cloned().collect();
    let mut pushed = PushReport::from_outcome(
        identifier,
        PushOutcome::new(
            report.tags_written.first().cloned().unwrap_or_default(),
            report.manifest_digest,
            cascade_tags,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            ocx_oci::LayerCounts::default(),
        ),
    );
    pushed.kind = Some(PushKind::PatchV2);
    pushed.signature = report
        .signature
        .map(|signed| super::package_sign_common::signature_report(pushed.identity.identifier(), None, signed.result));
    pushed.tags_written = report.tags_written;
    pushed.lints = report
        .lints
        .into_iter()
        .map(|lint| LintOut {
            rule: lint.rule,
            message: lint.message,
        })
        .collect();
    pushed
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_package_manager::patch::rule_set::Lint;
    use ocx_package_manager::tasks::patch_publish::RuleSetPushReport;

    fn pushed(tags: &[&str], lints: Vec<Lint>) -> serde_json::Value {
        let report = RuleSetPushReport {
            reference: "ocx.sh/corp/rules:1.2.0".to_owned(),
            manifest_digest: ocx_oci::Digest::Sha256("a".repeat(64)),
            lints,
            unresolvable_companions: Vec::new(),
            tags_written: tags.iter().map(ToString::to_string).collect(),
            signature: None,
        };
        let identifier = ocx_oci::PackageRef::parse_with_default_registry("corp/rules:1.2.0", "ocx.sh").unwrap();
        serde_json::to_value(push_report(identifier, report)).unwrap()
    }

    #[test]
    fn report_is_marked_patch_v2_with_tags_and_lints() {
        let value = pushed(
            &["1.2.0", "1.2", "1", "latest"],
            vec![Lint {
                code: "unless_without_present_guard",
                rule: "unguarded".to_owned(),
                message: "rule unguarded: unless on fact:x has no present guard".to_owned(),
            }],
        );
        assert_eq!(value["kind"], "patch_v2");
        assert_eq!(
            value["tags_written"],
            serde_json::json!(["1.2.0", "1.2", "1", "latest"])
        );
        assert_eq!(value["rolling_tags_written"], serde_json::json!(["1.2", "1", "latest"]));
        assert_eq!(value["lints"][0]["rule"], "unguarded");
        assert!(value["lints"][0]["message"].as_str().unwrap().contains("present guard"));
    }

    #[test]
    fn a_push_without_lints_omits_them() {
        let value = pushed(&["1.0.0"], Vec::new());
        assert!(value.get("lints").is_none());
    }

    #[test]
    fn a_legacy_descriptor_push_reports_the_reserved_tag_and_its_kind() {
        let identifier = ocx_oci::PackageRef::parse("patches.corp.com/global:__ocx.patch").unwrap();
        let pushed = ocx_oci::PinnedIdentity::new(identifier, ocx_oci::Digest::Sha256("a".repeat(64)));
        let value = serde_json::to_value(legacy_descriptor_report(&pushed)).unwrap();
        assert_eq!(value["kind"], "patch_descriptor");
        assert_eq!(value["identifier"], "patches.corp.com/global:__ocx.patch");
        assert_eq!(value["digest"], format!("sha256:{}", "a".repeat(64)));
        assert_eq!(value["tags_written"], serde_json::json!(["__ocx.patch"]));
        assert_eq!(value["rolling_tags_written"], serde_json::json!([]));
    }

    /// `--global` selects the reserved `global` repository and `--base` a path that names the base.
    #[test]
    fn a_legacy_descriptor_goes_to_the_global_repository_or_the_one_of_its_base() {
        let patches = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: "patches.corp.com".to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let global = legacy_descriptor_target(&patches, None);
        assert_eq!((global.registry(), global.repository()), ("patches.corp.com", "global"));

        let base = ocx_oci::PackageRef::parse("ocx.sh/cmake:3.28").unwrap();
        let own = legacy_descriptor_target(&patches, Some(&base));
        assert_eq!(own.registry(), "patches.corp.com");
        assert!(own.repository().contains("cmake"), "{own}");
    }

    #[test]
    fn sign_modifiers_without_sign_are_a_usage_error() {
        use clap::Parser as _;
        let refused =
            crate::app::Cli::try_parse_from(["ocx", "patch", "push", "-i", "corp/r:1", "--key", "k", "f.toml"]);
        assert!(refused.is_err(), "--key without --sign must be refused");
    }

    /// `-i` belongs to a rule document; `--global`, `--base` and `--registry` belong to `--legacy`.
    #[test]
    fn each_flag_belongs_to_one_of_the_two_formats() {
        use clap::Parser as _;
        use clap::error::ErrorKind;
        let parse = |words: &[&str]| crate::app::Cli::try_parse_from(["ocx", "patch", "push"].iter().chain(words));

        for accepted in [
            &["-i", "corp/r:1", "--cascade", "r.toml"][..],
            &["-i", "corp/r:1", "--sign", "--key", "k", "r.toml"],
            &["--legacy", "--global", "d.json"],
            &["--legacy", "--base", "cmake:1", "--registry", "h/p", "d.json"],
        ] {
            assert!(parse(accepted).is_ok(), "{accepted:?} must be accepted");
        }

        // Collected, not asserted one by one: a dropped relation names every call it lets through.
        let let_through: Vec<_> = [
            &["r.toml"][..],
            &["--cascade", "r.toml"],
            &["--legacy", "d.json"],
            &["--legacy", "--global"],
            &["--legacy", "--global", "--base", "cmake:1", "d.json"],
            &["--legacy", "--registry", "h/p", "d.json"],
            &["--global", "d.json"],
            &["--base", "cmake:1", "d.json"],
            &["--registry", "h/p", "d.json"],
            &["-i", "corp/r:1", "--global", "r.toml"],
            &["-i", "corp/r:1", "--base", "cmake:1", "r.toml"],
            &["-i", "corp/r:1", "--registry", "h/p", "r.toml"],
            &["-i", "corp/r:1", "--legacy", "--global", "r.toml"],
            &["--legacy", "--global", "--cascade", "d.json"],
            &["--legacy", "--global", "--sign", "d.json"],
            &["--legacy", "--global", "--key", "k", "d.json"],
        ]
        .into_iter()
        .filter(|words| {
            !parse(words).is_err_and(|error| {
                matches!(
                    error.kind(),
                    ErrorKind::ArgumentConflict | ErrorKind::MissingRequiredArgument
                )
            })
        })
        .collect();
        assert!(let_through.is_empty(), "not refused: {let_through:?}");
    }
}
