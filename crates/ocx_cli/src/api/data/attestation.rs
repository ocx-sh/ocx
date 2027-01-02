// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Report type for `ocx package attest` output.

use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// Summary of a successful keyless attestation.
///
/// Digests are always full in JSON. `payload_digest` and `referrer_digest`
/// describe the OCI 1.1 referrer and are absent under `--signature-format
/// simplesigning`, which publishes only the `sha256-<hex>.att` cosign tag that
/// `cosign_tag_digest` names. `predicate_type` is the **resolved** URI, not the
/// `--type` spelling passed: alias resolution decides what is published,
/// annotated and hashed, and echoing it keeps that resolution visible.
#[derive(Serialize, schemars::JsonSchema)]
pub struct AttestationReport {
    /// The package that was attested, resolved against the default registry: `identifier` without a
    /// digest, `pinned_identifier` and `digest` naming the subject manifest the Statement names.
    #[serde(flatten)]
    pub identity: ocx_oci::PinnedIdentity,
    /// The `--platform` the run narrowed into; absent when none was given and
    /// the run attested whatever the identifier resolved to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<ocx_oci::Platform>,
    /// The resolved `predicateType` URI written into the Statement.
    pub predicate_type: String,
    /// Digest of the referrer's layer content: the Sigstore bundle blob on a
    /// signed attach, the SBOM document itself on an unsigned one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_digest: Option<ocx_oci::Digest>,
    /// Digest of the published OCI referrer manifest wrapping the payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referrer_digest: Option<ocx_oci::Digest>,
    /// Digest of the `sha256-<hex>.att` cosign tag manifest, when
    /// `--signature-format` asked for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cosign_tag_digest: Option<ocx_oci::Digest>,
    /// Whether the referrer carries a signature. `false` means the document was
    /// attached as-is, with no identity behind it — the two certificate fields
    /// below are then absent rather than empty.
    pub signed: bool,
    /// Certificate SAN (identity) embedded in the Fulcio cert.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer URL embedded in the Fulcio cert.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Which key model produced this attestation (`keyless`, `file`, and —
    /// once they exist — `aws_kms` and friends). Absent on an unsigned attach,
    /// where no key model was involved at all. Same vocabulary as the
    /// `ocx package sign` report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_backend: Option<ocx_trust::key_ref::KeyBackendKind>,
    /// The signing key's cosign hint, in key mode only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key_hint: Option<String>,
    /// The Rekor log index of the transparency record this run created.
    ///
    /// Absent when no record was created: legal under a key, where
    /// `--rekor-upload` is opt-in, and on an unsigned attach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transparency_log_index: Option<u64>,
}

impl AttestationReport {
    /// Builds a report from the whole pipeline result, since same-typed positionals would swap silently.
    pub fn new(
        identifier: ocx_oci::PackageRef,
        platform: Option<&ocx_oci::Platform>,
        result: ocx_sign::attest::pipeline::AttestResult,
    ) -> Self {
        Self {
            identity: ocx_oci::PinnedIdentity::new(identifier, result.subject_digest),
            platform: platform.cloned(),
            predicate_type: result.predicate_type,
            payload_digest: result.referrer.as_ref().map(|leg| leg.payload_digest.clone()),
            referrer_digest: result.referrer.map(|leg| leg.manifest_digest),
            cosign_tag_digest: result.cosign_tag.map(|leg| leg.manifest_digest),
            signed: result.signed,
            certificate_identity: result.certificate_identity,
            certificate_oidc_issuer: result.certificate_oidc_issuer,
            key_backend: result.key_backend,
            public_key_hint: result.public_key_hint,
            transparency_log_index: result.transparency_log_index,
        }
    }

    /// The (label, value) pairs `print_plain` renders, every value neutralized (CWE-150): a signed
    /// `predicate_type` is still attacker-controlled, and a field added later is covered.
    fn plain_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = vec![
            (
                "Identifier",
                sanitize_for_terminal(&self.identity.identifier().to_string()),
            ),
            (
                "Platform",
                sanitize_for_terminal(&ocx_oci::Platform::display_or_any(self.platform.as_ref())),
            ),
            (
                "Subject digest",
                sanitize_for_terminal(&self.identity.digest().to_string()),
            ),
            ("Predicate type", sanitize_for_terminal(&self.predicate_type)),
            // Stated outright: an operator notices a row saying "unsigned", not two missing rows.
            (
                "Signature",
                match self.signed {
                    true => "signed".to_string(),
                    false => "unsigned (attached without an identity)".to_string(),
                },
            ),
        ];
        for (label, digest) in [
            ("Payload digest", self.payload_digest.as_ref()),
            ("Referrer digest", self.referrer_digest.as_ref()),
            ("Cosign tag digest", self.cosign_tag_digest.as_ref()),
        ] {
            if let Some(digest) = digest {
                fields.push((label, sanitize_for_terminal(&digest.to_short_string())));
            }
        }
        if let Some(identity) = &self.certificate_identity {
            fields.push(("Certificate identity", sanitize_for_terminal(identity)));
        }
        if let Some(issuer) = &self.certificate_oidc_issuer {
            fields.push(("Certificate OIDC issuer", sanitize_for_terminal(issuer)));
        }
        if let Some(backend) = &self.key_backend {
            fields.push(("Key backend", sanitize_for_terminal(&backend.to_string())));
        }
        // Stated, never omitted: under a key `--rekor-upload` is opt-in, so "no record" must be readable.
        fields.push((
            "Transparency log",
            match self.transparency_log_index {
                Some(index) => format!("Rekor index {index}"),
                None => "none".to_string(),
            },
        ));
        fields
    }
}

impl crate::api::data::sweep::SweptReport for AttestationReport {
    const SWEEP_ROOT: &'static str = "SweepReport<AttestationReport>";
}

impl Printable for AttestationReport {
    const SCHEMA_VERSION: u32 = 3;
    const ROOT: &'static str = "AttestationReport";

    fn print_plain(&self, data: &ocx_console::DataInterface) {
        data.print_fields(self.plain_fields());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_sign::attest::pipeline::AttestResult;
    use ocx_sign::sign::pipeline::LegDigests;

    fn id() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry("registry.example/pkg:1.0", "ocx.sh").expect("identifier")
    }

    fn digest(fill: char) -> ocx_oci::Digest {
        ocx_oci::Digest::Sha256(fill.to_string().repeat(64))
    }

    fn sample() -> AttestationReport {
        AttestationReport::new(
            id(),
            Some(&"linux/amd64".parse().expect("platform")),
            AttestResult {
                key_backend: None,
                public_key_hint: None,
                transparency_log_index: None,
                subject_digest: digest('a'),
                predicate_type: "https://cyclonedx.org/bom".into(),
                referrer: Some(LegDigests {
                    payload_digest: digest('b'),
                    manifest_digest: digest('c'),
                }),
                cosign_tag: None,
                signed: true,
                certificate_identity: Some("signer@example.com".into()),
                certificate_oidc_issuer: Some("https://accounts.google.com".into()),
            },
        )
    }

    #[test]
    fn the_identifier_never_carries_a_digest_and_the_pin_names_the_attested_subject() {
        let document = serde_json::to_value(sample()).expect("serialize");
        let identifier = document["identifier"].as_str().expect("identifier");
        assert_eq!(identifier, "registry.example/pkg:1.0");
        assert!(document.get("subject_digest").is_none());
        assert_eq!(document["digest"], digest('a').to_string());
        assert_eq!(document["pinned_identifier"], format!("{identifier}@{}", digest('a')));
    }

    /// The unsigned twin: same attach, no identity behind it.
    fn unsigned_sample() -> AttestationReport {
        AttestationReport::new(
            id(),
            Some(&"linux/amd64".parse().expect("platform")),
            AttestResult {
                key_backend: None,
                public_key_hint: None,
                transparency_log_index: None,
                subject_digest: digest('a'),
                predicate_type: "https://cyclonedx.org/bom".into(),
                referrer: Some(LegDigests {
                    payload_digest: digest('b'),
                    manifest_digest: digest('c'),
                }),
                cosign_tag: None,
                signed: false,
                certificate_identity: None,
                certificate_oidc_issuer: None,
            },
        )
    }

    /// An unsigned attach reports `signed: false` and omits both certificate
    /// keys rather than emitting them empty — an empty SAN reads as an identity
    /// that failed to render, which is the opposite of what happened.
    #[test]
    fn an_unsigned_attach_omits_the_certificate_keys_and_says_so() {
        let data = &serde_json::to_value(unsigned_sample()).expect("serialize");

        assert_eq!(data["signed"], false);
        assert!(data.get("certificate_identity").is_none(), "empty SAN would mislead");
        assert!(data.get("certificate_oidc_issuer").is_none());
        // The positive control: the signed shape still carries both, so this
        // pair cannot pass by the keys having been dropped everywhere.
        let signed = serde_json::to_value(sample()).expect("serialize");
        assert_eq!(signed["signed"], true);
        assert_eq!(signed["certificate_identity"], "signer@example.com");
    }

    /// A key-mode attest with `--rekor-upload` off: the report says which key
    /// model signed **and** that no transparency record exists.
    ///
    /// The schema states that an absent `transparency_log_index` means no
    /// record, and the plain table keeps a "Transparency log: none" row, so
    /// `attest --key` lets an operator tell a logged signature from an
    /// unlogged one.
    ///
    /// The `Some(index)` half runs beside it so neither can pass by the key
    /// having been dropped for both.
    #[test]
    fn a_key_mode_attest_reports_the_key_model_and_whether_a_record_exists() {
        let report = |transparency_log_index| {
            AttestationReport::new(
                id(),
                None,
                AttestResult {
                    key_backend: Some(ocx_trust::key_ref::KeyBackendKind::File),
                    public_key_hint: Some("cosign-hint".into()),
                    transparency_log_index,
                    subject_digest: digest('a'),
                    predicate_type: "https://cyclonedx.org/bom".into(),
                    referrer: Some(LegDigests {
                        payload_digest: digest('b'),
                        manifest_digest: digest('c'),
                    }),
                    cosign_tag: None,
                    signed: true,
                    certificate_identity: None,
                    certificate_oidc_issuer: None,
                },
            )
        };
        let render = |report: &AttestationReport| serde_json::to_value(report).expect("serialize");

        let unlogged = report(None);
        let data = &render(&unlogged);
        assert_eq!(data["key_backend"], "file");
        assert_eq!(data["public_key_hint"], "cosign-hint");
        assert!(
            data.get("transparency_log_index").is_none(),
            "a missing Rekor entry is stated by the key's absence, never `null`: {data}"
        );
        let plain: std::collections::BTreeMap<_, _> = unlogged.plain_fields().into_iter().collect();
        assert_eq!(plain["Key backend"], "file");
        assert_eq!(plain["Transparency log"], "none");

        let logged = report(Some(1234));
        assert_eq!(render(&logged)["transparency_log_index"], 1234);
        let plain: std::collections::BTreeMap<_, _> = logged.plain_fields().into_iter().collect();
        assert_eq!(plain["Transparency log"], "Rekor index 1234");
    }

    /// The unsigned twin: no key model was involved, so `key_backend` is
    /// omitted rather than defaulted to `keyless` — which would name a
    /// signing model for a document nothing signed.
    #[test]
    fn an_unsigned_attach_omits_the_key_backend_and_the_record() {
        let data = &serde_json::to_value(unsigned_sample()).expect("serialize");
        assert!(data.get("key_backend").is_none(), "nothing signed it: {data}");
        assert!(data.get("public_key_hint").is_none());
        assert!(data.get("transparency_log_index").is_none(), "no record: {data}");
    }

    /// Plain output names the trust class outright. Inferring it from two
    /// missing rows is exactly the reading an operator does not do.
    #[test]
    fn plain_output_states_whether_the_attach_was_signed() {
        let signed: std::collections::BTreeMap<_, _> = sample().plain_fields().into_iter().collect();
        assert_eq!(signed["Signature"], "signed");
        assert!(signed.contains_key("Certificate identity"));

        let unsigned: std::collections::BTreeMap<_, _> = unsigned_sample().plain_fields().into_iter().collect();
        assert!(
            unsigned["Signature"].contains("unsigned"),
            "got {:?}",
            unsigned["Signature"]
        );
        assert!(
            !unsigned.contains_key("Certificate identity"),
            "an unsigned attach has no certificate to name"
        );
    }

    #[test]
    fn json_output_is_the_unwrapped_report() {
        let data = &serde_json::to_value(sample()).expect("serialize");
        for envelope_key in ["schema_version", "command", "exit_code", "data"] {
            assert!(data.get(envelope_key).is_none(), "{envelope_key} leaked: {data}");
        }
        assert_eq!(data["identifier"], "registry.example/pkg:1.0");
        assert_eq!(
            data["platform"],
            serde_json::json!({"architecture": "amd64", "os": "linux"}),
            "platform is the OCI platform object"
        );
        assert_eq!(
            data["predicate_type"], "https://cyclonedx.org/bom",
            "the report echoes the RESOLVED predicateType, not the --type spelling"
        );
        // Exact equality, not `starts_with`: a shortened 12-hex form also
        // starts with "sha256:", so only equality pins that JSON never shortens.
        assert!(data.get("subject_digest").is_none());
        assert_eq!(data["digest"], format!("sha256:{}", "a".repeat(64)));
        assert_eq!(data["payload_digest"], format!("sha256:{}", "b".repeat(64)));
        assert!(data.get("bundle_digest").is_none(), "{data}");
        assert_eq!(data["referrer_digest"], format!("sha256:{}", "c".repeat(64)));
    }

    /// Plain mode spends its one full-width digest row on the subject — the
    /// answer to "what was attested" — and shortens the other two.
    #[test]
    fn plain_mode_shortens_every_digest_but_the_subject() {
        let report = sample();
        let fields: std::collections::BTreeMap<_, _> = report.plain_fields().into_iter().collect();
        assert_eq!(fields["Subject digest"], format!("sha256:{}", "a".repeat(64)));
        assert_ne!(fields["Payload digest"], format!("sha256:{}", "b".repeat(64)));
        assert_ne!(fields["Referrer digest"], format!("sha256:{}", "c".repeat(64)));
        assert!(fields["Payload digest"].len() < 30, "payload digest was not shortened");
    }

    /// A predicateType is attacker-controlled inside a signed payload: being
    /// authentic says nothing about being printable (CWE-150).
    #[test]
    fn registry_sourced_fields_are_neutralized_for_the_terminal() {
        let mut result = AttestResult {
            key_backend: None,
            public_key_hint: None,
            transparency_log_index: None,
            subject_digest: digest('a'),
            predicate_type: "https://evil.example/\u{1b}[2Jbom".into(),
            referrer: Some(LegDigests {
                payload_digest: digest('b'),
                manifest_digest: digest('c'),
            }),
            cosign_tag: None,
            signed: true,
            certificate_identity: Some("signer\u{202e}moc.elpmaxe@".into()),
            certificate_oidc_issuer: Some("https://accounts.google.com".into()),
        };
        result.predicate_type.push('\r');

        let report = AttestationReport::new(id(), Some(&"linux/amd64".parse().unwrap()), result);
        for (label, value) in report.plain_fields() {
            assert!(!value.contains('\u{1b}'), "{label} leaked an escape: {value:?}");
            assert!(!value.contains('\r'), "{label} leaked a carriage return: {value:?}");
            assert!(!value.contains('\u{202e}'), "{label} leaked a bidi override: {value:?}");
        }
    }

    /// The neutralization is identity on ordinary values, so routing every
    /// field through it costs nothing readable.
    #[test]
    fn ordinary_values_pass_through_verbatim() {
        let fields: std::collections::BTreeMap<_, _> = sample().plain_fields().into_iter().collect();
        assert_eq!(fields["Identifier"], "registry.example/pkg:1.0");
        assert_eq!(fields["Certificate identity"], "signer@example.com");
        assert_eq!(fields["Predicate type"], "https://cyclonedx.org/bom");
    }

    /// Plain output names the issuer as well as the SAN.
    ///
    /// An identity without its issuer is unattributable: two CAs can vouch for
    /// the same string, and `--certificate-oidc-issuer` is half of what verify
    /// pins. Indexing by label reds if the row is dropped; the length check
    /// reds if a row is dropped elsewhere and this one merely moved.
    #[test]
    fn plain_output_carries_the_certificate_issuer_beside_the_identity() {
        let report = sample();
        let rendered = report.plain_fields();
        // 10 = the eight this sample always had, plus the unconditional
        // "Transparency log" row. `sample()` carries no `key_backend`, so its
        // conditional row is absent here and covered by the key-mode test
        // above.
        assert_eq!(rendered.len(), 10, "a plain row went missing");
        let fields: std::collections::BTreeMap<_, _> = rendered.into_iter().collect();
        assert_eq!(fields["Certificate OIDC issuer"], "https://accounts.google.com");
    }
}
