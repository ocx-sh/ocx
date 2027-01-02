// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx package verify` — Sigstore verification of a package's signature referrer. State machine:
//! [`adr_oci_referrers_signing_v1.md`](../../../../../.claude/artifacts/adr_oci_referrers_signing_v1.md).
//!
//! No default identity or issuer: the signer comes from the flags, the publishers the index lists for the
//! package, or a matching `[[trust.policy]]`.
//! `--offline` stops the Sigstore trust services and reads local signatures before the registry; without
//! cached or supplied trust material it fails rather than skips verification.

use std::process::ExitCode;

use clap::Parser;

use ocx_package_manager::VerifyOptions;
use ocx_sign::attest::predicate::PredicateType;
use ocx_sign::verify::{VerifyContentMode, VerifyError, VerifyErrorKind};

use crate::api::data::verification::{SignatureEntry, VerificationReport};
use crate::command::package_sign_common;
use crate::options;

/// Runs `read` against each of the `local` places first, then against the registry; true beside a local answer.
///
/// The first local copy that was refused is the error reported when the registry gives no answer.
pub(super) async fn local_first<T>(
    local: &[ocx_oci::Client],
    registry: &ocx_oci::Client,
    mut read: impl AsyncFnMut(&ocx_oci::Client) -> anyhow::Result<T>,
) -> anyhow::Result<(T, bool)> {
    use ocx_sign::verify::pipeline::{found_nothing, is_read_failure, is_unanswered};

    let mut refused = None;
    for place in local {
        let error = match read(place).await {
            Ok(found) => return Ok((found, true)),
            Err(error) => error,
        };
        match verify_kind(&error) {
            Some(kind) if is_read_failure(kind) => {
                // The cause names the file that could not be read.
                log::warn!("could not read a local signature copy, trying elsewhere: {error:#}");
            }
            Some(kind) if found_nothing(kind) => {}
            // No verify kind: the refusal of the listed publishers has a type of its own.
            _ => {
                refused.get_or_insert(error);
            }
        }
    }
    match read(registry).await {
        Ok(found) => Ok((found, false)),
        Err(error) => Err(refused
            .filter(|_| verify_kind(&error).is_some_and(is_unanswered))
            .unwrap_or(error)),
    }
}

fn verify_kind(error: &anyhow::Error) -> Option<&VerifyErrorKind> {
    error.downcast_ref::<VerifyError>().map(|error| &error.kind)
}

#[derive(Parser, Clone)]
#[clap(mut_arg("signature_format", options::signature_format::read_side))]
pub struct PackageVerify {
    /// Platform of an image index to act on; defaults to the host platform.
    ///
    /// A tag that names an image index resolves to the platform manifest
    /// for this host, as `install` does. A tag that names a single manifest
    /// is used as is. A reference pinned by digest acts on exactly that
    /// object: an index digest needs `--platform` to reach a platform
    /// manifest, and `package push --sign` signs platform manifests, so the
    /// index itself carries no signature. Given against a reference that
    /// resolves to a single manifest, there is nothing to narrow and the
    /// command fails.
    #[clap(short = 'p', long = "platform", value_name = "PLATFORM")]
    platform: Option<ocx_oci::Platform>,

    /// Expected certificate SAN (exact match).
    ///
    /// Without this flag the identity comes from the publishers the index
    /// lists for the package or a matching `[trust.policy]`. Given with
    /// `--certificate-oidc-issuer`, the two replace both. Supplying one
    /// without the other is an error. Not usable with `--key`: a key signature
    /// carries no certificate, so there is no SAN to match.
    ///
    /// Example: `you@example.com`, `https://github.com/org/repo/.github/workflows/build.yml@refs/heads/main`.
    #[clap(
        long = "certificate-identity",
        value_name = "IDENTITY",
        requires = "certificate_oidc_issuer",
        conflicts_with = "key"
    )]
    certificate_identity: Option<String>,

    /// Expected certificate OIDC issuer (exact match).
    ///
    /// Without this flag the issuer comes from the index's listed publishers
    /// or a matching `[trust.policy]`; given with `--certificate-identity`,
    /// the pair replaces both. Not usable with `--key`, which names a public
    /// key rather than an issuer.
    ///
    /// Example: `https://github.com/login/oauth`, `https://token.actions.githubusercontent.com`.
    #[clap(
        long = "certificate-oidc-issuer",
        value_name = "URL",
        requires = "certificate_identity",
        conflicts_with = "key"
    )]
    certificate_oidc_issuer: Option<String>,

    #[clap(flatten)]
    sigstore: options::sigstore_instance::SigstoreInstanceOpt,

    /// Verify against a pinned public key instead of a Fulcio certificate.
    ///
    /// The key is a plain SPKI PEM — the public half only. No password is read
    /// and no decryption happens: `OCX_KEY_PASSWORD` belongs to signing.
    #[clap(flatten)]
    key: options::key::KeyOpt,

    /// Which cosign wire shape to accept.
    #[clap(flatten)]
    signature_format: options::signature_format::SignatureFormatOpt,

    // `Option`, not a clap default, or a table's `rekor_url` can never apply.
    /// Rekor transparency-log endpoint
    ///
    /// Defaults to the public instance's `[sigstore."fulcio.sigstore.dev"]` table `rekor_url`, else public Rekor.
    #[clap(long = "rekor-url", value_name = "URL")]
    rekor_url: Option<String>,

    /// Verify a signed in-toto attestation instead of an artifact signature.
    ///
    /// Same trust material and same identity resolution; a different kind of
    /// signed content. Use `ocx package sbom` to list or extract what an
    /// artifact carries.
    #[clap(long = "attestation")]
    attestation: bool,

    /// Restrict to one predicate type (for example cyclonedx or spdx); requires `--attestation`.
    ///
    /// Narrowing is by the signed payload, never by a referrer annotation.
    #[clap(long = "type", value_name = "TYPE", requires = "attestation")]
    predicate_type: Option<PredicateType>,

    /// Accept a keyless cosign sidecar that carries no transparency-log entry.
    #[arg(long_help = "\
        Accept a keyless cosign sidecar that carries no transparency-log entry.\n\n\
        A keyless `sha256-<hex>.sig` or `sha256-<hex>.att` proves nothing about *when* it was \
        signed unless its layer carries a `dev.sigstore.cosign/bundle` annotation: the Fulcio \
        certificate it names lived about ten minutes, so without an entry a long-expired \
        certificate is indistinguishable from a live one. Verify refuses both shapes (exit 65). \
        Pass this in air-gapped CI, where the entry could not be fetched or was never written, and \
        you accept a signature nothing timestamps. Inert everywhere else: a bundle's transparency \
        evidence stays mandatory under keyless and optional under `--key`.")]
    #[clap(long = "allow-unlogged-signature")]
    allow_unlogged_signature: bool,

    /// Bypass the referrers-capability cache for this invocation.
    #[clap(long = "no-cache")]
    no_cache: bool,

    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding trusted_root.json), named by a bare path or a file:// one. A file over 1 MiB or unreadable exits 74
    ///
    /// Supplies the Fulcio CA, the CT-log key and the pinned Rekor public key
    /// for air-gapped verification against a local trust-root mirror. No TUF
    /// network fetch is performed. Takes precedence over the
    /// OCX_SIGSTORE_TRUSTED_ROOT env var and over the `[sigstore."<host>"]` tables in
    /// config.toml. See
    /// https://ocx.sh/docs/guides/self-hosted-sigstore/
    #[clap(long = "sigstore-trusted-root", value_name = "PATH")]
    trusted_root: Option<std::path::PathBuf>,

    /// Package identifier to verify (`registry/repo:tag[@digest]`).
    #[arg(value_name = "PACKAGE")]
    identifier: options::Identifier,
}

impl PackageVerify {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifier = self.identifier.with_domain(context.default_registry())?;

        // `both` is a usage error (64): a verdict cannot report "either shape satisfied me".
        let signature_format = self.signature_format.pin().map_err(crate::error::UsageError::from)?;

        // Parsed up front, or `--key awskms://…` fails later as a missing file instead of exit 82.
        let key = self
            .key
            .reference()
            .map_err(|error| VerifyError::new(identifier.clone(), VerifyErrorKind::from(error)))?;

        let instance = self.sigstore.instance();

        // Also the SSRF guard (CWE-918): the endpoint is validated before any client dials it.
        let rekor_url = package_sign_common::resolve_rekor_endpoint(
            context.config_trust_sigstore(),
            &identifier,
            self.rekor_url.as_deref(),
            &instance,
        )?;

        // `verify_client`, not the offline-gated client: under `--offline` the registry is still the fallback.
        let client = context.verify_client();
        let local = context.local_signature_clients(identifier.registry());
        let offline = context.is_offline();

        let rekor_cache_key = ocx_sign::verify::trust_cache::cache_key_for_rekor(&rekor_url);
        let selected_override = package_sign_common::selected_trust_root_override(self.trusted_root.as_deref());
        package_sign_common::validate_explicit_trust_root(
            &context,
            &identifier,
            &instance,
            &rekor_cache_key,
            selected_override.as_deref(),
        )
        .await?;

        // Resolve first, then read publishers: a fresh home sees the declaration the resolve commits.
        let rounds = package_sign_common::resolve_rounds(
            &context,
            &identifier,
            self.certificate_identity.as_deref(),
            self.certificate_oidc_issuer.as_deref(),
            key.as_ref(),
            &instance,
        )
        .await?;
        if rounds.iter().all(|round| round.policies.is_empty()) {
            return Err(VerifyError::new(identifier.clone(), VerifyErrorKind::NoIdentityProvided).into());
        }

        // One pass per instance a keyless entry names; the flag and the variable override the selected one only.
        let warned = std::sync::Once::new();
        let passes = package_sign_common::InstancePasses {
            context: &context,
            identifier: &identifier,
            rounds: &rounds,
            selected: &instance,
            rekor_url: &rekor_url,
            selected_override: selected_override.as_deref(),
            offline,
            warned: &warned,
        };
        let (verified, _) = local_first(&local, client, async |client| {
            Box::pin(passes.run(async |pass_rounds, trust, pass_rekor| {
                let options = VerifyOptions {
                    policies: &[],
                    client,
                    trust_root: &trust.root,
                    rekor_url: pass_rekor,
                    offline,
                    state: &context.file_structure().state,
                    no_cache: self.no_cache,
                    content: self.content_mode(),
                    signature_format,
                    allow_unlogged_signature: self.allow_unlogged_signature,
                    // `signatures[]` reports every signature, so the scan must not stop at the first pass.
                    report_all: true,
                    transparency: trust.transparency,
                };
                // A signature counts only when it verifies in every round (matched by referrer digest).
                context
                    .manager()
                    .verify_rounds(&identifier, self.platform.as_ref(), pass_rounds, options)
                    .await
                    .map(|report| report.signatures)
            }))
            .await
        })
        .await?;

        // `VerifyPipeline::run` puts the passing verdict first.
        let mut signatures = verified.iter().map(Self::signature_entry);
        let Some(passing) = signatures.next() else {
            unreachable!("a successful verify returns at least one signature");
        };
        let subject_digest = verified[0].subject_digest.clone();
        let report = VerificationReport::new(identifier.clone(), subject_digest, passing, signatures.collect());
        context.api().report(&report)?;
        Ok(ExitCode::SUCCESS)
    }

    /// Projects one verified candidate onto the frozen `signatures[]` row; never rendered in
    /// plain text (CWE-150, see `SignatureEntry`).
    fn signature_entry(result: &ocx_sign::verify::VerifyResult) -> SignatureEntry {
        SignatureEntry {
            signature_format: result.signature_format,
            discovery_method: result.discovery_method,
            key_backend: result.key_backend,
            referrer_digest: result.referrer_digest.clone(),
            certificate_identity: result.certificate_identity.clone(),
            certificate_oidc_issuer: result.certificate_oidc_issuer.clone(),
            signed_at: result.signed_at.and_then(package_sign_common::signed_at),
            rekor_log_index: result.rekor_log_index,
        }
    }

    fn content_mode(&self) -> VerifyContentMode {
        if self.attestation {
            VerifyContentMode::Attestation {
                predicate_type: self.predicate_type.clone(),
            }
        } else {
            VerifyContentMode::Signature
        }
    }
}
#[cfg(test)]
mod tests {
    /// The `--attestation` / `--type` wiring, asserted through the parser so a
    /// revert is visible. Both reverts the review named are covered: hardcoding
    /// `Signature` reds rows 2 and 3, and hardcoding `predicate_type: None`
    /// reds row 3 alone — which is why the table carries a narrowed row rather
    /// than stopping at "attestation mode is reachable".
    #[test]
    fn the_content_mode_follows_the_flags() {
        use ocx_sign::attest::predicate::PredicateType;

        let cases: [(&[&str], VerifyContentMode); 3] = [
            (&[], VerifyContentMode::Signature),
            (
                &["--attestation"],
                VerifyContentMode::Attestation { predicate_type: None },
            ),
            (
                &["--attestation", "--type", "cyclonedx"],
                VerifyContentMode::Attestation {
                    predicate_type: Some(PredicateType::CycloneDx),
                },
            ),
        ];

        for (flags, expected) in cases {
            let mut argv = vec!["verify", "-p", "linux/amd64"];
            argv.extend_from_slice(flags);
            argv.push("registry.example/pkg:1.0");
            let parsed =
                super::PackageVerify::try_parse_from(&argv).unwrap_or_else(|error| panic!("parse {flags:?}: {error}"));
            assert_eq!(
                parsed.content_mode(),
                expected,
                "flags {flags:?} must select {expected:?}",
            );
        }
    }

    /// `--type` narrows a search that only attestation mode performs, so clap
    /// refuses it alone (`requires = "attestation"`). Asserted because the
    /// alternative — accepting it and ignoring it — is silent.
    #[test]
    fn type_without_attestation_is_a_usage_error() {
        // `let ... else` rather than `expect_err`: the Ok type is the clap
        // struct, which carries no `Debug` (no sibling command's does either).
        let Err(error) = super::PackageVerify::try_parse_from([
            "verify",
            "-p",
            "linux/amd64",
            "--type",
            "cyclonedx",
            "registry.example/pkg:1.0",
        ]) else {
            panic!("--type alone must not parse");
        };
        assert_eq!(error.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    /// `--sigstore` names the instance of the identity flags' entry, so clap refuses it alone.
    #[test]
    fn sigstore_needs_a_certificate_identity() {
        let base = [
            "verify",
            "--sigstore",
            "fulcio.corp.example",
            "registry.example/pkg:1.0",
        ];
        let Err(error) = super::PackageVerify::try_parse_from(base) else {
            panic!("--sigstore alone must not parse");
        };
        assert_eq!(error.kind(), clap::error::ErrorKind::MissingRequiredArgument);
        let with_identity = [
            "verify",
            "--sigstore",
            "fulcio.corp.example",
            "--certificate-identity",
            "me",
            "--certificate-oidc-issuer",
            "https://issuer.example",
            "registry.example/pkg:1.0",
        ];
        let parsed = super::PackageVerify::try_parse_from(with_identity).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(parsed.sigstore.instance().as_str(), "fulcio.corp.example");
    }

    /// The `signatures[]` row is projected from the pipeline's own result, not
    /// rebuilt from the flat report fields.
    ///
    /// The acceptance-level version of this — a real `ocx package verify
    /// --format json` against a signed artifact — is not writable in this tree:
    /// the sign path still emits the pre-parity `messageSignature` bundle shape
    /// that D-2's reader refuses, so every positive-path verify in
    /// `test/tests/test_verify.py` is red for a reason that has nothing to do
    /// with this projection. Asserted here instead, over the same
    /// `VerifyResult` the pipeline returns.
    #[test]
    fn the_signature_row_carries_what_the_pipeline_verified() {
        use ocx_oci::Digest;
        use ocx_sign::sign::SignatureFormat;
        use ocx_sign::verify::{DiscoveryMethod, VerifyResult};
        use ocx_trust::key_ref::KeyBackendKind;

        let verified = VerifyResult {
            subject_digest: Digest::Sha256("a".repeat(64)),
            referrer_digest: Digest::Sha256("b".repeat(64)),
            key_backend: KeyBackendKind::Keyless,
            certificate_identity: Some("ocx-test@example.com".into()),
            certificate_oidc_issuer: Some("http://dex:5556/dex".into()),
            signed_at: Some(1_787_969_275),
            signature_format: SignatureFormat::Simplesigning,
            discovery_method: DiscoveryMethod::SidecarTag,
            rekor_log_index: Some(11),
            source: Default::default(),
        };

        let row = serde_json::to_value(PackageVerify::signature_entry(&verified)).expect("the row serializes");
        // The three fields only a multi-signature listing states, and the three
        // the flat report also carries — all read off the verified candidate, so
        // a row can never describe a different signature from the one that
        // passed.
        assert_eq!(row["signature_format"], "simplesigning");
        assert_eq!(row["discovery_method"], "sidecar_tag");
        assert_eq!(row["key_backend"], "keyless");
        assert_eq!(row["referrer_digest"], format!("sha256:{}", "b".repeat(64)));
        assert_eq!(row["certificate_identity"], "ocx-test@example.com");
        assert_eq!(row["certificate_oidc_issuer"], "http://dex:5556/dex");
        assert_eq!(row["transparency_log_index"], 11);
        assert_eq!(row["signed_at"], "2026-08-29T02:07:55Z");

        // A key-mode candidate with no Rekor upload: the absences survive the
        // projection as absences, never as empty strings — the same rule the flat
        // report fields follow.
        let key_mode = VerifyResult {
            key_backend: KeyBackendKind::File,
            certificate_identity: None,
            certificate_oidc_issuer: None,
            signed_at: None,
            rekor_log_index: None,
            ..verified
        };
        let row = serde_json::to_value(PackageVerify::signature_entry(&key_mode)).expect("the row serializes");
        let object = row.as_object().expect("a row is an object");
        for absent in [
            "certificate_identity",
            "certificate_oidc_issuer",
            "signed_at",
            "transparency_log_index",
        ] {
            assert!(!object.contains_key(absent), "{absent} must be absent, not empty");
        }
    }

    /// What `ocx --offline package verify` reports for one local answer per place, then the registry's.
    async fn reported(mut local: Vec<anyhow::Error>, registry: anyhow::Error) -> String {
        let client = ocx_oci::client::ClientBuilder::new().build();
        let places = vec![client.clone(); local.len()];
        local.push(registry);
        let mut answers = local.into_iter();
        let outcome = local_first(&places, &client, async |_| {
            Err::<(), _>(answers.next().expect("one read per place"))
        })
        .await;
        assert!(answers.next().is_none(), "every place was read");
        format!("{:#}", outcome.expect_err("nothing passed"))
    }

    #[tokio::test]
    async fn a_local_refusal_stands_only_over_a_registry_without_an_answer() {
        let error = |kind| {
            anyhow::Error::new(VerifyError::new(
                ocx_oci::PackageRef::new_registry("pkg", "registry.example"),
                kind,
            ))
        };
        let down = || error(VerifyErrorKind::Internal(Box::new(std::io::Error::other("503"))));
        let refused = || error(VerifyErrorKind::SignatureInvalid);
        let nothing = || error(VerifyErrorKind::NoSignaturesFound);
        let mismatch = || error(VerifyErrorKind::IdentityMismatch);
        let changed = || {
            error(VerifyErrorKind::Internal(Box::new(
                ocx_oci::client::error::ClientError::DigestMismatch {
                    expected: "a".into(),
                    actual: "b".into(),
                },
            )))
        };
        let shown = |error: anyhow::Error| format!("{error:#}");

        assert_eq!(reported(vec![nothing(), refused()], down()).await, shown(refused()));
        assert_eq!(
            reported(vec![refused(), mismatch()], down()).await,
            shown(refused()),
            "the first refusal"
        );
        assert_eq!(
            reported(vec![anyhow::anyhow!("no listed publisher"), nothing()], down()).await,
            "no listed publisher",
            "a refusal that is no `VerifyError`"
        );
        assert_eq!(reported(vec![nothing()], down()).await, shown(down()));
        assert_eq!(reported(vec![refused()], mismatch()).await, shown(mismatch()));
        assert_eq!(
            reported(vec![down()], down()).await,
            shown(down()),
            "an unread copy was not judged"
        );
        assert_eq!(
            reported(vec![refused()], changed()).await,
            shown(changed()),
            "a registry that served corrupt data answered"
        );
        assert_eq!(reported(vec![changed()], down()).await, shown(changed()));
    }

    #[test]
    fn a_failed_name_lookup_is_a_temporary_failure_not_a_forbidden_target() {
        let lookup = ocx_oci::ssrf::SsrfError::Resolution {
            host: "registry.invalid".into(),
            source: std::io::Error::other("no such host"),
        };
        let error = anyhow::Error::new(VerifyError::new(
            ocx_oci::PackageRef::new_registry("pkg", "registry.example"),
            VerifyErrorKind::Internal(Box::new(lookup)),
        ));
        let document = crate::error_document::render_error_document("package verify", &error).expect("render");
        let value: serde_json::Value = serde_json::from_str(&document).expect("valid JSON");
        assert_eq!(value["exit_code"], 75, "document: {document}");
        assert_eq!(
            value["error"]["detail"], "host_resolution_failed",
            "document: {document}"
        );
    }

    use super::*;
}
