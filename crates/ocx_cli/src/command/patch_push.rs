// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use ocx_package::publisher::{Publisher, PushOutcome};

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
#[derive(Parser)]
pub struct PatchPushArgs {
    /// Identifier under which the rule document is published (e.g. `corp/patches/java:1.2.0`)
    #[clap(short = 'i', long = "identifier", required = true)]
    identifier: options::Identifier,

    /// Update rolling tags derived from the version tag
    ///
    /// Pushing `1.2.0` also updates `1.2`, `1`, and `latest`.
    #[clap(long = "cascade")]
    cascade: bool,

    #[clap(flatten)]
    signing: DocumentSigningArgs,

    /// The authored rule document to publish
    ///
    /// Scripts it names are read from plain file names beside it.
    #[arg(value_name = "FILE")]
    rules: PathBuf,
}

impl PatchPushArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        use anyhow::Context as _;
        use ocx_package_manager::tasks::patch_publish::RuleSetPushRequest;

        let identifier = self.identifier.with_domain(context.default_registry())?;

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
        let target = self.identifier.as_target(context.default_registry())?;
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
    fn sign_modifiers_without_sign_are_a_usage_error() {
        use clap::Parser as _;
        let refused =
            crate::app::Cli::try_parse_from(["ocx", "patch", "push", "-i", "corp/r:1", "--key", "k", "f.toml"]);
        assert!(refused.is_err(), "--key without --sign must be refused");
    }
}
