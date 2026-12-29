// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_config::document::{DocumentOrigin, parse_config_document};
use ocx_config::terminal::escape_for_terminal;
use ocx_package::publisher::Publisher;
use ocx_package_manager::managed_config::publish::{
    ConfigPushArtifact, ConfigPushKind, ConfigPushNotices, ConfigPushOutcome, ConfigPushRequest, push_config,
};
use ocx_package_manager::managed_config::publish::{
    ManagedConfigPublishError, refuse_document_defects, refuse_document_header_keys, refuse_document_syntax,
};
use ocx_package_manager::managed_config::{read_candidate_payload, validate_managed_config_payload};

use super::package_sign_common;
use crate::api::data::push::{PushKind, PushReport, PushStatus, RequiresChanged, SupersededBase};
use crate::options;

/// Arguments for `ocx config push`.
#[derive(Parser)]
pub struct ConfigPushArgs {
    /// Identifier under which the config is published (e.g. `corp/ocx-config:user-1.4.2`).
    #[clap(short = 'i', long = "identifier", required = true)]
    identifier: options::Identifier,

    /// Update rolling variant tags derived from the version tag.
    ///
    /// Pushing `user-1.4.2` also updates `user-1.4`, `user-1`, and `user`, so
    /// fleets adopting a shorter tag pick up the new version automatically.
    #[clap(long = "cascade")]
    cascade: bool,

    /// (deprecated) Publish the older config format, not `config.v2`
    ///
    /// Read by hosts still on the previous configuration system. Refuses `extends`, `requires`,
    /// `[facts]` and `patches.sources`, and takes no `--sign`. Removed in 1.0.0.
    // `signing_modifier` is named beside `sign`: clap drops the `requires` of a modifier while `--legacy` rules
    // `--sign` out.
    #[clap(long = "legacy", conflicts_with_all = ["sign", "signing_modifier"])]
    legacy: bool,

    /// Fail the push when it would print a notice about the chain
    #[clap(long = "deny-notices")]
    deny_notices: bool,

    #[clap(flatten)]
    signing: super::patch_push::DocumentSigningArgs,

    /// Platform entry written into the package index. Defaults to `any`.
    ///
    /// Valid only with `--legacy`: a document has no platform. `ocx config update` only
    /// consumes the platform-independent `any` entry; keep the default unless you know the
    /// consumer differs.
    #[clap(short, long, requires = "legacy")]
    platform: Option<ocx_oci::Platform>,

    /// The config file to publish (its content is staged as `config.toml`).
    #[arg(value_name = "FILE")]
    config: std::path::PathBuf,
}

impl ConfigPushArgs {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifier = self.identifier.as_target(context.default_registry())?;
        let artifact = ConfigPushArtifact::from_flags(self.legacy, self.platform.clone())?;

        // A payload the fleet would refuse (the retired `[trust.sigstore]` table, say) must fail before any registry contact.
        check_shape(&read_candidate_payload(&self.config).await?, self.legacy)
            .map_err(|error| super::config_test::name_the_candidate(error, &self.config))?;

        // Resolved before the push so no fallible step runs once the publish has landed.
        let named = self.identifier.with_domain(context.default_registry())?;
        let signing = self.signing.resolve(&context, &named).await?;

        let publisher = Publisher::new(context.remote_client()?.clone());
        publisher.ensure_auth(&identifier).await?;

        let manager = document_manager(&context)?;
        let outcome = push_config(
            &manager,
            &publisher,
            &ConfigPushRequest {
                identifier: &identifier,
                file: &self.config,
                cascade: self.cascade,
                deny_notices: self.deny_notices,
                artifact,
                sign: signing.as_ref(),
            },
        )
        .await?;

        for notice in notices_text(&outcome.notices) {
            context.ui().warn(notice);
        }
        // The reported digest is the operator's TOFU signal for a digest-pinned seed.
        context.api().report(&push_report(named, outcome))?;

        Ok(ExitCode::SUCCESS)
    }
}

/// The shape check of `config push` for the candidate's artifact; the header of a document candidate.
pub(crate) fn check_shape(
    bytes: &[u8],
    legacy: bool,
) -> Result<Option<ocx_config::document::DocumentHeader>, ManagedConfigPublishError> {
    if !legacy {
        refuse_document_syntax(bytes)?;
    }
    let text = validate_managed_config_payload(bytes)?;
    if legacy {
        refuse_document_header_keys(text)?;
        return Ok(None);
    }
    refuse_document_defects(text)?;
    let parsed = parse_config_document(text.as_bytes(), DocumentOrigin::Chain).map_err(|source| {
        ManagedConfigPublishError::Document {
            source: Box::new(source),
        }
    })?;
    Ok(Some(parsed.header))
}

/// The manager a document push or preview resolves bases with: a host without a managed tier has no
/// document client, so the registry client the push itself uses stands in.
pub(crate) fn document_manager(context: &crate::app::Context) -> anyhow::Result<ocx_package_manager::PackageManager> {
    let manager = context.manager().clone();
    if manager.can_fetch_managed_config() {
        return Ok(manager);
    }
    Ok(manager.with_managed_config_client(Some(context.remote_client()?.clone())))
}

/// One line per notice (ADR § 7.8.5); the JSON report carries them as fields.
fn notices_text(notices: &ConfigPushNotices) -> Vec<String> {
    let mut lines: Vec<String> = notices
        .superseded_bases
        .iter()
        .map(|superseded| {
            format!(
                "base '{}' names a successor: {}",
                escape_for_terminal(&superseded.base),
                escape_for_terminal(&superseded.successor)
            )
        })
        .collect();
    if let Some(changed) = &notices.requires_changed {
        let describe = |value: &Option<String>| {
            value
                .as_deref()
                .map_or_else(|| "none".to_owned(), |v| escape_for_terminal(v).into_owned())
        };
        lines.push(format!(
            "requires.ocx changed from {} to {}: hosts whose ocx does not meet the new requirement keep their current configuration, and for a base that is every host whose chain includes this document",
            describe(&changed.from),
            describe(&changed.to),
        ));
    }
    lines
}

fn push_report(named: ocx_oci::PackageRef, outcome: ConfigPushOutcome) -> PushReport {
    let signature = outcome
        .signature
        .map(|signed| package_sign_common::signature_report(&named, None, signed.result));
    match outcome.kind {
        ConfigPushKind::LegacyPackage(pushed) => PushReport {
            signature,
            ..PushReport::from_outcome(named, pushed)
        },
        ConfigPushKind::Document { manifest_digest } => PushReport {
            identity: ocx_oci::PinnedIdentity::new(named, manifest_digest),
            status: PushStatus::Pushed,
            cascade_tags_written: outcome.tags_written.iter().skip(1).cloned().collect(),
            keep_tags_written: Vec::new(),
            layers: ocx_oci::LayerCounts::default(),
            platform_digests: Default::default(),
            annotations_written: Default::default(),
            aliases_written: Vec::new(),
            signatures: Vec::new(),
            attestation: None,
            kind: Some(PushKind::ConfigV2),
            tags_written: outcome.tags_written,
            superseded_bases: outcome
                .notices
                .superseded_bases
                .into_iter()
                .map(|superseded| SupersededBase {
                    base: superseded.base,
                    successor: superseded.successor,
                })
                .collect(),
            requires_changed: outcome.notices.requires_changed.map(|changed| RequiresChanged {
                from: changed.from,
                to: changed.to,
            }),
            lints: Vec::new(),
            signature,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_escapes_control_and_format_characters_in_a_base_and_successor() {
        let notices = ConfigPushNotices {
            superseded_bases: vec![ocx_package_manager::managed_config::publish::SupersededBase {
                base: "corp/base\r\u{1b}[2J".to_owned(),
                successor: "corp/next\u{202e}\u{200b}\u{85}".to_owned(),
            }],
            requires_changed: Some(ocx_package_manager::managed_config::publish::RequiresChanged {
                from: Some(">=1\u{7}".to_owned()),
                to: None,
            }),
        };
        let text = notices_text(&notices).join("\n");
        assert!(
            !text
                .chars()
                .any(|c| ocx_util::string_ext::is_terminal_hazard(c) && c != '\n'),
            "{text:?}"
        );
        assert!(text.contains(r"corp/base\u{d}\u{1b}[2J"), "{text}");
        assert!(text.contains(r"corp/next\u{202e}\u{200b}\u{85}"), "{text}");
    }

    /// The older format takes a platform and is never signed; a document is the other way round.
    #[test]
    fn the_older_format_takes_a_platform_and_no_signature() {
        use clap::Parser as _;
        use clap::error::ErrorKind;
        let parse = |words: &[&str]| crate::app::Cli::try_parse_from(["ocx", "config", "push"].iter().chain(words));

        for accepted in [
            &["-i", "corp/c:1", "--cascade", "--sign", "--key", "k", "c.toml"][..],
            &["--legacy", "-i", "corp/c:1", "--cascade", "-p", "any", "c.toml"],
        ] {
            assert!(parse(accepted).is_ok(), "{accepted:?} must be accepted");
        }
        let let_through: Vec<_> = [
            &["-i", "corp/c:1", "-p", "any", "c.toml"][..],
            &["--legacy", "c.toml"],
            &["--legacy", "-i", "corp/c:1", "--sign", "c.toml"],
            &["--legacy", "-i", "corp/c:1", "--key", "k", "c.toml"],
            &["--legacy", "-i", "corp/c:1", "--sign", "--key", "k", "c.toml"],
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
