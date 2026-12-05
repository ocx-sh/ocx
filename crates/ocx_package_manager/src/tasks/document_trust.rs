// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Trust decisions for documents (config layers, rule sets): one pure decision table over the host-local view plus
//! the delegations of the chain, then verification and signing (ADR `adr_patch_config_v2.md` § 7.11, § 9.6).

use std::borrow::Cow;

use ocx_config::chain::RepositoryKey;
use ocx_config::loader::LoadedConfig;
use ocx_config::{Config, SignatureRequirement};
use ocx_oci::PinnedPackageRef;
use ocx_sign::verify::{VerifyError, VerifyErrorKind};
use ocx_trust::{CompiledPolicy, SignerSpec, TrustPolicy};

use super::auto_verify::ReferrerSource;
use super::sign::{SignOptions, SignReport};
use super::signer_rounds::SignerRounds;
use crate::PackageManager;
use crate::error::PackageErrorKind;

/// A refusal to accept a document, carrying what the next action needs (§ 7.11.5).
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum DocumentTrustError {
    /// Signatures are `required` for the registry and no covering policy exists, or an applicable policy found no
    /// signature.
    #[error("document '{target}' needs a signature: {detail}")]
    #[exit(
        PolicyBlocked,
        slug = "document_signature_required",
        summary = "A document needs a signature from a signer a policy allows; sign it or add a policy"
    )]
    SignatureRequired {
        /// The document's repository.
        target: String,
        /// What is missing.
        detail: String,
    },
}

/// Why [`decide`] refuses outright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    /// Signatures are `required` for the registry and no policy covers the target.
    SignatureRequiredNoPolicy,
    /// An applicable policy does not compile; carried so the caller re-raises the compile error (exit 78).
    PolicyInvalid(Box<TrustPolicy>),
}

/// The signer identities that satisfied the covering policies of a verified document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedBy(pub Vec<String>);

/// Built from [`LoadedConfig::local_only`] only; a chain-provided `[sigstore]`, key, CA or mirror never reaches it.
#[derive(Debug, Clone)]
pub struct TrustInputs {
    /// The host-local tiers: `[[trust.policy]]` and `[registries.*] signatures`.
    config: Config,
}

impl TrustInputs {
    /// The host-local view of `config`: system, user, `$OCX_HOME` and explicit tiers, never the managed chain.
    pub fn host_local(config: &LoadedConfig) -> Self {
        Self::from_local_config(config.local_only.clone())
    }

    /// A view over an already host-local `config`; the caller guarantees no chain tier was folded into it.
    pub fn from_local_config(config: Config) -> Self {
        Self { config }
    }

    /// The host-local config this view was built from.
    pub(crate) fn local_config(&self) -> &Config {
        &self.config
    }

    fn requires(&self, target: &RepositoryKey) -> bool {
        let registry = target
            .as_str()
            .split_once('/')
            .map_or(target.as_str(), |(registry, _)| registry);
        self.config.signature_requirement(registry) == SignatureRequirement::Required
    }
}

/// One policy a document of the chain declares for the target.
#[derive(Debug, Clone)]
pub struct DelegatedPolicy {
    /// The policy as the delegating document declared it; its scope is matched against the target.
    pub policy: TrustPolicy,
    /// The manifest digest of the document that declared it.
    pub delegator: ocx_oci::Digest,
    /// The delegator is an anchor or verified (§ 7.11.3).
    pub anchored: bool,
}

/// What the documents that name a target declare for it.
///
/// Built by the caller from documents that name the target directly, never from the target's own document.
#[derive(Debug, Clone, Default)]
pub struct Delegations {
    /// Declared policies.
    pub policies: Vec<DelegatedPolicy>,
    /// One of the delegators sets `signatures = "required"` for the target's registry.
    pub required: bool,
}

/// The outcome of the decision table (§ 7.11.3).
#[derive(Debug, Clone)]
pub enum DocumentTrustDecision {
    /// At least one covering (applicable, anchored) policy; every applicable policy listed, anchored or not.
    Covered {
        /// Every applicable policy.
        applicable: Vec<CompiledPolicy>,
        /// The key hints of each applicable policy's `key` signers, in `applicable` order.
        key_hints: Vec<Vec<String>>,
    },
    /// No covering policy; unanchored applicable policies still bind (§ 7.11.3 rows 5-7).
    Uncovered {
        /// The unanchored applicable policies.
        unanchored: Vec<CompiledPolicy>,
        /// The key hints of each unanchored policy's `key` signers, in `unanchored` order.
        key_hints: Vec<Vec<String>>,
    },
    /// Refused without looking at a signature.
    Refused(RefusalReason),
}

/// Pure decision of § 7.11.3 over the host-local view and the chain's delegations.
pub fn decide(target: &RepositoryKey, host_local: &TrustInputs, delegations: &Delegations) -> DocumentTrustDecision {
    let key = target.as_str();
    let host = ocx_trust::resolve(host_local.config.trust_policies(), key);
    let delegated = delegations
        .policies
        .iter()
        .filter(|declared| declared.policy.matches_scope(key))
        .filter_map(|declared| {
            Some((
                inline_keys_only(&declared.policy, &declared.delegator)?,
                declared.anchored,
            ))
        })
        .collect::<Vec<_>>();

    let mut covering = Vec::new();
    let mut covering_hints = Vec::new();
    let mut unanchored = Vec::new();
    let mut unanchored_hints = Vec::new();
    let anchored_declared = host
        .into_iter()
        .map(|policy| (Cow::Borrowed(policy), true))
        .chain(delegated);
    for (policy, anchored) in anchored_declared {
        let policy = policy.as_ref();
        match policy.compile() {
            Ok(compiled) if anchored => {
                covering.push(compiled);
                covering_hints.push(key_hints(policy));
            }
            Ok(compiled) => {
                unanchored.push(compiled);
                unanchored_hints.push(key_hints(policy));
            }
            Err(_) => return DocumentTrustDecision::Refused(RefusalReason::PolicyInvalid(Box::new(policy.clone()))),
        }
    }

    if !covering.is_empty() {
        covering.extend(unanchored);
        covering_hints.extend(unanchored_hints);
        return DocumentTrustDecision::Covered {
            applicable: covering,
            key_hints: covering_hints,
        };
    }
    if host_local.requires(target) || delegations.required {
        return DocumentTrustDecision::Refused(RefusalReason::SignatureRequiredNoPolicy);
    }
    DocumentTrustDecision::Uncovered {
        unanchored,
        key_hints: unanchored_hints,
    }
}

/// Whether this invocation has not yet reported `delegator`: `decide` runs per source, the warning once per document.
fn first_report_of(delegator: &ocx_oci::Digest) -> bool {
    static REPORTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut reported) = REPORTED.lock() else {
        return true;
    };
    let digest = delegator.to_string();
    if reported.contains(&digest) {
        return false;
    }
    reported.push(digest);
    true
}

/// A document-supplied policy with every `key` signer that names a path or an environment variable replaced by
/// `Unknown`: such a reference would make this host read its own files or environment on a remote document's say-so.
/// Host-local policies keep every form; inline `key_pem` and keyless signers pass through. `None` when no signer
/// is left, so the policy is dropped instead of failing to compile.
fn inline_keys_only<'a>(policy: &'a TrustPolicy, delegator: &ocx_oci::Digest) -> Option<Cow<'a, TrustPolicy>> {
    let names_host_resource = |signer: &SignerSpec| matches!(signer, SignerSpec::Key(matcher) if matcher.key.is_some());
    if !policy.signers.iter().any(names_host_resource) {
        return Some(Cow::Borrowed(policy));
    }
    if first_report_of(delegator) {
        log::warn!(
            "config document {delegator} declares a [[trust.policy]] key signer by path or environment variable; \
             ignored (a remote document cannot name a file or variable on this machine — inline the key as `key_pem`)"
        );
    }
    let mut policy = policy.clone();
    for signer in &mut policy.signers {
        if names_host_resource(signer) {
            *signer = SignerSpec::Unknown;
        }
    }
    policy
        .signers
        .iter()
        .any(|signer| !matches!(signer, SignerSpec::Unknown))
        .then_some(Cow::Owned(policy))
}

/// The hint of every `key` signer the policy compiled, named the way `ocx package verify` names a key.
///
/// A signer whose key cannot be read again here is left out; the policy already compiled, so that only drops a name.
fn key_hints(policy: &TrustPolicy) -> Vec<String> {
    use ocx_trust::key_ref::{KeyRef, read_key_env};

    policy
        .signers
        .iter()
        .filter_map(|signer| {
            let SignerSpec::Key(matcher) = signer else {
                return None;
            };
            let pem = match (&matcher.key_pem, &matcher.key) {
                (Some(pem), _) => pem.clone().into_bytes(),
                (None, Some(reference)) => {
                    let reference = KeyRef::parse(reference).ok()?;
                    match (reference.as_path(), reference.as_env_var()) {
                        (Some(path), _) => std::fs::read(path).ok()?,
                        (None, Some(variable)) => read_key_env(variable).ok()?.into_bytes(),
                        (None, None) => return None,
                    }
                }
                (None, None) => return None,
            };
            ocx_sign::sign::public_key_hint_from_pem(&pem)
        })
        .collect()
}

/// What checking the signature(s) of a document found, over every applicable policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureState {
    /// Every applicable policy passed.
    Valid,
    /// An applicable policy found no signature.
    Missing,
    /// A signature is present but invalid, or from a signer an applicable policy does not allow.
    Invalid,
}

/// The result of the table's last column (§ 7.11.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    /// Accepted and verified; `verified_by` is recorded.
    Verified,
    /// Accepted, shown as unverified; nothing is recorded.
    Unverified,
    /// Refused `document_signature_required` (81).
    RefuseRequired,
    /// Refused `signature_invalid` (65).
    RefuseInvalid,
}

/// The table's outcome for a `decision` and what the signature check found; pure.
pub fn judge(decision: &DocumentTrustDecision, signature: SignatureState) -> Judgement {
    match (decision, signature) {
        (DocumentTrustDecision::Refused(_), _) => Judgement::RefuseRequired,
        (DocumentTrustDecision::Uncovered { unanchored, .. }, _) if unanchored.is_empty() => Judgement::Unverified,
        (_, SignatureState::Missing) => Judgement::RefuseRequired,
        (_, SignatureState::Invalid) => Judgement::RefuseInvalid,
        (DocumentTrustDecision::Covered { .. }, SignatureState::Valid) => Judgement::Verified,
        (DocumentTrustDecision::Uncovered { .. }, SignatureState::Valid) => Judgement::Unverified,
    }
}

impl PackageManager {
    /// `Some` only for `Covered` with every policy passing; `Uncovered` never yields `Some`.
    ///
    /// Every applicable policy is its own round and must pass. `--no-verify` and `OCX_NO_VERIFY` are never read
    /// here: a document has no opt-out.
    ///
    /// # Errors
    /// `document_signature_required` (81) for a refusal or a missing signature, the verify error (65) for an
    /// invalid one, 78 for a policy that does not compile.
    pub async fn verify_document(
        &self,
        subject: &PinnedPackageRef,
        decision: &DocumentTrustDecision,
        referrers: ReferrerSource,
    ) -> crate::Result<Option<VerifiedBy>> {
        let target = format!("{}/{}", subject.registry(), subject.repository());
        let (applicable, key_hints) = match decision {
            DocumentTrustDecision::Refused(RefusalReason::SignatureRequiredNoPolicy) => {
                return Err(DocumentTrustError::SignatureRequired {
                    target,
                    detail: "signatures are required for this registry and no policy covers it".into(),
                }
                .into());
            }
            DocumentTrustDecision::Refused(RefusalReason::PolicyInvalid(policy)) => {
                let source = policy.compile().err().map_or_else(
                    || {
                        VerifyErrorKind::Internal(
                            "a trust policy that did not compile no longer reports an error".into(),
                        )
                    },
                    VerifyErrorKind::TrustPolicyInvalid,
                );
                return Err(crate::Error::Verify(Box::new(VerifyError::new(
                    (**subject).clone(),
                    source,
                ))));
            }
            DocumentTrustDecision::Covered { applicable, key_hints } => (applicable, key_hints),
            DocumentTrustDecision::Uncovered { unanchored, .. } if unanchored.is_empty() => return Ok(None),
            DocumentTrustDecision::Uncovered { unanchored, key_hints } => (unanchored, key_hints),
        };

        let Some(auto_verify) = self.document_auto_verify() else {
            return Err(DocumentTrustError::SignatureRequired {
                target,
                detail: "no signature verification is configured".into(),
            }
            .into());
        };
        let auto_verify = auto_verify.clone().with_referrer_source(referrers);
        let resolved: &ocx_oci::PackageRef = subject;
        let mut rounds = SignerRounds {
            publishers: None,
            operator: applicable.clone(),
        };
        let (trust_roots, transparency, _) =
            self.round_trust(&auto_verify, resolved, &mut rounds)
                .await
                .map_err(|kind| {
                    // No trust root to verify against: the required signature cannot be established (81, DP-20).
                    if is_trust_root_unavailable(&kind) {
                        return DocumentTrustError::SignatureRequired {
                            target: target.clone(),
                            detail: "no trust root is available to verify the signature".into(),
                        }
                        .into();
                    }
                    into_error(resolved, kind)
                })?;

        let mut identities = Vec::new();
        let mut failure = None;
        for (policy, hints) in rounds.operator.iter().zip(key_hints.iter()) {
            match self
                .verify_round(
                    &auto_verify,
                    resolved,
                    std::slice::from_ref(policy),
                    &trust_roots,
                    transparency,
                )
                .await
            {
                // A key signature names the signer's key, never the signature artifact that carries it.
                Ok(signatures) => {
                    identities.extend(signatures.into_iter().flat_map(
                        |signature| match signature.certificate_identity {
                            Some(identity) => vec![identity],
                            None if hints.is_empty() => vec!["key".to_owned()],
                            None => hints.iter().map(|hint| format!("key:{hint}")).collect(),
                        },
                    ))
                }
                Err(kind) => {
                    failure = Some(kind);
                    break;
                }
            }
        }

        if failure.is_some() {
            for instance in instances_without_table(&rounds.operator, auto_verify.sigstore_trust.as_ref()) {
                log::warn!(
                    "a trust policy for '{target}' names Sigstore instance `{instance}`, but no `[sigstore.\"{instance}\"]` table is configured, so that signer matches nothing"
                );
            }
        }
        let state = signature_state(failure.as_ref());
        match judge(decision, state) {
            Judgement::Verified => {
                identities.sort();
                identities.dedup();
                Ok(Some(VerifiedBy(identities)))
            }
            Judgement::Unverified => Ok(None),
            Judgement::RefuseRequired => Err(DocumentTrustError::SignatureRequired {
                target,
                detail: "an applicable policy found no signature".into(),
            }
            .into()),
            Judgement::RefuseInvalid => Err(failure.map_or_else(
                || {
                    crate::Error::from(DocumentTrustError::SignatureRequired {
                        target,
                        detail: "a signature did not satisfy a policy".into(),
                    })
                },
                |kind| wrong_signer_is_invalid(into_error(resolved, kind)),
            )),
        }
    }

    /// Signs a document's manifest digest as a referrer.
    ///
    /// The subject is the single manifest `subject` names (`SignTarget { enclosing_index: None }`), signed with the
    /// operator's own key or identity; a document never takes the publisher round.
    ///
    /// # Errors
    /// As [`PackageManager::sign_one`].
    pub async fn sign_document(&self, subject: &PinnedPackageRef, options: &SignOptions) -> crate::Result<SignReport> {
        let resolved: &ocx_oci::PackageRef = subject;
        self.sign_one(resolved, None, options.clone(), None)
            .await
            .map_err(|error| into_error(resolved, error.kind))
    }
}

/// What a failed round means for the table. A signature that exists but that no policy's signer matches is
/// invalid (65), also when the keyless entry names an instance with no local table: that entry matches nobody
/// (§ 9.7). Only an absent signature is missing (81); an unavailable trust root is raised before this point.
fn signature_state(failure: Option<&PackageErrorKind>) -> SignatureState {
    match failure {
        None => SignatureState::Valid,
        Some(kind) if is_missing(kind) => SignatureState::Missing,
        Some(_) => SignatureState::Invalid,
    }
}

/// The private Sigstore instances a keyless entry names that have no `[sigstore."<authority>"]` table: such an
/// entry matches nobody (§ 9.7), which reads as a wrong signer unless the missing table is named.
fn instances_without_table(
    policies: &[CompiledPolicy],
    tables: Option<&ocx_trust::SigstoreInstances>,
) -> std::collections::BTreeSet<ocx_trust::SigstoreAuthority> {
    let public = ocx_trust::SigstoreAuthority::public();
    policies
        .iter()
        .flat_map(|policy| &policy.backends)
        .filter_map(|backend| match backend {
            ocx_trust::PolicyBackend::Keyless(keyless) => Some(&keyless.instance),
            ocx_trust::PolicyBackend::Key(_) => None,
        })
        .filter(|instance| **instance != public && tables.is_none_or(|tables| tables.get(instance).is_none()))
        .cloned()
        .collect()
}

/// Whether the refusal is "no signature found" rather than a signature that failed a check.
fn is_missing(kind: &PackageErrorKind) -> bool {
    matches!(
        kind,
        PackageErrorKind::Internal(crate::Error::Verify(verify)) if matches!(verify.kind, VerifyErrorKind::NoSignaturesFound)
    )
}

fn is_trust_root_unavailable(kind: &PackageErrorKind) -> bool {
    matches!(
        kind,
        PackageErrorKind::Internal(crate::Error::Verify(verify)) if matches!(verify.kind, VerifyErrorKind::TrustRootUnavailable)
    )
}

/// A signer the applicable policy does not allow is `signature_invalid` (65) for a document, not the package
/// verifier's `identity_mismatch` / `issuer_mismatch` (77): there is no permission to obtain, the document is refused.
fn wrong_signer_is_invalid(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Verify(verify)
            if matches!(
                verify.kind,
                VerifyErrorKind::IdentityMismatch | VerifyErrorKind::IssuerMismatch
            ) =>
        {
            crate::Error::Verify(Box::new(VerifyError::new(
                verify.identifier,
                VerifyErrorKind::SignatureInvalid,
            )))
        }
        other => other,
    }
}

fn into_error(subject: &ocx_oci::PackageRef, kind: PackageErrorKind) -> crate::Error {
    match kind {
        PackageErrorKind::Internal(error) => error,
        other => crate::Error::Verify(Box::new(VerifyError::new(
            subject.clone(),
            VerifyErrorKind::Internal(Box::new(other)),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use ocx_oci::Algorithm;
    use ocx_trust::{KeylessMatcher, ScopeSpec, SignerSpec};

    use super::*;

    fn path_key_policy() -> TrustPolicy {
        let path_key = || {
            SignerSpec::Key(ocx_trust::KeyMatcher {
                key: Some("/keys/host.pub".into()),
                key_pem: None,
                sigstore: None,
            })
        };
        TrustPolicy {
            scope: Some(ScopeSpec::Prefix(format!("{REGISTRY}/{REPO}"))),
            builder: None,
            signers: vec![path_key(), path_key()],
            system_locked: false,
        }
    }

    #[test]
    fn a_delegating_document_naming_host_keys_warns_once_per_document() {
        crate::test_support::warnings::install_warning_capture();
        let first = Algorithm::Sha256.hash(b"warn-once-first-document");
        let second = Algorithm::Sha256.hash(b"warn-once-second-document");
        let policy = path_key_policy();

        // The policy carries two such signers and is decided for two sources.
        for _ in 0..2 {
            assert!(inline_keys_only(&policy, &first).is_none(), "no inline signer is left");
        }
        assert_eq!(crate::test_support::warnings::warnings_about(&first.to_string()), 1);

        assert!(inline_keys_only(&policy, &second).is_none());
        assert_eq!(crate::test_support::warnings::warnings_about(&second.to_string()), 1);
        assert_eq!(crate::test_support::warnings::warnings_about(&first.to_string()), 1);
    }

    /// The same key yields the same name on every document, whichever signature artifact carries it.
    #[test]
    fn a_key_signer_is_named_by_the_key_not_by_the_signature_artifact() {
        let pem = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");
        let keyed = TrustPolicy {
            scope: Some(ScopeSpec::Prefix(format!("{REGISTRY}/{REPO}"))),
            builder: None,
            signers: vec![SignerSpec::Key(ocx_trust::KeyMatcher {
                key: None,
                key_pem: Some(pem.to_owned()),
                sigstore: None,
            })],
            system_locked: false,
        };
        assert_eq!(key_hints(&keyed), ["IPToq8s+AghvzWpOChKmKD7Pi00bHB6zR/NABNmDFtA="]);
        assert!(
            key_hints(&policy("ci@x")).is_empty(),
            "a keyless signer has no key hint"
        );
    }

    #[test]
    fn a_wrong_signer_refuses_a_document_as_an_invalid_signature() {
        let subject = ocx_oci::PackageRef::parse("reg.example/acme/config:1").unwrap();
        for kind in [VerifyErrorKind::IdentityMismatch, VerifyErrorKind::IssuerMismatch] {
            let refused =
                wrong_signer_is_invalid(crate::Error::Verify(Box::new(VerifyError::new(subject.clone(), kind))));
            assert!(
                matches!(&refused, crate::Error::Verify(verify) if matches!(verify.kind, VerifyErrorKind::SignatureInvalid)),
                "{refused:?}"
            );
        }
        let other = wrong_signer_is_invalid(crate::Error::Verify(Box::new(VerifyError::new(
            subject,
            VerifyErrorKind::CertChainInvalid,
        ))));
        assert!(
            matches!(&other, crate::Error::Verify(verify) if matches!(verify.kind, VerifyErrorKind::CertChainInvalid))
        );
    }

    #[test]
    fn a_present_signature_no_policy_matches_is_invalid_not_missing() {
        let subject = ocx_oci::PackageRef::parse("reg.example/acme/config:1").unwrap();
        let failed =
            |kind| PackageErrorKind::Internal(crate::Error::Verify(Box::new(VerifyError::new(subject.clone(), kind))));
        assert_eq!(signature_state(None), SignatureState::Valid);
        assert_eq!(
            signature_state(Some(&failed(VerifyErrorKind::NoSignaturesFound))),
            SignatureState::Missing
        );
        for kind in [
            VerifyErrorKind::IdentityMismatch,
            VerifyErrorKind::CertChainInvalid,
            VerifyErrorKind::SignatureInvalid,
        ] {
            assert_eq!(signature_state(Some(&failed(kind))), SignatureState::Invalid);
        }
    }

    #[test]
    fn a_keyless_entry_on_an_instance_without_a_table_is_named() {
        let mut named = policy("ci@x");
        if let SignerSpec::Keyless(keyless) = &mut named.signers[0] {
            keyless.sigstore = Some(ocx_trust::SigstoreAuthority::parse("localhost").unwrap());
        }
        let compiled = [named.compile().expect("compiles")];
        let missing = instances_without_table(&compiled, None);
        assert_eq!(
            missing.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["localhost"]
        );
        let tables: ocx_trust::SigstoreInstances = toml::from_str("[\"localhost\"]\n").expect("table parses");
        assert!(instances_without_table(&compiled, Some(&tables)).is_empty());
        assert!(instances_without_table(&[policy("ci@x").compile().unwrap()], None).is_empty());
    }

    const REGISTRY: &str = "reg.example";
    const REPO: &str = "acme/config";

    fn target() -> RepositoryKey {
        RepositoryKey::new(format!("{REGISTRY}/{REPO}"))
    }

    fn policy(identity: &str) -> TrustPolicy {
        TrustPolicy {
            scope: Some(ScopeSpec::Prefix(format!("{REGISTRY}/{REPO}"))),
            builder: None,
            signers: vec![SignerSpec::Keyless(KeylessMatcher {
                sigstore: None,
                identity: Some(identity.into()),
                identity_regexp: None,
                oidc_issuer: Some("https://issuer.example".into()),
                claims: Default::default(),
            })],
            system_locked: false,
        }
    }

    fn delegated(identity: &str, anchored: bool) -> DelegatedPolicy {
        DelegatedPolicy {
            policy: policy(identity),
            delegator: Algorithm::Sha256.hash(identity.as_bytes()),
            anchored,
        }
    }

    fn inputs(required: bool, host_policy: bool) -> TrustInputs {
        let mut body = String::new();
        if required {
            body.push_str(&format!("[registries.\"{REGISTRY}\"]\nsignatures = \"required\"\n"));
        }
        if host_policy {
            body.push_str(&format!(
                "[[trust.policy]]\nscope = \"{REGISTRY}/{REPO}\"\nsigners = [{{ kind = \"keyless\", identity = \"host@x\", oidc_issuer = \"https://issuer.example\" }}]\n"
            ));
        }
        TrustInputs::from_local_config(toml::from_str(&body).expect("config parses"))
    }

    fn is_covered(decision: &DocumentTrustDecision) -> bool {
        matches!(decision, DocumentTrustDecision::Covered { .. })
    }

    /// Where a delegated policy comes from, for the matrix.
    #[derive(Clone, Copy, Debug)]
    enum Delegator {
        Absent,
        Anchor,
        Verified,
        Unverified,
    }

    /// Every row of § 7.11.3 x delegated policy x requirement x host-local policy, generated.
    #[test]
    fn document_trust_decision_matrix() {
        let signatures = [SignatureState::Valid, SignatureState::Missing, SignatureState::Invalid];
        let mut rows = 0;
        for required in [true, false] {
            for host_policy in [true, false] {
                for delegator in [
                    Delegator::Absent,
                    Delegator::Anchor,
                    Delegator::Verified,
                    Delegator::Unverified,
                ] {
                    let delegations = Delegations {
                        policies: match delegator {
                            Delegator::Absent => vec![],
                            Delegator::Anchor | Delegator::Verified => vec![delegated("d@x", true)],
                            Delegator::Unverified => vec![delegated("d@x", false)],
                        },
                        required: false,
                    };
                    let decision = decide(&target(), &inputs(required, host_policy), &delegations);
                    let covering = host_policy || matches!(delegator, Delegator::Anchor | Delegator::Verified);
                    let unanchored = matches!(delegator, Delegator::Unverified);
                    for signature in signatures {
                        rows += 1;
                        let context = format!("required={required} host={host_policy} {delegator:?} {signature:?}");
                        let expected = match (covering, required, unanchored, signature) {
                            (true, _, _, SignatureState::Valid) => Judgement::Verified,
                            (true, _, _, SignatureState::Missing) => Judgement::RefuseRequired,
                            (true, _, _, SignatureState::Invalid) => Judgement::RefuseInvalid,
                            (false, true, _, _) => Judgement::RefuseRequired,
                            (false, false, true, SignatureState::Valid) => Judgement::Unverified,
                            (false, false, true, SignatureState::Missing) => Judgement::RefuseRequired,
                            (false, false, true, SignatureState::Invalid) => Judgement::RefuseInvalid,
                            (false, false, false, _) => Judgement::Unverified,
                        };
                        assert_eq!(judge(&decision, signature), expected, "{context}");
                        assert_eq!(is_covered(&decision), covering, "{context}");
                    }
                }
            }
        }
        assert_eq!(rows, 2 * 2 * 4 * 3, "the generator visited every combination");
    }

    /// An unverified base U cannot launder trust: the policy it declares never covers, and a valid signature under
    /// it records nothing.
    #[test]
    fn child_signed_under_unverified_delegator_policy_is_unverified_base() {
        let delegations = Delegations {
            policies: vec![delegated("attacker@x", false)],
            required: false,
        };
        let decision = decide(&target(), &inputs(false, false), &delegations);
        assert!(matches!(&decision, DocumentTrustDecision::Uncovered { unanchored, .. } if unanchored.len() == 1));
        assert_eq!(judge(&decision, SignatureState::Valid), Judgement::Unverified);
    }

    /// The anchored flag is the previous hop's verdict, so one unverified link keeps every hop below unverified.
    #[test]
    fn verification_chain_has_no_unverified_link() {
        let mut parent_verified = false;
        for hop in 0..4 {
            let delegations = Delegations {
                policies: vec![delegated(&format!("hop{hop}@x"), parent_verified)],
                required: false,
            };
            let decision = decide(&target(), &inputs(false, false), &delegations);
            let judgement = judge(&decision, SignatureState::Valid);
            assert_eq!(judgement, Judgement::Unverified, "hop {hop} under an unverified root");
            parent_verified = judgement == Judgement::Verified;
        }
        let covered = decide(
            &target(),
            &inputs(false, false),
            &Delegations {
                policies: vec![delegated("anchor@x", true)],
                required: false,
            },
        );
        assert_eq!(judge(&covered, SignatureState::Valid), Judgement::Verified);
    }

    /// An added requirement still binds without covering the document.
    #[test]
    fn unanchored_policy_still_binds_missing_signature_refused() {
        let delegations = Delegations {
            policies: vec![delegated("d@x", false)],
            required: false,
        };
        let decision = decide(&target(), &inputs(false, false), &delegations);
        assert_eq!(judge(&decision, SignatureState::Missing), Judgement::RefuseRequired);
        assert_eq!(judge(&decision, SignatureState::Invalid), Judgement::RefuseInvalid);
    }

    /// A remote document cannot make the host read a path or an environment variable as a trust key (CWE-73).
    #[test]
    fn delegated_policy_key_by_path_or_env_is_dropped_not_read() {
        for reference in ["/nonexistent/host/key.pem", "env://OCX_TEST_NO_SUCH_KEY_VAR"] {
            let mut declared = delegated("d@x", true);
            declared.policy.signers = vec![SignerSpec::Key(ocx_trust::KeyMatcher {
                key: Some(reference.into()),
                key_pem: None,
                sigstore: None,
            })];
            let decision = decide(
                &target(),
                &inputs(false, false),
                &Delegations {
                    policies: vec![declared],
                    required: false,
                },
            );
            assert!(
                matches!(&decision, DocumentTrustDecision::Uncovered { unanchored, .. } if unanchored.is_empty()),
                "{reference}: the policy is dropped, not read and not refused: {decision:?}"
            );
            assert_eq!(judge(&decision, SignatureState::Missing), Judgement::Unverified);
        }
    }

    /// The seed anchor's `[[trust.policy]]` naming the moved root covers it.
    #[test]
    fn moved_root_covered_by_legacy_payload_policy() {
        let root = RepositoryKey::new("reg.example/acme/root");
        let mut seed_policy = delegated("seed@x", true);
        seed_policy.policy.scope = Some(ScopeSpec::Prefix("reg.example/acme/root".into()));
        let decision = decide(
            &root,
            &inputs(false, false),
            &Delegations {
                policies: vec![seed_policy],
                required: false,
            },
        );
        assert!(is_covered(&decision));
        assert_eq!(judge(&decision, SignatureState::Missing), Judgement::RefuseRequired);
        // A policy scoped to another name does not apply to this one.
        let other = decide(
            &target(),
            &inputs(false, false),
            &Delegations {
                policies: vec![{
                    let mut p = delegated("seed@x", true);
                    p.policy.scope = Some(ScopeSpec::Prefix("reg.example/acme/root".into()));
                    p
                }],
                required: false,
            },
        );
        assert!(matches!(other, DocumentTrustDecision::Uncovered { ref unanchored, .. } if unanchored.is_empty()));
    }

    /// The managed chain's policy and `required` never reach the host-local view.
    #[test]
    fn trust_inputs_host_local_never_sees_chain_sigstore_key_ca_or_mirror() {
        let chain = format!(
            "[registries.\"{REGISTRY}\"]\nsignatures = \"required\"\n\
             [[trust.policy]]\nscope = \"{REGISTRY}/{REPO}\"\nsigners = [{{ kind = \"keyless\", identity = \"chain@x\", oidc_issuer = \"https://issuer.example\" }}]\n"
        );
        let merged: Config = toml::from_str(&chain).expect("chain config");
        let loaded = LoadedConfig {
            merged,
            local_only: Config::default(),
            base: Config::default(),
            overlay: Config::default(),
            managed_config_snapshot: None,
            resolved_managed_config: None,
            managed_snapshot_state: ocx_config::managed::ManagedSnapshotState::Applied,
            chain: None,
            chain_unusable: None,
            config_tier_paths: Vec::new(),
            base_tier_sources: Vec::new(),
            overlay_tier_sources: Vec::new(),
            extra_ca_certs_tier: None,
            extra_ca_certs_tier_local: None,
        };
        let host = TrustInputs::host_local(&loaded);
        let decision = decide(&target(), &host, &Delegations::default());
        assert!(
            matches!(&decision, DocumentTrustDecision::Uncovered { unanchored, .. } if unanchored.is_empty()),
            "a chain-provided policy or requirement must not reach the decision: {decision:?}"
        );
    }

    /// `verify_document` never reads the opt-out: a covered document on a manager that has `--no-verify` set still
    /// fails closed instead of skipping.
    #[tokio::test]
    async fn no_verify_never_applies_to_required_document() {
        let temp = tempfile::TempDir::new().expect("ocx home");
        let manager = PackageManager::new(
            ocx_store::file_structure::FileStructure::with_root(temp.path().to_path_buf()),
            ocx_index::Index::from_impl(crate::tasks::verify::tests::SingleTagSource),
            None,
            "8.8.8.8",
        );
        let subject = PinnedPackageRef::pin(
            &ocx_oci::PackageRef::parse(&format!("{REGISTRY}/{REPO}:1")).expect("identifier"),
            Algorithm::Sha256.hash(b"document"),
        );
        let decision = decide(&target(), &inputs(true, true), &Delegations::default());
        assert!(is_covered(&decision));
        let result = manager
            .verify_document(&subject, &decision, ReferrerSource::default())
            .await;
        assert!(
            result.is_err(),
            "a required document is never accepted without a verified signature"
        );
        let required = decide(&target(), &inputs(true, false), &Delegations::default());
        let refused = manager
            .verify_document(&subject, &required, ReferrerSource::default())
            .await;
        assert!(matches!(refused, Err(crate::Error::DocumentTrust(_))), "{refused:?}");
    }

    /// A keyless document on a `required` registry, offline, with no trust-root cache: the policy covers it, so
    /// verification starts, and the missing pinned Rekor key refuses it with exit 81 `offline_mode`. The
    /// `document_signature_required` slug is reached only for a refused decision or a missing signature.
    #[tokio::test]
    async fn keyless_document_offline_without_trust_root_cache_exits_81_as_offline_mode() {
        use crate::tasks::auto_verify::{AutoVerify, AutoVerifyInput};
        use ocx_exit::{ClassifyExitCode, ExitCode};

        let temp = tempfile::TempDir::new().expect("ocx home");
        let state = ocx_store::file_structure::StateStore::new(temp.path().join("state"));
        let auto_verify = AutoVerify::new(AutoVerifyInput {
            operator_policies: vec![policy("ci@x")],
            project_policies: Vec::new(),
            config: Config::default(),
            registry_client: ocx_oci::Client::with_transport(Box::new(
                ocx_oci::client::test_transport::StubTransport::new(
                    ocx_oci::client::test_transport::StubTransportData::new(),
                ),
            )),
            rekor_url: "https://rekor.example".parse().expect("url"),
            offline: true,
            state,
            sigstore_trust: None,
            home_trusted_root: None,
            user_opted_out: false,
        });
        let manager = PackageManager::new(
            ocx_store::file_structure::FileStructure::with_root(temp.path().to_path_buf()),
            ocx_index::Index::from_impl(crate::tasks::verify::tests::SingleTagSource),
            None,
            "8.8.8.8",
        )
        .with_document_auto_verify(Some(auto_verify));
        let subject = PinnedPackageRef::pin(
            &ocx_oci::PackageRef::parse(&format!("{REGISTRY}/{REPO}:1")).expect("identifier"),
            Algorithm::Sha256.hash(b"document"),
        );
        let decision = decide(&target(), &inputs(true, true), &Delegations::default());
        assert!(is_covered(&decision), "setup: the host policy covers the document");

        let refused = manager
            .verify_document(&subject, &decision, ReferrerSource::default())
            .await
            .expect_err("no pinned Rekor key and no network: the document is refused");

        assert!(
            matches!(&refused, crate::Error::Verify(verify) if matches!(verify.kind, VerifyErrorKind::OfflineNoPinnedRekorKey)),
            "{refused:?}"
        );
        assert_eq!(refused.classify(), Some(ExitCode::PolicyBlocked));
    }

    /// A document has no slot to vouch for itself: with no host policy and no delegation, nothing covers it.
    #[test]
    fn document_never_vouches_for_itself() {
        let decision = decide(&target(), &inputs(false, false), &Delegations::default());
        assert!(matches!(&decision, DocumentTrustDecision::Uncovered { unanchored, .. } if unanchored.is_empty()));
        assert_eq!(judge(&decision, SignatureState::Valid), Judgement::Unverified);
        // Even its own policy fed back as unanchored cannot cover it.
        let own = Delegations {
            policies: vec![delegated("self@x", false)],
            required: false,
        };
        assert!(!is_covered(&decide(&target(), &inputs(false, false), &own)));
    }
}
