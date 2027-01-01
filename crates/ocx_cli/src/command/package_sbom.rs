// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx package sbom` — list, extract or summarize the SBOM attestations a published package carries, using
//! the same identity resolution and trust-root ladder as `ocx package verify`.
//!
//! Permissive mode (no cryptography) stays safe only while every row is `verified: false` in both formats, carries no
//! signer identity, and the summary reports the effective mode.

use std::collections::BTreeSet;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use tokio::io::AsyncWriteExt as _;

use ocx_package_manager::error::PackageError;
use ocx_package_manager::{InspectOptions, InspectResult, Round, SbomOptions, SbomReport};
use ocx_sign::attest::predicate::PredicateType;
use ocx_sign::sbom;
use ocx_sign::verify::{
    AttestationMatch, RefusedCandidate, Transparency, TrustRoot, UnverifiedSbom, VerificationMode, VerifyError,
    VerifyErrorKind,
};

use crate::api::data::sanitize_for_terminal;
use crate::api::data::sbom::{ListingVerification, RefusedEntry, SbomEntry, SbomListingReport, SbomSummaryOut};
use crate::app::CliRefusal;
use crate::command::package_sign_common;
use crate::command::package_verify::local_first;
use crate::options;

/// List the SBOM attestations a published package carries, verified or not.
#[derive(Parser, Clone)]
#[clap(mut_arg("signature_format", options::signature_format::read_side))]
pub struct PackageSbom {
    /// Platform of an image index to act on; defaults to the host platform.
    ///
    /// A tag that names an image index resolves to the platform manifest
    /// for this host, as `install` does. A tag that names a single manifest
    /// is used as is. A reference pinned by digest acts on exactly that
    /// object: an index digest needs `--platform` to reach a platform
    /// manifest, and `package push --sign` signs platform manifests, so the
    /// index itself carries no SBOM. Given against a reference that resolves
    /// to a single manifest, there is nothing to narrow and the command
    /// fails.
    #[clap(short = 'p', long = "platform", value_name = "PLATFORM")]
    platform: Option<ocx_oci::Platform>,

    /// Write the SBOM document to PATH ("-" for stdout). Several candidates of one type resolve to the newest; otherwise exit 65 (`multiple_attestations`), a terminal exits 64; under `--no-verify` a stderr warning names the referrer digest
    ///
    /// The bytes are exactly what was attached, never a re-serialization.
    /// Under --no-verify nothing was checked, so a stderr warning names the
    /// referrer digest. Several candidates of one type resolve to the
    /// newest when every one carries a creation time; mixed
    /// types, a candidate without one or a tie on the newest is refused
    /// (`multiple_attestations`): narrow with --type. Writing to a terminal
    /// is refused - redirect to a file or a pipe.
    #[clap(long = "output", short = 'o', value_name = "PATH", conflicts_with_all = ["summary", "dependencies"])]
    output: Option<PathBuf>,

    /// Parse each SBOM and report component counts (CycloneDX 1.5-1.7 only).
    ///
    /// A predicate outside that range refuses that entry - it moves to the
    /// refused list, naming the type it could not read - never an empty
    /// summary, and never the rest of the listing. The listing still works
    /// without this flag. When every candidate is refused the report is still
    /// printed and the command exits 79; one usable entry keeps it at 0.
    #[clap(long = "summary", conflicts_with = "output")]
    summary: bool,

    /// Restrict to one predicate type (for example cyclonedx or spdx).
    ///
    /// Use it to settle a `multiple_attestations` refusal caused by mixed
    /// predicate types.
    #[clap(long = "type", value_name = "TYPE")]
    predicate_type: Option<PredicateType>,

    /// Expected certificate SAN (exact match).
    ///
    /// Without this flag the identity comes from the publishers the index
    /// lists for the package or a matching `[trust.policy]`. Given with
    /// `--certificate-oidc-issuer`, the two replace both. Supplying one
    /// without the other is an error. Not usable with `--key`: a key signature
    /// carries no certificate, so there is no SAN to match.
    #[clap(
        long = "certificate-identity",
        value_name = "IDENTITY",
        requires = "certificate_oidc_issuer",
        conflicts_with_all = ["key", "dependencies"]
    )]
    certificate_identity: Option<String>,

    /// Expected certificate OIDC issuer (exact match).
    ///
    /// Without this flag the issuer comes from the index's listed publishers
    /// or a matching `[trust.policy]`; given with `--certificate-identity`,
    /// the pair replaces both. Not usable with `--key`, which names a public
    /// key rather than an issuer.
    #[clap(
        long = "certificate-oidc-issuer",
        value_name = "URL",
        requires = "certificate_identity",
        conflicts_with_all = ["key", "dependencies"]
    )]
    certificate_oidc_issuer: Option<String>,

    #[clap(flatten)]
    sigstore: options::sigstore_instance::SigstoreInstanceOpt,

    #[clap(flatten)]
    dependencies: options::Dependencies,

    /// Verify against a pinned public key instead of a Fulcio certificate.
    ///
    /// The key is a plain SPKI PEM — the public half only. No password is read
    /// and no decryption happens: `OCX_KEY_PASSWORD` belongs to signing.
    #[clap(flatten)]
    key: options::key::KeyOpt,

    /// Which cosign wire shape to accept.
    #[clap(flatten)]
    signature_format: options::signature_format::SignatureFormatOpt,

    /// Trust-root override: a Sigstore trusted-root JSON (or a directory holding trusted_root.json), named by a bare path or a file:// one. A file over 1 MiB or unreadable exits 74
    ///
    /// Supplies the Fulcio CA, the CT-log key and the pinned Rekor public key
    /// for air-gapped verification against a local trust-root mirror. No TUF
    /// network fetch is performed. Takes precedence over the
    /// OCX_SIGSTORE_TRUSTED_ROOT env var and over the `[sigstore."<host>"]` tables in
    /// config.toml. See
    /// https://ocx.sh/docs/guides/self-hosted-sigstore/
    #[clap(long = "sigstore-trusted-root", value_name = "PATH")]
    trusted_root: Option<PathBuf>,

    /// Rekor transparency-log endpoint
    ///
    /// Defaults to the public instance's `[sigstore."fulcio.sigstore.dev"]` table `rekor_url`, else public Rekor.
    #[clap(long = "rekor-url", value_name = "URL")]
    rekor_url: Option<String>,

    /// Bypass the referrers-capability cache for this invocation.
    #[clap(long = "no-cache")]
    no_cache: bool,

    #[clap(flatten)]
    verification: options::Verification,

    /// Package identifier to read (`registry/repo:tag[@digest]`).
    #[arg(value_name = "PACKAGE")]
    identifier: options::Identifier,
}

/// `reason_kind` for an attestation `--summary` could not parse; outside `VerifyErrorKind::kind_detail`,
/// since the signature held and only the payload failed.
const SUMMARY_FAILED: &str = "sbom_summary_failed";

/// Where `--output` sends the predicate bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OutputDestination {
    /// `-` — the process's own stdout.
    Stdout,
    File(PathBuf),
}

impl PackageSbom {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifier = self.identifier.with_domain(context.default_registry())?;

        // `both` cannot pin one verification result, so it is a usage error before any request.
        let signature_format = self.signature_format.pin().map_err(crate::error::UsageError::from)?;

        // Parsed up front, or `--key awskms://...` is reported as a missing file instead of exit 82.
        let key = self
            .key
            .reference()
            .map_err(|error| VerifyError::new(identifier.clone(), VerifyErrorKind::from(error)))?;

        let destination = destination(self.output.as_deref());
        if let Some(destination) = &destination {
            refuse_tty_output(destination, std::io::stdout().is_terminal())?;
        }

        // One warning per command, however many passes or closure members skip their keyless signers.
        let warned = std::sync::Once::new();
        let root = Box::pin(self.scan_package(
            &context,
            &identifier,
            self.platform.as_ref(),
            signature_format,
            key.as_ref(),
            None,
            &warned,
        ))
        .await?;
        let verification = root.verification;
        let report = root.report;

        match destination {
            Some(destination) => {
                let selected = single_document(&identifier, &report.attestations, &report.unverified, report.refused)?;
                if let Selected::Unverified(sbom) = &selected {
                    // stderr keeps `--output -` byte-exact; the digest is registry-sourced, so sanitized (CWE-150).
                    log::warn!(
                        "SBOM is unverified: no signature over referrer {} was checked, \
                         so nothing vouches for what it says",
                        sanitize_for_terminal(&sbom.referrer_digest.to_string())
                    );
                }
                write_predicate(&destination, selected.document()).await?;
            }
            None => {
                let (mut entries, mut refusals) = self.entries(
                    &identifier,
                    report.attestations,
                    report.unverified,
                    report.refused,
                    &report.shadowed,
                );
                if self.dependencies.enabled(false) {
                    let dependencies = self.closure_dependencies(&context, &identifier).await?;
                    let scanned = scan_dependencies(dependencies, |dependency| {
                        let (context, key, warned) = (&context, key.as_ref(), &warned);
                        async move {
                            // A closure member is a concrete platform manifest, so no platform narrows it.
                            let scan = Box::pin(self.scan_package(
                                context,
                                &dependency,
                                None,
                                signature_format,
                                key,
                                Some(verification),
                                warned,
                            ))
                            .await?;
                            Ok(scan.report)
                        }
                    })
                    .await?;
                    for (package, outcome) in scanned {
                        match outcome {
                            DependencyScan::Report(report) => {
                                let (more_entries, more_refusals) = self.entries(
                                    &package,
                                    report.attestations,
                                    report.unverified,
                                    report.refused,
                                    &report.shadowed,
                                );
                                entries.extend(more_entries);
                                refusals.extend(more_refusals);
                            }
                            DependencyScan::NoAttestation => {
                                refusals.push(missing_refusal(&package, VerifyErrorKind::AttestationNotFound));
                            }
                            DependencyScan::NoSignatures => {
                                refusals.push(missing_refusal(&package, VerifyErrorKind::NoSignaturesFound));
                            }
                        }
                    }
                }
                let listing = SbomListingReport::new(listing_verification(verification), entries, refusals);
                context.api().report(&listing)?;
                if let Some(error) = no_usable_entry(&identifier, &listing) {
                    return Err(error);
                }
            }
        }
        Ok(ExitCode::SUCCESS)
    }

    /// Scans one package under its own signer set: its rekor endpoint, trust root and publisher rounds.
    ///
    /// `inherited` is the mode the root resolved, so a closure is never listed half verified and half not.
    #[expect(
        clippy::too_many_arguments,
        reason = "one argument per input the root resolved once; a struct would only rename them"
    )]
    async fn scan_package(
        &self,
        context: &crate::app::Context,
        identifier: &ocx_oci::PackageRef,
        platform: Option<&ocx_oci::Platform>,
        signature_format: Option<ocx_sign::sign::SignatureFormat>,
        key: Option<&ocx_trust::key_ref::KeyRef>,
        inherited: Option<VerificationMode>,
        warned: &std::sync::Once,
    ) -> anyhow::Result<PackageScan> {
        let instance = self.sigstore.instance();
        // SSRF-checked (CWE-918) through `verify`'s ladder, or the two disagree on the Rekor keying their
        // shared trust-root cache.
        let rekor_url = package_sign_common::resolve_rekor_endpoint(
            context.config_trust_sigstore(),
            identifier,
            self.rekor_url.as_deref(),
            &instance,
        )?;

        let offline = context.is_offline();
        let requested = inherited.or_else(|| self.verification.requested());
        let (verification, rounds) = self.mode(context, identifier, key, &rekor_url, requested).await?;

        let selected_override = package_sign_common::selected_trust_root_override(self.trusted_root.as_deref());
        let local = context.local_verify_client(identifier.registry());
        let (report, is_local) = local_first(local.as_ref(), context.verify_client(), async |client| {
            let report = match verification {
                VerificationMode::Permissive => {
                    // `TrustRoot::default()` has no anchors, so leaked into a signed pass it fails closed (`NoCtLogKey`).
                    let options = SbomOptions {
                        policies: &[],
                        client,
                        trust_root: &TrustRoot::default(),
                        rekor_url: &rekor_url,
                        offline,
                        state: &context.file_structure().state,
                        no_cache: self.no_cache,
                        predicate_type: self.predicate_type.clone(),
                        verification,
                        signature_format,
                        transparency: Transparency::Verify,
                    };
                    // Re-rooted on the bare `VerifyError` (`PackageError` has no `#[source]`), or every failure exits 1
                    // (`each_verify_kind_keeps_its_own_exit_code_through_the_wrapper`).
                    context
                        .manager()
                        .sbom_rounds(identifier, platform, &rounds, options)
                        .await
                        .map_err(package_sign_common::verify_error_into_anyhow)?
                }
                VerificationMode::Demand => {
                    // One pass per instance a keyless entry names; the flag and the variable override the selected one only.
                    let passes = package_sign_common::InstancePasses {
                        context,
                        identifier,
                        rounds: &rounds,
                        selected: &instance,
                        rekor_url: &rekor_url,
                        selected_override: selected_override.as_deref(),
                        offline,
                        warned,
                    };
                    Box::pin(passes.run(async |pass_rounds, trust, pass_rekor| {
                        let options = SbomOptions {
                            policies: &[],
                            client,
                            trust_root: &trust.root,
                            rekor_url: pass_rekor,
                            offline,
                            state: &context.file_structure().state,
                            no_cache: self.no_cache,
                            predicate_type: self.predicate_type.clone(),
                            verification,
                            signature_format,
                            transparency: trust.transparency,
                        };
                        context
                            .manager()
                            .sbom_rounds(identifier, platform, pass_rounds, options)
                            .await
                    }))
                    .await?
                }
            };
            // A local signature is an attestation too, and must not end the search for the SBOM.
            if client.blob_overlay_mode().is_some() {
                return require_sbom(identifier, self.predicate_type.as_ref(), report);
            }
            Ok(report)
        })
        .await?;
        if is_local {
            log::warn!(
                "the SBOM of {} is a local copy; the registry may hold a newer one",
                sanitize_for_terminal(&identifier.to_string())
            );
        }
        Ok(PackageScan { verification, report })
    }

    /// The packages of `root`'s dependency closure, root excluded, read from registry metadata alone: the
    /// walk behind `ocx package inspect --closure` fetches manifests and config blobs and installs nothing.
    async fn closure_dependencies(
        &self,
        context: &crate::app::Context,
        root: &ocx_oci::PackageRef,
    ) -> anyhow::Result<Vec<ocx_oci::PackageRef>> {
        let platform = crate::conventions::platform_or_default(self.platform.clone());
        let options = InspectOptions {
            resolve: false,
            closure: true,
        };
        let result = context
            .manager()
            .inspect(root, platform, options)
            .await
            .map_err(|kind| anyhow::Error::from(PackageError::new(root.clone(), kind)))?;
        let closure = match result {
            InspectResult::Manifest { closure, .. } | InspectResult::Resolved { closure, .. } => closure,
            InspectResult::Candidates { .. } => None,
        };
        let closure =
            closure.ok_or_else(|| anyhow::anyhow!("the dependency closure of {root} could not be resolved"))?;
        Ok(closure
            .nodes
            .into_iter()
            .filter(|node| !node.is_root)
            .map(|node| node.identifier.as_identifier().clone())
            .collect())
    }

    /// Resolves the verification mode and the policies to verify against; `--no-verify` resolves
    /// nothing, or a run that resolves no signer identity at all is refused (exit 64).
    async fn mode(
        &self,
        context: &crate::app::Context,
        identifier: &ocx_oci::PackageRef,
        key: Option<&ocx_trust::key_ref::KeyRef>,
        rekor_url: &ocx_oci::endpoint::Url,
        requested: Option<VerificationMode>,
    ) -> anyhow::Result<(VerificationMode, Vec<Round>)> {
        if requested == Some(VerificationMode::Permissive) {
            if key.is_some() {
                return Err(crate::error::UsageError::new(
                    "--no-verify cannot be combined with --key: it names a key nothing would check",
                )
                .into());
            }
            return Ok((VerificationMode::Permissive, vec![Round::flags(Vec::new())]));
        }
        package_sign_common::validate_explicit_trust_root(
            context,
            identifier,
            &self.sigstore.instance(),
            &ocx_sign::verify::trust_cache::cache_key_for_rekor(rekor_url),
            package_sign_common::selected_trust_root_override(self.trusted_root.as_deref()).as_deref(),
        )
        .await?;
        let rounds = package_sign_common::resolve_rounds(
            context,
            identifier,
            self.certificate_identity.as_deref(),
            self.certificate_oidc_issuer.as_deref(),
            key,
            &self.sigstore.instance(),
        )
        .await?;
        match resolve_mode(requested, rounds.iter().all(|round| round.policies.is_empty())) {
            Some(VerificationMode::Demand) => Ok((VerificationMode::Demand, rounds)),
            Some(VerificationMode::Permissive) => Ok((VerificationMode::Permissive, vec![Round::flags(Vec::new())])),
            None => Err(VerifyError::new(identifier.clone(), VerifyErrorKind::NoIdentityProvided).into()),
        }
    }

    /// Projects one package's scan into report entries, summarizing under `--summary`; an unsummarizable
    /// document refuses its own entry, never the listing.
    fn entries(
        &self,
        package: &ocx_oci::PackageRef,
        attestations: Vec<AttestationMatch>,
        unverified: Vec<UnverifiedSbom>,
        refused: Vec<RefusedCandidate>,
        shadowed: &BTreeSet<ocx_oci::Digest>,
    ) -> (Vec<SbomEntry>, Vec<RefusedEntry>) {
        let mut entries = Vec::with_capacity(attestations.len() + unverified.len());
        let mut refusals: Vec<RefusedEntry> = refused
            .into_iter()
            .map(|candidate| RefusedEntry {
                identifier: package.without_digest(),
                referrer_digest: ocx_oci::Digest::try_from(candidate.referrer_digest.as_str()).ok(),
                reason: candidate.reason.to_string(),
                reason_kind: crate::exit::detail_slug(ocx_exit::ClassifyErrorKind::kind_detail(&candidate.reason)),
            })
            .collect();

        for candidate in attestations {
            let is_shadowed = shadowed.contains(&candidate.verify.referrer_digest);
            let referrer_digest = candidate.verify.referrer_digest;
            let summary = match self.summary_for(
                package,
                &candidate.attestation.predicate_type,
                candidate.attestation.predicate.get().as_bytes(),
                &referrer_digest,
            ) {
                Ok(summary) => summary,
                Err(refusal) => {
                    refusals.push(refusal);
                    continue;
                }
            };
            entries.push(SbomEntry {
                identity: ocx_oci::PinnedIdentity::new(package.clone(), candidate.attestation.subject_digest.clone()),
                predicate_type: candidate.attestation.predicate_type,
                verified: true,
                shadowed: is_shadowed,
                referrer_digest,
                certificate_identity: candidate.verify.certificate_identity,
                certificate_oidc_issuer: candidate.verify.certificate_oidc_issuer,
                signed_at: candidate.verify.signed_at.and_then(package_sign_common::signed_at),
                summary,
            });
        }

        // Always `verified: false` with no signer fields: the permissive-mode safety invariant.
        for candidate in unverified {
            let is_shadowed = shadowed.contains(&candidate.referrer_digest);
            let referrer_digest = candidate.referrer_digest;
            let summary = match self.summary_for(
                package,
                &candidate.predicate_type,
                &candidate.document,
                &referrer_digest,
            ) {
                Ok(summary) => summary,
                Err(refusal) => {
                    refusals.push(refusal);
                    continue;
                }
            };
            entries.push(SbomEntry {
                identity: ocx_oci::PinnedIdentity::new(package.clone(), candidate.subject_digest.clone()),
                predicate_type: candidate.predicate_type,
                verified: false,
                shadowed: is_shadowed,
                referrer_digest,
                certificate_identity: None,
                certificate_oidc_issuer: None,
                signed_at: None,
                summary,
            });
        }
        (entries, refusals)
    }

    /// One package's report, the unit the tests exercise.
    #[cfg(test)]
    fn listing(
        &self,
        package: &ocx_oci::PackageRef,
        verification: VerificationMode,
        attestations: Vec<AttestationMatch>,
        unverified: Vec<UnverifiedSbom>,
        refused: Vec<RefusedCandidate>,
        shadowed: &BTreeSet<ocx_oci::Digest>,
    ) -> SbomListingReport {
        let (entries, refusals) = self.entries(package, attestations, unverified, refused, shadowed);
        SbomListingReport::new(listing_verification(verification), entries, refusals)
    }

    /// The `--summary` cell for one document (`Ok(None)` without the flag), or the refusal that
    /// replaces its row.
    #[expect(
        clippy::result_large_err,
        reason = "the refusal row is reported whole and built once per entry"
    )]
    fn summary_for(
        &self,
        package: &ocx_oci::PackageRef,
        predicate_type: &str,
        document: &[u8],
        referrer_digest: &ocx_oci::Digest,
    ) -> Result<Option<SbomSummaryOut>, RefusedEntry> {
        if !self.summary {
            return Ok(None);
        }
        summarize(predicate_type, document)
            .map(Some)
            .map_err(|reason| RefusedEntry {
                identifier: package.without_digest(),
                referrer_digest: Some(referrer_digest.clone()),
                reason,
                reason_kind: SUMMARY_FAILED,
            })
    }
}

/// `report` when it holds what the request selects: any entry under `--type`, else an SBOM.
///
/// The error is the first refused candidate's, else "not found".
fn require_sbom(
    identifier: &ocx_oci::PackageRef,
    requested: Option<&PredicateType>,
    report: SbomReport,
) -> anyhow::Result<SbomReport> {
    let is_sbom = |uri: &str| uri == PredicateType::CycloneDx.uri() || uri == PredicateType::Spdx.uri();
    let holds = report
        .attestations
        .iter()
        .map(|found| found.attestation.predicate_type.as_str())
        .chain(report.unverified.iter().map(|found| found.predicate_type.as_str()))
        .any(|uri| requested.is_some() || is_sbom(uri));
    if holds {
        return Ok(report);
    }
    let kind = report
        .refused
        .into_iter()
        .next()
        .map_or(VerifyErrorKind::AttestationNotFound, |refused| refused.reason);
    Err(VerifyError::new(identifier.clone(), kind).into())
}

/// One package's scan with the mode it ran under.
struct PackageScan {
    verification: VerificationMode,
    report: SbomReport,
}

/// What scanning one closure member produced.
enum DependencyScan {
    Report(SbomReport),
    /// The member carries no attestation; the root's absence is an error, a dependency's is a refused row.
    NoAttestation,
    /// The member was never signed at all.
    NoSignatures,
}

/// Scans every dependency with `scan`, one at a time and each on its own signer set. Any failure but a
/// missing attestation or a member that was never signed aborts the listing.
async fn scan_dependencies<F, Fut>(
    dependencies: Vec<ocx_oci::PackageRef>,
    mut scan: F,
) -> anyhow::Result<Vec<(ocx_oci::PackageRef, DependencyScan)>>
where
    F: FnMut(ocx_oci::PackageRef) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<SbomReport>>,
{
    let mut scanned = Vec::with_capacity(dependencies.len());
    for dependency in dependencies {
        let outcome = match scan(dependency.clone()).await {
            Ok(report) => DependencyScan::Report(report),
            Err(error) if is_attestation_not_found(&error) => DependencyScan::NoAttestation,
            Err(error) if is_never_signed(&error) => DependencyScan::NoSignatures,
            Err(error) => return Err(error),
        };
        scanned.push((dependency, outcome));
    }
    Ok(scanned)
}

fn is_attestation_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<VerifyError>()
        .is_some_and(|error| matches!(error.kind, VerifyErrorKind::AttestationNotFound))
}

/// Every spelling of "no signature referrers": none, none on an index, none exported.
fn is_never_signed(error: &anyhow::Error) -> bool {
    error.downcast_ref::<VerifyError>().is_some_and(|error| {
        matches!(
            error.kind,
            VerifyErrorKind::NoSignaturesFound
                | VerifyErrorKind::NoSignaturesOnIndex
                | VerifyErrorKind::NoSignaturesNotExported
        )
    })
}

fn missing_refusal(package: &ocx_oci::PackageRef, kind: VerifyErrorKind) -> RefusedEntry {
    RefusedEntry {
        identifier: package.without_digest(),
        referrer_digest: None,
        reason: kind.to_string(),
        reason_kind: crate::exit::detail_slug(ocx_exit::ClassifyErrorKind::kind_detail(&kind)),
    }
}

fn listing_verification(mode: VerificationMode) -> ListingVerification {
    match mode {
        VerificationMode::Demand => ListingVerification::Verified,
        VerificationMode::Permissive => ListingVerification::Unverified,
    }
}

/// The mode decision over what the flags asked for and whether any identity source resolved;
/// `None` is the usage error.
fn resolve_mode(requested: Option<VerificationMode>, policies_empty: bool) -> Option<VerificationMode> {
    match (requested, policies_empty) {
        (Some(VerificationMode::Permissive), _) => Some(VerificationMode::Permissive),
        (Some(VerificationMode::Demand), true) => None,
        (Some(VerificationMode::Demand), false) => Some(VerificationMode::Demand),
        // No flag: an identity source means verification was asked for.
        (None, true) => Some(VerificationMode::Permissive),
        (None, false) => Some(VerificationMode::Demand),
    }
}

/// The parsed `--output` destination, if the flag was given.
fn destination(output: Option<&Path>) -> Option<OutputDestination> {
    output.map(|path| {
        if path == Path::new("-") {
            OutputDestination::Stdout
        } else {
            OutputDestination::File(path.to_path_buf())
        }
    })
}

/// Refuses writing raw predicate bytes to a terminal (exit 64): they are publisher-authored and
/// unsanitized, so an OSC 52 sequence could set the clipboard (CWE-150).
fn refuse_tty_output(destination: &OutputDestination, stdout_is_terminal: bool) -> Result<(), CliRefusal> {
    if matches!(destination, OutputDestination::Stdout) && stdout_is_terminal {
        return Err(CliRefusal::TerminalOutputRefused(
            "refusing to write raw predicate bytes to a terminal: the document is publisher-authored \
             and unsanitized; redirect to a file or a pipe"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Which document `--output` resolved to; an enum, not a `(&[u8], bool)`, so the unverified
/// warning cannot be skipped silently.
#[derive(Debug)]
enum Selected<'a> {
    /// A document with a verified signature over it.
    Verified(&'a AttestationMatch),
    /// A document attached with no signature at all.
    Unverified(&'a UnverifiedSbom),
}

impl Selected<'_> {
    /// The bytes to write, verbatim in both cases.
    fn document(&self) -> &[u8] {
        match self {
            Self::Verified(candidate) => candidate.attestation.predicate.get().as_bytes(),
            Self::Unverified(candidate) => &candidate.document,
        }
    }
}

/// The one document `--output` may write, or a refusal naming the rest.
///
/// A truncated scan refuses even a lone candidate: a second SBOM past the budget is indistinguishable
/// from none (`adr_sbom_attestations.md` § "Rationale from code: ocx_cli").
fn single_document<'a>(
    identifier: &ocx_oci::PackageRef,
    attestations: &'a [AttestationMatch],
    unverified: &'a [UnverifiedSbom],
    refused: Vec<RefusedCandidate>,
) -> anyhow::Result<Selected<'a>> {
    if let Some(reason) = truncation_refusal(refused) {
        return Err(VerifyError::new(identifier.clone(), reason).into());
    }
    match attestations {
        [only] => return Ok(Selected::Verified(only)),
        [] => {}
        many => {
            // newest-wins only within one predicate type; a mixed set is the user's to narrow with `--type`.
            let one_type = many
                .iter()
                .all(|c| c.attestation.predicate_type == many[0].attestation.predicate_type);
            if let Some(newest) = one_type
                .then(|| newest_by(many, |candidate| candidate.referrer_created_at))
                .flatten()
            {
                return Ok(Selected::Verified(newest));
            }
            return Err(ambiguous(
                identifier,
                many.iter()
                    .map(|candidate| {
                        (
                            candidate.attestation.predicate_type.clone(),
                            candidate.verify.referrer_digest.to_string(),
                        )
                    })
                    .collect(),
            ));
        }
    }
    match unverified {
        [only] => Ok(Selected::Unverified(only)),
        // Unreachable (the library ends an empty scan as `AttestationNotFound`); returned, not asserted,
        // so a library contract change reports instead of panicking.
        [] => Err(VerifyError::new(identifier.clone(), VerifyErrorKind::AttestationNotFound).into()),
        many => {
            let one_type = many.iter().all(|c| c.predicate_type == many[0].predicate_type);
            if let Some(newest) = one_type
                .then(|| newest_by(many, |candidate| candidate.referrer_created_at))
                .flatten()
            {
                return Ok(Selected::Unverified(newest));
            }
            Err(ambiguous(
                identifier,
                many.iter()
                    .map(|candidate| (candidate.predicate_type.clone(), candidate.referrer_digest.to_string()))
                    .collect(),
            ))
        }
    }
}

/// The strictly newest candidate by the referrer manifest's `created` annotation.
///
/// One key for signed and unsigned alike, read from the manifest the scan already fetched. `None` when any
/// candidate lacks the key or two share the newest one: ordering is then unproven. The annotation is the
/// publisher's claim, so the choice is a convenience for `--output`, never a trust statement.
fn newest_by<T>(candidates: &[T], key: impl Fn(&T) -> Option<u64>) -> Option<&T> {
    let newest = candidates
        .iter()
        .map(&key)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max()?;
    let mut at_newest = candidates.iter().filter(|candidate| key(candidate) == Some(newest));
    let first = at_newest.next()?;
    at_newest.next().is_none().then_some(first)
}

/// The listing was printed; it still fails when every candidate was refused, so a script never reads an
/// all-refused run as a package that carries an SBOM. One usable entry keeps the run at exit 0.
fn no_usable_entry(identifier: &ocx_oci::PackageRef, report: &SbomListingReport) -> Option<anyhow::Error> {
    if !report.attestations.is_empty() || report.refused.is_empty() {
        return None;
    }
    Some(
        anyhow::Error::new(VerifyError::new(
            identifier.clone(),
            VerifyErrorKind::AttestationNotFound,
        ))
        .context(format!("{} candidate(s) refused, none usable", report.refused.len())),
    )
}

/// The truncation refusal among a scan's refused candidates, if it carries one.
///
/// Lists every kind the scan budget stops on; a new budget stop missing here lets a truncated scan
/// pick a document.
fn truncation_refusal(refused: Vec<RefusedCandidate>) -> Option<VerifyErrorKind> {
    refused.into_iter().map(|candidate| candidate.reason).find(|reason| {
        matches!(
            reason,
            VerifyErrorKind::TooManyAttestations { .. }
                | VerifyErrorKind::AttestationBudgetExhausted { .. }
                | VerifyErrorKind::CandidateLimitExhausted { .. }
        )
    })
}

/// The `MultipleAttestations` refusal over one trust class's colliding set.
fn ambiguous(identifier: &ocx_oci::PackageRef, candidates: Vec<(String, String)>) -> anyhow::Error {
    VerifyError::new(
        identifier.clone(),
        VerifyErrorKind::MultipleAttestations {
            predicate_types: candidates
                .iter()
                .map(|(predicate_type, _)| predicate_type.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            referrer_digests: candidates.into_iter().map(|(_, digest)| digest).collect(),
        },
    )
    .into()
}

/// Summarizes one CycloneDX 1.5-1.7 predicate, or returns refusal prose naming the type, never an
/// empty summary (`adr_sbom_attestations.md` D-e).
fn summarize(predicate_type: &str, document: &[u8]) -> Result<SbomSummaryOut, String> {
    sbom::cyclonedx::summarize_cyclonedx(document)
        .map(SbomSummaryOut::from)
        .map_err(|error| {
            format!("cannot summarize the {predicate_type} predicate: {error}; drop --summary, or narrow with --type cyclonedx")
        })
}

/// Writes the predicate bytes verbatim; sanitizing would break the byte-exact round-trip.
async fn write_predicate(destination: &OutputDestination, bytes: &[u8]) -> anyhow::Result<()> {
    match destination {
        OutputDestination::Stdout => write_stream(&mut tokio::io::stdout(), bytes).await?,
        OutputDestination::File(path) => tokio::fs::write(path, bytes)
            .await
            .map_err(|error| ocx_util::error::FileError::new(path, error))?,
    }
    Ok(())
}

/// Writes the slice and nothing else, so `shasum` on `--output -` equals `shasum` on the file.
async fn write_stream<W: tokio::io::AsyncWrite + Unpin>(sink: &mut W, bytes: &[u8]) -> anyhow::Result<()> {
    sink.write_all(bytes).await?;
    sink.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    fn test_package() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry("ocx.sh/tool:1", "ocx.sh").expect("a valid identifier")
    }

    use super::*;
    use crate::error_document::render_error_document;
    use ocx_package_manager::error::{PackageError, PackageErrorKind};

    #[test]
    fn sigstore_needs_a_certificate_identity() {
        let Err(error) =
            PackageSbom::try_parse_from(["sbom", "--sigstore", "fulcio.corp.example", "registry.example/pkg:1.0"])
        else {
            panic!("--sigstore alone must not parse");
        };
        assert_eq!(error.kind(), clap::error::ErrorKind::MissingRequiredArgument);
        let parsed = PackageSbom::try_parse_from([
            "sbom",
            "--sigstore",
            "fulcio.corp.example",
            "--certificate-identity",
            "me",
            "--certificate-oidc-issuer",
            "https://issuer.example",
            "registry.example/pkg:1.0",
        ])
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(parsed.sigstore.instance().as_str(), "fulcio.corp.example");
    }

    fn identifier() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse("registry.example/pkg:1.0").expect("parse identifier")
    }

    fn envelope(err: &anyhow::Error) -> serde_json::Value {
        let json = render_error_document("package sbom", err).expect("render envelope");
        serde_json::from_str(&json).expect("valid json")
    }

    /// The code the process would exit with, through the same authority
    /// `main.rs` uses.
    fn exit_code(err: &anyhow::Error) -> u8 {
        crate::exit::classify_error(err.as_ref()) as u8
    }

    /// The `verify_error_into_anyhow` re-rooting, asserted so it **discriminates**:
    /// two kinds with different codes, through the identical wrapper.
    ///
    /// A single-kind test cannot tell a working unwrap from a broken one that
    /// happens to agree on one value. `PackageError` omits `#[source]` on its
    /// `kind` and `Error::Verify` is `#[error(transparent)]`, so a naive
    /// `anyhow::Error::new(package_error)` leaves the classifier unable to
    /// reach the `VerifyErrorKind` — and **every** sbom exit collapses to 1.
    /// Neuter the unwrap and both rows below go to 1, which is exactly what
    /// two distinct expectations make visible.
    #[test]
    fn each_verify_kind_keeps_its_own_exit_code_through_the_wrapper() {
        let cases = [
            (VerifyErrorKind::AttestationNotFound, 79, "attestation_not_found"),
            (
                VerifyErrorKind::MultipleSignatures { count: 2 },
                65,
                "multiple_signatures",
            ),
        ];
        for (kind, expected_code, expected_detail) in cases {
            let id = identifier();
            let package_error = PackageError::new(
                id.clone(),
                PackageErrorKind::Internal(ocx_package_manager::Error::Verify(Box::new(VerifyError::new(id, kind)))),
            );
            let parsed = envelope(&package_sign_common::verify_error_into_anyhow(package_error));
            assert_eq!(
                parsed["exit_code"], expected_code,
                "`{expected_detail}` must keep its own code, not collapse to 1",
            );
            assert_eq!(parsed["error"]["detail"], expected_detail);
            assert_eq!(
                parsed["error"]["context"]["identifier"], "registry.example/pkg:1.0",
                "the identifier must survive the PackageError wrap",
            );
        }
    }

    // ── `--output` ──────────────────────────────────────────────────────────

    #[test]
    fn a_bare_dash_is_stdout_and_anything_else_is_a_file() {
        assert_eq!(destination(None), None);
        assert_eq!(destination(Some(Path::new("-"))), Some(OutputDestination::Stdout));
        assert_eq!(
            destination(Some(Path::new("./-"))),
            Some(OutputDestination::File(PathBuf::from("./-"))),
            "only a bare `-` means stdout; a path that merely ends in one is a file",
        );
        assert_eq!(
            destination(Some(Path::new("bom.json"))),
            Some(OutputDestination::File(PathBuf::from("bom.json"))),
        );
    }

    /// Both outcomes of the TTY gate, on inputs this test controls — a
    /// refusal-only assertion cannot tell a working gate from one that refuses
    /// unconditionally.
    #[test]
    fn each_refusal_carries_its_own_frozen_slug() {
        // `reason_kind` is what a script branches on, so it has to
        // track the variant rather than be a constant. Two different kinds
        // through the same projection is what rules a constant out — one row
        // would pass whatever the field were wired to.
        let refused = vec![
            RefusedCandidate {
                referrer_digest: "sha256:aa".to_string(),
                reason: VerifyErrorKind::IdentityMismatch,
            },
            RefusedCandidate {
                referrer_digest: "sha256:bb".to_string(),
                reason: VerifyErrorKind::BundleParseFailed,
            },
        ];

        let report = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            Vec::new(),
            Vec::new(),
            refused,
            &BTreeSet::new(),
        );
        let slugs: Vec<&str> = report.refused.iter().map(|entry| entry.reason_kind).collect();

        assert_eq!(slugs, ["identity_mismatch", "bundle_parse_failed"]);
        assert_eq!(
            report.refused[0].reason,
            VerifyErrorKind::IdentityMismatch.to_string(),
            "the prose stays beside the slug, not replaced by it",
        );
    }

    fn refused_candidate(digest: &str) -> RefusedCandidate {
        RefusedCandidate {
            referrer_digest: digest.to_string(),
            reason: VerifyErrorKind::BundleParseFailed,
        }
    }

    #[test]
    fn a_listing_with_refusals_and_no_usable_entry_fails_with_not_found() {
        let report = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            Vec::new(),
            Vec::new(),
            vec![refused_candidate("sha256:aa")],
            &BTreeSet::new(),
        );

        let error = no_usable_entry(&identifier(), &report).expect("every candidate refused is a failure");

        assert_eq!(exit_code(&error), 79);
    }

    #[test]
    fn a_listing_with_refusals_and_one_usable_entry_succeeds() {
        let report = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX)],
            Vec::new(),
            vec![refused_candidate("sha256:aa")],
            &BTreeSet::new(),
        );

        assert!(no_usable_entry(&identifier(), &report).is_none());
    }

    #[test]
    fn a_listing_with_no_candidates_at_all_is_unchanged() {
        let report = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            &BTreeSet::new(),
        );

        assert!(no_usable_entry(&identifier(), &report).is_none());
    }

    // ── `--output` across the two trust classes ─────────────────────────────

    /// A verified document wins outright, and the unverified set is not even
    /// consulted. A publisher who signed an SBOM and left an unsigned one
    /// beside it has said which one they stand behind — and a registry that
    /// adds an unsigned referrer must not be able to turn a working `--output`
    /// into an ambiguity refusal.
    #[test]
    fn a_verified_document_wins_over_an_unverified_one() {
        let verified = [attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX)];
        let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", SPDX)];

        let selected =
            single_document(&identifier(), &verified, &unverified, Vec::new()).expect("the signed document wins");
        let Selected::Verified(only) = selected else {
            panic!("a verified document must outrank an unverified one");
        };
        assert_eq!(
            only.attestation.predicate.get(),
            CYCLONEDX,
            "the bytes written must be the signed ones",
        );
    }

    /// With nothing verified, the single unverified document is written — and
    /// the caller learns it is unverified from the variant, which is what makes
    /// the warning impossible to forget at the call site.
    #[test]
    fn a_lone_unverified_document_is_selected_and_marked_as_such() {
        let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX)];

        let selected =
            single_document(&identifier(), &[], &unverified, Vec::new()).expect("one document is one document");
        let Selected::Unverified(only) = selected else {
            panic!("with nothing verified the unsigned document is the answer");
        };
        assert_eq!(only.document, CYCLONEDX.as_bytes());
        assert_eq!(selected.document(), CYCLONEDX.as_bytes(), "written verbatim");
    }

    /// Ambiguity is judged **within** a trust class, never across it. Two
    /// verified documents collide; two unverified ones collide; one of each
    /// does not — which is the row `a_verified_document_wins_over_an_unverified_one`
    /// pins, and this is its complement.
    #[test]
    fn ambiguity_is_per_trust_class() {
        let two_unverified = [
            unverified_sbom("b", "https://cyclonedx.org/bom", CYCLONEDX),
            unverified_sbom("c", "https://spdx.dev/Document", SPDX),
        ];
        let error = single_document(&identifier(), &[], &two_unverified, Vec::new())
            .expect_err("two unverified documents are not one document");
        let parsed = envelope(&error);

        assert_eq!(parsed["exit_code"], 65);
        assert_eq!(parsed["error"]["detail"], "multiple_attestations");
        let message = parsed["error"]["message"].as_str().expect("message is a string");
        for named in [
            "https://cyclonedx.org/bom",
            "https://spdx.dev/Document",
            &"b".repeat(64),
            &"c".repeat(64),
        ] {
            assert!(
                message.contains(named),
                "the refusal must name every colliding candidate: {message}"
            );
        }

        // And the cross-class pair does NOT collide, so the rule is genuinely
        // per-class rather than "any two documents refuse".
        let verified = [attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX)];
        let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", SPDX)];
        assert!(
            single_document(&identifier(), &verified, &unverified, Vec::new()).is_ok(),
            "one verified and one unverified document is not an ambiguity",
        );
    }

    /// A truncated scan refuses to pick, even when it happens to hold exactly
    /// one document.
    ///
    /// The one candidate here is real, and picking it
    /// would look correct. What makes it wrong is that the budget stopped
    /// before the listing was exhausted, so "exactly one" was never
    /// established — a second SBOM behind the cap is indistinguishable from no
    /// second SBOM, and the ambiguity check fails open rather than closed.
    ///
    /// Asserted on the exit code and the slug rather than the message, because
    /// those are the contract a script branches on.
    #[test]
    fn a_truncated_scan_refuses_to_pick_a_document() {
        let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX)];
        let refused = vec![RefusedCandidate {
            referrer_digest: "d".repeat(64),
            reason: VerifyErrorKind::TooManyAttestations { limit: 32 },
        }];

        let error = single_document(&identifier(), &[], &unverified, refused)
            .expect_err("a partial candidate set cannot answer which document");
        let parsed = envelope(&error);

        assert_eq!(parsed["exit_code"], 65);
        assert_eq!(parsed["error"]["detail"], "too_many_attestations");
    }

    /// Every budget stop refuses, not just the candidate cap — the three are
    /// one condition reached three ways, and a guard covering one of them is
    /// the same bug for the other two.
    #[test]
    fn every_budget_stop_refuses_a_pick() {
        for reason in [
            VerifyErrorKind::TooManyAttestations { limit: 32 },
            VerifyErrorKind::AttestationBudgetExhausted { limit: 65_536 },
            VerifyErrorKind::CandidateLimitExhausted { unexamined: 4 },
        ] {
            let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX)];
            let refused = vec![RefusedCandidate {
                referrer_digest: "d".repeat(64),
                reason,
            }];
            assert!(
                single_document(&identifier(), &[], &unverified, refused).is_err(),
                "a budget stop is a budget stop however it was reached",
            );
        }
    }

    /// An untruncated scan still serves, and a per-candidate refusal is not a
    /// truncation.
    ///
    /// The complement that keeps the guard from being "refuse whenever anything
    /// was refused": one malformed referrer beside one good document is exactly
    /// the case the per-candidate independence exists to keep working, and
    /// refusing it would hand a registry a denial of service for the price of
    /// one junk attachment.
    #[test]
    fn a_refusal_that_is_not_a_truncation_still_serves_the_document() {
        let unverified = [unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX)];
        let refused = vec![RefusedCandidate {
            referrer_digest: "d".repeat(64),
            reason: VerifyErrorKind::BundleParseFailed,
        }];

        let selected = single_document(&identifier(), &[], &unverified, refused)
            .expect("one unreadable sibling does not make the readable document ambiguous");
        assert_eq!(selected.document(), CYCLONEDX.as_bytes());
    }

    // ── the listing across the two trust classes ────────────────────────────

    /// Both classes reach the listing, each labelled, and `--summary` reads an
    /// unsigned document exactly as it reads a signed one: whether anyone
    /// signed it says nothing about whether it parses.
    ///
    /// Two listings, not one mixed listing: a scan returns verified matches or
    /// unverified documents and never both, because the mode decides which
    /// pass runs. What is shared is the projection under test — the same
    /// summarizer and the same refusal channel serve both.
    #[test]
    fn the_listing_carries_both_trust_classes_and_summarizes_either() {
        let demanded = command(&["--summary"]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX)],
            Vec::new(),
            Vec::new(),
            &BTreeSet::new(),
        );
        assert_eq!(demanded.candidate_counts.verified_count, 1);
        assert_eq!(demanded.candidate_counts.unverified_count, 0);
        assert_eq!(
            demanded.verification,
            ListingVerification::Verified,
            "a demanded listing must say so, so a script can read the rows correctly",
        );
        let signed = &demanded.attestations[0];
        assert!(signed.verified);
        assert_eq!(signed.certificate_identity.as_deref(), Some("you@example.com"));
        assert!(signed.summary.is_some());

        let permissive = command(&["--summary"]).listing(
            &test_package(),
            VerificationMode::Permissive,
            Vec::new(),
            vec![unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX)],
            Vec::new(),
            &BTreeSet::new(),
        );
        assert_eq!(permissive.candidate_counts.verified_count, 0);
        assert_eq!(permissive.candidate_counts.unverified_count, 1);
        assert_eq!(
            permissive.verification,
            ListingVerification::Unverified,
            "an unverified listing must say so: the rows look the same either way",
        );
        let unverified = &permissive.attestations[0];
        assert!(!unverified.verified, "an unverified entry must be labelled as such");
        assert_eq!(
            unverified.certificate_identity, None,
            "an unverified entry has no checked certificate to name",
        );
        assert_eq!(unverified.signed_at, None);
        assert!(
            unverified.summary.is_some(),
            "--summary reads an unverified CycloneDX document like any other",
        );
    }

    /// The whole mode matrix, in one place, over the two inputs that decide
    /// it: what the flags asked for, and whether any identity source resolved.
    ///
    /// The `--verify`-with-nothing-to-verify-against row is the one that must
    /// stay an error. Every other row that resolves to permissive would be
    /// indistinguishable from it if that one silently degraded, and an
    /// operator who typed `--verify` would get an unverified listing.
    #[test]
    fn the_mode_matrix_resolves_every_combination() {
        use VerificationMode::{Demand, Permissive};

        // No flag: the identity sources decide.
        assert_eq!(resolve_mode(None, true), Some(Permissive));
        assert_eq!(resolve_mode(None, false), Some(Demand));
        // --verify: demanded, and an empty policy set is the usage error.
        assert_eq!(resolve_mode(Some(Demand), false), Some(Demand));
        assert_eq!(
            resolve_mode(Some(Demand), true),
            None,
            "--verify with no identity source must not degrade to permissive",
        );
        // --no-verify never reaches this function, but if it ever did it must
        // not be turned into a demand by a policy the operator refused.
        assert_eq!(resolve_mode(Some(Permissive), false), Some(Permissive));
        assert_eq!(resolve_mode(Some(Permissive), true), Some(Permissive));
    }

    /// The two flags name their modes, and neither names one.
    ///
    /// Asserted through the real command's argv so the flatten is covered:
    /// a `#[clap(flatten)]` that silently stopped wiring the pair would leave
    /// [`resolve_mode`] correct and the command permanently on its default.
    #[test]
    fn the_flags_reach_the_command_through_the_flatten() {
        assert_eq!(command(&[]).verification.requested(), None);
        assert_eq!(
            command(&["--verify"]).verification.requested(),
            Some(VerificationMode::Demand),
        );
        assert_eq!(
            command(&["--no-verify"]).verification.requested(),
            Some(VerificationMode::Permissive),
        );
    }

    /// `--no-verify` with an identity is contradictory, and clap refuses it
    /// (exit 64) rather than silently ignoring one of the two.
    #[test]
    fn no_verify_with_a_certificate_identity_is_a_usage_error() {
        let parsed = PackageSbom::try_parse_from([
            "sbom",
            "-p",
            "linux/amd64",
            "--no-verify",
            "--certificate-identity",
            "you@example.com",
            "--certificate-oidc-issuer",
            "https://example.com",
            "ocx.sh/acme/tool:1.0",
        ]);
        assert!(parsed.is_err(), "an identity flag with --no-verify must not parse");
    }

    /// The two verification flags last-win through the real command, both
    /// orders — the flatten must carry the `overrides_with` pair, not just the
    /// flags.
    #[test]
    fn verify_and_no_verify_last_win() {
        let permissive = command(&["--verify", "--no-verify"]);
        assert_eq!(
            permissive.verification.requested(),
            Some(VerificationMode::Permissive),
            "--no-verify wins when last",
        );
        let demand = command(&["--no-verify", "--verify"]);
        assert_eq!(
            demand.verification.requested(),
            Some(VerificationMode::Demand),
            "--verify wins when last",
        );
    }

    /// The closure flag pair last-wins through the real command and defaults to the root alone.
    #[test]
    fn dependencies_default_off_and_last_flag_wins() {
        assert!(!command(&[]).dependencies.enabled(false));
        assert!(command(&["--dependencies"]).dependencies.enabled(false));
        assert!(
            !command(&["--dependencies", "--no-dependencies"])
                .dependencies
                .enabled(false)
        );
        assert!(
            command(&["--no-dependencies", "--dependencies"])
                .dependencies
                .enabled(false)
        );
    }

    /// Several documents cannot be one byte stream, and one pinned identity cannot speak for a closure of
    /// different publishers: clap refuses both before any request.
    #[test]
    fn dependencies_conflicts_with_output_and_a_pinned_identity() {
        use clap::error::ErrorKind;
        let refused = |extra: &[&str]| {
            let mut argv = vec!["sbom", "-p", "linux/amd64"];
            argv.extend_from_slice(extra);
            argv.push("ocx.sh/acme/tool:1.0");
            PackageSbom::try_parse_from(argv).err().map(|error| error.kind())
        };
        assert_eq!(
            refused(&["--dependencies", "--output", "-"]),
            Some(ErrorKind::ArgumentConflict)
        );
        assert_eq!(
            refused(&[
                "--dependencies",
                "--certificate-identity",
                "you@example.com",
                "--certificate-oidc-issuer",
                "https://example.com"
            ]),
            Some(ErrorKind::ArgumentConflict),
        );
        // The negative form and the default stay compatible with both.
        assert_eq!(refused(&["--no-dependencies", "--output", "-"]), None);
        assert_eq!(refused(&["--dependencies", "--no-dependencies", "--output", "-"]), None);
        assert_eq!(refused(&["--dependencies", "--summary"]), None);
    }

    fn dependency(name: &str) -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry(&format!("ocx.sh/{name}:1"), "ocx.sh")
            .expect("a valid identifier")
    }

    fn report_with(attestations: Vec<AttestationMatch>) -> SbomReport {
        SbomReport {
            attestations,
            unverified: Vec::new(),
            refused: Vec::new(),
            shadowed: BTreeSet::new(),
        }
    }

    /// Every closure member is scanned on its own, in closure order, and each entry names its own package.
    #[tokio::test]
    async fn each_dependency_is_scanned_alone_and_its_entries_carry_its_package() {
        let asked = std::cell::RefCell::new(Vec::new());
        let scanned = scan_dependencies(vec![dependency("zlib"), dependency("openssl")], |package| {
            asked.borrow_mut().push(package.to_string());
            let candidate = attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX);
            async move { Ok(report_with(vec![candidate])) }
        })
        .await
        .expect("both scans succeed");

        assert_eq!(asked.into_inner(), ["ocx.sh/zlib:1", "ocx.sh/openssl:1"]);
        let command = command(&[]);
        let mut entries = Vec::new();
        for (package, outcome) in scanned {
            let DependencyScan::Report(report) = outcome else {
                panic!("a scan that returned a report is a report");
            };
            entries.extend(
                command
                    .entries(&package, report.attestations, Vec::new(), Vec::new(), &BTreeSet::new())
                    .0,
            );
        }
        let packages: Vec<String> = entries
            .iter()
            .map(|entry| entry.identity.identifier().to_string())
            .collect();
        assert_eq!(packages, ["ocx.sh/zlib:1", "ocx.sh/openssl:1"]);
    }

    /// A dependency without an attestation is one refused row; any other failure aborts the listing.
    #[tokio::test]
    async fn a_dependency_without_an_sbom_is_a_refusal_and_any_other_failure_aborts() {
        let missing = |package: ocx_oci::PackageRef| async move {
            Err::<SbomReport, _>(anyhow::Error::new(VerifyError::new(
                package,
                VerifyErrorKind::AttestationNotFound,
            )))
        };
        let scanned = scan_dependencies(vec![dependency("zlib")], missing)
            .await
            .expect("a missing attestation does not abort");
        assert!(matches!(scanned[0].1, DependencyScan::NoAttestation));
        let refusal = missing_refusal(&scanned[0].0, VerifyErrorKind::AttestationNotFound);
        assert_eq!(refusal.identifier.to_string(), "ocx.sh/zlib:1");
        assert_eq!(refusal.reason_kind, "attestation_not_found");

        let failing = |package: ocx_oci::PackageRef| async move {
            Err::<SbomReport, _>(anyhow::Error::new(VerifyError::new(
                package,
                VerifyErrorKind::IdentityMismatch,
            )))
        };
        let aborted = scan_dependencies(vec![dependency("zlib"), dependency("openssl")], failing).await;
        assert_eq!(exit_code(&aborted.err().expect("a mismatch aborts")), 77);
    }

    /// A dependency that was never signed is one refused row too, whichever spelling of "no signatures" it raised.
    #[tokio::test]
    async fn a_dependency_that_was_never_signed_is_a_refusal_not_an_abort() {
        let unsigned = |package: ocx_oci::PackageRef| async move {
            Err::<SbomReport, _>(anyhow::Error::new(VerifyError::new(
                package,
                VerifyErrorKind::NoSignaturesFound,
            )))
        };
        let scanned = scan_dependencies(vec![dependency("zlib")], unsigned)
            .await
            .expect("an unsigned dependency does not abort");
        assert!(matches!(scanned[0].1, DependencyScan::NoSignatures));
        let refusal = missing_refusal(&scanned[0].0, VerifyErrorKind::NoSignaturesFound);
        assert_eq!(refusal.identifier.to_string(), "ocx.sh/zlib:1");
        assert_eq!(refusal.reason_kind, "no_signatures_found");
    }

    /// The refusal channel is shared too: an unsigned document `--summary`
    /// cannot read costs its own entry and not the listing.
    #[test]
    fn an_unsummarizable_unsigned_document_refuses_only_its_own_entry() {
        let listing = command(&["--summary"]).listing(
            &test_package(),
            VerificationMode::Permissive,
            Vec::new(),
            vec![
                unverified_sbom("b", "https://cyclonedx.org/bom", CYCLONEDX),
                unverified_sbom("c", "https://spdx.dev/Document", SPDX),
            ],
            Vec::new(),
            &BTreeSet::new(),
        );

        assert_eq!(listing.attestations.len(), 1, "the readable document is still listed");
        assert_eq!(
            listing.attestations[0].referrer_digest.to_string(),
            format!("sha256:{}", "b".repeat(64))
        );
        assert_eq!(listing.refused.len(), 1);
        assert_eq!(listing.refused[0].reason_kind, "sbom_summary_failed");
        assert_eq!(listing.candidate_counts.unverified_count, 1);
    }

    #[test]
    fn stdout_to_a_terminal_is_refused_and_every_other_combination_is_allowed() {
        let refusal = refuse_tty_output(&OutputDestination::Stdout, true).expect_err("a TTY must be refused");
        let message = refusal.to_string();
        assert!(
            message.contains("redirect to a file or a pipe"),
            "the refusal must name the remedy: {message}"
        );
        assert_eq!(
            exit_code(&anyhow::Error::new(refusal)),
            64,
            "the bytes are fine and the destination is not: that is a usage error",
        );

        refuse_tty_output(&OutputDestination::Stdout, false).expect("a pipe is byte-exact and allowed");
        refuse_tty_output(&OutputDestination::File(PathBuf::from("bom.json")), true)
            .expect("a file is unaffected by what stdout happens to be");
    }

    // ── `--summary` ─────────────────────────────────────────────────────────

    #[test]
    fn a_cyclonedx_document_summarizes() {
        let document = br#"{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"name":"zlib"}]}"#;
        let summary = summarize("https://cyclonedx.org/bom", document).expect("1.6 is in range");
        assert_eq!(summary.spec_version, "1.6");
        assert_eq!(summary.component_count, 1);
    }

    /// A non-CycloneDX or out-of-range predicate is an explicit refusal
    /// naming the type and the remedy, never a silently empty summary.
    #[test]
    fn a_non_cyclonedx_predicate_is_refused_naming_the_type_and_the_remedy() {
        let message = summarize("https://spdx.dev/Document", br#"{"spdxVersion":"SPDX-2.3"}"#)
            .expect_err("an SPDX document is not summarizable");
        assert!(
            message.contains("https://spdx.dev/Document"),
            "the refusal must name the offending predicate type: {message}"
        );
        assert!(
            message.contains("--type cyclonedx"),
            "the refusal must name the remedy: {message}"
        );
    }

    #[test]
    fn an_out_of_range_cyclonedx_version_is_refused_too() {
        let message = summarize(
            "https://cyclonedx.org/bom",
            br#"{"bomFormat":"CycloneDX","specVersion":"1.4"}"#,
        )
        .expect_err("1.4 is below the supported range");
        assert!(
            message.contains("1.4"),
            "the refusal must name the version it read: {message}"
        );
    }

    // ── `--output` ambiguity ────────────────────────────────────────────────

    /// A verified attestation, as `sbom_one` would hand it back.
    fn attestation_match(referrer_hex: &str, predicate_type: &str) -> AttestationMatch {
        attestation_match_carrying(referrer_hex, predicate_type, "{}")
    }

    /// The same, with a predicate document `--summary` will actually read.
    fn attestation_match_carrying(referrer_hex: &str, predicate_type: &str, predicate: &str) -> AttestationMatch {
        let digest = |hex: &str| {
            ocx_oci::Digest::try_from(format!("sha256:{}", hex.repeat(64 / hex.len())).as_str())
                .expect("build test digest")
        };
        AttestationMatch {
            verify: ocx_sign::verify::VerifyResult {
                subject_digest: digest("a"),
                referrer_digest: digest(referrer_hex),
                key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
                certificate_identity: Some("you@example.com".into()),
                certificate_oidc_issuer: Some("https://token.actions.githubusercontent.com".into()),
                signed_at: Some(1_755_597_600),
                signature_format: ocx_sign::sign::SignatureFormat::Bundle,
                discovery_method: ocx_sign::verify::DiscoveryMethod::ReferrersApi,
                rekor_log_index: None,
                source: Default::default(),
            },
            referrer_created_at: None,
            attestation: ocx_sign::verify::VerifiedAttestation {
                predicate_type: predicate_type.into(),
                payload: b"{}".to_vec(),
                predicate: serde_json::value::RawValue::from_string(predicate.to_string()).expect("raw value"),
                subject_digest: digest("a"),
            },
        }
    }

    /// An SBOM attached with nothing behind it.
    fn unverified_sbom(referrer_hex: &str, predicate_type: &str, document: &str) -> UnverifiedSbom {
        let digest = |hex: &str| {
            ocx_oci::Digest::try_from(format!("sha256:{}", hex.repeat(64 / hex.len())).as_str())
                .expect("build test digest")
        };
        UnverifiedSbom {
            referrer_digest: digest(referrer_hex),
            subject_digest: digest("a"),
            predicate_type: predicate_type.into(),
            document: document.as_bytes().to_vec(),
            referrer_created_at: None,
        }
    }

    /// A parsed command, so the `--summary` gate under test is the one clap
    /// actually wires rather than a hand-set field.
    fn command(extra: &[&str]) -> PackageSbom {
        let mut argv = vec!["sbom", "--platform", "linux/amd64"];
        argv.extend_from_slice(extra);
        argv.push("registry.example/pkg:1.0");
        PackageSbom::try_parse_from(argv).expect("the fixture invocation parses")
    }

    const CYCLONEDX: &str = r#"{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"name":"zlib"}]}"#;
    const SPDX: &str = r#"{"spdxVersion":"SPDX-2.3"}"#;

    fn signed_at(mut candidate: AttestationMatch, at: Option<u64>) -> AttestationMatch {
        candidate.referrer_created_at = at;
        candidate
    }

    fn unsigned_at(mut candidate: UnverifiedSbom, at: Option<u64>) -> UnverifiedSbom {
        candidate.referrer_created_at = at;
        candidate
    }

    /// two unsigned documents of one type: `--output` takes the one whose referrer manifest is newer, as it
    /// does for two signed ones.
    #[test]
    fn c017_the_strictly_newest_unsigned_document_wins() {
        let documents = [
            unsigned_at(
                unverified_sbom("b", "https://cyclonedx.org/bom", CYCLONEDX),
                Some(1_755_597_600),
            ),
            unsigned_at(
                unverified_sbom("c", "https://cyclonedx.org/bom", CYCLONEDX),
                Some(1_755_597_900),
            ),
        ];
        let selected = single_document(&identifier(), &[], &documents, Vec::new())
            .expect("the newest of two unsigned documents is selected");
        assert!(matches!(selected, Selected::Unverified(chosen) if std::ptr::eq(chosen, &documents[1])));
    }

    /// the same rule refuses an unsigned set with a missing, tied or mixed key, exactly as a signed one.
    #[test]
    fn c017_an_unsigned_set_without_a_provable_order_refuses_as_ambiguous() {
        let cyclonedx = "https://cyclonedx.org/bom";
        let sets = [
            vec![
                unsigned_at(unverified_sbom("b", cyclonedx, CYCLONEDX), Some(1_755_597_600)),
                unsigned_at(unverified_sbom("c", cyclonedx, CYCLONEDX), None),
            ],
            vec![
                unsigned_at(unverified_sbom("b", cyclonedx, CYCLONEDX), Some(1_755_597_900)),
                unsigned_at(unverified_sbom("c", cyclonedx, CYCLONEDX), Some(1_755_597_900)),
            ],
            vec![
                unsigned_at(unverified_sbom("b", cyclonedx, CYCLONEDX), Some(1_755_597_600)),
                unsigned_at(
                    unverified_sbom("c", "https://spdx.dev/Document", SPDX),
                    Some(1_755_597_900),
                ),
            ],
        ];
        for documents in &sets {
            let error = single_document(&identifier(), &[], documents, Vec::new()).expect_err("no provable order");
            assert_eq!(envelope(&error)["error"]["detail"], "multiple_attestations");
        }
    }

    /// several eligible documents, all logged, one strictly newest: that one is selected.
    #[test]
    fn c017_the_strictly_newest_attestation_by_creation_wins() {
        let matches = [
            signed_at(attestation_match("b", "https://cyclonedx.org/bom"), Some(1_755_597_600)),
            signed_at(attestation_match("c", "https://cyclonedx.org/bom"), Some(1_755_597_900)),
        ];
        let selected = single_document(&identifier(), &matches, &[], Vec::new())
            .expect("the newest of two logged documents is selected");
        assert!(matches!(selected, Selected::Verified(chosen) if std::ptr::eq(chosen, &matches[1])));
    }

    /// newest-wins picks within one predicate type; a mixed set stays ambiguous however the times fall.
    #[test]
    fn c017_a_mixed_predicate_type_set_refuses_even_when_one_is_newest() {
        let matches = [
            signed_at(attestation_match("b", "https://cyclonedx.org/bom"), Some(1_755_597_600)),
            signed_at(attestation_match("c", "https://spdx.dev/Document"), Some(1_755_597_900)),
        ];
        let error = single_document(&identifier(), &matches, &[], Vec::new()).expect_err("mixed predicate types");
        assert_eq!(envelope(&error)["error"]["detail"], "multiple_attestations");
    }

    /// one candidate without a creation time (`referrer_created_at = None`) makes the set ambiguous.
    #[test]
    fn c017_an_unlogged_candidate_refuses_as_ambiguous() {
        let matches = [
            signed_at(attestation_match("b", "https://cyclonedx.org/bom"), Some(1_755_597_600)),
            signed_at(attestation_match("c", "https://cyclonedx.org/bom"), None),
        ];
        let error = single_document(&identifier(), &matches, &[], Vec::new()).expect_err("an unlogged candidate");
        assert_eq!(envelope(&error)["error"]["detail"], "multiple_attestations");
    }

    /// two different documents sharing the newest time refuse as ambiguous.
    #[test]
    fn c017_a_tie_on_the_newest_time_refuses_as_ambiguous() {
        let matches = [
            signed_at(attestation_match("b", "https://cyclonedx.org/bom"), Some(1_755_597_900)),
            signed_at(attestation_match("c", "https://cyclonedx.org/bom"), Some(1_755_597_900)),
            signed_at(attestation_match("d", "https://cyclonedx.org/bom"), Some(1_755_597_600)),
        ];
        let error = single_document(&identifier(), &matches, &[], Vec::new()).expect_err("a tie on the newest");
        assert_eq!(envelope(&error)["error"]["detail"], "multiple_attestations");
    }

    /// Two real matches, so the refusal is asserted on the path a user
    /// reaches. The empty slice this once drove is structurally unreachable —
    /// the library ends a zero-match scan as `AttestationNotFound` — and it
    /// also could not carry a predicate type or a second digest, which are the
    /// two things the message has to name for `--type` to be actionable advice.
    #[test]
    fn more_than_one_match_refuses_with_the_digests_named() {
        let matches = [
            attestation_match("b", "https://cyclonedx.org/bom"),
            attestation_match("c", "https://cyclonedx.org/bom"),
        ];
        let error =
            single_document(&identifier(), &matches, &[], Vec::new()).expect_err("two matches are not one match");
        let parsed = envelope(&error);

        assert_eq!(parsed["exit_code"], 65);
        assert_eq!(parsed["error"]["detail"], "multiple_attestations");

        let message = parsed["error"]["message"].as_str().expect("message is a string");
        for hex in ["b".repeat(64), "c".repeat(64)] {
            assert!(
                message.contains(&hex),
                "both candidate digests must be named, or `--type` is unactionable advice: {message}"
            );
        }
        assert!(
            message.contains("https://cyclonedx.org/bom"),
            "the real predicate type must be named, not a default: {message}"
        );
        assert!(
            message.contains("--type cannot narrow further"),
            "one type across every match means --type is not the remedy, and saying so \
             is the difference between advice and a loop: {message}"
        );
    }

    /// A mixed-type match set. The message must name **both** types and
    /// point at `--type`; naming only the first — which is what
    /// `many.first()` produced — tells the operator the SPDX candidate is a
    /// CycloneDX one, and withholds the one value that resolves the ambiguity.
    #[test]
    fn a_mixed_type_match_set_names_every_type_and_the_type_flag() {
        let matches = [
            attestation_match("b", "https://spdx.dev/Document"),
            attestation_match("c", "https://cyclonedx.org/bom"),
        ];
        let error =
            single_document(&identifier(), &matches, &[], Vec::new()).expect_err("two matches are not one match");
        let parsed = envelope(&error);

        assert_eq!(parsed["exit_code"], 65);
        assert_eq!(parsed["error"]["detail"], "multiple_attestations");

        let message = parsed["error"]["message"].as_str().expect("message is a string");
        for predicate_type in ["https://spdx.dev/Document", "https://cyclonedx.org/bom"] {
            assert!(
                message.contains(predicate_type),
                "every matched predicate type must be named, not just the first: {message}"
            );
        }
        assert!(
            message.contains("--type"),
            "the flag that disambiguates a mixed-type set must be named: {message}"
        );
    }

    /// The type list is sorted and deduplicated, so the same match set reads
    /// the same however the registry happened to order its referrers.
    #[test]
    fn the_named_types_are_deduplicated_and_ordered() {
        let matches = [
            attestation_match("d", "https://spdx.dev/Document"),
            attestation_match("b", "https://cyclonedx.org/bom"),
            attestation_match("c", "https://spdx.dev/Document"),
        ];
        let error =
            single_document(&identifier(), &matches, &[], Vec::new()).expect_err("three matches are not one match");
        let message = envelope(&error)["error"]["message"]
            .as_str()
            .expect("message is a string")
            .to_owned();

        assert_eq!(
            message.matches("https://spdx.dev/Document").count(),
            1,
            "a repeated type must be named once, not once per candidate: {message}"
        );
        let cyclonedx = message.find("https://cyclonedx.org/bom").expect("cyclonedx is named");
        let spdx = message.find("https://spdx.dev/Document").expect("spdx is named");
        assert!(
            cyclonedx < spdx,
            "the type list is sorted, so listing order cannot change the message: {message}"
        );
    }

    /// The Ok side of the same seam — without it, a `single_match` that refused
    /// unconditionally would pass the test above.
    #[test]
    fn exactly_one_match_is_returned() {
        let matches = [attestation_match("b", "https://cyclonedx.org/bom")];
        let selected = single_document(&identifier(), &matches, &[], Vec::new()).expect("one match is the whole point");
        let Selected::Verified(only) = selected else {
            panic!("a verified match must select as verified");
        };
        assert_eq!(
            only.verify.referrer_digest.to_string(),
            format!("sha256:{}", "b".repeat(64))
        );
    }

    // ── listing under `--summary` ───────────────────────────────────────────

    /// One document `--summary` cannot read refuses that entry, never
    /// the listing.
    ///
    /// The library already refuses per candidate — `AttestationScan`'s own doc
    /// says failing closed would "hand a single malformed referrer the power
    /// to hide every valid attestation on the subject". A bare `?` in this
    /// loop handed it that power back one layer up, and it takes exactly one
    /// SPDX document beside a CycloneDX one to trigger.
    #[test]
    fn one_unsummarizable_document_refuses_that_entry_and_keeps_the_listing() {
        let listing = command(&["--summary"]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![
                attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX),
                attestation_match_carrying("c", "https://spdx.dev/Document", SPDX),
            ],
            Vec::new(),
            Vec::new(),
            &BTreeSet::new(),
        );

        assert_eq!(
            listing.attestations.len(),
            1,
            "the readable document must still be listed, not lost with the other one",
        );
        assert_eq!(
            listing.attestations[0].referrer_digest.to_string(),
            format!("sha256:{}", "b".repeat(64))
        );
        assert!(
            listing.attestations[0].summary.is_some(),
            "the entry that did summarize must still carry its summary",
        );

        assert_eq!(listing.refused.len(), 1, "the unreadable document moves to refused");
        let refusal = &listing.refused[0];
        assert_eq!(
            refusal.referrer_digest.as_ref().map(ToString::to_string),
            Some(format!("sha256:{}", "c".repeat(64)))
        );
        assert_eq!(
            refusal.reason_kind, "sbom_summary_failed",
            "a script branches on the slug, so it must be the summary one, not a verify slug",
        );
        assert!(
            refusal.reason.contains("https://spdx.dev/Document"),
            "the refusal prose must name the type it could not read: {}",
            refusal.reason,
        );

        assert_eq!(
            listing.candidate_counts.total_count, 2,
            "every candidate is still accounted for"
        );
        assert_eq!(listing.candidate_counts.verified_count, 1);
        assert_eq!(listing.candidate_counts.refused_count, 1);
        assert_eq!(
            listing.status,
            crate::api::data::sbom::ListingStatus::PartialFailure,
            "a refusal beside a result is a reported partial failure, not an error",
        );
    }

    /// The gate's other side: without `--summary` nothing is parsed, so a
    /// document no reader understands is an ordinary listing row.
    #[test]
    fn without_summary_an_unreadable_document_is_listed_like_any_other() {
        let listing = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![attestation_match_carrying("c", "https://spdx.dev/Document", SPDX)],
            Vec::new(),
            Vec::new(),
            &BTreeSet::new(),
        );

        assert_eq!(listing.attestations.len(), 1);
        assert!(listing.attestations[0].summary.is_none());
        assert!(
            listing.refused.is_empty(),
            "nothing was read, so nothing can be refused"
        );
        assert_eq!(listing.status, crate::api::data::sbom::ListingStatus::Success);
    }

    /// A summary refusal joins the pipeline's own refusals rather than
    /// replacing them — both kinds are reported, and the slugs stay distinct.
    #[test]
    fn summary_refusals_travel_beside_the_pipelines_own() {
        let listing = command(&["--summary"]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![attestation_match_carrying("c", "https://spdx.dev/Document", SPDX)],
            Vec::new(),
            vec![RefusedCandidate {
                referrer_digest: format!("sha256:{}", "d".repeat(64)),
                reason: VerifyErrorKind::MultipleSignatures { count: 2 },
            }],
            &BTreeSet::new(),
        );

        assert!(listing.attestations.is_empty());
        assert_eq!(listing.candidate_counts.total_count, 2);
        let slugs: Vec<&str> = listing.refused.iter().map(|entry| entry.reason_kind).collect();
        assert_eq!(
            slugs,
            vec!["multiple_signatures", "sbom_summary_failed"],
            "the pipeline's refusals come first and keep their own slugs",
        );
    }

    /// The library's shadow set reaches the entry it names, on both
    /// trust classes, and marks nothing else.
    ///
    /// The set is keyed on the referrer manifest digest, which is where a
    /// transposition would land: a lookup against the *subject* digest instead
    /// would mark every row on one subject, and a lookup against the wrong
    /// candidate's digest would mark the preferred document.
    #[test]
    fn the_shadow_set_marks_the_document_it_names_and_no_other() {
        let superseded = attestation_match_carrying("b", "https://cyclonedx.org/bom", CYCLONEDX);
        let shadowed = BTreeSet::from([superseded.verify.referrer_digest.clone()]);

        let listing = command(&[]).listing(
            &test_package(),
            VerificationMode::Demand,
            vec![
                superseded,
                attestation_match_carrying("c", "https://spdx.dev/Document", SPDX),
            ],
            Vec::new(),
            Vec::new(),
            &shadowed,
        );
        let marked: Vec<bool> = listing.attestations.iter().map(|entry| entry.shadowed).collect();
        assert_eq!(
            marked,
            vec![true, false],
            "only the named referrer is marked; a subject-keyed lookup would mark both",
        );

        let unverified = unverified_sbom("b", "https://cyclonedx.org/bom", CYCLONEDX);
        let shadowed = BTreeSet::from([unverified.referrer_digest.clone()]);
        let permissive = command(&[]).listing(
            &test_package(),
            VerificationMode::Permissive,
            Vec::new(),
            vec![unverified, unverified_sbom("c", "https://spdx.dev/Document", SPDX)],
            Vec::new(),
            &shadowed,
        );
        assert_eq!(
            permissive
                .attestations
                .iter()
                .map(|entry| entry.shadowed)
                .collect::<Vec<bool>>(),
            vec![true, false],
            "the unsigned half reads the same set; marking only the verified half would leave \
             --no-verify rendering both copies",
        );
    }

    // ── byte-exactness ──────────────────────────────────────────────────────

    /// D-e pins `--output` as the bytes the publisher signed. Both branches are
    /// asserted: a stream-only test cannot see a file branch that re-encodes,
    /// and a file-only test cannot see the trailing newline a pipe would carry.
    #[tokio::test]
    async fn both_destinations_emit_the_input_slice_verbatim() {
        // No trailing newline in the fixture, so an appended one is visible.
        let predicate = br#"{"bomFormat":"CycloneDX","specVersion":"1.6"}"#;

        let mut stream = Vec::new();
        write_stream(&mut stream, predicate).await.expect("write to stream");
        assert_eq!(
            stream, predicate,
            "the stream branch must not frame, pad or newline-terminate the predicate",
        );

        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("bom.json");
        write_predicate(&OutputDestination::File(path.clone()), predicate)
            .await
            .expect("write to file");
        let written = tokio::fs::read(&path).await.expect("read back");
        assert_eq!(written, predicate, "the file branch must be byte-identical too");

        assert_eq!(stream, written, "and the two destinations must agree with each other");
    }
}
