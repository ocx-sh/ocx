// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The types of the machine documents, decoded as `ocx` prints them.

use std::collections::BTreeMap;

use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::wire::{Unknowns, field, payload, sealed::Sealed};

/// System information about the ocx installation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct About {
    /// The version ocx reports for itself.
    pub version: String,
    /// The default registry a bare identifier resolves against.
    pub default_registry: RegistryHost,
    /// The host platform as ocx matches it, `os.features` included.
    pub platforms: Vec<Platform>,
    /// The host's full `os.features` (a superset of `libc`); a package is runnable when its offered
    /// features are a subset of these.
    pub features: Vec<String>,
    /// Detected host libc `os.features` tags (e.g. `\["libc.glibc"\]`,
    /// `\["libc.glibc","libc.musl"\]`), empty when none detected (`non-Linux`, `NixOS`, failed
    /// probe). Reflects the same host detection the index-resolution path uses; a host may
    /// advertise multiple families.
    pub libc: Vec<String>,
    /// The shell ocx detected; absent when it detected none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// The ocx home directory.
    pub ocx_home: AbsolutePath,
    /// The release channel the binary was built for (`dev`, `stable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The git commit the binary was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitInfo>,
    /// The build environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// The CI run that built the binary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiInfo>,
}

impl Sealed for About {}

impl Unknowns for About {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "version", &self.version);
        field(pointer, out, "default_registry", &self.default_registry);
        field(pointer, out, "platforms", &self.platforms);
        field(pointer, out, "features", &self.features);
        field(pointer, out, "libc", &self.libc);
        field(pointer, out, "shell", &self.shell);
        field(pointer, out, "ocx_home", &self.ocx_home);
        field(pointer, out, "channel", &self.channel);
        field(pointer, out, "commit", &self.commit);
        field(pointer, out, "build", &self.build);
        field(pointer, out, "ci", &self.ci);
    }
}

/// Absolute path in the native spelling of the host that wrote it.
pub type AbsolutePath = String;

/// How a rendered toolchain tree reaches a shell's environment.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ActivateMode {
    /// Compose the toolchain environment on every prompt. The default.
    Env,
    /// Put `<home>/toolchain/active/bin` on `PATH` and compose nothing else, so a tool is resolved
    /// by its launcher at invocation time.
    Bin,
    /// Neither. The shell hook withdraws whatever it owns and adds nothing.
    None,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ActivateMode {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Env => "env",
            Self::Bin => "bin",
            Self::None => "none",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "env" => Self::Env,
            "bin" => Self::Bin,
            "none" => Self::None,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ActivateMode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ActivateMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ActivateMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ActivateMode {}

impl Unknowns for ActivateMode {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What the registry holds at a rolling tag, taken as a whole.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AliasState {
    /// An image index — the shape every alias is supposed to have.
    Present,
    /// No such tag at the registry: the alias was never created.
    Absent,
    /// The tag exists but resolves to a bare image manifest, so it has no per-platform slots at all
    /// and every expected platform reads as missing.
    NotAnIndex {
        /// The bare manifest the tag resolves to.
        observed_digest: Digest,
    },
    /// An image index whose slots are all right, but which is not the bytes of the one build it is
    /// made of: the same entries in another order, or with other index-level fields. Repair points
    /// it at that build's own index.
    Diverged {
        /// The index the alias holds now.
        observed_digest: Digest,
        /// The build whose entries make up the whole alias.
        source_version: PackageVersion,
        /// The digest of that build's own index.
        source_digest: Digest,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for AliasState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Present => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "present")?;
                object.end()
            }
            Self::Absent => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "absent")?;
                object.end()
            }
            Self::NotAnIndex {
                observed_digest: field_0,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "not_an_index")?;
                object.serialize_entry("observed_digest", field_0)?;
                object.end()
            }
            Self::Diverged {
                observed_digest: field_0,
                source_version: field_1,
                source_digest: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "diverged")?;
                object.serialize_entry("observed_digest", field_0)?;
                object.serialize_entry("source_version", field_1)?;
                object.serialize_entry("source_digest", field_2)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AliasState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "present" => Ok(Self::Present),
            "absent" => Ok(Self::Absent),
            "not_an_index" => {
                #[derive(Deserialize)]
                struct Fields {
                    observed_digest: Digest,
                }
                let fields = payload::<Fields, D::Error>("not_an_index", value)?;
                Ok(Self::NotAnIndex {
                    observed_digest: fields.observed_digest,
                })
            }
            "diverged" => {
                #[derive(Deserialize)]
                struct Fields {
                    observed_digest: Digest,
                    source_version: PackageVersion,
                    source_digest: Digest,
                }
                let fields = payload::<Fields, D::Error>("diverged", value)?;
                Ok(Self::Diverged {
                    observed_digest: fields.observed_digest,
                    source_version: fields.source_version,
                    source_digest: fields.source_digest,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for AliasState {}

impl Unknowns for AliasState {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Present | Self::Absent => {}
            Self::NotAnIndex {
                observed_digest: field_0,
            } => {
                field(pointer, out, "observed_digest", field_0);
            }
            Self::Diverged {
                observed_digest: field_0,
                source_version: field_1,
                source_digest: field_2,
            } => {
                field(pointer, out, "observed_digest", field_0);
                field(pointer, out, "source_version", field_1);
                field(pointer, out, "source_digest", field_2);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// The registry tag itself, e.g. latest, 3, 3.28, 3.28.1, or a variant name.
pub type AliasTag = String;

/// One OCI annotation a push wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AnnotationRow {
    /// The annotation key.
    pub key: String,
    /// The annotation value.
    pub value: String,
}

impl Sealed for AnnotationRow {}

impl Unknowns for AnnotationRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "value", &self.value);
    }
}

/// Result of a successful `ocx package announce`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AnnounceReport {
    /// The announced package, registry-qualified; never pinned.
    pub identifier: PackageRef,
    /// `unchanged` when the rebuilt root was byte-identical to the committed one and the base
    /// already carries every object it references, so nothing was committed; `updated` otherwise.
    pub status: WriteStatus,
    /// `updated` when the package's `__ocx.desc` artifact moved, so the root's `desc` object was
    /// rebuilt and its readme (and logo) written as new content-addressed objects; `unchanged` when
    /// the description sits where the committed root already recorded it, or there is none.
    pub description_status: WriteStatus,
    /// The resolved forge kind, after `--forge`.
    pub forge: Forge,
    /// The selected write transport.
    pub transport: Transport,
    /// The API credential's kind. `job_token` only when the credential is this environment's own
    /// `CI_JOB_TOKEN` — ocx cannot tell a personal from a project, group or `OAuth` token, so it
    /// reports no kind it cannot observe.
    pub credential_kind: CredentialKind,
    /// The push credential's kind; absent under the `api` transport, which pushes nothing.
    /// `git_helper` means nothing was injected and git's own credential helpers authenticated the
    /// push.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_credential_kind: Option<PushCredentialKind>,
    /// The announce branch; absent under `--output`, which opens no request and so has no branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The opened or updated pull request's web URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_url: Option<String>,
    /// The opened or updated pull request's number; absent under the same conditions as
    /// `pull_request_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_number: Option<i64>,
    /// The verified fork, as `owner/repo`; absent for `--output`, and in `--fork` mode only when
    /// the run made no pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
    /// The announce branch's state when the run began; absent under `--output`, which has no
    /// branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_state: Option<BranchState>,
    /// The index commit the run read the committed root at, and the base of its commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    /// How the run moved the announce branch; absent when it committed nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_update: Option<BranchRefUpdate>,
    /// Tags carried onto the rebuilt root from a `stale` branch, sorted; absent when none were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<Vec<String>>,
    /// The login of the pull request's author; absent when the run made no pull request or the
    /// forge did not name one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_author: Option<String>,
    /// The relative paths written under the `--output` directory; empty outside `--output`.
    pub written_paths: Vec<String>,
    /// Every preflight row, including the ones that did not apply.
    pub capability_checks: Vec<CapabilityCheckEntry>,
    /// Tags dropped from the curated set because they are reserved.
    pub reserved_tags_dropped: Vec<String>,
    /// Tags whose rows this run removed from the index because the registry no longer has them.
    /// Always an array, empty rather than absent.
    pub removed: Vec<String>,
    /// Durable tags the registry no longer has, found by `--refresh` or `--tags-from-registry` and
    /// kept in the index; name them with `--tags` or `--tags-file` to remove them. Always an array,
    /// empty rather than absent.
    pub durable_missing: Vec<String>,
}

impl Sealed for AnnounceReport {}

impl Unknowns for AnnounceReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "description_status", &self.description_status);
        field(pointer, out, "forge", &self.forge);
        field(pointer, out, "transport", &self.transport);
        field(pointer, out, "credential_kind", &self.credential_kind);
        field(pointer, out, "push_credential_kind", &self.push_credential_kind);
        field(pointer, out, "branch", &self.branch);
        field(pointer, out, "pull_request_url", &self.pull_request_url);
        field(pointer, out, "pull_request_number", &self.pull_request_number);
        field(pointer, out, "fork", &self.fork);
        field(pointer, out, "branch_state", &self.branch_state);
        field(pointer, out, "base_sha", &self.base_sha);
        field(pointer, out, "ref_update", &self.ref_update);
        field(pointer, out, "carried", &self.carried);
        field(pointer, out, "pull_request_author", &self.pull_request_author);
        field(pointer, out, "written_paths", &self.written_paths);
        field(pointer, out, "capability_checks", &self.capability_checks);
        field(pointer, out, "reserved_tags_dropped", &self.reserved_tags_dropped);
        field(pointer, out, "removed", &self.removed);
        field(pointer, out, "durable_missing", &self.durable_missing);
    }
}

/// One value ocx applied to an environment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AppliedReport {
    /// Environment-variable name.
    pub key: String,
    /// The exact string ocx wrote.
    pub value: String,
    /// How the value combines.
    pub kind: ValueKindReport,
    /// The effective list separator; present only for a `list` record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// The element was already present and was only moved; reverting keeps it.
    pub pre_existing: bool,
    /// Who applied it.
    pub owner: OwnerReport,
    /// The scope of a session record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ScopeIdReport>,
    /// The origin of a session record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<OriginReport>,
    /// What a constant held before; absent for a path or list record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior: Option<PriorReport>,
}

impl Sealed for AppliedReport {}

impl Unknowns for AppliedReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "value", &self.value);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "separator", &self.separator);
        field(pointer, out, "pre_existing", &self.pre_existing);
        field(pointer, out, "owner", &self.owner);
        field(pointer, out, "scope", &self.scope);
        field(pointer, out, "origin", &self.origin);
        field(pointer, out, "prior", &self.prior);
    }
}

/// The terminating assertion record (when the run failed on an assertion).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AssertionRecord {
    /// Assertion kind (e.g. `ok`, `eq`, `contains`).
    pub kind: String,
    /// Failure detail. For `expect.ok`, auto-embeds the child stderr.
    pub message: String,
    /// Where in the script the failure happened. Additive-optional: absent for an outcome the
    /// engine could not locate (a timeout, a pre-engine host fault), never emitted as `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<SourceLocation>,
}

impl Sealed for AssertionRecord {}

impl Unknowns for AssertionRecord {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "location", &self.location);
    }
}

/// What `--sbom` did after the push landed. A failed attestation emits the error document instead
/// of this report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AttestationOutcome {
    /// Whether the attestation was published.
    pub status: AttestationStatus,
    /// Digest of the published OCI referrer manifest. Absent under `--signature-format
    /// simplesigning`, which publishes the `sha256-<hex>.att` sidecar alone and no referrer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer_digest: Option<Digest>,
    /// Digest of the `sha256-<hex>.att` sidecar manifest, when `--signature-format` asked for one.
    /// Spelled as in the `ocx package attest` report, so one vocabulary names both addresses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidecar_digest: Option<Digest>,
    /// The resolved `predicateType` URI written into the Statement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predicate_type: Option<String>,
    /// Whether the referrer carries a signature. `false` means the SBOM was attached raw because
    /// the run had no signing identity available — the push still succeeded, and nothing vouches
    /// for the document.
    pub signed: bool,
}

impl Sealed for AttestationOutcome {}

impl Unknowns for AttestationOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "sidecar_digest", &self.sidecar_digest);
        field(pointer, out, "predicate_type", &self.predicate_type);
        field(pointer, out, "signed", &self.signed);
    }
}

/// Summary of a successful keyless attestation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AttestationReport {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The `--platform` the run narrowed into; absent when none was given and the run attested
    /// whatever the identifier resolved to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    /// The resolved `predicateType` URI written into the Statement.
    pub predicate_type: String,
    /// Digest of the referrer's layer content: the Sigstore bundle blob on a signed attach, the
    /// SBOM document itself on an unsigned one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_digest: Option<Digest>,
    /// Digest of the published OCI referrer manifest wrapping the payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer_digest: Option<Digest>,
    /// Digest of the `sha256-<hex>.att` sidecar manifest, when `--signature-format` asked for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidecar_digest: Option<Digest>,
    /// Whether the referrer carries a signature. `false` means the document was attached as-is,
    /// with no identity behind it — the two certificate fields below are then absent rather than
    /// empty.
    pub signed: bool,
    /// Certificate SAN (identity) embedded in the Fulcio cert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer URL embedded in the Fulcio cert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Which key model produced this attestation (`keyless`, `file`, and — once they exist —
    /// `aws_kms` and friends). Absent on an unsigned attach, where no key model was involved at
    /// all. Same vocabulary as the `ocx package sign` report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_backend: Option<KeyBackendKind>,
    /// The signing key's cosign hint, in key mode only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_hint: Option<String>,
    /// The Rekor log index of the transparency record this run created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency_log_index: Option<i64>,
}

impl Sealed for AttestationReport {}

impl Unknowns for AttestationReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "predicate_type", &self.predicate_type);
        field(pointer, out, "payload_digest", &self.payload_digest);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "sidecar_digest", &self.sidecar_digest);
        field(pointer, out, "signed", &self.signed);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "key_backend", &self.key_backend);
        field(pointer, out, "public_key_hint", &self.public_key_hint);
        field(pointer, out, "transparency_log_index", &self.transparency_log_index);
    }
}

/// What a `--tags` / `--tags-file` sweep did, one row per swept tag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AttestationReportSweep {
    /// One row per swept tag, in the order the tags were given.
    pub items: Vec<AttestationReportSweptTag>,
}

impl Sealed for AttestationReportSweep {}

impl Unknowns for AttestationReportSweep {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One swept tag's row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AttestationReportSweptTag {
    /// The tag as the caller spelled it, so the report names what was asked for rather than what it
    /// resolved to.
    pub tag: String,
    /// What the sweep did to this tag.
    pub status: SweptStatus,
    /// The per-reference report, verbatim. Present for every tag whose run produced one, which
    /// includes a `failed` row carrying a partial report: a `--signature-format both` tag where one
    /// leg landed and one did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<AttestationReport>,
    /// The error's category: the `error.kind` its error document would carry. Present exactly when
    /// `status` is `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The error's slug: the `error.detail` its error document would carry. Present on a `failed`
    /// row whose error has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Human-readable cause, sanitized for the terminal (CWE-150). Present exactly when `status` is
    /// `failed` or `covered` — for a `covered` row it names the tag whose run wrote the referrer,
    /// not a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for AttestationReportSweptTag {}

impl Unknowns for AttestationReportSweptTag {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "report", &self.report);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "detail", &self.detail);
        field(pointer, out, "message", &self.message);
    }
}

/// Whether the `--sbom` attestation was published.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AttestationStatus {
    /// The attestation was published on the pushed manifest.
    Succeeded,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl AttestationStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "succeeded" => Self::Succeeded,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for AttestationStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for AttestationStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AttestationStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for AttestationStatus {}

impl Unknowns for AttestationStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A newer release outside the current major, which only `--major` moves to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BeyondMajor {
    /// Local binding name (the `ocx.toml` key).
    pub name: String,
    /// Owning group — `default` for the top-level `\[tools\]` table.
    pub group: String,
    /// The tag declared after this run.
    pub tag: String,
    /// The newest tag at the same precision in a higher major.
    pub newest_tag: String,
}

impl Sealed for BeyondMajor {}

impl Unknowns for BeyondMajor {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "newest_tag", &self.newest_tag);
    }
}

/// Publisher-declared, unverified claim of interface-surface executable names exposed on PATH by
/// this package. Absent means undeclared; an empty array means the publisher asserts zero interface
/// binaries. On Windows the claim reflects the default executable-resolution set
/// (.exe/.com/.bat/.cmd); a customized child PATHEXT may resolve fewer.
pub type Binaries = Vec<String>;

/// A single admitted `binaries`/`entrypoints` claim, attributed to the package that declared it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BinaryAttribution {
    /// The claimed executable or entry point name.
    pub name: String,
    /// The declaring package; absent when attribution is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

impl Sealed for BinaryAttribution {}

impl Unknowns for BinaryAttribution {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "package", &self.package);
    }
}

/// The `ocx` binary generated launchers re-enter (`OCX_BINARY_PIN`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BinaryPinReport {
    /// The pinned path; absent when no pin is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Whether the pinned path exists.
    pub present: bool,
    /// Whether the pinned path and the running binary canonicalise to one file.
    pub matches_running: bool,
}

impl Sealed for BinaryPinReport {}

impl Unknowns for BinaryPinReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "path", &self.path);
        field(pointer, out, "present", &self.present);
        field(pointer, out, "matches_running", &self.matches_running);
    }
}

/// One `(group, binding, platform)` pin that moved between the predecessor lock and the candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BindingChange {
    /// Local binding name (the `ocx.toml` key).
    pub name: String,
    /// Owning group — `default` for the top-level `\[tools\]` table.
    pub group: String,
    /// The platform the pin belongs to.
    pub platform: Platform,
    /// The tag the declaration spells; absent when it is digest-pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Pull identifier before the update; absent when newly pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_pinned_identifier: Option<PinnedPackageRef>,
    /// Pull identifier after the update; absent when dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_pinned_identifier: Option<PinnedPackageRef>,
    /// The release `tag` named before the update (`3` -> `3.28.3`); absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    /// The release `tag` names after the update; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_version: Option<String>,
}

impl Sealed for BindingChange {}

impl Unknowns for BindingChange {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "from_pinned_identifier", &self.from_pinned_identifier);
        field(pointer, out, "to_pinned_identifier", &self.to_pinned_identifier);
        field(pointer, out, "from_version", &self.from_version);
        field(pointer, out, "to_version", &self.to_version);
    }
}

/// One `(group, binding, platform)` pin the update left where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BindingState {
    /// Local binding name (the `ocx.toml` key).
    pub name: String,
    /// Owning group — `default` for the top-level `\[tools\]` table.
    pub group: String,
    /// The platform the pin belongs to.
    pub platform: Platform,
    /// The tag the declaration spells; absent when it is digest-pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The unchanged pull identifier — the same `registry/repository@sha256:<hex>` form
    /// `changes\[\].from_pinned_identifier` / `to_pinned_identifier` carry, so the two arrays are
    /// directly comparable.
    pub pinned_identifier: PinnedPackageRef,
    /// The release `tag` names (`3` -> `3.28.4`); absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl Sealed for BindingState {}

impl Unknowns for BindingState {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "version", &self.version);
    }
}

/// Blob traffic, summed over every platform.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BlobCounts {
    /// Already at the target — nothing transferred.
    pub present_count: i64,
    /// Mounted from another repository in the same registry.
    pub mounted_count: i64,
    /// Downloaded from the source and uploaded to the target.
    pub uploaded_count: i64,
}

impl Sealed for BlobCounts {}

impl Unknowns for BlobCounts {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "present_count", &self.present_count);
        field(pointer, out, "mounted_count", &self.mounted_count);
        field(pointer, out, "uploaded_count", &self.uploaded_count);
    }
}

/// Whether this run installed ocx into its own object store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BootstrapEntry {
    /// What the bootstrap did.
    pub status: BootstrapStatus,
    /// The version pulled, or that a dry run would pull.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Resolved digest; present when a pinned version produced one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
}

impl Sealed for BootstrapEntry {}

impl Unknowns for BootstrapEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "version", &self.version);
        field(pointer, out, "digest", &self.digest);
    }
}

/// What a bootstrap did.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BootstrapStatus {
    /// The requested ocx was already installed.
    Unchanged,
    /// The requested ocx was pulled.
    Pulled,
    /// Dry run: the requested ocx would be pulled.
    WouldPull,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl BootstrapStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Pulled => "pulled",
            Self::WouldPull => "would_pull",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "pulled" => Self::Pulled,
            "would_pull" => Self::WouldPull,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for BootstrapStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for BootstrapStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BootstrapStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for BootstrapStatus {}

impl Unknowns for BootstrapStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// How the run moved the announce branch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BranchRefUpdate {
    /// The commit sits on the branch head; a branch that moved meanwhile is refused.
    FastForward,
    /// The commit tolerates a branch head the run did not read.
    Accumulate,
    /// The branch was repointed at a commit on the index base, replacing its head.
    Reset,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl BranchRefUpdate {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::FastForward => "fast_forward",
            Self::Accumulate => "accumulate",
            Self::Reset => "reset",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "fast_forward" => Self::FastForward,
            "accumulate" => Self::Accumulate,
            "reset" => Self::Reset,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for BranchRefUpdate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for BranchRefUpdate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BranchRefUpdate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for BranchRefUpdate {}

impl Unknowns for BranchRefUpdate {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What the announce branch was worth when the run began.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BranchState {
    /// No announce branch yet: the first announce for the package.
    Absent,
    /// Unmerged commits that fast-forward onto the index base; the run adds to them.
    Live,
    /// Nothing the index base needs (merged, or closed unmerged); the run rebuilds from the base.
    Spent,
    /// Unmerged commits the index base moved away from, with a pull request still open; the run
    /// rebuilds on the base and carries the branch's tags.
    Stale,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl BranchState {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Absent => "absent",
            Self::Live => "live",
            Self::Spent => "spent",
            Self::Stale => "stale",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "absent" => Self::Absent,
            "live" => Self::Live,
            "spent" => Self::Spent,
            "stale" => Self::Stale,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for BranchState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for BranchState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BranchState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for BranchState {}

impl Unknowns for BranchState {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Build environment metadata (timestamp, profile, target, rustc).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BuildInfo {
    /// Build time, whole seconds, UTC.
    pub built_at: Timestamp,
    /// `"release"` or `"debug"` — derived from the `CARGO_DEBUG` flag.
    pub profile: String,
    /// Target triple the binary was compiled for.
    pub target_triple: String,
    /// `rustc` version that compiled the binary.
    pub rustc: String,
}

impl Sealed for BuildInfo {}

impl Unknowns for BuildInfo {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "built_at", &self.built_at);
        field(pointer, out, "profile", &self.profile);
        field(pointer, out, "target_triple", &self.target_triple);
        field(pointer, out, "rustc", &self.rustc);
    }
}

/// Bundle metadata format version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BundleMetadataVersion {
    /// The first bundle metadata format.
    Code1,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(i64),
}

impl BundleMetadataVersion {
    /// The wire value.
    #[must_use]
    pub fn value(&self) -> i64 {
        match self {
            Self::Code1 => 1,
            Self::Unknown(value) => *value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: i64) -> Self {
        match value {
            1 => Self::Code1,
            _ => Self::Unknown(value),
        }
    }
}

impl Serialize for BundleMetadataVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.value())
    }
}

impl<'de> Deserialize<'de> for BundleMetadataVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(i64::deserialize(deserializer)?))
    }
}

impl Sealed for BundleMetadataVersion {}

impl Unknowns for BundleMetadataVersion {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Size in bytes.
pub type ByteSize = i64;

/// What a prune removed, or would remove in a dry run, and what the cache holds afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CachePrune {
    /// The selected entries, in removal order.
    pub items: Vec<CachePruneEntry>,
    /// Cache entries left: those that could not be removed count, those that could not be listed do
    /// not.
    pub remaining_count: i64,
    /// Size of the entries left.
    pub remaining_bytes: ByteSize,
}

impl Sealed for CachePrune {}

impl Unknowns for CachePrune {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "remaining_count", &self.remaining_count);
        field(pointer, out, "remaining_bytes", &self.remaining_bytes);
    }
}

/// One entry a prune selected.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CachePruneEntry {
    /// What the entry is.
    pub kind: CachePruneKind,
    /// What happened to it.
    pub status: CachePruneStatus,
    /// Where the entry is, or was.
    pub path: String,
    /// Size of the entry.
    pub size_bytes: ByteSize,
    /// When the entry was last used.
    pub last_used_at: Timestamp,
}

impl Sealed for CachePruneEntry {}

impl Unknowns for CachePruneEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "path", &self.path);
        field(pointer, out, "size_bytes", &self.size_bytes);
        field(pointer, out, "last_used_at", &self.last_used_at);
    }
}

/// What a removal was of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CachePruneKind {
    /// A cache entry.
    Blob,
    /// An abandoned temporary file.
    Temp,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CachePruneKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Blob => "blob",
            Self::Temp => "temp",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "blob" => Self::Blob,
            "temp" => Self::Temp,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CachePruneKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CachePruneKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CachePruneKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CachePruneKind {}

impl Unknowns for CachePruneKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What happened to one selected entry.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CachePruneStatus {
    /// The entry was removed.
    Deleted,
    /// A dry run: the entry would be removed.
    WouldDelete,
    /// The entry could not be removed or listed.
    Failed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CachePruneStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Deleted => "deleted",
            Self::WouldDelete => "would_delete",
            Self::Failed => "failed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "deleted" => Self::Deleted,
            "would_delete" => Self::WouldDelete,
            "failed" => Self::Failed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CachePruneStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CachePruneStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CachePruneStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CachePruneStatus {}

impl Unknowns for CachePruneStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The counts a script branches on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CandidateCounts {
    /// `verified + unverified + refused` — every candidate the scan examined.
    pub total_count: i64,
    /// Attestations that passed every check.
    pub verified_count: i64,
    /// Documents no signature was checked for. Counted apart from `verified_count` so a script
    /// branches on the trust class instead of filtering the array — an unverified document is a
    /// real answer to "what `SBOMs` does this carry" and not a real answer to "who vouches for
    /// them".
    pub unverified_count: i64,
    /// Candidates examined and refused.
    pub refused_count: i64,
}

impl Sealed for CandidateCounts {}

impl Unknowns for CandidateCounts {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "total_count", &self.total_count);
        field(pointer, out, "verified_count", &self.verified_count);
        field(pointer, out, "unverified_count", &self.unverified_count);
        field(pointer, out, "refused_count", &self.refused_count);
    }
}

/// One platform child of an image index, or one locked platform leaf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CandidateOut {
    /// The candidate manifest's digest.
    pub digest: Digest,
    /// This candidate as a pullable reference — the entry's identifier with this child's digest
    /// attached. A candidate carries no `identifier`: it is a child of the entry that has one. Its
    /// digest is the shared `digest` key.
    pub pinned_identifier: PinnedPackageRef,
    /// The platform the candidate serves.
    pub platform: Platform,
    /// Absent for a lock-projected candidate: `ocx.lock` records the leaf digest per platform, not
    /// the descriptor that pointed at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The candidate manifest's size; absent for a lock-projected candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

impl Sealed for CandidateOut {}

impl Unknowns for CandidateOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "media_type", &self.media_type);
        field(pointer, out, "size", &self.size);
    }
}

/// A write-preflight capability.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Capability {
    /// The local `git` version against the floor the git transport needs.
    GitVersion,
    /// The credential's push permission on the repository being written.
    PushAccess,
    /// Whether the project lets a CI job token push to its repository.
    JobTokenPush,
    /// Whether the index project's job-token allowlist admits the publishing project.
    JobTokenAllowlist,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Capability {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::GitVersion => "git_version",
            Self::PushAccess => "push_access",
            Self::JobTokenPush => "job_token_push",
            Self::JobTokenAllowlist => "job_token_allowlist",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "git_version" => Self::GitVersion,
            "push_access" => Self::PushAccess,
            "job_token_push" => Self::JobTokenPush,
            "job_token_allowlist" => Self::JobTokenAllowlist,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Capability {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Capability {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Capability {}

impl Unknowns for Capability {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One row of the write preflight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CapabilityCheckEntry {
    /// The capability this row reports on.
    pub name: Capability,
    /// How the check came out.
    pub status: CapabilityStatus,
    /// A human-readable qualifier where the forge exposes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for CapabilityCheckEntry {}

impl Unknowns for CapabilityCheckEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "message", &self.message);
    }
}

/// How one capability check came out. There is no `failed`: a check that fails raises an error and
/// no report is rendered.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CapabilityStatus {
    /// The capability was read and is present.
    Passed,
    /// The forge did not let the credential read the capability; never fails the run.
    UnknownValue,
    /// The check does not apply to this run's forge, transport or credential.
    Skipped,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CapabilityStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Passed => "passed",
            Self::UnknownValue => "unknown",
            Self::Skipped => "skipped",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "passed" => Self::Passed,
            "unknown" => Self::UnknownValue,
            "skipped" => Self::Skipped,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CapabilityStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CapabilityStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CapabilityStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CapabilityStatus {}

impl Unknowns for CapabilityStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The whole finding set for one package — the value both `check` and `repair` report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CascadeReport {
    /// The physical repository the graph was read from.
    pub identifier: PackageRef,
    /// The logical name the user asked for, when it differed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_identifier: Option<PackageRef>,
    /// Per alias, what the registry holds as a whole.
    pub rolling_tags: BTreeMap<String, AliasState>,
    /// Per-slot rows, sorted by (tag, platform). Includes `Ok` rows so a reader sees the whole
    /// graph, not only its damage.
    pub rows: Vec<SlotRow>,
    /// Registry-versus-index findings; always empty for a physical identifier.
    pub index_findings: Vec<IndexFinding>,
    /// Tags excluded from the graph, verbatim.
    pub ignored_tags: Vec<String>,
    /// Findings that need new content published before they can be fixed.
    pub unrepairable: Vec<Unrepairable>,
}

impl Sealed for CascadeReport {}

impl Unknowns for CascadeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "logical_identifier", &self.logical_identifier);
        field(pointer, out, "rolling_tags", &self.rolling_tags);
        field(pointer, out, "rows", &self.rows);
        field(pointer, out, "index_findings", &self.index_findings);
        field(pointer, out, "ignored_tags", &self.ignored_tags);
        field(pointer, out, "unrepairable", &self.unrepairable);
    }
}

/// Repository catalog listing, optionally including tags per repository.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Catalog {
    /// One entry per repository: in registry order without `--with-tags`, sorted by name with it.
    pub items: Vec<CatalogEntry>,
}

impl Sealed for Catalog {}

impl Unknowns for Catalog {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One repository of the catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CatalogEntry {
    /// The repository name.
    pub repository: String,
    /// The repository's tags, sorted; present only when tags were requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

impl Sealed for CatalogEntry {}

impl Unknowns for CatalogEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "repository", &self.repository);
        field(pointer, out, "tags", &self.tags);
    }
}

/// What `ocx index sync --dry-run` would refresh, per registry, in argument order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CatalogPreview {
    /// One entry per registry, in argument order.
    pub items: Vec<CatalogPreviewEntry>,
}

impl Sealed for CatalogPreview {}

impl Unknowns for CatalogPreview {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One registry's enumerated package set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CatalogPreviewEntry {
    /// The registry the packages were enumerated from.
    pub registry: RegistryHost,
    /// The packages a sync would refresh, sorted.
    pub packages: Vec<String>,
}

impl Sealed for CatalogPreviewEntry {}

impl Unknowns for CatalogPreviewEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "registry", &self.registry);
        field(pointer, out, "packages", &self.packages);
    }
}

/// One blob in the resolution chain. Same descriptor surface as a layer (digest, media type, size)
/// plus the OCI `role` so a consumer can tell the index from the manifest from the config without
/// decoding digests.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ChainOut {
    /// The blob's digest.
    pub digest: Digest,
    /// What the blob is in the walk: `image_index`, `manifest` or `config`.
    pub role: String,
    /// The blob's media type.
    pub media_type: String,
    /// The blob's size; absent when it is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

impl Sealed for ChainOut {}

impl Unknowns for ChainOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "role", &self.role);
        field(pointer, out, "media_type", &self.media_type);
        field(pointer, out, "size", &self.size);
    }
}

/// `GitHub` Actions context. Present only when built under a `GitHub` workflow that exported the
/// standard `GITHUB_*` env vars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CiInfo {
    /// The CI system (`github-actions`).
    pub provider: String,
    /// Direct link to the run that produced this binary. Composed as
    /// `{server_url}/{repository}/actions/runs/{run_id}`.
    pub run_url: String,
    /// The workflow name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The git ref the run built (`refs/tags/v1.2.3`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    /// The commit SHA the run built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
}

impl Sealed for CiInfo {}

impl Unknowns for CiInfo {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "provider", &self.provider);
        field(pointer, out, "run_url", &self.run_url);
        field(pointer, out, "workflow", &self.workflow);
        field(pointer, out, "ref", &self.r#ref);
        field(pointer, out, "sha", &self.sha);
    }
}

/// Result of a successful `ocx package claim`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClaimReport {
    /// The claimed package, registry-qualified; never pinned.
    pub identifier: PackageRef,
    /// `unchanged` when the open claim branch already carries a byte-identical root; `updated`
    /// otherwise, which `--output` always is.
    pub status: WriteStatus,
    /// The resolved forge kind, after `--forge`.
    pub forge: Forge,
    /// The selected write transport.
    pub transport: Transport,
    /// The API credential's kind. `job_token` only when the credential is this environment's own
    /// `CI_JOB_TOKEN` — ocx cannot tell a personal from a project, group or `OAuth` token, so it
    /// reports no kind it cannot observe.
    pub credential_kind: CredentialKind,
    /// The push credential's kind; absent under the `api` transport, which pushes nothing.
    /// `git_helper` means nothing was injected and git's own credential helpers authenticated the
    /// push.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_credential_kind: Option<PushCredentialKind>,
    /// The identity that authored the request; absent when none is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<OwnerEntry>,
    /// Which rule produced `author`: `resolved` or `ci_environment`; absent exactly when `author`
    /// is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_identity_source: Option<IdentitySource>,
    /// The resolved owner list written into the root, in the order given.
    pub owners: Vec<OwnerEntry>,
    /// Which rule produced `owners`: `resolved`, `asserted` or `ci_environment`.
    pub owner_identity_source: IdentitySource,
    /// The claim branch, so a script need not re-derive the naming convention. Always present,
    /// `--output` included: the name is derived from the package, not read from the forge, so a run
    /// that opens no request still reports the branch a later run would use.
    pub branch: String,
    /// The opened or updated request's web URL; absent when the run opened none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_url: Option<String>,
    /// The opened or updated request's number; absent when the run opened none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_number: Option<i64>,
    /// The verified fork, as `namespace/project`; absent on the direct path and under the `git`
    /// transport.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
    /// The relative paths written under the `--output` directory; empty otherwise.
    pub written_paths: Vec<String>,
    /// Every preflight row, including the ones that did not apply.
    pub capability_checks: Vec<CapabilityCheckEntry>,
}

impl Sealed for ClaimReport {}

impl Unknowns for ClaimReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "forge", &self.forge);
        field(pointer, out, "transport", &self.transport);
        field(pointer, out, "credential_kind", &self.credential_kind);
        field(pointer, out, "push_credential_kind", &self.push_credential_kind);
        field(pointer, out, "author", &self.author);
        field(pointer, out, "author_identity_source", &self.author_identity_source);
        field(pointer, out, "owners", &self.owners);
        field(pointer, out, "owner_identity_source", &self.owner_identity_source);
        field(pointer, out, "branch", &self.branch);
        field(pointer, out, "pull_request_url", &self.pull_request_url);
        field(pointer, out, "pull_request_number", &self.pull_request_number);
        field(pointer, out, "fork", &self.fork);
        field(pointer, out, "written_paths", &self.written_paths);
        field(pointer, out, "capability_checks", &self.capability_checks);
    }
}

/// Objects, temp directories, consent stamps and launcher directories a clean removed, or would
/// remove in a dry run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Clean {
    /// One entry per resource: objects, then temp directories, then consent stamps, then launcher
    /// directories.
    pub items: Vec<CleanEntry>,
}

impl Sealed for Clean {}

impl Unknowns for Clean {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// A single cleaned-up resource entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CleanEntry {
    /// What kind of resource this is.
    pub kind: CleanKind,
    /// Whether the resource was removed, would be removed, or is held and kept.
    pub status: CleanStatus,
    /// Where the resource is, or was.
    pub path: String,
    /// Project `ocx.lock` paths holding this entry. Empty when the entry is not protected by any
    /// registered project, or when `--force` was specified.
    pub held_by: Vec<String>,
}

impl Sealed for CleanEntry {}

impl Unknowns for CleanEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "path", &self.path);
        field(pointer, out, "held_by", &self.held_by);
    }
}

/// The kind of resource cleaned up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CleanKind {
    /// An unreferenced package in the object store.
    Object,
    /// A leftover temporary directory.
    Temp,
    /// A `state/projects/<key>/` directory whose consent stamp was swept.
    Consent,
    /// A superseded launcher generation directory.
    Launcher,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CleanKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Object => "object",
            Self::Temp => "temp",
            Self::Consent => "consent",
            Self::Launcher => "launcher",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "object" => Self::Object,
            "temp" => Self::Temp,
            "consent" => Self::Consent,
            "launcher" => Self::Launcher,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CleanKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CleanKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CleanKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CleanKind {}

impl Unknowns for CleanKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What a clean did, or on a dry run would do, with one resource.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CleanStatus {
    /// The resource was removed.
    Deleted,
    /// A dry run: the resource would be removed.
    WouldDelete,
    /// A dry run: a registered project holds the resource, so a clean keeps it.
    SkippedHeld,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CleanStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Deleted => "deleted",
            Self::WouldDelete => "would_delete",
            Self::SkippedHeld => "skipped_held",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "deleted" => Self::Deleted,
            "would_delete" => Self::WouldDelete,
            "skipped_held" => Self::SkippedHeld,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CleanStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CleanStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CleanStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CleanStatus {}

impl Unknowns for CleanStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One transitive dependency in the `--closure` object, in transitive-closure order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClosureDepOut {
    /// Short display name — the repository's final path segment (e.g. `deps-mid`). The flat plain
    /// tree labels each dep by this.
    pub name: String,
    /// The node as the registry-qualified package reference, never digest-bearing.
    pub identifier: PackageRef,
    /// The artifact the node resolved to. A closure node is a resolved artifact, so `identifier`,
    /// `pinned_identifier` and `digest` are always all present.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The visibility composed from the root down to this dependency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_visibility: Option<Visibility>,
    /// Tri-state, mirrors `Bundle.binaries`: key absent = undeclared, `Some(empty)` = publisher
    /// asserts zero interface executables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binaries: Option<Vec<String>>,
    /// The dep's declared entry point names.
    pub entrypoints: Vec<String>,
    /// The dep's own declared integration keys, lexicographically ordered. Keys only — a closure
    /// node is not installed, so `${installPath}` has no value and an interpolated payload would be
    /// a half-truth. Always present, `\[\]` when the dep declares none: absent and empty are the
    /// same state here (unlike `binaries`' tri-state).
    pub integrations: Vec<String>,
    /// The dep's own declared dependency edges (as authored) — lets a consumer rebuild the DAG
    /// from the flat list.
    pub dependencies: Vec<ClosureEdgeOut>,
}

impl Sealed for ClosureDepOut {}

impl Unknowns for ClosureDepOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "effective_visibility", &self.effective_visibility);
        field(pointer, out, "binaries", &self.binaries);
        field(pointer, out, "entrypoints", &self.entrypoints);
        field(pointer, out, "integrations", &self.integrations);
        field(pointer, out, "dependencies", &self.dependencies);
    }
}

/// A declared dependency edge (as authored) of one closure dependency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClosureEdgeOut {
    /// The dependency, digest-pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The visibility the edge declares.
    pub visibility: Visibility,
    /// The dependency's name as the edge declares it.
    pub name: String,
}

impl Sealed for ClosureEdgeOut {}

impl Unknowns for ClosureEdgeOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "visibility", &self.visibility);
        field(pointer, out, "name", &self.name);
    }
}

/// The dependency closure emitted with `--closure`. Everything nests under one object: `deps` (the
/// transitive dependencies in transitive-closure order), `surface` (the interface + private
/// projections), and interface-projection `conflicts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ClosureOut {
    /// Transitive dependencies in transitive-closure order (deps before dependents). The inspected
    /// root is NOT listed here — it is named by the top-level `identifier` and appears in each
    /// surface's attributions.
    pub deps: Vec<ClosureDepOut>,
    /// What would land on each axis if the root were installed.
    pub surface: SurfacesOut,
    /// Conditions on the interface projection that install would refuse.
    pub conflicts: ConflictsOut,
}

impl Sealed for ClosureOut {}

impl Unknowns for ClosureOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "deps", &self.deps);
        field(pointer, out, "surface", &self.surface);
        field(pointer, out, "conflicts", &self.conflicts);
    }
}

/// Git commit metadata baked at build time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CommitInfo {
    /// Full 40-character SHA-1.
    pub sha: String,
    /// 8-character abbreviated SHA — convenience for humans.
    pub short: String,
    /// `git describe --tags --dirty` output, including any `-dirty` suffix.
    pub describe: String,
    /// `true` if the working tree had uncommitted changes when built.
    pub dirty: bool,
    /// Commit time (author date), whole seconds, UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_at: Option<Timestamp>,
    /// The branch the binary was built from, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl Sealed for CommitInfo {}

impl Unknowns for CommitInfo {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "sha", &self.sha);
        field(pointer, out, "short", &self.short);
        field(pointer, out, "describe", &self.describe);
        field(pointer, out, "dirty", &self.dirty);
        field(pointer, out, "committed_at", &self.committed_at);
        field(pointer, out, "branch", &self.branch);
    }
}

/// Which condition list decided a rule.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConditionList {
    /// The `when` conditions decided the rule.
    When,
    /// The `unless` conditions decided the rule.
    Unless,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ConditionList {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::When => "when",
            Self::Unless => "unless",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "when" => Self::When,
            "unless" => Self::Unless,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ConditionList {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ConditionList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConditionList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ConditionList {}

impl Unknowns for ConditionList {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// `ocx config history undo`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigHistoryUndoReport {
    /// What the run did.
    pub status: ConfigHistoryUndoStatus,
}

impl Sealed for ConfigHistoryUndoReport {}

impl Unknowns for ConfigHistoryUndoReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
    }
}

/// What `ocx config history undo` did.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConfigHistoryUndoStatus {
    /// The recorded move was forgotten.
    Undone,
    /// No move was recorded.
    Unchanged,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ConfigHistoryUndoStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Undone => "undone",
            Self::Unchanged => "unchanged",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "undone" => Self::Undone,
            "unchanged" => Self::Unchanged,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ConfigHistoryUndoStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ConfigHistoryUndoStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConfigHistoryUndoStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ConfigHistoryUndoStatus {}

impl Unknowns for ConfigHistoryUndoStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One document of the resolved chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigLayerOut {
    /// The document's repository reference.
    pub reference: String,
    /// Digest of the document's manifest.
    pub manifest_digest: Digest,
    /// The version annotation, when the document carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Signers that verified the document; absent when it is unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_identities: Option<Vec<String>>,
    /// The document or rule that pins this layer's version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_by: Option<String>,
    /// The first path from the seed through `extends` that reaches this layer.
    pub first_path: Vec<String>,
    /// Keys this layer sets that no signature covers.
    pub unverified_keys: Vec<String>,
}

impl Sealed for ConfigLayerOut {}

impl Unknowns for ConfigLayerOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "reference", &self.reference);
        field(pointer, out, "manifest_digest", &self.manifest_digest);
        field(pointer, out, "version", &self.version);
        field(pointer, out, "signer_identities", &self.signer_identities);
        field(pointer, out, "pinned_by", &self.pinned_by);
        field(pointer, out, "first_path", &self.first_path);
        field(pointer, out, "unverified_keys", &self.unverified_keys);
    }
}

/// Report of `ocx config setup`: the outcome of adopting the managed config.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigSetupData {
    /// The adoption outcome, in the entry shape `ocx self setup` reports.
    pub managed_config: ManagedConfigEntry,
}

impl Sealed for ConfigSetupData {}

impl Unknowns for ConfigSetupData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "managed_config", &self.managed_config);
    }
}

/// Where the active configuration comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConfigSourceKind {
    /// A legacy managed-config package snapshot.
    Legacy,
    /// A `config.v2` document chain.
    Chain,
    /// No managed tier.
    None,
    /// A chain is recorded but cannot apply (a stored document is missing or torn); `fallback` says
    /// why.
    Unusable,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ConfigSourceKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Legacy => "legacy",
            Self::Chain => "chain",
            Self::None => "none",
            Self::Unusable => "unusable",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "legacy" => Self::Legacy,
            "chain" => Self::Chain,
            "none" => Self::None,
            "unusable" => Self::Unusable,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ConfigSourceKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ConfigSourceKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConfigSourceKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ConfigSourceKind {}

impl Unknowns for ConfigSourceKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// CLI report for `ocx config test` — a candidate managed-config payload validated locally, plus
/// the configuration adopting it would produce.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigTestData {
    /// The candidate file this report describes.
    pub candidate: String,
    /// Always `true`: an invalid payload fails the command (exit 78) and produces no report.
    /// Carried so a JSON consumer reads the verdict from the document rather than inferring it from
    /// the exit code.
    pub valid: bool,
    /// Effective `\[registry\] default`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_registry: Option<String>,
    /// Effective `\[registries.<name>\]` keys, sorted.
    pub registries: Vec<String>,
    /// Effective `\[mirrors."<host>"\]` keys, sorted.
    pub mirrors: Vec<String>,
    /// Hosts this machine would contact over plain HTTP once the candidate is adopted, sorted —
    /// the candidate's own `\[registries.<name>\] insecure` entries unioned with this machine's
    /// `OCX_INSECURE_REGISTRIES`, less anything the system scope locked shut.
    pub plain_http: Vec<String>,
    /// Effective `\[patches\]` tier, defaults applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patches: Option<PatchesView>,
    /// The machine's `\[managed\]` tier posture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed: Option<ManagedView>,
    /// Dotted paths of keys the config schema ignores, sorted. Advisory: the loader ignores unknown
    /// keys by design, so these are equally typos and settings a newer OCX understands.
    pub unknown_keys: Vec<String>,
    /// The bases a `config.v2` candidate extends, bases first, each at the digest it resolves to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_layers: Option<Vec<ConfigTestLayer>>,
    /// Keys a `--legacy` candidate sets that older hosts ignore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored_keys: Option<Vec<IgnoredKey>>,
}

impl Sealed for ConfigTestData {}

impl Unknowns for ConfigTestData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "candidate", &self.candidate);
        field(pointer, out, "valid", &self.valid);
        field(pointer, out, "default_registry", &self.default_registry);
        field(pointer, out, "registries", &self.registries);
        field(pointer, out, "mirrors", &self.mirrors);
        field(pointer, out, "plain_http", &self.plain_http);
        field(pointer, out, "patches", &self.patches);
        field(pointer, out, "managed", &self.managed);
        field(pointer, out, "unknown_keys", &self.unknown_keys);
        field(pointer, out, "config_layers", &self.config_layers);
        field(pointer, out, "ignored_keys", &self.ignored_keys);
    }
}

/// One chain document a `config.v2` candidate resolves to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigTestLayer {
    /// The document's repository reference.
    pub reference: String,
    /// Digest of the document's manifest.
    pub manifest_digest: Digest,
}

impl Sealed for ConfigTestLayer {}

impl Unknowns for ConfigTestLayer {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "reference", &self.reference);
        field(pointer, out, "manifest_digest", &self.manifest_digest);
    }
}

/// CLI report for `ocx config update` — both the full-update path and the `--check` probe-only
/// path (mirrors `ocx self update --check`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigUpdateData {
    /// What the run found or did.
    pub status: ConfigUpdateStatus,
    /// The effective managed-config source (flag > env > seed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The local snapshot's manifest digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// When the snapshot was last fetched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<Timestamp>,
    /// The tier's refresh policy (`apply` / `notify` / `manual`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    /// Active kill switches (e.g. `OCX_NO_CONFIG_REFRESH`), by env-var name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kill_switches: Option<Vec<String>>,
    /// Whether the registry's current digest differs from the local snapshot; `false` unless a
    /// `--check` probe detected drift.
    pub drift: bool,
    /// The tag the local snapshot was fetched under (snapshot v2 bookkeeping — shows which
    /// floating/pinned tag the tier tracks).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The instant until which the background tick is paused (`ocx config update --pause`); absent
    /// when no pause is in force.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_ends_at: Option<Timestamp>,
    /// The version spec pinned alongside an in-force pause (`--pause <d> <VERSION>`); absent when
    /// the pause carries no pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_version: Option<String>,
    /// The successor a refresh found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor: Option<SuccessorOut>,
    /// One row per chain document after the refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_layers: Option<Vec<UpdateLayerOut>>,
    /// Whether any document is blocked (`false` outside `--check`), so a script needs no walk of
    /// `config_layers`.
    pub blocked: bool,
    /// One row per rule source, the `ocx patch sync` shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_sets: Option<Vec<RuleSetOut>>,
    /// The legacy-package refresh a `config.v2` host still runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_refresh: Option<LegacyRefreshOut>,
    /// When the chain was last refreshed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_refreshed_at: Option<Timestamp>,
    /// `--check` only: why the stored chain does not apply (a deleted document, a torn pointer);
    /// absent when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for ConfigUpdateData {}

impl Unknowns for ConfigUpdateData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "source", &self.source);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "fetched_at", &self.fetched_at);
        field(pointer, out, "refresh", &self.refresh);
        field(pointer, out, "kill_switches", &self.kill_switches);
        field(pointer, out, "drift", &self.drift);
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "pause_ends_at", &self.pause_ends_at);
        field(pointer, out, "pinned_version", &self.pinned_version);
        field(pointer, out, "successor", &self.successor);
        field(pointer, out, "config_layers", &self.config_layers);
        field(pointer, out, "blocked", &self.blocked);
        field(pointer, out, "rule_sets", &self.rule_sets);
        field(pointer, out, "legacy_refresh", &self.legacy_refresh);
        field(pointer, out, "last_refreshed_at", &self.last_refreshed_at);
        field(pointer, out, "message", &self.message);
    }
}

/// Top-level `status` of the `ocx config update` report.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConfigUpdateStatus {
    /// No managed-config tier is configured.
    NotConfigured,
    /// The registry was probed and its digest matches the local snapshot — verified current.
    /// Reported only when the probe actually ran.
    Unchanged,
    /// A new snapshot was fetched and persisted (full-update path only).
    Updated,
    /// A probe-only report (`--check`) that found work the plain run would do — no swap was
    /// attempted. A check that cannot be made is an error, never a status.
    WouldUpdate,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ConfigUpdateStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Unchanged => "unchanged",
            Self::Updated => "updated",
            Self::WouldUpdate => "would_update",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "not_configured" => Self::NotConfigured,
            "unchanged" => Self::Unchanged,
            "updated" => Self::Updated,
            "would_update" => Self::WouldUpdate,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ConfigUpdateStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ConfigUpdateStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConfigUpdateStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ConfigUpdateStatus {}

impl Unknowns for ConfigUpdateStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// `ocx config upgrade \[--check\]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigUpgradeReport {
    /// What the run found or did.
    pub status: ConfigUpgradeStatus,
    /// The root the host moved from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The successor root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Signers that verified the successor root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_identities: Option<Vec<String>>,
    /// Why the status is `blocked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The chain after the move.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_layers: Option<Vec<ConfigLayerOut>>,
}

impl Sealed for ConfigUpgradeReport {}

impl Unknowns for ConfigUpgradeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "from", &self.from);
        field(pointer, out, "to", &self.to);
        field(pointer, out, "signer_identities", &self.signer_identities);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "config_layers", &self.config_layers);
    }
}

/// What `ocx config upgrade` found or did.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ConfigUpgradeStatus {
    /// The host moved to the successor.
    Moved,
    /// `--check`: a successor is offered.
    WouldMove,
    /// No successor is named.
    NoSuccessor,
    /// Only candidates the running ocx cannot satisfy exist.
    Blocked,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ConfigUpgradeStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Moved => "moved",
            Self::WouldMove => "would_move",
            Self::NoSuccessor => "no_successor",
            Self::Blocked => "blocked",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "moved" => Self::Moved,
            "would_move" => Self::WouldMove,
            "no_successor" => Self::NoSuccessor,
            "blocked" => Self::Blocked,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ConfigUpgradeStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ConfigUpgradeStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConfigUpgradeStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ConfigUpgradeStatus {}

impl Unknowns for ConfigUpgradeStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// `ocx config why \[KEY\]`: where the configuration comes from and which layer decided each key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConfigWhyReport {
    /// Which managed tier shape supplies the configuration.
    pub source_kind: ConfigSourceKind,
    /// The managed seed reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<String>,
    /// The chain's root document reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Whether the host moved to a successor; `false` when no chain applies.
    pub moved: bool,
    /// Why the configuration fell back to an earlier tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The resolved chain, root first.
    pub config_layers: Vec<ConfigLayerOut>,
    /// Repositories reached by several paths that resolved to one digest.
    pub deduplicated_repositories: Vec<DeduplicatedOut>,
    /// Version pins that replaced another document's digest.
    pub pins: Vec<PinOut>,
    /// Every effective key and the layer that decided it.
    pub keys: Vec<KeyOut>,
    /// Every effective fact and its origin.
    pub facts: Vec<FactOut>,
    /// The rule sources the configuration names.
    pub patch_sources: Vec<PatchSourceOut>,
    /// Keys a chain document set that a host-local setting overrode.
    pub dropped_policies: Vec<DroppedPolicyOut>,
}

impl Sealed for ConfigWhyReport {}

impl Unknowns for ConfigWhyReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source_kind", &self.source_kind);
        field(pointer, out, "seed", &self.seed);
        field(pointer, out, "root", &self.root);
        field(pointer, out, "moved", &self.moved);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "config_layers", &self.config_layers);
        field(
            pointer,
            out,
            "deduplicated_repositories",
            &self.deduplicated_repositories,
        );
        field(pointer, out, "pins", &self.pins);
        field(pointer, out, "keys", &self.keys);
        field(pointer, out, "facts", &self.facts);
        field(pointer, out, "patch_sources", &self.patch_sources);
        field(pointer, out, "dropped_policies", &self.dropped_policies);
    }
}

/// Install/compose-gate conditions detected over the interface projection. Both arrays always
/// present; empty means the surface is realizable. Inspect stays a view, not a gate — exit 0
/// either way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ConflictsOut {
    /// Entry point names claimed by more than one package.
    pub entrypoints: Vec<EntrypointConflictOut>,
    /// Repositories resolved to more than one digest.
    pub repositories: Vec<RepositoryConflictOut>,
}

impl Sealed for ConflictsOut {}

impl Unknowns for ConflictsOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "entrypoints", &self.entrypoints);
        field(pointer, out, "repositories", &self.repositories);
    }
}

/// The version of every gated machine document, so a caller can refuse a command before running it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ContractVersions {
    /// The error document's `schema_version`.
    pub errors: i64,
    /// Each command's contract version, keyed by its path below `ocx`, space-separated.
    pub commands: BTreeMap<String, i64>,
    /// Each `--format json` root's `schema_version`, keyed by the root name the command grammar
    /// uses.
    pub reports: BTreeMap<String, i64>,
}

impl Sealed for ContractVersions {}

impl Unknowns for ContractVersions {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "errors", &self.errors);
        field(pointer, out, "commands", &self.commands);
        field(pointer, out, "reports", &self.reports);
    }
}

/// What became of one platform.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CopiedPlatformRow {
    /// The platform this manifest serves.
    pub platform: Platform,
    /// The leaf digest the target serves for this platform. For a `kept_not_in_source` row this is
    /// the digest it already had.
    pub digest: Digest,
    /// What became of this platform at the target: `added`, `unchanged`, `replaced` or
    /// `kept_not_in_source`. Typed, so the table renders prose.
    pub status: Disposition,
}

impl Sealed for CopiedPlatformRow {}

impl Unknowns for CopiedPlatformRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
    }
}

/// Result of `ocx package copy`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CopyReport {
    /// The source reference as given.
    pub source: String,
    /// The resolved target reference.
    pub target: String,
    /// `copied`, or `would_copy` under `--dry-run`.
    pub status: CopyStatus,
    /// One row per platform manifest the target offers after this copy, including any it already
    /// had that the source does not ship.
    pub manifests: Vec<CopiedPlatformRow>,
    /// Rolling tags written in addition to the target's own tag.
    pub rolling_tags_written: Vec<String>,
    /// Digest-named `__ocx.keep.<algorithm>-<hex>` tags written, one per distinct manifest.
    pub keep_tags_written: Vec<String>,
    /// Referrer manifests carried over — signatures, `SBOMs`, attestations.
    pub copied_referrer_count: i64,
    /// cosign `<algorithm>-<hex>.{sig,att,sbom}` sidecar tags carried over.
    pub copied_sidecar_count: i64,
    /// Sidecar tags the target already held under a different manifest, and this copy therefore
    /// refused to overwrite. Non-empty means exit 65.
    pub sidecar_conflicts: Vec<String>,
    /// Blob traffic, summed over every platform.
    pub blob_counts: BlobCounts,
    /// What became of the repository description; absent when `--with-description` was not passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_status: Option<DescriptionOutcome>,
}

impl Sealed for CopyReport {}

impl Unknowns for CopyReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source", &self.source);
        field(pointer, out, "target", &self.target);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "manifests", &self.manifests);
        field(pointer, out, "rolling_tags_written", &self.rolling_tags_written);
        field(pointer, out, "keep_tags_written", &self.keep_tags_written);
        field(pointer, out, "copied_referrer_count", &self.copied_referrer_count);
        field(pointer, out, "copied_sidecar_count", &self.copied_sidecar_count);
        field(pointer, out, "sidecar_conflicts", &self.sidecar_conflicts);
        field(pointer, out, "blob_counts", &self.blob_counts);
        field(pointer, out, "description_status", &self.description_status);
    }
}

/// Whether this run copied or only would copy.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CopyStatus {
    /// The copy was written to the target.
    Copied,
    /// `--dry-run`: the copy was planned and nothing was written.
    WouldCopy,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CopyStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Copied => "copied",
            Self::WouldCopy => "would_copy",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "copied" => Self::Copied,
            "would_copy" => Self::WouldCopy,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CopyStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CopyStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CopyStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CopyStatus {}

impl Unknowns for CopyStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The API credential's kind.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CredentialKind {
    /// The credential is this environment's own `CI_JOB_TOKEN`.
    JobToken,
    /// A credential ocx holds but cannot classify further.
    Token,
    /// The ladder resolved nothing — the unauthenticated `--output` path.
    None,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl CredentialKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::JobToken => "job_token",
            Self::Token => "token",
            Self::None => "none",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "job_token" => Self::JobToken,
            "token" => Self::Token,
            "none" => Self::None,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for CredentialKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for CredentialKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CredentialKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for CredentialKind {}

impl Unknowns for CredentialKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The condition that decided a rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DecidingOut {
    /// The condition list that decided.
    pub list: ConditionList,
    /// Zero-based position of the deciding condition in its list.
    pub position: i64,
}

impl Sealed for DecidingOut {}

impl Unknowns for DecidingOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "list", &self.list);
        field(pointer, out, "position", &self.position);
    }
}

/// A repository reached by several paths that resolved to one digest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DeduplicatedOut {
    /// `registry/repository` reached by several paths.
    pub repository: String,
    /// The one digest every path resolved to.
    pub digest: Digest,
    /// Every path from the seed to the repository.
    pub paths: Vec<Vec<String>>,
}

impl Sealed for DeduplicatedOut {}

impl Unknowns for DeduplicatedOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "repository", &self.repository);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "paths", &self.paths);
    }
}

/// Ordered list of package dependencies; array position is the environment import order.
pub type Dependencies = Vec<Dependency>;

/// Why view: all paths from roots to a target dependency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DependenciesTrace {
    /// Every path from a requested root to the target.
    pub items: Vec<TracePath>,
    /// Why no path was found; present only when `items` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for DependenciesTrace {}

impl Unknowns for DependenciesTrace {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "message", &self.message);
    }
}

/// A pinned dependency descriptor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Dependency {
    /// Fully qualified pinned identifier with required explicit registry and digest. The tag
    /// portion is advisory (for update tooling) — only the digest is used for resolution.
    pub identifier: PinnedPackageRef,
    /// Controls how this dependency's environment variables propagate. Default: `sealed` — no env
    /// contribution. One of four levels: `sealed`, `private`, `public`, `interface`.
    pub visibility: Visibility,
    /// Optional name for this dependency used in `${deps.NAME.installPath}` interpolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DependencyName>,
}

impl Sealed for Dependency {}

impl Unknowns for Dependency {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "visibility", &self.visibility);
        field(pointer, out, "name", &self.name);
    }
}

/// Interpolation name for this dependency. Must match `^\[a-z0-9\]\[a-z0-9_-\]*$` (max 64 chars).
pub type DependencyName = String;

/// A node in the dependency tree (for tree view output).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DependencyNode {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// Whether this package already appeared earlier in the tree; its dependencies are listed
    /// there.
    pub repeated: bool,
    /// The visibility the parent declared for this edge, not the propagated result; absent on a
    /// root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// This package's own dependencies.
    pub dependencies: Vec<DependencyNode>,
}

impl Sealed for DependencyNode {}

impl Unknowns for DependencyNode {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "repeated", &self.repeated);
        field(pointer, out, "visibility", &self.visibility);
        field(pointer, out, "dependencies", &self.dependencies);
    }
}

/// Tree view of the dependency graph (default output).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DependencyTree {
    /// One tree per requested package, in request order.
    pub items: Vec<DependencyNode>,
}

impl Sealed for DependencyTree {}

impl Unknowns for DependencyTree {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// What became of the repository description.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DescriptionOutcome {
    /// Pulled from the source and pushed to the target.
    Copied,
    /// The source publishes none, so there was nothing to copy. Not a failure: a description is
    /// repository-level prose and legitimately absent.
    Absent,
    /// `--dry-run` was in force, so the description was not read or written.
    WouldCopy,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl DescriptionOutcome {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Copied => "copied",
            Self::Absent => "absent",
            Self::WouldCopy => "would_copy",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "copied" => Self::Copied,
            "absent" => Self::Absent,
            "would_copy" => Self::WouldCopy,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for DescriptionOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for DescriptionOutcome {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DescriptionOutcome {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for DescriptionOutcome {}

impl Unknowns for DescriptionOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// OCI content-addressed digest (e.g. 'sha256:abcdef...').
pub type Digest = String;

/// Where a signature referrer was discovered.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiscoveryMethod {
    /// `GET /v2/<name>/referrers/<digest>` — the OCI 1.1 Referrers API.
    ReferrersApi,
    /// The `sha256-<hex>` fallback referrers index a registry without the Referrers API gets
    /// instead.
    FallbackTag,
    /// The cosign `sha256-<hex>.sig` / `.att` / `.sbom` sidecar tag.
    SidecarTag,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl DiscoveryMethod {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::ReferrersApi => "referrers_api",
            Self::FallbackTag => "fallback_tag",
            Self::SidecarTag => "sidecar_tag",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "referrers_api" => Self::ReferrersApi,
            "fallback_tag" => Self::FallbackTag,
            "sidecar_tag" => Self::SidecarTag,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for DiscoveryMethod {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for DiscoveryMethod {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DiscoveryMethod {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for DiscoveryMethod {}

impl Unknowns for DiscoveryMethod {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What became of one platform at the target.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Disposition {
    /// The target's index had no entry for this platform.
    Added,
    /// The target already pointed at this exact digest — nothing to do.
    Unchanged,
    /// The target pointed at a different digest for this platform.
    Replaced,
    /// The target offers this platform and the source does not, so the merge leaves it alone.
    KeptNotInSource,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Disposition {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Added => "added",
            Self::Unchanged => "unchanged",
            Self::Replaced => "replaced",
            Self::KeptNotInSource => "kept_not_in_source",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "added" => Self::Added,
            "unchanged" => Self::Unchanged,
            "replaced" => Self::Replaced,
            "kept_not_in_source" => Self::KeptNotInSource,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Disposition {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Disposition {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Disposition {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Disposition {}

impl Unknowns for Disposition {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A key a chain document set that a host-local setting overrode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DroppedPolicyOut {
    /// The overridden config key, e.g. `registries.<name>.signatures`.
    pub key: String,
    /// The layer reference that set the key.
    pub set_by: String,
}

impl Sealed for DroppedPolicyOut {}

impl Unknowns for DroppedPolicyOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "set_by", &self.set_by);
    }
}

/// A single dry-run preview row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DryRunEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// Whether the tool is already in the store or would be pulled.
    pub status: PullStatus,
    /// The package root; absent when nothing is materialized yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Sealed for DryRunEntry {}

impl Unknowns for DryRunEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "path", &self.path);
    }
}

/// Origin of a resolved environment variable entry, shown under `--show-patches`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum EntrySource {
    /// Declared by the package itself.
    Package,
    /// Contributed by a companion patch overlay.
    Patch {
        /// The descriptor rule glob that admitted the companion for the base.
        rule: String,
        /// The identifier of the companion that produced the entry.
        companion: String,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for EntrySource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Package => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "package")?;
                object.end()
            }
            Self::Patch {
                rule: field_0,
                companion: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "patch")?;
                object.serialize_entry("rule", field_0)?;
                object.serialize_entry("companion", field_1)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for EntrySource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "package" => Ok(Self::Package),
            "patch" => {
                #[derive(Deserialize)]
                struct Fields {
                    rule: String,
                    companion: String,
                }
                let fields = payload::<Fields, D::Error>("patch", value)?;
                Ok(Self::Patch {
                    rule: fields.rule,
                    companion: fields.companion,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for EntrySource {}

impl Unknowns for EntrySource {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Package => {}
            Self::Patch {
                rule: field_0,
                companion: field_1,
            } => {
                field(pointer, out, "rule", field_0);
                field(pointer, out, "companion", field_1);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// A single named entry point for a package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Entrypoint {
    /// Dispatch target resolved on the composed `PATH`, when it differs from the invocable name.
    /// Absent means the entry point name *is* the command (the common case): a package may expose
    /// `hello` while dispatching a differently named binary such as `hello-bin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<EntrypointName>,
    /// Fixed leading arguments the generated launcher prepends before the user's own arguments.
    /// Each element may carry `${self.installPath}` — or its alias `${installPath}` —
    /// optionally suffixed `:native` or `:posix`; `${deps.*}` and `${self.env.*}` are NOT permitted
    /// here, and every other `${...}` is rejected (write `$${` for a literal `${`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
}

impl Sealed for Entrypoint {}

impl Unknowns for Entrypoint {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "command", &self.command);
        field(pointer, out, "args", &self.args);
    }
}

/// Two or more interface-admitted closure nodes declare the same entry point name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EntrypointConflictOut {
    /// The contested entry point name.
    pub name: String,
    /// Every package claiming it.
    pub packages: Vec<String>,
}

impl Sealed for EntrypointConflictOut {}

impl Unknowns for EntrypointConflictOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "packages", &self.packages);
    }
}

/// Entry point name for invocation by users. Must match `^\[a-z0-9\]\[a-z0-9_-\]*$` and be at most
/// 64 characters.
pub type EntrypointName = String;

/// Map of entry point names to entry point definitions. Each key is the user-invokable command
/// name; the value object carries an optional `command` field naming the binary the generated
/// launcher dispatches to when it differs from the invokable name (omit it and the name is
/// dispatched directly).
pub type Entrypoints = BTreeMap<String, Entrypoint>;

/// A package's declared environment variables, in declaration order.
pub type Env = Vec<Var>;

/// A single resolved environment variable entry, tagged with its modifier kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EnvEntry {
    /// The environment variable name.
    pub key: String,
    /// The resolved value this entry contributes.
    pub value: String,
    /// How the value combines with the variable's existing value.
    pub kind: ModifierKind,
    /// The separator a `list` entry folds with; absent on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// The package that declared this row; absent for project `\[env\]` and `--env` rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Origin annotation under `--show-patches`: absent for a package-native entry, the patch
    /// provenance object for a companion overlay entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

impl Sealed for EnvEntry {}

impl Unknowns for EnvEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "value", &self.value);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "separator", &self.separator);
        field(pointer, out, "package", &self.package);
        field(pointer, out, "source", &self.source);
    }
}

/// The decoded `__OCX_ENV_STATE`: what a parent handed this process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EnvStateReport {
    /// Whether the value is unset, readable or unreadable.
    pub status: EnvStateStatus,
    /// The major version this ocx reads.
    pub major: i64,
    /// The minor version the state was written with; present when readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minor: Option<i64>,
    /// The major the header carries; present when unreadable and the header parsed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_major: Option<i64>,
    /// The narrowings the header carries; present when readable or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narrowing: Option<Vec<NarrowingName>>,
    /// The `OCX_HOME` the header carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx_home: Option<AbsolutePath>,
    /// What was dropped to fit the size cap; omitted when nothing was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncation: Option<TruncationReport>,
    /// The inherited settings that are set; present when readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<PolicyReport>,
    /// The set settings that relax a protection, plus `ocx_home`, sorted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relaxing_policy: Option<Vec<String>>,
    /// Whether a shell instance claimed the session; the token itself is not published.
    pub session_claimed: bool,
    /// Scopes an outer frame composed, oldest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited_scopes: Option<Vec<ScopeReport>>,
    /// What was applied, oldest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<Vec<AppliedReport>>,
    /// Counts of the records launchers replay; zero when the state is absent or unreadable.
    pub replay_counts: ReplayCounts,
    /// What the writing invocation selected; present when readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<SelectionReport>,
}

impl Sealed for EnvStateReport {}

impl Unknowns for EnvStateReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "major", &self.major);
        field(pointer, out, "minor", &self.minor);
        field(pointer, out, "found_major", &self.found_major);
        field(pointer, out, "narrowing", &self.narrowing);
        field(pointer, out, "ocx_home", &self.ocx_home);
        field(pointer, out, "truncation", &self.truncation);
        field(pointer, out, "policy", &self.policy);
        field(pointer, out, "relaxing_policy", &self.relaxing_policy);
        field(pointer, out, "session_claimed", &self.session_claimed);
        field(pointer, out, "inherited_scopes", &self.inherited_scopes);
        field(pointer, out, "applied", &self.applied);
        field(pointer, out, "replay_counts", &self.replay_counts);
        field(pointer, out, "selection", &self.selection);
    }
}

/// Whether `__OCX_ENV_STATE` is set, and whether it could be read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EnvStateStatus {
    /// The variable is unset or empty.
    Absent,
    /// The value decoded; its fields follow.
    Readable,
    /// The value is set and could not be read; only the header fields follow.
    Unreadable,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl EnvStateStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Absent => "absent",
            Self::Readable => "readable",
            Self::Unreadable => "unreadable",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "absent" => Self::Absent,
            "readable" => Self::Readable,
            "unreadable" => Self::Unreadable,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for EnvStateStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for EnvStateStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for EnvStateStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for EnvStateStatus {}

impl Unknowns for EnvStateStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One declared environment value, normalized: `kind` and `value` are always emitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EnvValueOut {
    /// How the value combines with the variable's existing value.
    pub kind: ModifierKind,
    /// The declared separator for a `list`-typed value. `None` for every other kind, and for a
    /// `list` that declared none — the project surface may omit it, and what the omission
    /// inherits is decided at compose time, which status does not do. Skipped in JSON when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// Verbatim as written: a relative `path` value stays relative. `ocx inspect` and `ocx env`
    /// resolve it against the project root.
    pub value: String,
}

impl Sealed for EnvValueOut {}

impl Unknowns for EnvValueOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "separator", &self.separator);
        field(pointer, out, "value", &self.value);
    }
}

/// One env key exposed on the interface surface, attributed to the package that declares it, with
/// the author's value text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EnvVarAttribution {
    /// The environment variable name.
    pub key: String,
    /// How the value combines with the variable's existing value.
    pub kind: ModifierKind,
    /// The declared separator for a `list`-kind entry; `None` for every other kind. Skipped in JSON
    /// when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// The declaring package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The author's value text, `${…}` keys unexpanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl Sealed for EnvVarAttribution {}

impl Unknowns for EnvVarAttribution {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "separator", &self.separator);
        field(pointer, out, "package", &self.package);
        field(pointer, out, "value", &self.value);
    }
}

/// Resolved environment variables for one or more packages, in declaration order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EnvVars {
    /// The resolved entries, in application order.
    pub items: Vec<EnvEntry>,
    /// Admitted `binaries` claims, attributed to their packages.
    pub binaries: Vec<BinaryAttribution>,
    /// Admitted `entrypoints` claims, attributed to their packages.
    pub entrypoints: Vec<BinaryAttribution>,
    /// Admitted integration payloads, one per (package, namespace) pair.
    pub integrations: Vec<IntegrationAttribution>,
    /// Advisories raised for the **deferred** packages in this composition — always present,
    /// empty whenever nothing was deferred. Warning-only.
    pub advisories: Vec<LazyAdvisoryReport>,
}

impl Sealed for EnvVars {}

impl Unknowns for EnvVars {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "binaries", &self.binaries);
        field(pointer, out, "entrypoints", &self.entrypoints);
        field(pointer, out, "integrations", &self.integrations);
        field(pointer, out, "advisories", &self.advisories);
    }
}

/// The `error` object of an error document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErrorBody {
    /// Coarse error category.
    pub kind: ErrorCategory,
    /// The specific error within its category (e.g., `"oidc_token_rejected"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<ErrorDetail>,
    /// Full user-facing message.
    pub message: String,
    /// Whether the same command may succeed if run again unchanged.
    pub retryable: bool,
    /// The packages the failure is about; always emitted, possibly empty.
    pub context: ErrorContext,
}

impl Sealed for ErrorBody {}

impl Unknowns for ErrorBody {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "detail", &self.detail);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "retryable", &self.retryable);
        field(pointer, out, "context", &self.context);
    }
}

/// The coarse class of an error.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCategory {
    /// The command line is invalid
    UsageError,
    /// Configuration is invalid or incomplete
    ConfigError,
    /// Input data is malformed or fails verification
    DataError,
    /// Authentication failed or credentials are missing
    AuthError,
    /// The operation was refused: a permission or a local policy
    PermissionDenied,
    /// A named package, tag, file or resource does not exist
    NotFound,
    /// A required service is unavailable and rerunning will not help
    Unavailable,
    /// A transient failure; the same command may succeed on retry
    TempFail,
    /// The operation as requested is not supported or not enabled by this registry, forge or build;
    /// retrying will not help
    Unsupported,
    /// A filesystem read or write failed
    IoError,
    /// A failure with no more specific category
    Internal,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ErrorCategory {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::UsageError => "usage_error",
            Self::ConfigError => "config_error",
            Self::DataError => "data_error",
            Self::AuthError => "auth_error",
            Self::PermissionDenied => "permission_denied",
            Self::NotFound => "not_found",
            Self::Unavailable => "unavailable",
            Self::TempFail => "temp_fail",
            Self::Unsupported => "unsupported",
            Self::IoError => "io_error",
            Self::Internal => "internal",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "usage_error" => Self::UsageError,
            "config_error" => Self::ConfigError,
            "data_error" => Self::DataError,
            "auth_error" => Self::AuthError,
            "permission_denied" => Self::PermissionDenied,
            "not_found" => Self::NotFound,
            "unavailable" => Self::Unavailable,
            "temp_fail" => Self::TempFail,
            "unsupported" => Self::Unsupported,
            "io_error" => Self::IoError,
            "internal" => Self::Internal,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ErrorCategory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ErrorCategory {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorCategory {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ErrorCategory {}

impl Unknowns for ErrorCategory {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The packages an error is about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErrorContext {
    /// The package a sign or verify failure is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<PackageRef>,
    /// The package a copy failure reads from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PackageRef>,
    /// The repository a copy failure writes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PackageRef>,
}

impl Sealed for ErrorContext {}

impl Unknowns for ErrorContext {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "source", &self.source);
        field(pointer, out, "target", &self.target);
    }
}

/// The specific error within its class.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorDetail {
    /// Shell activation failed with an unclassified cause
    ActivationFailed,
    /// A libc-agnostic platform ships a binary that needs a libc
    AgnosticPlatformLibcClaim,
    /// Both `extra_ca_certs` and `extra_ca_certs_pem` are declared
    AmbiguousExtraCaCerts,
    /// ocx.lock pins several platforms this host could run, none preferred
    AmbiguousHostPlatformManifest,
    /// The payload declares both `trusted_root` and `trusted_root_json`
    AmbiguousTrustRoot,
    /// Announcing failed with an unclassified cause
    AnnounceFailed,
    /// A dependency pinned as `any` is not published for any platform
    AnyPinNotAdvertisedAsAny,
    /// Verifying an `any` pin's provenance failed with an unclassified cause
    AnyPinProvenanceUnavailable,
    /// Two archive entry names differ only in case and the file system ignores case
    ArchiveEntryCaseCollision,
    /// An archive entry path escapes the extraction root
    ArchiveEntryEscape,
    /// The archive extracted no entries
    ArchiveExtractedNoEntries,
    /// Extraction exceeded the decompressed-size cap
    ArchiveExtractionCapExceeded,
    /// An archive entry uses the unsupported GNU sparse format
    ArchiveGnuSparseUnsupported,
    /// An archive hard link does not resolve inside the extraction root
    ArchiveHardLinkEscape,
    /// An internal archive operation failed
    ArchiveInternal,
    /// Reading or writing an archive entry failed
    ArchiveIo,
    /// An archive symlink points outside the extraction root
    ArchiveSymlinkEscape,
    /// The tar stream is malformed
    ArchiveTarInvalid,
    /// The archive format is not supported
    ArchiveUnsupportedFormat,
    /// The zip archive is malformed
    ArchiveZipInvalid,
    /// The reference holds a config or rule document, not a package; use `ocx config` or `ocx
    /// patch`
    ArtifactNotAPackage,
    /// The attestations together exceed the total size limit
    AttestationBudgetExhausted,
    /// No verified attestation matches the requested predicate type
    AttestationNotFound,
    /// The attestation statement exceeds its size limit
    AttestationPayloadTooLarge,
    /// The attestation envelope exceeds its size limit
    AttestationTooLarge,
    /// An environment variable the authentication type needs is not set
    AuthEnvMissing,
    /// Scanning for interface binaries failed with an unclassified cause
    BinScanFailed,
    /// This host cannot scan for the target platform's executables
    BinScanUnsupportedHost,
    /// A binding with this name already exists
    BindingAlreadyExists,
    /// A binding exists in several groups and no group was named
    BindingAmbiguous,
    /// A group binding's from reference is malformed or has no target
    BindingFromInvalid,
    /// The named binding does not exist in ocx.toml
    BindingNotFound,
    /// The named binding is declared in no selected group
    BindingNotSelected,
    /// A binding's platforms list holds an invalid platform filter
    BindingPlatformInvalid,
    /// A binding's value is not a string or a well-formed table
    BindingTableInvalid,
    /// A binding's value is not a valid identifier
    BindingValueInvalid,
    /// A binding's identifier names no registry
    BindingValueMissingRegistry,
    /// Reading or writing a blob directory failed
    BlobDirIo,
    /// A --blob-dir path does not exist or is not a directory
    BlobDirNotFound,
    /// The registry has no such blob
    BlobNotFound,
    /// The acting identity is a bot account
    BotIdentity,
    /// No build receipt exists beside the bundle
    BuildReceiptNotFound,
    /// The provenance builder does not match the pinned builder
    BuilderMismatch,
    /// The signature bundle could not be parsed
    BundleParseFailed,
    /// The directory is not a cache that may be pruned
    CacheDirRefused,
    /// No permission to remove or list a cache entry
    CacheEntryDenied,
    /// A cache entry could not be removed or listed
    CacheEntryIo,
    /// A \[cache\] limit in a config file cannot be used
    CacheLimitInvalid,
    /// No permission to lock the cache
    CacheLockDenied,
    /// The cache could not be locked
    CacheLockIo,
    /// No cache directory is set; set \[cache\] dir, `OCX_CACHE_DIR` or --cache-dir
    CacheNotConfigured,
    /// Another prune holds the lock of the cache
    CachePruneLocked,
    /// The cache is not pruned because \[cache\] `read_only` is set
    CacheReadOnly,
    /// The examination cap was reached with candidates unexamined and none passing
    CandidateLimitExhausted,
    /// The index source serves no catalog document
    CatalogDocumentAbsent,
    /// The certificate chain does not verify against the trust root
    CertChainInvalid,
    /// The log entry time falls outside the certificate validity window
    CertificateValidityWindow,
    /// Writing the CI export stream failed
    CiExportWrite,
    /// A CI environment variable the export needs is not set
    CiMissingEnv,
    /// Writing a CI output file failed
    CiOutputFileWrite,
    /// A registry operation failed with an unclassified cause
    ClientInternal,
    /// Reading or writing a local file during a registry operation failed
    ClientIo,
    /// A registry document could not be serialized or parsed
    ClientSerialization,
    /// The command resolves to a file that is not executable
    CommandNotExecutable,
    /// The command does not resolve in the composed environment
    CommandNotFound,
    /// The command resolves to a toolchain launcher that would re-enter itself
    CommandTrampolineRefused,
    /// The announce would drop tags the index already committed
    CommittedTagsDropped,
    /// Creating compressed output failed
    CompressionCreate,
    /// The format can be extracted but not written
    CompressionDecodeOnly,
    /// The compression engine failed to initialize
    CompressionEngineInit,
    /// A compression stream failed to read or write
    CompressionIo,
    /// Opening a file for decompression failed
    CompressionOpen,
    /// The compression algorithm could not be determined
    CompressionUnknownFormat,
    /// The config chain has a version conflict, a cycle or exceeds a cap; fix the chain so every
    /// layer is unique and acyclic
    ConfigChainConflict,
    /// A config document is not valid TOML or breaks the document rules; fix the document and retry
    ConfigDocumentInvalid,
    /// Reading or writing the config file being edited failed
    ConfigEditIo,
    /// Another process holds the lock on the config file being edited
    ConfigEditLocked,
    /// The config file being edited has a shape the edit cannot apply to
    ConfigEditMalformed,
    /// The config file being edited does not parse as TOML
    ConfigEditParse,
    /// The config file being edited exceeds the allowed size
    ConfigEditTooLarge,
    /// An explicitly named config or project file does not exist
    ConfigFileNotFound,
    /// A config file exceeds the allowed size
    ConfigFileTooLarge,
    /// Reading a config file failed
    ConfigIo,
    /// A path list holds more entries than the limit
    ConfigListTooLong,
    /// A config file does not parse
    ConfigParse,
    /// A config path contains the `OCX_CONFIG` list separator
    ConfigPathContainsSeparator,
    /// A config path key starts with a '~' that cannot expand; write the path out in full
    ConfigPathUnexpandable,
    /// The config carries a notice and --deny-notices is set; remove the notice or the flag
    ConfigPushNoticeDenied,
    /// A platform was given for a config document; drop it or push with --legacy
    ConfigPushPlatformRequiresLegacy,
    /// A config document requires a newer OCX; upgrade OCX
    ConfigRequiresNewerOcx,
    /// The credential helper failed to supply credentials
    CredentialHelperFailed,
    /// The credential helper answered with invalid JSON
    CredentialHelperInvalidJson,
    /// The credential helper is not installed, and an OCX started by a credential helper never
    /// downloads
    CredentialHelperNotInstalled,
    /// The configured credential helper is not on PATH
    CredentialHelperNotOnPath,
    /// The credential helper did not answer in time
    CredentialHelperTimeout,
    /// The credential helper resolves to an unsafe path
    CredentialHelperUnsafePath,
    /// The registry credential lookup was cancelled before it finished
    CredentialLookupAborted,
    /// Writing the credential store failed
    CredentialStoreWrite,
    /// A declared binary is not executable
    DeclaredBinaryNotExecutable,
    /// A layer decompressed past the size cap
    DecompressionCapExceeded,
    /// A tag delete names no single tag, or also names a digest
    DeleteNeedsTag,
    /// Several of a dependency's platforms match the target equally
    DependencyAmbiguousPlatform,
    /// Dependencies pin conflicting versions of one repository
    DependencyConflict,
    /// A package declares its dependencies invalidly
    DependencyDeclarationInvalid,
    /// A pinned dependency manifest is not in the registry
    DependencyManifestNotFound,
    /// A dependency is published for no platform compatible with the target
    DependencyNoCompatiblePlatform,
    /// A dependency is not in the selected index
    DependencyNotFound,
    /// Resolving a dependency pin failed with an unclassified cause
    DependencyPinResolutionFailed,
    /// Verifying a dependency pin failed with an unclassified cause
    DependencyPinVerificationFailed,
    /// A dependency is pinned to an image index rather than a platform manifest
    DependencyPinnedToImageIndex,
    /// Routing a dependency through the index failed with an unclassified cause
    DependencyRoutingFailed,
    /// Setting up a dependency failed with an unclassified cause
    DependencySetupFailed,
    /// The package description vanished between two reads
    DescDisappeared,
    /// Inspecting the destination directory failed
    DestinationCheckIo,
    /// The destination exists and is not a directory
    DestinationNotADirectory,
    /// The destination directory is not empty
    DestinationNotEmpty,
    /// A destination path resolves through a symlink
    DestinationThroughSymlink,
    /// Downloaded content does not hash to its expected digest; retry the download, or check the
    /// registry content
    DigestMismatch,
    /// An `any` package pins a dependency by a platform-specific digest
    DirectDigestPinInAnyTarget,
    /// A stored dispatch object does not hash to its claimed digest
    DispatchObjectDigestMismatch,
    /// Reading Docker credentials failed
    DockerCredentialRetrieval,
    /// A reference does not hold the expected document artifact; check the reference or run `ocx
    /// config setup`
    DocumentArtifactUnexpected,
    /// A config layer or rule source is not in the registry; check the tag or digest
    DocumentNotFound,
    /// A document tag starts with the reserved `__ocx.` prefix; pick another tag
    DocumentPushTagInvalid,
    /// A document tag already holds another kind of artifact; push to a new tag
    DocumentPushTagKindConflict,
    /// The registry refuses to overwrite an existing tag; push a new version, or move the rolling
    /// tags with the registry's own tooling and re-run the push
    DocumentPushTagOverwriteRefused,
    /// A document needs a signature from a signer a policy allows; sign it or add a policy
    DocumentSignatureRequired,
    /// A document artifact exceeds its size or annotation cap; use a smaller document
    DocumentTooLarge,
    /// A binding is defined in more than one selected group
    DuplicateBindingAcrossGroups,
    /// The same owner was supplied twice
    DuplicateOwner,
    /// ocx.lock lists the same platform twice for one binding
    DuplicatePlatformKey,
    /// A group filter names an empty group
    EmptyGroupFilter,
    /// A push names no target platform
    EmptyPushSet,
    /// An endpoint host does not resolve
    EndpointUnresolvable,
    /// Two packages declare the same entry point name
    EntryPointCollision,
    /// An .envrc already exists and --force was not given
    EnvrcExists,
    /// An export directory or archive is not valid
    ExportDirInvalid,
    /// The export directory lacks something that was asked for
    ExportNotFound,
    /// A digest identifier needs exactly one platform to export
    ExportPlatformRequired,
    /// The extra CA bundle the payload names is not usable
    ExtraCaCertsInvalid,
    /// The extra CA bundle is not UTF-8 and cannot be persisted
    ExtraCaCertsNotUtf8,
    /// The extra CA bundle inlined in the payload is not usable
    ExtraCaCertsPemInvalid,
    /// Reading the extra CA bundle the payload names failed
    ExtraCaCertsReadFailed,
    /// The extra CA bundle file holds no usable certificate
    ExtraCaFileInvalid,
    /// The extra CA bundle file exceeds the allowed size
    ExtraCaFileTooLarge,
    /// The extra CA bundle cannot be read
    ExtraCaUnreadable,
    /// The configured extra CA bundle value holds no usable certificate
    ExtraCaValueInvalid,
    /// The configured extra CA bundle value exceeds the allowed size
    ExtraCaValueTooLarge,
    /// The package needs a platform feature this host lacks
    FeatureMismatch,
    /// Reading or writing an internal file failed
    FileIo,
    /// The rewritten registry resolves into a forbidden address range
    ForbiddenRegistryTarget,
    /// The forge rejected the request's credentials
    ForgeAuthFailed,
    /// The forge or project lacks a capability the transport needs
    ForgeCapabilityUnavailable,
    /// The forge HTTP client could not be built
    ForgeClientBuild,
    /// A forge write found no API credential to authenticate with
    ForgeCredentialMissing,
    /// A forge response could not be decoded
    ForgeDecode,
    /// A forge operation failed with an unclassified cause
    ForgeFailed,
    /// The forge kind of a self-hosted host is unknown; name it explicitly
    ForgeKindUnknown,
    /// A forge response lacks a required field
    ForgeMissingField,
    /// The push was not a fast-forward; another writer moved the branch
    ForgeNonFastForward,
    /// A proxy refused the forge request's tunnel for want of credentials
    ForgeProxyAuthFailed,
    /// The publishing project is not on the index project's job-token allowlist
    ForgePublisherNotAllowlisted,
    /// The credential may not push to the repository
    ForgePushAccessDenied,
    /// The forge refused the push
    ForgePushRefused,
    /// A forge request body could not be encoded
    ForgeRequestEncode,
    /// No forge was supplied to read the committed root document through
    ForgeRequired,
    /// The branch moved since it was read
    ForgeStaleLease,
    /// The forge answered with an unexpected HTTP status
    ForgeStatus,
    /// The forge answered with a status a retry may clear
    ForgeTransient,
    /// The forge could not be reached
    ForgeTransportFailed,
    /// The selected transport does not support this operation
    ForgeTransportOperationUnsupported,
    /// Reaching the forge failed in a way a retry may clear
    ForgeTransportTransient,
    /// The forge does not support the selected transport
    ForgeTransportUnsupported,
    /// The forge answered with a server error
    ForgeUnavailable,
    /// The fork's branch cannot reach the upstream base
    ForkBaseUnreachable,
    /// A fork response lacks a required field
    ForkFieldMissing,
    /// The fork lives on another host than the index
    ForkHostMismatch,
    /// The fork did not become ready in time
    ForkNotReady,
    /// The fork is owned by another account than expected
    ForkOwnerMismatch,
    /// The fork reports no parent
    ForkParentAbsent,
    /// The fork's parent is not the expected upstream
    ForkParentMismatch,
    /// The verb discovers new digests, which frozen mode forbids
    FrozenRefused,
    /// The certificate authority rejected the signing request
    FulcioBadRequest,
    /// The certificate authority is unreachable or overloaded
    FulcioUnavailable,
    /// A git command failed
    GitCommandFailed,
    /// A git push failed for an unrecognised reason
    GitPushFailed,
    /// The git executable the transport needs is unavailable
    GitUnavailable,
    /// A group table holds a binding outside its tools table
    GroupHoldsDirectBinding,
    /// A registry host could not be resolved
    HostResolutionFailed,
    /// The certificate identity does not match the required signer
    IdentityMismatch,
    /// The identity token file is readable by group or other
    IdentityTokenFilePermissive,
    /// The source names an image index by digest, which cannot merge into the target
    ImageIndexNamedByDigest,
    /// The index catalog's validity window has ended
    IndexCatalogExpired,
    /// The index catalog is older than one already verified
    IndexCatalogRollback,
    /// The signed index catalog cannot be checked through a registry mirror, so `index_signature`
    /// enforce has nothing to check
    IndexCatalogThroughMirror,
    /// A dispatch object does not hash to the digest its root claims
    IndexDispatchDigestMismatch,
    /// An index request failed
    IndexHttpFailed,
    /// An index request failed in a way a retry may clear
    IndexHttpTransient,
    /// The registry has no manifest for a tag the index update walked
    IndexManifestNotFound,
    /// The signed catalog lists no entry for the package
    IndexPackageNotInCatalog,
    /// A local index path is invalid
    IndexPathInvalid,
    /// A proxy refused the index request's tunnel for want of credentials
    IndexProxyAuthFailed,
    /// The index catalog is not signed by a signer that `index_publishers` lists
    IndexPublisherMismatch,
    /// An `index_publishers` entry is malformed
    IndexPublishersInvalid,
    /// Index signature enforcement is on with no publishers to check against
    IndexPublishersMissing,
    /// No index publisher entry is of a kind this build understands
    IndexPublishersUnrecognized,
    /// A local policy refused resolving through the index
    IndexResolutionBlocked,
    /// An index document could not be serialized
    IndexSerialization,
    /// The index catalog's signature does not verify
    IndexSignatureInvalid,
    /// The index serves no signature for its catalog
    IndexSignatureNotFound,
    /// A shared index operation failed with an unclassified cause
    IndexSingleflightFailed,
    /// An index source failed with an unclassified cause
    IndexSourceFailed,
    /// The registry is not a published index source, so it has no catalog to regenerate
    IndexSourceNotPublished,
    /// The index catalog signature could not be checked: no trust root
    IndexTrustRootUnavailable,
    /// An integration key is invalid
    IntegrationKeyInvalid,
    /// An integrations payload exceeds its size limit
    IntegrationTooLarge,
    /// A package's integrations exceed the per-package size limit
    IntegrationsTooLarge,
    /// A failure no classifier recognises
    Internal,
    /// An internal store path has an unexpected structure
    InternalPathInvalid,
    /// The configured authentication type is not recognized
    InvalidAuthType,
    /// A binary name is not valid
    InvalidBinaryName,
    /// A binding name carries a character outside the allowed set
    InvalidBindingName,
    /// A value is not one of the accepted boolean spellings
    InvalidBooleanString,
    /// A version's build metadata is invalid
    InvalidBuildMetadata,
    /// The command line names an unknown flag or nested subcommand, or a missing or malformed
    /// argument
    InvalidCommandLine,
    /// A digest is not a valid algorithm-prefixed hash
    InvalidDigest,
    /// Registry content is not valid UTF-8
    InvalidEncoding,
    /// A Sigstore endpoint URL failed validation
    InvalidEndpointUrl,
    /// An OCX environment variable holds a value its declaration refuses
    InvalidEnv,
    /// A group name carries a character outside the allowed set
    InvalidGroupName,
    /// A package identifier does not parse
    InvalidIdentifier,
    /// An image index document is invalid
    InvalidImageIndex,
    /// A configured index URL is invalid
    InvalidIndexUrl,
    /// A layer's strip-components or prefix annotation is invalid
    InvalidLayerLayout,
    /// A layer reference or its layout suffix does not parse
    InvalidLayerRef,
    /// A package env entry declares an unusable list separator
    InvalidListSeparator,
    /// The logo file's content does not match its format
    InvalidLogoContent,
    /// The managed-config source is not a valid identifier
    InvalidManagedConfigSource,
    /// A manifest is invalid
    InvalidManifest,
    /// An owner login carries a character outside letters, digits, dot, underscore and hyphen
    InvalidOwnerLogin,
    /// A platform string does not follow the platform grammar
    InvalidPlatform,
    /// A repository coordinate is not a valid owner/name
    InvalidRepoCoordinate,
    /// A tag is malformed, or not one the operation may act on
    InvalidTag,
    /// A group or binding name carries a character toolchain paths refuse
    InvalidToolchainNameCharset,
    /// The version argument is not a tag, a digest, or a tag pinned to a digest
    InvalidVersionSpec,
    /// The certificate OIDC issuer does not match the required issuer
    IssuerMismatch,
    /// JSON could not be serialized or deserialized
    JsonSerialization,
    /// The signing key backend is temporarily unavailable
    KeyBackendUnavailable,
    /// A signing or verification key holds no usable key
    KeyMalformed,
    /// A key reference could not be parsed
    KeyReferenceInvalid,
    /// A signing or verification key could not be read from its location
    KeyUnreadable,
    /// The resolved command could not be started
    LaunchSpawnFailed,
    /// A path baked into a generated launcher is not valid UTF-8
    LauncherPathNotUtf8,
    /// A launch record breaks a rule the launcher enforces when it reads it
    LauncherRecordRefused,
    /// A value baked into a generated launcher contains an unsafe character
    LauncherUnsafeCharacter,
    /// Resolving a layer layout failed with an unclassified cause
    LayerLayoutFailed,
    /// A layer list does not parse
    LayerListInvalid,
    /// A layer the package needs was not staged
    LayerNotStaged,
    /// A layer declares a size above the allowed maximum
    LayerSizeExceeded,
    /// Reading a file while checking its libc requirement failed
    LibcLintRead,
    /// Walking the content tree for the libc check failed with an unclassified cause
    LibcLintScanFailed,
    /// The libc scan scope carries a modifier it cannot honour
    LibcScanScopeModifier,
    /// The libc scan scope cannot be resolved
    LibcScanScopeUnresolvable,
    /// The install link path holds something other than an OCX package link
    LinkPathOccupied,
    /// A list-valued environment entry conflicts with or edges on its separator
    ListSeparatorInvalid,
    /// ocx.lock records a declared spelling its version does not allow
    LockDeclaredMismatch,
    /// ocx.lock does not exist
    LockMissing,
    /// ocx.lock records a repository carrying a tag or digest
    LockRepositoryNotBare,
    /// ocx.lock does not match ocx.toml
    LockStale,
    /// The registry rejected the supplied credentials
    LoginRejected,
    /// An index source served a malformed catalog key
    MalformedCatalogKey,
    /// A fork's full name is malformed
    MalformedForkFullName,
    /// An index document is not valid JSON of the expected shape
    MalformedIndexDocument,
    /// A root document carries a malformed physical repository reference
    MalformedPhysicalRef,
    /// The root document names a malformed registry repository
    MalformedPhysicalRepository,
    /// The repository is not a well-formed oci:// pointer
    MalformedRepository,
    /// A local root document is not valid JSON of the expected shape
    MalformedRootDocument,
    /// The managed-config payload contains a \[managed\] section
    ManagedConfigContainsManagedSection,
    /// The managed-config config.toml entry exceeds the allowed size
    ManagedConfigEntryTooLarge,
    /// A file the managed-config payload names does not exist
    ManagedConfigInputNotFound,
    /// The managed-config settings are invalid, or a system lock refuses the change
    ManagedConfigInvalid,
    /// The managed-config layer is not a readable archive
    ManagedConfigInvalidArchive,
    /// The fetched managed-config payload is not valid TOML
    ManagedConfigInvalidToml,
    /// The payload declares a trust-policy key signer by path instead of inline
    ManagedConfigKeyByPath,
    /// The managed-config layer does not hash to its declared digest
    ManagedConfigLayerDigestMismatch,
    /// The managed-config layer declares a size above the allowed maximum
    ManagedConfigLayerSizeExceeded,
    /// The managed-config layer contains no config.toml
    ManagedConfigMissingConfigToml,
    /// The managed-config package has no any/any platform entry
    ManagedConfigNoAnyPlatform,
    /// The managed-config package has no tar+gzip layer
    ManagedConfigNoGzipLayer,
    /// The managed-config payload is not a valid config file
    ManagedConfigPayloadInvalidToml,
    /// Reading the managed-config payload failed
    ManagedConfigPayloadReadFailed,
    /// The managed-config payload exceeds the allowed size
    ManagedConfigPayloadTooLarge,
    /// Writing the managed-config snapshot failed
    ManagedConfigSnapshotWrite,
    /// The registry has no managed-config package at the configured source
    ManagedConfigSourceNotFound,
    /// Staging the managed-config payload for publishing failed
    ManagedConfigStageFailed,
    /// The managed-config package has an unexpected manifest shape
    ManagedConfigUnexpectedManifest,
    /// Syncing the managed-config snapshot failed with an unclassified cause
    ManagedConfigUpdateFailed,
    /// A path key of a managed config is relative where only an absolute one is accepted
    ManagedPathRelative,
    /// The registry has no such manifest
    ManifestNotFound,
    /// The forge did not confirm the merge request in time
    MergeRequestUnconfirmed,
    /// More than one candidate package metadata file was found
    MetadataAmbiguous,
    /// A package metadata blob exceeds the size cap
    MetadataBlobTooLarge,
    /// A layer path cannot anchor a metadata file search
    MetadataInvalidLayerPath,
    /// No package metadata file was given or found
    MetadataRequired,
    /// A registry mirror setting is invalid
    MirrorConfigInvalid,
    /// The index base branch does not exist
    MissingBaseRef,
    /// A concurrent claim's or announce's head carries no root document
    MissingHeadRoot,
    /// A list-valued package env entry omits its separator
    MissingListSeparator,
    /// More than one verified attestation matched
    MultipleAttestations,
    /// The envelope carries other than exactly one signature
    MultipleSignatures,
    /// An image index nests another image index, which OCI does not support
    NestedImageIndex,
    /// The forge does not support nested namespaces
    NestedNamespaceUnsupported,
    /// No owner could be determined to write into the claim
    NoActingIdentity,
    /// No credential helper or store is available to save credentials in
    NoCredentialStore,
    /// No tag is left to announce once reserved tags are dropped
    NoCuratedTags,
    /// ocx.lock pins no platform this host can run
    NoHostPlatformManifest,
    /// No signer identity was given by flags or a matching trust policy
    NoIdentityProvided,
    /// The repository carries no tag the index can record
    NoIndexableTag,
    /// The source index offers no requested platform
    NoMatchingPlatform,
    /// No ocx.toml exists in the working directory or any parent
    NoProject,
    /// The explicitly selected project directory holds no ocx.toml
    NoProjectIn,
    /// The target has no signature referrers
    NoSignaturesFound,
    /// Referrers exist but none is a recognised Sigstore bundle
    NoUsableBundle,
    /// --no-verify was refused because the system config requires signatures
    NoVerifyRefused,
    /// A local index path is not valid UTF-8
    NonUtf8WireName,
    /// ocx.lock records a platform key not in canonical form
    NoncanonicalPlatformKey,
    /// The registry did not answer with a manifest
    NotAManifest,
    /// The package is not listed in the index
    NotInIndex,
    /// A tag appeared between the two reads of one announce
    ObserveRaced,
    /// The OCX home is always active and takes no consent stamp
    OcxHomeNeedsNoConsent,
    /// Attaching was refused because offline mode is on
    OfflineAttestRefused,
    /// Offline mode and the manifest is not stored locally
    OfflineManifestMissing,
    /// A network operation was attempted in offline mode
    OfflineMode,
    /// Signing was refused because offline mode is on
    OfflineSignRefused,
    /// The OIDC token failed a client-side check before reaching the certificate authority
    OidcPreCheckFailed,
    /// The certificate authority rejected the OIDC token
    OidcTokenRejected,
    /// The CI provider's OIDC token endpoint is unreachable or overloaded
    OidcTokenUnavailable,
    /// Writing the output tree failed
    OutputWrite,
    /// A supplied owner id disagrees with the forge account
    OwnerIdMismatch,
    /// The forge has no account with this login
    OwnerUnknown,
    /// Package metadata cannot be authored as given
    PackageAuthoringInvalid,
    /// Reading or writing a package file failed
    PackageFileIo,
    /// A package operation failed with an unclassified cause
    PackageInternal,
    /// A package key is not a valid identifier
    PackageKeyInvalid,
    /// A package key names no registry
    PackageKeyMissingRegistry,
    /// Reading or writing an internal package file failed
    PackageManagerInternalFile,
    /// The package does not exist
    PackageNotFound,
    /// A package document could not be serialized
    PackageSerialization,
    /// A per-package operation failed with an unclassified cause
    PackageTaskFailed,
    /// Persisting a patch descriptor blob failed
    PatchBlobWriteFailed,
    /// A patch-tier setting is invalid
    PatchConfigInvalid,
    /// A patch descriptor is not valid JSON of the expected shape
    PatchDescriptorInvalidJson,
    /// A patch descriptor exceeds its structural limits
    PatchDescriptorTooLarge,
    /// A patch descriptor has a version this build does not understand
    PatchDescriptorUnsupportedVersion,
    /// A pinned patch descriptor is no longer in the registry
    PatchDescriptorVanished,
    /// Discovering patches failed with an unclassified cause
    PatchDiscoveryFailed,
    /// A patch descriptor layer does not hash to its declared digest
    PatchLayerDigestMismatch,
    /// A patch descriptor layer declares a size above the allowed maximum
    PatchLayerSizeExceeded,
    /// A patch descriptor manifest does not hash to its declared digest
    PatchManifestDigestMismatch,
    /// A local policy refused fetching a patch descriptor
    PatchPolicyBlocked,
    /// The project config patches would freeze into is unreadable
    PatchProjectConfigUnreadable,
    /// A strict patch rule's script failed; fix the script and run `ocx patch sync`
    PatchRuleScriptFailed,
    /// A strict patch rule needs a newer OCX; upgrade OCX
    PatchRuleUnsupported,
    /// Patch pins cannot advance while `OCX_PATCH_SNAPSHOT` is set
    PatchSnapshotActive,
    /// The patch snapshot names a descriptor that is not stored locally; run again without
    /// --offline to fetch it
    PatchSnapshotDescriptorMissing,
    /// The patch snapshot file is truncated or malformed; re-run `ocx patch freeze`
    PatchSnapshotMalformed,
    /// The patch snapshot has a format version this build does not understand
    PatchSnapshotUnsupportedVersion,
    /// A patch rule source has no admitted rule set; run `ocx patch sync`
    PatchSourceUnsynced,
    /// A strict patch rule needs a package field the package does not carry; fix the package
    /// metadata or relax the rule
    PatchSubjectIncomplete,
    /// A patch descriptor manifest carries an unexpected artifact type
    PatchUnexpectedArtifactType,
    /// A patch descriptor layer carries an unexpected media type
    PatchUnexpectedLayerMediaType,
    /// A patch descriptor manifest has an unexpected shape
    PatchUnexpectedManifest,
    /// A patch descriptor manifest carries other than exactly one layer
    PatchWrongLayerCount,
    /// A relative path is absolute, escapes its root, or is otherwise unsafe to join
    PathEscape,
    /// The envelope payload type is not in-toto JSON
    PayloadTypeUnsupported,
    /// The operating system refused access to a file or directory
    PermissionDenied,
    /// The registry resolved the pinned tag to a different digest
    PinDigestMismatch,
    /// An identifier that must be pinned carries no digest
    PinnedIdentifierMissingDigest,
    /// An index URL uses plain HTTP for a host not allowed to
    PlainHttpIndexNotAllowed,
    /// The source is a single-platform manifest and more than one platform was named
    PlatformAmbiguous,
    /// The source is a single-platform manifest and no platform was named
    PlatformRequired,
    /// The predicate file is not JSON
    PredicateNotJson,
    /// The predicate or statement exceeds its size limit
    PredicateTooLarge,
    /// The signed predicate type is not the requested one
    PredicateTypeMismatch,
    /// ocx.toml already exists at the target path
    ProjectAlreadyExists,
    /// The project directory baked into a launcher is not an absolute path
    ProjectDirNotAbsolute,
    /// ocx.toml sets an invalid environment variable name
    ProjectEnvInvalidKey,
    /// An ocx.toml environment entry has an unusable list separator
    ProjectEnvInvalidSeparator,
    /// An ocx.toml environment entry has a value of the wrong shape
    ProjectEnvInvalidValue,
    /// An ocx.toml path value contains the platform path separator
    ProjectEnvPathSeparatorInValue,
    /// ocx.toml sets a reserved OCX environment key
    ProjectEnvReservedKey,
    /// An ocx.toml list value starts or ends with its separator
    ProjectEnvSeparatorEdgedValue,
    /// An ocx.toml environment entry sets a separator on a non-list value
    ProjectEnvSeparatorOnNonList,
    /// An ocx.toml environment entry names an unknown modifier type
    ProjectEnvUnknownModifier,
    /// An ocx.toml environment entry table holds an unknown field
    ProjectEnvUnknownValueField,
    /// A project file exceeds the allowed size
    ProjectFileTooLarge,
    /// Reading or writing an internal project file failed
    ProjectInternalFile,
    /// Reading or writing a project file failed
    ProjectIo,
    /// Loading the project failed with an unclassified cause
    ProjectLoadFailed,
    /// Another process holds the lock on ocx.toml
    ProjectLocked,
    /// The edited ocx.toml no longer matches the staged configuration
    ProjectManifestEditDiverged,
    /// ocx.toml is not an editable TOML document
    ProjectManifestNotEditable,
    /// Reading or writing the project registry failed
    ProjectRegistryIo,
    /// A local policy refused resolving a binding
    ProjectResolutionBlocked,
    /// ocx.toml or ocx.lock is not valid TOML of the expected shape
    ProjectTomlInvalid,
    /// A project file could not be serialized
    ProjectTomlSerialize,
    /// The provenance predicate type is older than SLSA v1.0
    ProvenanceVersionUnsupported,
    /// A digest was given where prune takes a tag
    PruneDigestTag,
    /// The index row for a tag names a different build than the registry serves
    PruneIndexStale,
    /// No index is configured to check the tags against
    PruneNoIndex,
    /// The --prerelease value is not a pre-release without a build
    PruneNotAPrerelease,
    /// The package argument carries a tag or digest
    PrunePackageNotBare,
    /// The index still lists a tag prune would delete, and the tag is durable
    PruneRefusedDurable,
    /// The index still lists a tag prune would delete, pending an announce
    PruneRefusedPending,
    /// A version selected for deletion is shared with another tag
    PruneSharedVersion,
    /// A deleted tag is still present in the registry
    PruneTagStillPresent,
    /// No publisher listed by the index signed the package
    PublisherMismatch,
    /// The index lists publishers that are malformed
    PublishersInvalid,
    /// The registry requires index-declared publishers and the package has none
    PublishersRequired,
    /// The index lists publishers only a newer OCX understands
    PublishersUnrecognized,
    /// The open announce pull request conflicts with the index
    PullRequestUnmergeable,
    /// The forge refused a git push option
    PushOptionRefused,
    /// The execution-record exemption was refused
    RecordExemptionRefused,
    /// An execution record frame carries no argv
    RecordInputsIncomplete,
    /// The record name is not a plain filename
    RecordNameNotAFilename,
    /// Serializing an execution record failed
    RecordSerializeFailed,
    /// The execution-record sink is a symlink
    RecordSinkSymlink,
    /// The record name template has no varying component
    RecordTemplateNotUnique,
    /// The record name template names an unknown placeholder
    RecordTemplateUnknownPlaceholder,
    /// Writing an execution record failed
    RecordWriteFailed,
    /// Execution records are required but no sink is configured
    RecordsRequiredWithoutSink,
    /// The registry supports neither the OCI Referrers API nor a referrers fallback tag
    ReferrersUnsupported,
    /// The registry rejected the request's authentication
    RegistryAuthFailed,
    /// The registry API cannot delete tags; on ghcr.io, `ocx package prune --forge github` deletes
    /// them
    RegistryDeleteUnsupported,
    /// A proxy refused the registry request's tunnel for want of credentials
    RegistryProxyAuthFailed,
    /// A registry operation failed in a way a retry may clear
    RegistryTransient,
    /// A registry operation failed in a way a retry does not clear
    RegistryUnavailable,
    /// The registry could not be reached
    RegistryUnreachable,
    /// The bundle carries no transparency log inclusion proof
    RekorInclusionProofAbsent,
    /// The bundle has a timestamp authority stamp but no transparency log timestamp, which this
    /// build cannot verify
    RekorSetAbsentTsaPresent,
    /// The transparency log timestamp does not verify against the log key
    RekorSetInvalid,
    /// The transparency log answered with an unusable timestamp or body
    RekorSetMalformed,
    /// Skipping the transparency log upload requires a signing key
    RekorUploadRequiredForKeyless,
    /// The command or flag spelling was removed; the replacement is named
    RemovedSpelling,
    /// Persisting the extra CA bundle would exceed the config size limit
    RenderedConfigTooLarge,
    /// An index repository path escapes its source directory
    RepositoryEscapesIndexHome,
    /// A re-claim supplied a repository other than the committed one
    RepositoryMismatch,
    /// The registry has no such repository
    RepositoryNotFound,
    /// A required path does not exist
    RequiredPathMissing,
    /// required-platforms holds an invalid platform
    RequiredPlatformInvalid,
    /// A tool has no build for a required platform
    RequiredPlatformMissing,
    /// A required platform names no architecture
    RequiredPlatformWithoutArch,
    /// required-platforms is an empty list
    RequiredPlatformsEmpty,
    /// A package env entry sets a reserved OCX key
    ReservedEnvKey,
    /// ocx.toml declares a reserved group name
    ReservedGroupName,
    /// Resolving a binding timed out
    ResolveTimeout,
    /// A retired OCX environment variable is set
    RetiredEnv,
    /// A root document differs from the digest its signed catalog lists
    RootDocumentDigestMismatch,
    /// The committed root document lacks a required field
    RootDocumentMissingField,
    /// A package the signed catalog lists is not served
    RootDocumentNotFound,
    /// The committed root document is not a JSON object
    RootDocumentNotObject,
    /// The committed root document is not valid JSON
    RootDocumentParse,
    /// The committed root document names a different package
    RootNameMismatch,
    /// The announce would commit a root that references an object it does not carry
    RootReferencesUnwrittenObject,
    /// A derived root document points at another repository
    RootRepositoryMismatch,
    /// A rule document is invalid; fix it and push it again
    RuleSetInvalid,
    /// Probing whether two paths share a filesystem failed
    SameFilesystemCheckFailed,
    /// An unsigned SBOM referrer declares a media type outside the SBOM set
    SbomMediaTypeUnsupported,
    /// An OCX secret variable holds a file:// or env:// reference the grammar refuses
    SecretReferenceInvalid,
    /// A file referenced by an OCX secret variable is too large or not UTF-8
    SecretReferenceMalformed,
    /// A file:// or env:// reference in an OCX secret variable has nothing to read
    SecretReferenceUnreadable,
    /// The selection matches more than one package
    SelectionAmbiguous,
    /// The fork namespace is the upstream's own
    SelfForkRefused,
    /// The newest release tag of OCX is not a version
    SelfReleaseUnparseable,
    /// The registry lists no release version of OCX
    SelfUpdateNoRelease,
    /// The installed OCX reported a version that is not a version
    SelfVersionUnparseable,
    /// The installed OCX could not report its own version
    SelfVersionUnreadable,
    /// A package list value starts or ends with its separator
    SeparatorEdgedListValue,
    /// A session PATH entry is not an absolute path
    SessionPathNotAbsolute,
    /// A session PATH entry is not valid UTF-8
    SessionPathNotUtf8,
    /// A session PATH entry contains a character the host format cannot store
    SessionPathUnencodable,
    /// Installing OCX into the object store failed with an unclassified cause
    SetupBootstrapFailed,
    /// Reading or writing a setup file failed
    SetupIo,
    /// A shell subprocess setup needs could not run
    SetupProfileSubprocess,
    /// Two digests share one blob directory
    ShardCollision,
    /// ocx.toml declares a \[shell\] section, which only config.toml may hold
    ShellSectionInProject,
    /// A declared interface name does not exist in the package
    ShimClaimUnfulfilled,
    /// A shim name is not a valid binary name
    ShimNameInvalid,
    /// A shim name is not an interface name the package declares
    ShimNameNotClaimed,
    /// The package's interface names cannot be enumerated
    ShimNamesNotEnumerable,
    /// The registry ended a blob download early
    ShortBlobRead,
    /// A sidecar signature format was requested without a signing identity
    SidecarRequiresSignature,
    /// The signature does not verify over the subject digest
    SignatureInvalid,
    /// A Sigstore authority is not a valid host and port
    SigstoreAuthorityInvalid,
    /// A proxy refused the tunnel to the Sigstore, OIDC or TUF endpoint and a rerun will not change
    /// that
    SigstoreProxyAuthFailed,
    /// A Sigstore table has no `rekor_url` to upload a signature to
    SigstoreRekorUrlMissing,
    /// A Sigstore table's `fulcio_url` names another authority than its key
    SigstoreTableKeyMismatch,
    /// A private Sigstore instance has no trusted root configured
    SigstoreTrustedRootMissing,
    /// The simple signing payload declares an unsupported claim type
    SimpleSigningClaimUnsupported,
    /// The leader of shared in-flight work stopped without a result
    SingleflightAbandoned,
    /// Too many distinct operations were in flight at once
    SingleflightCapacityExceeded,
    /// Shared in-flight work failed with an unclassified cause
    SingleflightFailed,
    /// Waiting for shared in-flight work timed out
    SingleflightTimeout,
    /// A registry host resolves to an address outside the trusted set
    SsrfForbiddenTarget,
    /// The signed statement carries no subjects
    StatementSubjectAbsent,
    /// No subject in the signed statement binds the target digest
    StatementSubjectMismatch,
    /// A statement subject carries no sha256 digest
    StatementSubjectWeakAlgorithm,
    /// The statement type is not an accepted in-toto statement type
    StatementTypeUnsupported,
    /// The registry served subject bytes that do not hash to the resolved digest
    SubjectDigestMismatch,
    /// The subject digest is not sha256
    SubjectDigestUnsupported,
    /// The package has no candidate or current symlink to resolve
    SymlinkNotFound,
    /// Symlink resolution needs a tag, not a digest
    SymlinkRequiresTag,
    /// Inspecting a destination path component failed
    SymlinkWalkIo,
    /// The system-wide config file is unusable
    SystemConfigInvalid,
    /// A tag to announce does not point at an image index
    TagNotAnImageIndex,
    /// The registry has no such tag
    TagNotFound,
    /// A platform was requested but the reference names a single manifest
    TargetNotAnImageIndex,
    /// The reference resolves to no manifest for the requested platform
    TargetNotFound,
    /// A package task panicked
    TaskPanicked,
    /// ocx.toml declares a \[telemetry\] section, which only config.toml may hold
    TelemetrySectionInProject,
    /// An interpolation token names an ambiguous dependency
    TemplateAmbiguousDependencyRef,
    /// An interpolation token names an env var declared more than once
    TemplateAmbiguousSelfEnvRef,
    /// An interpolation token names a dependency that is not installed
    TemplateDependencyNotInstalled,
    /// An interpolation token is not permitted in this field
    TemplateDisallowedToken,
    /// An interpolation modifier does not apply to its token
    TemplateModifierNotApplicable,
    /// An interpolation token names an env var not declared before it
    TemplateUndefinedSelfEnvRef,
    /// An interpolation token names an unknown dependency
    TemplateUnknownDependencyRef,
    /// An interpolation token names an unknown field
    TemplateUnknownField,
    /// An interpolation token carries an unknown modifier
    TemplateUnknownModifier,
    /// An interpolation token is not recognised
    TemplateUnknownToken,
    /// An interpolated value exceeds its size budget
    TemplateValueTooLarge,
    /// Unsanitized document bytes were bound for a terminal; redirect to a file or a pipe
    TerminalOutputRefused,
    /// The target has more attestation referrers than the candidate limit
    TooManyAttestations,
    /// A named tool's platforms list leaves the target platform out
    ToolSkippedOnPlatform,
    /// The `toolchain_dir` directory is writable by other users
    ToolchainDirGroupOrWorldWritable,
    /// The `toolchain_dir` setting names a path that cannot be inspected
    ToolchainDirInaccessible,
    /// The `toolchain_dir` setting resolves inside `$OCX_HOME/toolchain`
    ToolchainDirInsideGlobalToolchainTree,
    /// The `toolchain_dir` setting names the home directory or `OCX_HOME` itself
    ToolchainDirIsContainmentAnchor,
    /// No home directory or `OCX_HOME` exists to contain `toolchain_dir`
    ToolchainDirNoContainmentAnchor,
    /// The `toolchain_dir` setting names something other than a directory
    ToolchainDirNotADirectory,
    /// The `toolchain_dir` directory is not owned by the current user
    ToolchainDirNotOwnerOwned,
    /// The `toolchain_dir` setting resolves outside the home directory and `OCX_HOME`
    ToolchainDirOutsideHome,
    /// The `toolchain_dir` setting contains a '..' component
    ToolchainDirParentComponent,
    /// The `toolchain_dir` setting is a relative path
    ToolchainDirRelative,
    /// The `toolchain_dir` setting resolves to a system location
    ToolchainDirSystemPrefix,
    /// The `toolchain_dir` setting starts with a '~' that cannot be expanded
    ToolchainDirUnexpandable,
    /// A toolchain group or entry name contains a control character
    ToolchainNameControlCharacter,
    /// A toolchain group or entry name is empty
    ToolchainNameEmpty,
    /// A toolchain group or entry name carries a path prefix
    ToolchainNamePathPrefix,
    /// A toolchain group or entry name is a relative path component
    ToolchainNameRelative,
    /// A toolchain group or entry name contains a path separator
    ToolchainNameSeparator,
    /// A toolchain group or entry name ends with a dot or a space
    ToolchainNameTrailingDotOrSpace,
    /// The transparency log entry belongs to another subject
    TransparencyBodyMismatch,
    /// The transparency log entry does not match the received envelope
    TransparencyLogBindingMismatch,
    /// The transparency log answered its public-key request with a client error
    TransparencyLogKeyUnavailable,
    /// The transparency log answered with a public-key body that is oversize or not text
    TransparencyLogResponseInvalid,
    /// The transparency log is unavailable
    TransparencyLogUnavailable,
    /// The transparency log cannot be reached and a rerun will not change that
    TransparencyLogUnreachable,
    /// Copying a manifest graph exceeded a traversal limit
    TraversalLimitExceeded,
    /// A trust policy entry is malformed
    TrustPolicyInvalid,
    /// The Sigstore trust root could not be fetched
    TrustRootFetchFailed,
    /// Trust material failed to load
    TrustRootLoad,
    /// The trust root could not be loaded
    TrustRootUnavailable,
    /// A trust root file named by the operator could not be read
    TrustRootUnreadable,
    /// A config file declares the retired \[trust.sigstore\] table
    TrustSigstoreRetired,
    /// The named file is not a usable Sigstore trusted root
    TrustedRootInvalid,
    /// Reading the trusted root the payload names failed
    TrustedRootReadFailed,
    /// The package has no index entry to announce into
    UnclaimedPackage,
    /// A scanned executable is not declared in binaries
    UndeclaredBinary,
    /// A binary needs a libc the package's platform does not declare
    UndeclaredLibc,
    /// An artifact carries an unexpected artifact type
    UnexpectedArtifactType,
    /// A layer carries an unexpected media type
    UnexpectedLayerMediaType,
    /// An image index arrived where an image manifest was expected
    UnexpectedManifestType,
    /// The registry answered with a redirect the transport did not follow
    UnfollowedRedirect,
    /// A forge compare returned a status the client does not model
    UnknownCompareStatus,
    /// A package env entry declares a type this build does not know
    UnknownEnvModifier,
    /// A group filter names a group ocx.toml does not declare
    UnknownGroup,
    /// A group table holds an unknown key
    UnknownGroupSection,
    /// A file carries an ELF header but cannot be parsed
    UnparseableElf,
    /// A binary names a dynamic loader no libc family claims
    UnrecognizedDynamicLoader,
    /// A tag to announce does not exist in the registry
    UnresolvedTag,
    /// The registry named a destination the transport refuses
    UnsafeDestination,
    /// An unsigned document was refused because a signature is required
    UnsignedRejectedByPolicy,
    /// An unsigned attach names a predicate type with no SBOM media type
    UnsignedTypeUnsupported,
    /// ocx.lock records a declaration hash version this build does not understand
    UnsupportedDeclarationHashVersion,
    /// The index format version is not supported
    UnsupportedIndexFormat,
    /// A key reference names a recognised key backend this build does not implement
    UnsupportedKeyBackend,
    /// ocx.lock has a version this build does not understand
    UnsupportedLockVersion,
    /// The logo file has an unsupported format
    UnsupportedLogoFormat,
    /// A manifest carries an unsupported media type
    UnsupportedMediaType,
    /// The transparency log entry kind is not accepted
    UnsupportedTransparencyLogEntryKind,
    /// A tag to unyank is not a curated tag
    UnyankTagNotCurated,
    /// ocx.toml declares an \[update\] section, which only config.toml may hold
    UpdateSectionInProject,
    /// The command was invoked with arguments it cannot act on
    Usage,
    /// use-version in ocx.toml has a bad value or stands in the global file
    UseVersionInvalid,
    /// OCX versions started one another past the depth limit
    UseVersionLoop,
    /// The version ocx.lock records differs from what that OCX reports
    UseVersionMismatch,
    /// An OCX version was named, but no home directory is known
    UseVersionNoHome,
    /// A version was chosen for a command that always runs the installed OCX
    UseVersionNotApplicable,
    /// --self was given in a project without use-version
    UseVersionNotDeclared,
    /// Nothing proves that the digest is a version of ocx.sh/ocx/cli
    UseVersionNotFound,
    /// The chosen OCX version is not installed and may not be fetched
    UseVersionNotInstalled,
    /// An OCX version was named by the digest of one platform, not of the image index
    UseVersionSinglePlatform,
    /// The chosen OCX version cannot be started
    UseVersionStartFailed,
    /// A project names an OCX version older than 0.7.0
    UseVersionTooOld,
    /// A project file is damaged where it names the OCX version
    UseVersionUnreadable,
    /// The forge offers no users API to resolve owners through
    UsersApiUnavailable,
    /// The vendor output directory exists and is not an empty directory
    VendorOutputNotEmpty,
    /// A symbolic link dangles, escapes its package, loops, forms a cycle or exceeds the copy
    /// limit, or a name or path breaks the manifest's path rules
    VendorPathUnrepresentable,
    /// A package version does not parse; fix the version string
    VersionInvalid,
    /// A source answered a digest request with different content
    WalkedDigestMismatch,
    /// A \[packages\] writable entry is not a plain package name
    WritablePackageInvalid,
    /// An artifact carries other than exactly one layer
    WrongLayerCount,
    /// A tag to yank is not a curated tag
    YankTagNotCurated,
    /// The same tag is both yanked and unyanked
    YankUnyankOverlap,
    /// The resolved version is yanked
    YankedRefused,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ErrorDetail {
    /// The wire value.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "a table with one arm per entry")]
    pub fn as_str(&self) -> &str {
        match self {
            Self::ActivationFailed => "activation_failed",
            Self::AgnosticPlatformLibcClaim => "agnostic_platform_libc_claim",
            Self::AmbiguousExtraCaCerts => "ambiguous_extra_ca_certs",
            Self::AmbiguousHostPlatformManifest => "ambiguous_host_platform_manifest",
            Self::AmbiguousTrustRoot => "ambiguous_trust_root",
            Self::AnnounceFailed => "announce_failed",
            Self::AnyPinNotAdvertisedAsAny => "any_pin_not_advertised_as_any",
            Self::AnyPinProvenanceUnavailable => "any_pin_provenance_unavailable",
            Self::ArchiveEntryCaseCollision => "archive_entry_case_collision",
            Self::ArchiveEntryEscape => "archive_entry_escape",
            Self::ArchiveExtractedNoEntries => "archive_extracted_no_entries",
            Self::ArchiveExtractionCapExceeded => "archive_extraction_cap_exceeded",
            Self::ArchiveGnuSparseUnsupported => "archive_gnu_sparse_unsupported",
            Self::ArchiveHardLinkEscape => "archive_hard_link_escape",
            Self::ArchiveInternal => "archive_internal",
            Self::ArchiveIo => "archive_io",
            Self::ArchiveSymlinkEscape => "archive_symlink_escape",
            Self::ArchiveTarInvalid => "archive_tar_invalid",
            Self::ArchiveUnsupportedFormat => "archive_unsupported_format",
            Self::ArchiveZipInvalid => "archive_zip_invalid",
            Self::ArtifactNotAPackage => "artifact_not_a_package",
            Self::AttestationBudgetExhausted => "attestation_budget_exhausted",
            Self::AttestationNotFound => "attestation_not_found",
            Self::AttestationPayloadTooLarge => "attestation_payload_too_large",
            Self::AttestationTooLarge => "attestation_too_large",
            Self::AuthEnvMissing => "auth_env_missing",
            Self::BinScanFailed => "bin_scan_failed",
            Self::BinScanUnsupportedHost => "bin_scan_unsupported_host",
            Self::BindingAlreadyExists => "binding_already_exists",
            Self::BindingAmbiguous => "binding_ambiguous",
            Self::BindingFromInvalid => "binding_from_invalid",
            Self::BindingNotFound => "binding_not_found",
            Self::BindingNotSelected => "binding_not_selected",
            Self::BindingPlatformInvalid => "binding_platform_invalid",
            Self::BindingTableInvalid => "binding_table_invalid",
            Self::BindingValueInvalid => "binding_value_invalid",
            Self::BindingValueMissingRegistry => "binding_value_missing_registry",
            Self::BlobDirIo => "blob_dir_io",
            Self::BlobDirNotFound => "blob_dir_not_found",
            Self::BlobNotFound => "blob_not_found",
            Self::BotIdentity => "bot_identity",
            Self::BuildReceiptNotFound => "build_receipt_not_found",
            Self::BuilderMismatch => "builder_mismatch",
            Self::BundleParseFailed => "bundle_parse_failed",
            Self::CacheDirRefused => "cache_dir_refused",
            Self::CacheEntryDenied => "cache_entry_denied",
            Self::CacheEntryIo => "cache_entry_io",
            Self::CacheLimitInvalid => "cache_limit_invalid",
            Self::CacheLockDenied => "cache_lock_denied",
            Self::CacheLockIo => "cache_lock_io",
            Self::CacheNotConfigured => "cache_not_configured",
            Self::CachePruneLocked => "cache_prune_locked",
            Self::CacheReadOnly => "cache_read_only",
            Self::CandidateLimitExhausted => "candidate_limit_exhausted",
            Self::CatalogDocumentAbsent => "catalog_document_absent",
            Self::CertChainInvalid => "cert_chain_invalid",
            Self::CertificateValidityWindow => "certificate_validity_window",
            Self::CiExportWrite => "ci_export_write",
            Self::CiMissingEnv => "ci_missing_env",
            Self::CiOutputFileWrite => "ci_output_file_write",
            Self::ClientInternal => "client_internal",
            Self::ClientIo => "client_io",
            Self::ClientSerialization => "client_serialization",
            Self::CommandNotExecutable => "command_not_executable",
            Self::CommandNotFound => "command_not_found",
            Self::CommandTrampolineRefused => "command_trampoline_refused",
            Self::CommittedTagsDropped => "committed_tags_dropped",
            Self::CompressionCreate => "compression_create",
            Self::CompressionDecodeOnly => "compression_decode_only",
            Self::CompressionEngineInit => "compression_engine_init",
            Self::CompressionIo => "compression_io",
            Self::CompressionOpen => "compression_open",
            Self::CompressionUnknownFormat => "compression_unknown_format",
            Self::ConfigChainConflict => "config_chain_conflict",
            Self::ConfigDocumentInvalid => "config_document_invalid",
            Self::ConfigEditIo => "config_edit_io",
            Self::ConfigEditLocked => "config_edit_locked",
            Self::ConfigEditMalformed => "config_edit_malformed",
            Self::ConfigEditParse => "config_edit_parse",
            Self::ConfigEditTooLarge => "config_edit_too_large",
            Self::ConfigFileNotFound => "config_file_not_found",
            Self::ConfigFileTooLarge => "config_file_too_large",
            Self::ConfigIo => "config_io",
            Self::ConfigListTooLong => "config_list_too_long",
            Self::ConfigParse => "config_parse",
            Self::ConfigPathContainsSeparator => "config_path_contains_separator",
            Self::ConfigPathUnexpandable => "config_path_unexpandable",
            Self::ConfigPushNoticeDenied => "config_push_notice_denied",
            Self::ConfigPushPlatformRequiresLegacy => "config_push_platform_requires_legacy",
            Self::ConfigRequiresNewerOcx => "config_requires_newer_ocx",
            Self::CredentialHelperFailed => "credential_helper_failed",
            Self::CredentialHelperInvalidJson => "credential_helper_invalid_json",
            Self::CredentialHelperNotInstalled => "credential_helper_not_installed",
            Self::CredentialHelperNotOnPath => "credential_helper_not_on_path",
            Self::CredentialHelperTimeout => "credential_helper_timeout",
            Self::CredentialHelperUnsafePath => "credential_helper_unsafe_path",
            Self::CredentialLookupAborted => "credential_lookup_aborted",
            Self::CredentialStoreWrite => "credential_store_write",
            Self::DeclaredBinaryNotExecutable => "declared_binary_not_executable",
            Self::DecompressionCapExceeded => "decompression_cap_exceeded",
            Self::DeleteNeedsTag => "delete_needs_tag",
            Self::DependencyAmbiguousPlatform => "dependency_ambiguous_platform",
            Self::DependencyConflict => "dependency_conflict",
            Self::DependencyDeclarationInvalid => "dependency_declaration_invalid",
            Self::DependencyManifestNotFound => "dependency_manifest_not_found",
            Self::DependencyNoCompatiblePlatform => "dependency_no_compatible_platform",
            Self::DependencyNotFound => "dependency_not_found",
            Self::DependencyPinResolutionFailed => "dependency_pin_resolution_failed",
            Self::DependencyPinVerificationFailed => "dependency_pin_verification_failed",
            Self::DependencyPinnedToImageIndex => "dependency_pinned_to_image_index",
            Self::DependencyRoutingFailed => "dependency_routing_failed",
            Self::DependencySetupFailed => "dependency_setup_failed",
            Self::DescDisappeared => "desc_disappeared",
            Self::DestinationCheckIo => "destination_check_io",
            Self::DestinationNotADirectory => "destination_not_a_directory",
            Self::DestinationNotEmpty => "destination_not_empty",
            Self::DestinationThroughSymlink => "destination_through_symlink",
            Self::DigestMismatch => "digest_mismatch",
            Self::DirectDigestPinInAnyTarget => "direct_digest_pin_in_any_target",
            Self::DispatchObjectDigestMismatch => "dispatch_object_digest_mismatch",
            Self::DockerCredentialRetrieval => "docker_credential_retrieval",
            Self::DocumentArtifactUnexpected => "document_artifact_unexpected",
            Self::DocumentNotFound => "document_not_found",
            Self::DocumentPushTagInvalid => "document_push_tag_invalid",
            Self::DocumentPushTagKindConflict => "document_push_tag_kind_conflict",
            Self::DocumentPushTagOverwriteRefused => "document_push_tag_overwrite_refused",
            Self::DocumentSignatureRequired => "document_signature_required",
            Self::DocumentTooLarge => "document_too_large",
            Self::DuplicateBindingAcrossGroups => "duplicate_binding_across_groups",
            Self::DuplicateOwner => "duplicate_owner",
            Self::DuplicatePlatformKey => "duplicate_platform_key",
            Self::EmptyGroupFilter => "empty_group_filter",
            Self::EmptyPushSet => "empty_push_set",
            Self::EndpointUnresolvable => "endpoint_unresolvable",
            Self::EntryPointCollision => "entry_point_collision",
            Self::EnvrcExists => "envrc_exists",
            Self::ExportDirInvalid => "export_dir_invalid",
            Self::ExportNotFound => "export_not_found",
            Self::ExportPlatformRequired => "export_platform_required",
            Self::ExtraCaCertsInvalid => "extra_ca_certs_invalid",
            Self::ExtraCaCertsNotUtf8 => "extra_ca_certs_not_utf8",
            Self::ExtraCaCertsPemInvalid => "extra_ca_certs_pem_invalid",
            Self::ExtraCaCertsReadFailed => "extra_ca_certs_read_failed",
            Self::ExtraCaFileInvalid => "extra_ca_file_invalid",
            Self::ExtraCaFileTooLarge => "extra_ca_file_too_large",
            Self::ExtraCaUnreadable => "extra_ca_unreadable",
            Self::ExtraCaValueInvalid => "extra_ca_value_invalid",
            Self::ExtraCaValueTooLarge => "extra_ca_value_too_large",
            Self::FeatureMismatch => "feature_mismatch",
            Self::FileIo => "file_io",
            Self::ForbiddenRegistryTarget => "forbidden_registry_target",
            Self::ForgeAuthFailed => "forge_auth_failed",
            Self::ForgeCapabilityUnavailable => "forge_capability_unavailable",
            Self::ForgeClientBuild => "forge_client_build",
            Self::ForgeCredentialMissing => "forge_credential_missing",
            Self::ForgeDecode => "forge_decode",
            Self::ForgeFailed => "forge_failed",
            Self::ForgeKindUnknown => "forge_kind_unknown",
            Self::ForgeMissingField => "forge_missing_field",
            Self::ForgeNonFastForward => "forge_non_fast_forward",
            Self::ForgeProxyAuthFailed => "forge_proxy_auth_failed",
            Self::ForgePublisherNotAllowlisted => "forge_publisher_not_allowlisted",
            Self::ForgePushAccessDenied => "forge_push_access_denied",
            Self::ForgePushRefused => "forge_push_refused",
            Self::ForgeRequestEncode => "forge_request_encode",
            Self::ForgeRequired => "forge_required",
            Self::ForgeStaleLease => "forge_stale_lease",
            Self::ForgeStatus => "forge_status",
            Self::ForgeTransient => "forge_transient",
            Self::ForgeTransportFailed => "forge_transport_failed",
            Self::ForgeTransportOperationUnsupported => "forge_transport_operation_unsupported",
            Self::ForgeTransportTransient => "forge_transport_transient",
            Self::ForgeTransportUnsupported => "forge_transport_unsupported",
            Self::ForgeUnavailable => "forge_unavailable",
            Self::ForkBaseUnreachable => "fork_base_unreachable",
            Self::ForkFieldMissing => "fork_field_missing",
            Self::ForkHostMismatch => "fork_host_mismatch",
            Self::ForkNotReady => "fork_not_ready",
            Self::ForkOwnerMismatch => "fork_owner_mismatch",
            Self::ForkParentAbsent => "fork_parent_absent",
            Self::ForkParentMismatch => "fork_parent_mismatch",
            Self::FrozenRefused => "frozen_refused",
            Self::FulcioBadRequest => "fulcio_bad_request",
            Self::FulcioUnavailable => "fulcio_unavailable",
            Self::GitCommandFailed => "git_command_failed",
            Self::GitPushFailed => "git_push_failed",
            Self::GitUnavailable => "git_unavailable",
            Self::GroupHoldsDirectBinding => "group_holds_direct_binding",
            Self::HostResolutionFailed => "host_resolution_failed",
            Self::IdentityMismatch => "identity_mismatch",
            Self::IdentityTokenFilePermissive => "identity_token_file_permissive",
            Self::ImageIndexNamedByDigest => "image_index_named_by_digest",
            Self::IndexCatalogExpired => "index_catalog_expired",
            Self::IndexCatalogRollback => "index_catalog_rollback",
            Self::IndexCatalogThroughMirror => "index_catalog_through_mirror",
            Self::IndexDispatchDigestMismatch => "index_dispatch_digest_mismatch",
            Self::IndexHttpFailed => "index_http_failed",
            Self::IndexHttpTransient => "index_http_transient",
            Self::IndexManifestNotFound => "index_manifest_not_found",
            Self::IndexPackageNotInCatalog => "index_package_not_in_catalog",
            Self::IndexPathInvalid => "index_path_invalid",
            Self::IndexProxyAuthFailed => "index_proxy_auth_failed",
            Self::IndexPublisherMismatch => "index_publisher_mismatch",
            Self::IndexPublishersInvalid => "index_publishers_invalid",
            Self::IndexPublishersMissing => "index_publishers_missing",
            Self::IndexPublishersUnrecognized => "index_publishers_unrecognized",
            Self::IndexResolutionBlocked => "index_resolution_blocked",
            Self::IndexSerialization => "index_serialization",
            Self::IndexSignatureInvalid => "index_signature_invalid",
            Self::IndexSignatureNotFound => "index_signature_not_found",
            Self::IndexSingleflightFailed => "index_singleflight_failed",
            Self::IndexSourceFailed => "index_source_failed",
            Self::IndexSourceNotPublished => "index_source_not_published",
            Self::IndexTrustRootUnavailable => "index_trust_root_unavailable",
            Self::IntegrationKeyInvalid => "integration_key_invalid",
            Self::IntegrationTooLarge => "integration_too_large",
            Self::IntegrationsTooLarge => "integrations_too_large",
            Self::Internal => "internal",
            Self::InternalPathInvalid => "internal_path_invalid",
            Self::InvalidAuthType => "invalid_auth_type",
            Self::InvalidBinaryName => "invalid_binary_name",
            Self::InvalidBindingName => "invalid_binding_name",
            Self::InvalidBooleanString => "invalid_boolean_string",
            Self::InvalidBuildMetadata => "invalid_build_metadata",
            Self::InvalidCommandLine => "invalid_command_line",
            Self::InvalidDigest => "invalid_digest",
            Self::InvalidEncoding => "invalid_encoding",
            Self::InvalidEndpointUrl => "invalid_endpoint_url",
            Self::InvalidEnv => "invalid_env",
            Self::InvalidGroupName => "invalid_group_name",
            Self::InvalidIdentifier => "invalid_identifier",
            Self::InvalidImageIndex => "invalid_image_index",
            Self::InvalidIndexUrl => "invalid_index_url",
            Self::InvalidLayerLayout => "invalid_layer_layout",
            Self::InvalidLayerRef => "invalid_layer_ref",
            Self::InvalidListSeparator => "invalid_list_separator",
            Self::InvalidLogoContent => "invalid_logo_content",
            Self::InvalidManagedConfigSource => "invalid_managed_config_source",
            Self::InvalidManifest => "invalid_manifest",
            Self::InvalidOwnerLogin => "invalid_owner_login",
            Self::InvalidPlatform => "invalid_platform",
            Self::InvalidRepoCoordinate => "invalid_repo_coordinate",
            Self::InvalidTag => "invalid_tag",
            Self::InvalidToolchainNameCharset => "invalid_toolchain_name_charset",
            Self::InvalidVersionSpec => "invalid_version_spec",
            Self::IssuerMismatch => "issuer_mismatch",
            Self::JsonSerialization => "json_serialization",
            Self::KeyBackendUnavailable => "key_backend_unavailable",
            Self::KeyMalformed => "key_malformed",
            Self::KeyReferenceInvalid => "key_reference_invalid",
            Self::KeyUnreadable => "key_unreadable",
            Self::LaunchSpawnFailed => "launch_spawn_failed",
            Self::LauncherPathNotUtf8 => "launcher_path_not_utf8",
            Self::LauncherRecordRefused => "launcher_record_refused",
            Self::LauncherUnsafeCharacter => "launcher_unsafe_character",
            Self::LayerLayoutFailed => "layer_layout_failed",
            Self::LayerListInvalid => "layer_list_invalid",
            Self::LayerNotStaged => "layer_not_staged",
            Self::LayerSizeExceeded => "layer_size_exceeded",
            Self::LibcLintRead => "libc_lint_read",
            Self::LibcLintScanFailed => "libc_lint_scan_failed",
            Self::LibcScanScopeModifier => "libc_scan_scope_modifier",
            Self::LibcScanScopeUnresolvable => "libc_scan_scope_unresolvable",
            Self::LinkPathOccupied => "link_path_occupied",
            Self::ListSeparatorInvalid => "list_separator_invalid",
            Self::LockDeclaredMismatch => "lock_declared_mismatch",
            Self::LockMissing => "lock_missing",
            Self::LockRepositoryNotBare => "lock_repository_not_bare",
            Self::LockStale => "lock_stale",
            Self::LoginRejected => "login_rejected",
            Self::MalformedCatalogKey => "malformed_catalog_key",
            Self::MalformedForkFullName => "malformed_fork_full_name",
            Self::MalformedIndexDocument => "malformed_index_document",
            Self::MalformedPhysicalRef => "malformed_physical_ref",
            Self::MalformedPhysicalRepository => "malformed_physical_repository",
            Self::MalformedRepository => "malformed_repository",
            Self::MalformedRootDocument => "malformed_root_document",
            Self::ManagedConfigContainsManagedSection => "managed_config_contains_managed_section",
            Self::ManagedConfigEntryTooLarge => "managed_config_entry_too_large",
            Self::ManagedConfigInputNotFound => "managed_config_input_not_found",
            Self::ManagedConfigInvalid => "managed_config_invalid",
            Self::ManagedConfigInvalidArchive => "managed_config_invalid_archive",
            Self::ManagedConfigInvalidToml => "managed_config_invalid_toml",
            Self::ManagedConfigKeyByPath => "managed_config_key_by_path",
            Self::ManagedConfigLayerDigestMismatch => "managed_config_layer_digest_mismatch",
            Self::ManagedConfigLayerSizeExceeded => "managed_config_layer_size_exceeded",
            Self::ManagedConfigMissingConfigToml => "managed_config_missing_config_toml",
            Self::ManagedConfigNoAnyPlatform => "managed_config_no_any_platform",
            Self::ManagedConfigNoGzipLayer => "managed_config_no_gzip_layer",
            Self::ManagedConfigPayloadInvalidToml => "managed_config_payload_invalid_toml",
            Self::ManagedConfigPayloadReadFailed => "managed_config_payload_read_failed",
            Self::ManagedConfigPayloadTooLarge => "managed_config_payload_too_large",
            Self::ManagedConfigSnapshotWrite => "managed_config_snapshot_write",
            Self::ManagedConfigSourceNotFound => "managed_config_source_not_found",
            Self::ManagedConfigStageFailed => "managed_config_stage_failed",
            Self::ManagedConfigUnexpectedManifest => "managed_config_unexpected_manifest",
            Self::ManagedConfigUpdateFailed => "managed_config_update_failed",
            Self::ManagedPathRelative => "managed_path_relative",
            Self::ManifestNotFound => "manifest_not_found",
            Self::MergeRequestUnconfirmed => "merge_request_unconfirmed",
            Self::MetadataAmbiguous => "metadata_ambiguous",
            Self::MetadataBlobTooLarge => "metadata_blob_too_large",
            Self::MetadataInvalidLayerPath => "metadata_invalid_layer_path",
            Self::MetadataRequired => "metadata_required",
            Self::MirrorConfigInvalid => "mirror_config_invalid",
            Self::MissingBaseRef => "missing_base_ref",
            Self::MissingHeadRoot => "missing_head_root",
            Self::MissingListSeparator => "missing_list_separator",
            Self::MultipleAttestations => "multiple_attestations",
            Self::MultipleSignatures => "multiple_signatures",
            Self::NestedImageIndex => "nested_image_index",
            Self::NestedNamespaceUnsupported => "nested_namespace_unsupported",
            Self::NoActingIdentity => "no_acting_identity",
            Self::NoCredentialStore => "no_credential_store",
            Self::NoCuratedTags => "no_curated_tags",
            Self::NoHostPlatformManifest => "no_host_platform_manifest",
            Self::NoIdentityProvided => "no_identity_provided",
            Self::NoIndexableTag => "no_indexable_tag",
            Self::NoMatchingPlatform => "no_matching_platform",
            Self::NoProject => "no_project",
            Self::NoProjectIn => "no_project_in",
            Self::NoSignaturesFound => "no_signatures_found",
            Self::NoUsableBundle => "no_usable_bundle",
            Self::NoVerifyRefused => "no_verify_refused",
            Self::NonUtf8WireName => "non_utf8_wire_name",
            Self::NoncanonicalPlatformKey => "noncanonical_platform_key",
            Self::NotAManifest => "not_a_manifest",
            Self::NotInIndex => "not_in_index",
            Self::ObserveRaced => "observe_raced",
            Self::OcxHomeNeedsNoConsent => "ocx_home_needs_no_consent",
            Self::OfflineAttestRefused => "offline_attest_refused",
            Self::OfflineManifestMissing => "offline_manifest_missing",
            Self::OfflineMode => "offline_mode",
            Self::OfflineSignRefused => "offline_sign_refused",
            Self::OidcPreCheckFailed => "oidc_pre_check_failed",
            Self::OidcTokenRejected => "oidc_token_rejected",
            Self::OidcTokenUnavailable => "oidc_token_unavailable",
            Self::OutputWrite => "output_write",
            Self::OwnerIdMismatch => "owner_id_mismatch",
            Self::OwnerUnknown => "owner_unknown",
            Self::PackageAuthoringInvalid => "package_authoring_invalid",
            Self::PackageFileIo => "package_file_io",
            Self::PackageInternal => "package_internal",
            Self::PackageKeyInvalid => "package_key_invalid",
            Self::PackageKeyMissingRegistry => "package_key_missing_registry",
            Self::PackageManagerInternalFile => "package_manager_internal_file",
            Self::PackageNotFound => "package_not_found",
            Self::PackageSerialization => "package_serialization",
            Self::PackageTaskFailed => "package_task_failed",
            Self::PatchBlobWriteFailed => "patch_blob_write_failed",
            Self::PatchConfigInvalid => "patch_config_invalid",
            Self::PatchDescriptorInvalidJson => "patch_descriptor_invalid_json",
            Self::PatchDescriptorTooLarge => "patch_descriptor_too_large",
            Self::PatchDescriptorUnsupportedVersion => "patch_descriptor_unsupported_version",
            Self::PatchDescriptorVanished => "patch_descriptor_vanished",
            Self::PatchDiscoveryFailed => "patch_discovery_failed",
            Self::PatchLayerDigestMismatch => "patch_layer_digest_mismatch",
            Self::PatchLayerSizeExceeded => "patch_layer_size_exceeded",
            Self::PatchManifestDigestMismatch => "patch_manifest_digest_mismatch",
            Self::PatchPolicyBlocked => "patch_policy_blocked",
            Self::PatchProjectConfigUnreadable => "patch_project_config_unreadable",
            Self::PatchRuleScriptFailed => "patch_rule_script_failed",
            Self::PatchRuleUnsupported => "patch_rule_unsupported",
            Self::PatchSnapshotActive => "patch_snapshot_active",
            Self::PatchSnapshotDescriptorMissing => "patch_snapshot_descriptor_missing",
            Self::PatchSnapshotMalformed => "patch_snapshot_malformed",
            Self::PatchSnapshotUnsupportedVersion => "patch_snapshot_unsupported_version",
            Self::PatchSourceUnsynced => "patch_source_unsynced",
            Self::PatchSubjectIncomplete => "patch_subject_incomplete",
            Self::PatchUnexpectedArtifactType => "patch_unexpected_artifact_type",
            Self::PatchUnexpectedLayerMediaType => "patch_unexpected_layer_media_type",
            Self::PatchUnexpectedManifest => "patch_unexpected_manifest",
            Self::PatchWrongLayerCount => "patch_wrong_layer_count",
            Self::PathEscape => "path_escape",
            Self::PayloadTypeUnsupported => "payload_type_unsupported",
            Self::PermissionDenied => "permission_denied",
            Self::PinDigestMismatch => "pin_digest_mismatch",
            Self::PinnedIdentifierMissingDigest => "pinned_identifier_missing_digest",
            Self::PlainHttpIndexNotAllowed => "plain_http_index_not_allowed",
            Self::PlatformAmbiguous => "platform_ambiguous",
            Self::PlatformRequired => "platform_required",
            Self::PredicateNotJson => "predicate_not_json",
            Self::PredicateTooLarge => "predicate_too_large",
            Self::PredicateTypeMismatch => "predicate_type_mismatch",
            Self::ProjectAlreadyExists => "project_already_exists",
            Self::ProjectDirNotAbsolute => "project_dir_not_absolute",
            Self::ProjectEnvInvalidKey => "project_env_invalid_key",
            Self::ProjectEnvInvalidSeparator => "project_env_invalid_separator",
            Self::ProjectEnvInvalidValue => "project_env_invalid_value",
            Self::ProjectEnvPathSeparatorInValue => "project_env_path_separator_in_value",
            Self::ProjectEnvReservedKey => "project_env_reserved_key",
            Self::ProjectEnvSeparatorEdgedValue => "project_env_separator_edged_value",
            Self::ProjectEnvSeparatorOnNonList => "project_env_separator_on_non_list",
            Self::ProjectEnvUnknownModifier => "project_env_unknown_modifier",
            Self::ProjectEnvUnknownValueField => "project_env_unknown_value_field",
            Self::ProjectFileTooLarge => "project_file_too_large",
            Self::ProjectInternalFile => "project_internal_file",
            Self::ProjectIo => "project_io",
            Self::ProjectLoadFailed => "project_load_failed",
            Self::ProjectLocked => "project_locked",
            Self::ProjectManifestEditDiverged => "project_manifest_edit_diverged",
            Self::ProjectManifestNotEditable => "project_manifest_not_editable",
            Self::ProjectRegistryIo => "project_registry_io",
            Self::ProjectResolutionBlocked => "project_resolution_blocked",
            Self::ProjectTomlInvalid => "project_toml_invalid",
            Self::ProjectTomlSerialize => "project_toml_serialize",
            Self::ProvenanceVersionUnsupported => "provenance_version_unsupported",
            Self::PruneDigestTag => "prune_digest_tag",
            Self::PruneIndexStale => "prune_index_stale",
            Self::PruneNoIndex => "prune_no_index",
            Self::PruneNotAPrerelease => "prune_not_a_prerelease",
            Self::PrunePackageNotBare => "prune_package_not_bare",
            Self::PruneRefusedDurable => "prune_refused_durable",
            Self::PruneRefusedPending => "prune_refused_pending",
            Self::PruneSharedVersion => "prune_shared_version",
            Self::PruneTagStillPresent => "prune_tag_still_present",
            Self::PublisherMismatch => "publisher_mismatch",
            Self::PublishersInvalid => "publishers_invalid",
            Self::PublishersRequired => "publishers_required",
            Self::PublishersUnrecognized => "publishers_unrecognized",
            Self::PullRequestUnmergeable => "pull_request_unmergeable",
            Self::PushOptionRefused => "push_option_refused",
            Self::RecordExemptionRefused => "record_exemption_refused",
            Self::RecordInputsIncomplete => "record_inputs_incomplete",
            Self::RecordNameNotAFilename => "record_name_not_a_filename",
            Self::RecordSerializeFailed => "record_serialize_failed",
            Self::RecordSinkSymlink => "record_sink_symlink",
            Self::RecordTemplateNotUnique => "record_template_not_unique",
            Self::RecordTemplateUnknownPlaceholder => "record_template_unknown_placeholder",
            Self::RecordWriteFailed => "record_write_failed",
            Self::RecordsRequiredWithoutSink => "records_required_without_sink",
            Self::ReferrersUnsupported => "referrers_unsupported",
            Self::RegistryAuthFailed => "registry_auth_failed",
            Self::RegistryDeleteUnsupported => "registry_delete_unsupported",
            Self::RegistryProxyAuthFailed => "registry_proxy_auth_failed",
            Self::RegistryTransient => "registry_transient",
            Self::RegistryUnavailable => "registry_unavailable",
            Self::RegistryUnreachable => "registry_unreachable",
            Self::RekorInclusionProofAbsent => "rekor_inclusion_proof_absent",
            Self::RekorSetAbsentTsaPresent => "rekor_set_absent_tsa_present",
            Self::RekorSetInvalid => "rekor_set_invalid",
            Self::RekorSetMalformed => "rekor_set_malformed",
            Self::RekorUploadRequiredForKeyless => "rekor_upload_required_for_keyless",
            Self::RemovedSpelling => "removed_spelling",
            Self::RenderedConfigTooLarge => "rendered_config_too_large",
            Self::RepositoryEscapesIndexHome => "repository_escapes_index_home",
            Self::RepositoryMismatch => "repository_mismatch",
            Self::RepositoryNotFound => "repository_not_found",
            Self::RequiredPathMissing => "required_path_missing",
            Self::RequiredPlatformInvalid => "required_platform_invalid",
            Self::RequiredPlatformMissing => "required_platform_missing",
            Self::RequiredPlatformWithoutArch => "required_platform_without_arch",
            Self::RequiredPlatformsEmpty => "required_platforms_empty",
            Self::ReservedEnvKey => "reserved_env_key",
            Self::ReservedGroupName => "reserved_group_name",
            Self::ResolveTimeout => "resolve_timeout",
            Self::RetiredEnv => "retired_env",
            Self::RootDocumentDigestMismatch => "root_document_digest_mismatch",
            Self::RootDocumentMissingField => "root_document_missing_field",
            Self::RootDocumentNotFound => "root_document_not_found",
            Self::RootDocumentNotObject => "root_document_not_object",
            Self::RootDocumentParse => "root_document_parse",
            Self::RootNameMismatch => "root_name_mismatch",
            Self::RootReferencesUnwrittenObject => "root_references_unwritten_object",
            Self::RootRepositoryMismatch => "root_repository_mismatch",
            Self::RuleSetInvalid => "rule_set_invalid",
            Self::SameFilesystemCheckFailed => "same_filesystem_check_failed",
            Self::SbomMediaTypeUnsupported => "sbom_media_type_unsupported",
            Self::SecretReferenceInvalid => "secret_reference_invalid",
            Self::SecretReferenceMalformed => "secret_reference_malformed",
            Self::SecretReferenceUnreadable => "secret_reference_unreadable",
            Self::SelectionAmbiguous => "selection_ambiguous",
            Self::SelfForkRefused => "self_fork_refused",
            Self::SelfReleaseUnparseable => "self_release_unparseable",
            Self::SelfUpdateNoRelease => "self_update_no_release",
            Self::SelfVersionUnparseable => "self_version_unparseable",
            Self::SelfVersionUnreadable => "self_version_unreadable",
            Self::SeparatorEdgedListValue => "separator_edged_list_value",
            Self::SessionPathNotAbsolute => "session_path_not_absolute",
            Self::SessionPathNotUtf8 => "session_path_not_utf8",
            Self::SessionPathUnencodable => "session_path_unencodable",
            Self::SetupBootstrapFailed => "setup_bootstrap_failed",
            Self::SetupIo => "setup_io",
            Self::SetupProfileSubprocess => "setup_profile_subprocess",
            Self::ShardCollision => "shard_collision",
            Self::ShellSectionInProject => "shell_section_in_project",
            Self::ShimClaimUnfulfilled => "shim_claim_unfulfilled",
            Self::ShimNameInvalid => "shim_name_invalid",
            Self::ShimNameNotClaimed => "shim_name_not_claimed",
            Self::ShimNamesNotEnumerable => "shim_names_not_enumerable",
            Self::ShortBlobRead => "short_blob_read",
            Self::SidecarRequiresSignature => "sidecar_requires_signature",
            Self::SignatureInvalid => "signature_invalid",
            Self::SigstoreAuthorityInvalid => "sigstore_authority_invalid",
            Self::SigstoreProxyAuthFailed => "sigstore_proxy_auth_failed",
            Self::SigstoreRekorUrlMissing => "sigstore_rekor_url_missing",
            Self::SigstoreTableKeyMismatch => "sigstore_table_key_mismatch",
            Self::SigstoreTrustedRootMissing => "sigstore_trusted_root_missing",
            Self::SimpleSigningClaimUnsupported => "simple_signing_claim_unsupported",
            Self::SingleflightAbandoned => "singleflight_abandoned",
            Self::SingleflightCapacityExceeded => "singleflight_capacity_exceeded",
            Self::SingleflightFailed => "singleflight_failed",
            Self::SingleflightTimeout => "singleflight_timeout",
            Self::SsrfForbiddenTarget => "ssrf_forbidden_target",
            Self::StatementSubjectAbsent => "statement_subject_absent",
            Self::StatementSubjectMismatch => "statement_subject_mismatch",
            Self::StatementSubjectWeakAlgorithm => "statement_subject_weak_algorithm",
            Self::StatementTypeUnsupported => "statement_type_unsupported",
            Self::SubjectDigestMismatch => "subject_digest_mismatch",
            Self::SubjectDigestUnsupported => "subject_digest_unsupported",
            Self::SymlinkNotFound => "symlink_not_found",
            Self::SymlinkRequiresTag => "symlink_requires_tag",
            Self::SymlinkWalkIo => "symlink_walk_io",
            Self::SystemConfigInvalid => "system_config_invalid",
            Self::TagNotAnImageIndex => "tag_not_an_image_index",
            Self::TagNotFound => "tag_not_found",
            Self::TargetNotAnImageIndex => "target_not_an_image_index",
            Self::TargetNotFound => "target_not_found",
            Self::TaskPanicked => "task_panicked",
            Self::TelemetrySectionInProject => "telemetry_section_in_project",
            Self::TemplateAmbiguousDependencyRef => "template_ambiguous_dependency_ref",
            Self::TemplateAmbiguousSelfEnvRef => "template_ambiguous_self_env_ref",
            Self::TemplateDependencyNotInstalled => "template_dependency_not_installed",
            Self::TemplateDisallowedToken => "template_disallowed_token",
            Self::TemplateModifierNotApplicable => "template_modifier_not_applicable",
            Self::TemplateUndefinedSelfEnvRef => "template_undefined_self_env_ref",
            Self::TemplateUnknownDependencyRef => "template_unknown_dependency_ref",
            Self::TemplateUnknownField => "template_unknown_field",
            Self::TemplateUnknownModifier => "template_unknown_modifier",
            Self::TemplateUnknownToken => "template_unknown_token",
            Self::TemplateValueTooLarge => "template_value_too_large",
            Self::TerminalOutputRefused => "terminal_output_refused",
            Self::TooManyAttestations => "too_many_attestations",
            Self::ToolSkippedOnPlatform => "tool_skipped_on_platform",
            Self::ToolchainDirGroupOrWorldWritable => "toolchain_dir_group_or_world_writable",
            Self::ToolchainDirInaccessible => "toolchain_dir_inaccessible",
            Self::ToolchainDirInsideGlobalToolchainTree => "toolchain_dir_inside_global_toolchain_tree",
            Self::ToolchainDirIsContainmentAnchor => "toolchain_dir_is_containment_anchor",
            Self::ToolchainDirNoContainmentAnchor => "toolchain_dir_no_containment_anchor",
            Self::ToolchainDirNotADirectory => "toolchain_dir_not_a_directory",
            Self::ToolchainDirNotOwnerOwned => "toolchain_dir_not_owner_owned",
            Self::ToolchainDirOutsideHome => "toolchain_dir_outside_home",
            Self::ToolchainDirParentComponent => "toolchain_dir_parent_component",
            Self::ToolchainDirRelative => "toolchain_dir_relative",
            Self::ToolchainDirSystemPrefix => "toolchain_dir_system_prefix",
            Self::ToolchainDirUnexpandable => "toolchain_dir_unexpandable",
            Self::ToolchainNameControlCharacter => "toolchain_name_control_character",
            Self::ToolchainNameEmpty => "toolchain_name_empty",
            Self::ToolchainNamePathPrefix => "toolchain_name_path_prefix",
            Self::ToolchainNameRelative => "toolchain_name_relative",
            Self::ToolchainNameSeparator => "toolchain_name_separator",
            Self::ToolchainNameTrailingDotOrSpace => "toolchain_name_trailing_dot_or_space",
            Self::TransparencyBodyMismatch => "transparency_body_mismatch",
            Self::TransparencyLogBindingMismatch => "transparency_log_binding_mismatch",
            Self::TransparencyLogKeyUnavailable => "transparency_log_key_unavailable",
            Self::TransparencyLogResponseInvalid => "transparency_log_response_invalid",
            Self::TransparencyLogUnavailable => "transparency_log_unavailable",
            Self::TransparencyLogUnreachable => "transparency_log_unreachable",
            Self::TraversalLimitExceeded => "traversal_limit_exceeded",
            Self::TrustPolicyInvalid => "trust_policy_invalid",
            Self::TrustRootFetchFailed => "trust_root_fetch_failed",
            Self::TrustRootLoad => "trust_root_load",
            Self::TrustRootUnavailable => "trust_root_unavailable",
            Self::TrustRootUnreadable => "trust_root_unreadable",
            Self::TrustSigstoreRetired => "trust_sigstore_retired",
            Self::TrustedRootInvalid => "trusted_root_invalid",
            Self::TrustedRootReadFailed => "trusted_root_read_failed",
            Self::UnclaimedPackage => "unclaimed_package",
            Self::UndeclaredBinary => "undeclared_binary",
            Self::UndeclaredLibc => "undeclared_libc",
            Self::UnexpectedArtifactType => "unexpected_artifact_type",
            Self::UnexpectedLayerMediaType => "unexpected_layer_media_type",
            Self::UnexpectedManifestType => "unexpected_manifest_type",
            Self::UnfollowedRedirect => "unfollowed_redirect",
            Self::UnknownCompareStatus => "unknown_compare_status",
            Self::UnknownEnvModifier => "unknown_env_modifier",
            Self::UnknownGroup => "unknown_group",
            Self::UnknownGroupSection => "unknown_group_section",
            Self::UnparseableElf => "unparseable_elf",
            Self::UnrecognizedDynamicLoader => "unrecognized_dynamic_loader",
            Self::UnresolvedTag => "unresolved_tag",
            Self::UnsafeDestination => "unsafe_destination",
            Self::UnsignedRejectedByPolicy => "unsigned_rejected_by_policy",
            Self::UnsignedTypeUnsupported => "unsigned_type_unsupported",
            Self::UnsupportedDeclarationHashVersion => "unsupported_declaration_hash_version",
            Self::UnsupportedIndexFormat => "unsupported_index_format",
            Self::UnsupportedKeyBackend => "unsupported_key_backend",
            Self::UnsupportedLockVersion => "unsupported_lock_version",
            Self::UnsupportedLogoFormat => "unsupported_logo_format",
            Self::UnsupportedMediaType => "unsupported_media_type",
            Self::UnsupportedTransparencyLogEntryKind => "unsupported_transparency_log_entry_kind",
            Self::UnyankTagNotCurated => "unyank_tag_not_curated",
            Self::UpdateSectionInProject => "update_section_in_project",
            Self::Usage => "usage",
            Self::UseVersionInvalid => "use_version_invalid",
            Self::UseVersionLoop => "use_version_loop",
            Self::UseVersionMismatch => "use_version_mismatch",
            Self::UseVersionNoHome => "use_version_no_home",
            Self::UseVersionNotApplicable => "use_version_not_applicable",
            Self::UseVersionNotDeclared => "use_version_not_declared",
            Self::UseVersionNotFound => "use_version_not_found",
            Self::UseVersionNotInstalled => "use_version_not_installed",
            Self::UseVersionSinglePlatform => "use_version_single_platform",
            Self::UseVersionStartFailed => "use_version_start_failed",
            Self::UseVersionTooOld => "use_version_too_old",
            Self::UseVersionUnreadable => "use_version_unreadable",
            Self::UsersApiUnavailable => "users_api_unavailable",
            Self::VendorOutputNotEmpty => "vendor_output_not_empty",
            Self::VendorPathUnrepresentable => "vendor_path_unrepresentable",
            Self::VersionInvalid => "version_invalid",
            Self::WalkedDigestMismatch => "walked_digest_mismatch",
            Self::WritablePackageInvalid => "writable_package_invalid",
            Self::WrongLayerCount => "wrong_layer_count",
            Self::YankTagNotCurated => "yank_tag_not_curated",
            Self::YankUnyankOverlap => "yank_unyank_overlap",
            Self::YankedRefused => "yanked_refused",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "a table with one arm per entry")]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "activation_failed" => Self::ActivationFailed,
            "agnostic_platform_libc_claim" => Self::AgnosticPlatformLibcClaim,
            "ambiguous_extra_ca_certs" => Self::AmbiguousExtraCaCerts,
            "ambiguous_host_platform_manifest" => Self::AmbiguousHostPlatformManifest,
            "ambiguous_trust_root" => Self::AmbiguousTrustRoot,
            "announce_failed" => Self::AnnounceFailed,
            "any_pin_not_advertised_as_any" => Self::AnyPinNotAdvertisedAsAny,
            "any_pin_provenance_unavailable" => Self::AnyPinProvenanceUnavailable,
            "archive_entry_case_collision" => Self::ArchiveEntryCaseCollision,
            "archive_entry_escape" => Self::ArchiveEntryEscape,
            "archive_extracted_no_entries" => Self::ArchiveExtractedNoEntries,
            "archive_extraction_cap_exceeded" => Self::ArchiveExtractionCapExceeded,
            "archive_gnu_sparse_unsupported" => Self::ArchiveGnuSparseUnsupported,
            "archive_hard_link_escape" => Self::ArchiveHardLinkEscape,
            "archive_internal" => Self::ArchiveInternal,
            "archive_io" => Self::ArchiveIo,
            "archive_symlink_escape" => Self::ArchiveSymlinkEscape,
            "archive_tar_invalid" => Self::ArchiveTarInvalid,
            "archive_unsupported_format" => Self::ArchiveUnsupportedFormat,
            "archive_zip_invalid" => Self::ArchiveZipInvalid,
            "artifact_not_a_package" => Self::ArtifactNotAPackage,
            "attestation_budget_exhausted" => Self::AttestationBudgetExhausted,
            "attestation_not_found" => Self::AttestationNotFound,
            "attestation_payload_too_large" => Self::AttestationPayloadTooLarge,
            "attestation_too_large" => Self::AttestationTooLarge,
            "auth_env_missing" => Self::AuthEnvMissing,
            "bin_scan_failed" => Self::BinScanFailed,
            "bin_scan_unsupported_host" => Self::BinScanUnsupportedHost,
            "binding_already_exists" => Self::BindingAlreadyExists,
            "binding_ambiguous" => Self::BindingAmbiguous,
            "binding_from_invalid" => Self::BindingFromInvalid,
            "binding_not_found" => Self::BindingNotFound,
            "binding_not_selected" => Self::BindingNotSelected,
            "binding_platform_invalid" => Self::BindingPlatformInvalid,
            "binding_table_invalid" => Self::BindingTableInvalid,
            "binding_value_invalid" => Self::BindingValueInvalid,
            "binding_value_missing_registry" => Self::BindingValueMissingRegistry,
            "blob_dir_io" => Self::BlobDirIo,
            "blob_dir_not_found" => Self::BlobDirNotFound,
            "blob_not_found" => Self::BlobNotFound,
            "bot_identity" => Self::BotIdentity,
            "build_receipt_not_found" => Self::BuildReceiptNotFound,
            "builder_mismatch" => Self::BuilderMismatch,
            "bundle_parse_failed" => Self::BundleParseFailed,
            "cache_dir_refused" => Self::CacheDirRefused,
            "cache_entry_denied" => Self::CacheEntryDenied,
            "cache_entry_io" => Self::CacheEntryIo,
            "cache_limit_invalid" => Self::CacheLimitInvalid,
            "cache_lock_denied" => Self::CacheLockDenied,
            "cache_lock_io" => Self::CacheLockIo,
            "cache_not_configured" => Self::CacheNotConfigured,
            "cache_prune_locked" => Self::CachePruneLocked,
            "cache_read_only" => Self::CacheReadOnly,
            "candidate_limit_exhausted" => Self::CandidateLimitExhausted,
            "catalog_document_absent" => Self::CatalogDocumentAbsent,
            "cert_chain_invalid" => Self::CertChainInvalid,
            "certificate_validity_window" => Self::CertificateValidityWindow,
            "ci_export_write" => Self::CiExportWrite,
            "ci_missing_env" => Self::CiMissingEnv,
            "ci_output_file_write" => Self::CiOutputFileWrite,
            "client_internal" => Self::ClientInternal,
            "client_io" => Self::ClientIo,
            "client_serialization" => Self::ClientSerialization,
            "command_not_executable" => Self::CommandNotExecutable,
            "command_not_found" => Self::CommandNotFound,
            "command_trampoline_refused" => Self::CommandTrampolineRefused,
            "committed_tags_dropped" => Self::CommittedTagsDropped,
            "compression_create" => Self::CompressionCreate,
            "compression_decode_only" => Self::CompressionDecodeOnly,
            "compression_engine_init" => Self::CompressionEngineInit,
            "compression_io" => Self::CompressionIo,
            "compression_open" => Self::CompressionOpen,
            "compression_unknown_format" => Self::CompressionUnknownFormat,
            "config_chain_conflict" => Self::ConfigChainConflict,
            "config_document_invalid" => Self::ConfigDocumentInvalid,
            "config_edit_io" => Self::ConfigEditIo,
            "config_edit_locked" => Self::ConfigEditLocked,
            "config_edit_malformed" => Self::ConfigEditMalformed,
            "config_edit_parse" => Self::ConfigEditParse,
            "config_edit_too_large" => Self::ConfigEditTooLarge,
            "config_file_not_found" => Self::ConfigFileNotFound,
            "config_file_too_large" => Self::ConfigFileTooLarge,
            "config_io" => Self::ConfigIo,
            "config_list_too_long" => Self::ConfigListTooLong,
            "config_parse" => Self::ConfigParse,
            "config_path_contains_separator" => Self::ConfigPathContainsSeparator,
            "config_path_unexpandable" => Self::ConfigPathUnexpandable,
            "config_push_notice_denied" => Self::ConfigPushNoticeDenied,
            "config_push_platform_requires_legacy" => Self::ConfigPushPlatformRequiresLegacy,
            "config_requires_newer_ocx" => Self::ConfigRequiresNewerOcx,
            "credential_helper_failed" => Self::CredentialHelperFailed,
            "credential_helper_invalid_json" => Self::CredentialHelperInvalidJson,
            "credential_helper_not_installed" => Self::CredentialHelperNotInstalled,
            "credential_helper_not_on_path" => Self::CredentialHelperNotOnPath,
            "credential_helper_timeout" => Self::CredentialHelperTimeout,
            "credential_helper_unsafe_path" => Self::CredentialHelperUnsafePath,
            "credential_lookup_aborted" => Self::CredentialLookupAborted,
            "credential_store_write" => Self::CredentialStoreWrite,
            "declared_binary_not_executable" => Self::DeclaredBinaryNotExecutable,
            "decompression_cap_exceeded" => Self::DecompressionCapExceeded,
            "delete_needs_tag" => Self::DeleteNeedsTag,
            "dependency_ambiguous_platform" => Self::DependencyAmbiguousPlatform,
            "dependency_conflict" => Self::DependencyConflict,
            "dependency_declaration_invalid" => Self::DependencyDeclarationInvalid,
            "dependency_manifest_not_found" => Self::DependencyManifestNotFound,
            "dependency_no_compatible_platform" => Self::DependencyNoCompatiblePlatform,
            "dependency_not_found" => Self::DependencyNotFound,
            "dependency_pin_resolution_failed" => Self::DependencyPinResolutionFailed,
            "dependency_pin_verification_failed" => Self::DependencyPinVerificationFailed,
            "dependency_pinned_to_image_index" => Self::DependencyPinnedToImageIndex,
            "dependency_routing_failed" => Self::DependencyRoutingFailed,
            "dependency_setup_failed" => Self::DependencySetupFailed,
            "desc_disappeared" => Self::DescDisappeared,
            "destination_check_io" => Self::DestinationCheckIo,
            "destination_not_a_directory" => Self::DestinationNotADirectory,
            "destination_not_empty" => Self::DestinationNotEmpty,
            "destination_through_symlink" => Self::DestinationThroughSymlink,
            "digest_mismatch" => Self::DigestMismatch,
            "direct_digest_pin_in_any_target" => Self::DirectDigestPinInAnyTarget,
            "dispatch_object_digest_mismatch" => Self::DispatchObjectDigestMismatch,
            "docker_credential_retrieval" => Self::DockerCredentialRetrieval,
            "document_artifact_unexpected" => Self::DocumentArtifactUnexpected,
            "document_not_found" => Self::DocumentNotFound,
            "document_push_tag_invalid" => Self::DocumentPushTagInvalid,
            "document_push_tag_kind_conflict" => Self::DocumentPushTagKindConflict,
            "document_push_tag_overwrite_refused" => Self::DocumentPushTagOverwriteRefused,
            "document_signature_required" => Self::DocumentSignatureRequired,
            "document_too_large" => Self::DocumentTooLarge,
            "duplicate_binding_across_groups" => Self::DuplicateBindingAcrossGroups,
            "duplicate_owner" => Self::DuplicateOwner,
            "duplicate_platform_key" => Self::DuplicatePlatformKey,
            "empty_group_filter" => Self::EmptyGroupFilter,
            "empty_push_set" => Self::EmptyPushSet,
            "endpoint_unresolvable" => Self::EndpointUnresolvable,
            "entry_point_collision" => Self::EntryPointCollision,
            "envrc_exists" => Self::EnvrcExists,
            "export_dir_invalid" => Self::ExportDirInvalid,
            "export_not_found" => Self::ExportNotFound,
            "export_platform_required" => Self::ExportPlatformRequired,
            "extra_ca_certs_invalid" => Self::ExtraCaCertsInvalid,
            "extra_ca_certs_not_utf8" => Self::ExtraCaCertsNotUtf8,
            "extra_ca_certs_pem_invalid" => Self::ExtraCaCertsPemInvalid,
            "extra_ca_certs_read_failed" => Self::ExtraCaCertsReadFailed,
            "extra_ca_file_invalid" => Self::ExtraCaFileInvalid,
            "extra_ca_file_too_large" => Self::ExtraCaFileTooLarge,
            "extra_ca_unreadable" => Self::ExtraCaUnreadable,
            "extra_ca_value_invalid" => Self::ExtraCaValueInvalid,
            "extra_ca_value_too_large" => Self::ExtraCaValueTooLarge,
            "feature_mismatch" => Self::FeatureMismatch,
            "file_io" => Self::FileIo,
            "forbidden_registry_target" => Self::ForbiddenRegistryTarget,
            "forge_auth_failed" => Self::ForgeAuthFailed,
            "forge_capability_unavailable" => Self::ForgeCapabilityUnavailable,
            "forge_client_build" => Self::ForgeClientBuild,
            "forge_credential_missing" => Self::ForgeCredentialMissing,
            "forge_decode" => Self::ForgeDecode,
            "forge_failed" => Self::ForgeFailed,
            "forge_kind_unknown" => Self::ForgeKindUnknown,
            "forge_missing_field" => Self::ForgeMissingField,
            "forge_non_fast_forward" => Self::ForgeNonFastForward,
            "forge_proxy_auth_failed" => Self::ForgeProxyAuthFailed,
            "forge_publisher_not_allowlisted" => Self::ForgePublisherNotAllowlisted,
            "forge_push_access_denied" => Self::ForgePushAccessDenied,
            "forge_push_refused" => Self::ForgePushRefused,
            "forge_request_encode" => Self::ForgeRequestEncode,
            "forge_required" => Self::ForgeRequired,
            "forge_stale_lease" => Self::ForgeStaleLease,
            "forge_status" => Self::ForgeStatus,
            "forge_transient" => Self::ForgeTransient,
            "forge_transport_failed" => Self::ForgeTransportFailed,
            "forge_transport_operation_unsupported" => Self::ForgeTransportOperationUnsupported,
            "forge_transport_transient" => Self::ForgeTransportTransient,
            "forge_transport_unsupported" => Self::ForgeTransportUnsupported,
            "forge_unavailable" => Self::ForgeUnavailable,
            "fork_base_unreachable" => Self::ForkBaseUnreachable,
            "fork_field_missing" => Self::ForkFieldMissing,
            "fork_host_mismatch" => Self::ForkHostMismatch,
            "fork_not_ready" => Self::ForkNotReady,
            "fork_owner_mismatch" => Self::ForkOwnerMismatch,
            "fork_parent_absent" => Self::ForkParentAbsent,
            "fork_parent_mismatch" => Self::ForkParentMismatch,
            "frozen_refused" => Self::FrozenRefused,
            "fulcio_bad_request" => Self::FulcioBadRequest,
            "fulcio_unavailable" => Self::FulcioUnavailable,
            "git_command_failed" => Self::GitCommandFailed,
            "git_push_failed" => Self::GitPushFailed,
            "git_unavailable" => Self::GitUnavailable,
            "group_holds_direct_binding" => Self::GroupHoldsDirectBinding,
            "host_resolution_failed" => Self::HostResolutionFailed,
            "identity_mismatch" => Self::IdentityMismatch,
            "identity_token_file_permissive" => Self::IdentityTokenFilePermissive,
            "image_index_named_by_digest" => Self::ImageIndexNamedByDigest,
            "index_catalog_expired" => Self::IndexCatalogExpired,
            "index_catalog_rollback" => Self::IndexCatalogRollback,
            "index_catalog_through_mirror" => Self::IndexCatalogThroughMirror,
            "index_dispatch_digest_mismatch" => Self::IndexDispatchDigestMismatch,
            "index_http_failed" => Self::IndexHttpFailed,
            "index_http_transient" => Self::IndexHttpTransient,
            "index_manifest_not_found" => Self::IndexManifestNotFound,
            "index_package_not_in_catalog" => Self::IndexPackageNotInCatalog,
            "index_path_invalid" => Self::IndexPathInvalid,
            "index_proxy_auth_failed" => Self::IndexProxyAuthFailed,
            "index_publisher_mismatch" => Self::IndexPublisherMismatch,
            "index_publishers_invalid" => Self::IndexPublishersInvalid,
            "index_publishers_missing" => Self::IndexPublishersMissing,
            "index_publishers_unrecognized" => Self::IndexPublishersUnrecognized,
            "index_resolution_blocked" => Self::IndexResolutionBlocked,
            "index_serialization" => Self::IndexSerialization,
            "index_signature_invalid" => Self::IndexSignatureInvalid,
            "index_signature_not_found" => Self::IndexSignatureNotFound,
            "index_singleflight_failed" => Self::IndexSingleflightFailed,
            "index_source_failed" => Self::IndexSourceFailed,
            "index_source_not_published" => Self::IndexSourceNotPublished,
            "index_trust_root_unavailable" => Self::IndexTrustRootUnavailable,
            "integration_key_invalid" => Self::IntegrationKeyInvalid,
            "integration_too_large" => Self::IntegrationTooLarge,
            "integrations_too_large" => Self::IntegrationsTooLarge,
            "internal" => Self::Internal,
            "internal_path_invalid" => Self::InternalPathInvalid,
            "invalid_auth_type" => Self::InvalidAuthType,
            "invalid_binary_name" => Self::InvalidBinaryName,
            "invalid_binding_name" => Self::InvalidBindingName,
            "invalid_boolean_string" => Self::InvalidBooleanString,
            "invalid_build_metadata" => Self::InvalidBuildMetadata,
            "invalid_command_line" => Self::InvalidCommandLine,
            "invalid_digest" => Self::InvalidDigest,
            "invalid_encoding" => Self::InvalidEncoding,
            "invalid_endpoint_url" => Self::InvalidEndpointUrl,
            "invalid_env" => Self::InvalidEnv,
            "invalid_group_name" => Self::InvalidGroupName,
            "invalid_identifier" => Self::InvalidIdentifier,
            "invalid_image_index" => Self::InvalidImageIndex,
            "invalid_index_url" => Self::InvalidIndexUrl,
            "invalid_layer_layout" => Self::InvalidLayerLayout,
            "invalid_layer_ref" => Self::InvalidLayerRef,
            "invalid_list_separator" => Self::InvalidListSeparator,
            "invalid_logo_content" => Self::InvalidLogoContent,
            "invalid_managed_config_source" => Self::InvalidManagedConfigSource,
            "invalid_manifest" => Self::InvalidManifest,
            "invalid_owner_login" => Self::InvalidOwnerLogin,
            "invalid_platform" => Self::InvalidPlatform,
            "invalid_repo_coordinate" => Self::InvalidRepoCoordinate,
            "invalid_tag" => Self::InvalidTag,
            "invalid_toolchain_name_charset" => Self::InvalidToolchainNameCharset,
            "invalid_version_spec" => Self::InvalidVersionSpec,
            "issuer_mismatch" => Self::IssuerMismatch,
            "json_serialization" => Self::JsonSerialization,
            "key_backend_unavailable" => Self::KeyBackendUnavailable,
            "key_malformed" => Self::KeyMalformed,
            "key_reference_invalid" => Self::KeyReferenceInvalid,
            "key_unreadable" => Self::KeyUnreadable,
            "launch_spawn_failed" => Self::LaunchSpawnFailed,
            "launcher_path_not_utf8" => Self::LauncherPathNotUtf8,
            "launcher_record_refused" => Self::LauncherRecordRefused,
            "launcher_unsafe_character" => Self::LauncherUnsafeCharacter,
            "layer_layout_failed" => Self::LayerLayoutFailed,
            "layer_list_invalid" => Self::LayerListInvalid,
            "layer_not_staged" => Self::LayerNotStaged,
            "layer_size_exceeded" => Self::LayerSizeExceeded,
            "libc_lint_read" => Self::LibcLintRead,
            "libc_lint_scan_failed" => Self::LibcLintScanFailed,
            "libc_scan_scope_modifier" => Self::LibcScanScopeModifier,
            "libc_scan_scope_unresolvable" => Self::LibcScanScopeUnresolvable,
            "link_path_occupied" => Self::LinkPathOccupied,
            "list_separator_invalid" => Self::ListSeparatorInvalid,
            "lock_declared_mismatch" => Self::LockDeclaredMismatch,
            "lock_missing" => Self::LockMissing,
            "lock_repository_not_bare" => Self::LockRepositoryNotBare,
            "lock_stale" => Self::LockStale,
            "login_rejected" => Self::LoginRejected,
            "malformed_catalog_key" => Self::MalformedCatalogKey,
            "malformed_fork_full_name" => Self::MalformedForkFullName,
            "malformed_index_document" => Self::MalformedIndexDocument,
            "malformed_physical_ref" => Self::MalformedPhysicalRef,
            "malformed_physical_repository" => Self::MalformedPhysicalRepository,
            "malformed_repository" => Self::MalformedRepository,
            "malformed_root_document" => Self::MalformedRootDocument,
            "managed_config_contains_managed_section" => Self::ManagedConfigContainsManagedSection,
            "managed_config_entry_too_large" => Self::ManagedConfigEntryTooLarge,
            "managed_config_input_not_found" => Self::ManagedConfigInputNotFound,
            "managed_config_invalid" => Self::ManagedConfigInvalid,
            "managed_config_invalid_archive" => Self::ManagedConfigInvalidArchive,
            "managed_config_invalid_toml" => Self::ManagedConfigInvalidToml,
            "managed_config_key_by_path" => Self::ManagedConfigKeyByPath,
            "managed_config_layer_digest_mismatch" => Self::ManagedConfigLayerDigestMismatch,
            "managed_config_layer_size_exceeded" => Self::ManagedConfigLayerSizeExceeded,
            "managed_config_missing_config_toml" => Self::ManagedConfigMissingConfigToml,
            "managed_config_no_any_platform" => Self::ManagedConfigNoAnyPlatform,
            "managed_config_no_gzip_layer" => Self::ManagedConfigNoGzipLayer,
            "managed_config_payload_invalid_toml" => Self::ManagedConfigPayloadInvalidToml,
            "managed_config_payload_read_failed" => Self::ManagedConfigPayloadReadFailed,
            "managed_config_payload_too_large" => Self::ManagedConfigPayloadTooLarge,
            "managed_config_snapshot_write" => Self::ManagedConfigSnapshotWrite,
            "managed_config_source_not_found" => Self::ManagedConfigSourceNotFound,
            "managed_config_stage_failed" => Self::ManagedConfigStageFailed,
            "managed_config_unexpected_manifest" => Self::ManagedConfigUnexpectedManifest,
            "managed_config_update_failed" => Self::ManagedConfigUpdateFailed,
            "managed_path_relative" => Self::ManagedPathRelative,
            "manifest_not_found" => Self::ManifestNotFound,
            "merge_request_unconfirmed" => Self::MergeRequestUnconfirmed,
            "metadata_ambiguous" => Self::MetadataAmbiguous,
            "metadata_blob_too_large" => Self::MetadataBlobTooLarge,
            "metadata_invalid_layer_path" => Self::MetadataInvalidLayerPath,
            "metadata_required" => Self::MetadataRequired,
            "mirror_config_invalid" => Self::MirrorConfigInvalid,
            "missing_base_ref" => Self::MissingBaseRef,
            "missing_head_root" => Self::MissingHeadRoot,
            "missing_list_separator" => Self::MissingListSeparator,
            "multiple_attestations" => Self::MultipleAttestations,
            "multiple_signatures" => Self::MultipleSignatures,
            "nested_image_index" => Self::NestedImageIndex,
            "nested_namespace_unsupported" => Self::NestedNamespaceUnsupported,
            "no_acting_identity" => Self::NoActingIdentity,
            "no_credential_store" => Self::NoCredentialStore,
            "no_curated_tags" => Self::NoCuratedTags,
            "no_host_platform_manifest" => Self::NoHostPlatformManifest,
            "no_identity_provided" => Self::NoIdentityProvided,
            "no_indexable_tag" => Self::NoIndexableTag,
            "no_matching_platform" => Self::NoMatchingPlatform,
            "no_project" => Self::NoProject,
            "no_project_in" => Self::NoProjectIn,
            "no_signatures_found" => Self::NoSignaturesFound,
            "no_usable_bundle" => Self::NoUsableBundle,
            "no_verify_refused" => Self::NoVerifyRefused,
            "non_utf8_wire_name" => Self::NonUtf8WireName,
            "noncanonical_platform_key" => Self::NoncanonicalPlatformKey,
            "not_a_manifest" => Self::NotAManifest,
            "not_in_index" => Self::NotInIndex,
            "observe_raced" => Self::ObserveRaced,
            "ocx_home_needs_no_consent" => Self::OcxHomeNeedsNoConsent,
            "offline_attest_refused" => Self::OfflineAttestRefused,
            "offline_manifest_missing" => Self::OfflineManifestMissing,
            "offline_mode" => Self::OfflineMode,
            "offline_sign_refused" => Self::OfflineSignRefused,
            "oidc_pre_check_failed" => Self::OidcPreCheckFailed,
            "oidc_token_rejected" => Self::OidcTokenRejected,
            "oidc_token_unavailable" => Self::OidcTokenUnavailable,
            "output_write" => Self::OutputWrite,
            "owner_id_mismatch" => Self::OwnerIdMismatch,
            "owner_unknown" => Self::OwnerUnknown,
            "package_authoring_invalid" => Self::PackageAuthoringInvalid,
            "package_file_io" => Self::PackageFileIo,
            "package_internal" => Self::PackageInternal,
            "package_key_invalid" => Self::PackageKeyInvalid,
            "package_key_missing_registry" => Self::PackageKeyMissingRegistry,
            "package_manager_internal_file" => Self::PackageManagerInternalFile,
            "package_not_found" => Self::PackageNotFound,
            "package_serialization" => Self::PackageSerialization,
            "package_task_failed" => Self::PackageTaskFailed,
            "patch_blob_write_failed" => Self::PatchBlobWriteFailed,
            "patch_config_invalid" => Self::PatchConfigInvalid,
            "patch_descriptor_invalid_json" => Self::PatchDescriptorInvalidJson,
            "patch_descriptor_too_large" => Self::PatchDescriptorTooLarge,
            "patch_descriptor_unsupported_version" => Self::PatchDescriptorUnsupportedVersion,
            "patch_descriptor_vanished" => Self::PatchDescriptorVanished,
            "patch_discovery_failed" => Self::PatchDiscoveryFailed,
            "patch_layer_digest_mismatch" => Self::PatchLayerDigestMismatch,
            "patch_layer_size_exceeded" => Self::PatchLayerSizeExceeded,
            "patch_manifest_digest_mismatch" => Self::PatchManifestDigestMismatch,
            "patch_policy_blocked" => Self::PatchPolicyBlocked,
            "patch_project_config_unreadable" => Self::PatchProjectConfigUnreadable,
            "patch_rule_script_failed" => Self::PatchRuleScriptFailed,
            "patch_rule_unsupported" => Self::PatchRuleUnsupported,
            "patch_snapshot_active" => Self::PatchSnapshotActive,
            "patch_snapshot_descriptor_missing" => Self::PatchSnapshotDescriptorMissing,
            "patch_snapshot_malformed" => Self::PatchSnapshotMalformed,
            "patch_snapshot_unsupported_version" => Self::PatchSnapshotUnsupportedVersion,
            "patch_source_unsynced" => Self::PatchSourceUnsynced,
            "patch_subject_incomplete" => Self::PatchSubjectIncomplete,
            "patch_unexpected_artifact_type" => Self::PatchUnexpectedArtifactType,
            "patch_unexpected_layer_media_type" => Self::PatchUnexpectedLayerMediaType,
            "patch_unexpected_manifest" => Self::PatchUnexpectedManifest,
            "patch_wrong_layer_count" => Self::PatchWrongLayerCount,
            "path_escape" => Self::PathEscape,
            "payload_type_unsupported" => Self::PayloadTypeUnsupported,
            "permission_denied" => Self::PermissionDenied,
            "pin_digest_mismatch" => Self::PinDigestMismatch,
            "pinned_identifier_missing_digest" => Self::PinnedIdentifierMissingDigest,
            "plain_http_index_not_allowed" => Self::PlainHttpIndexNotAllowed,
            "platform_ambiguous" => Self::PlatformAmbiguous,
            "platform_required" => Self::PlatformRequired,
            "predicate_not_json" => Self::PredicateNotJson,
            "predicate_too_large" => Self::PredicateTooLarge,
            "predicate_type_mismatch" => Self::PredicateTypeMismatch,
            "project_already_exists" => Self::ProjectAlreadyExists,
            "project_dir_not_absolute" => Self::ProjectDirNotAbsolute,
            "project_env_invalid_key" => Self::ProjectEnvInvalidKey,
            "project_env_invalid_separator" => Self::ProjectEnvInvalidSeparator,
            "project_env_invalid_value" => Self::ProjectEnvInvalidValue,
            "project_env_path_separator_in_value" => Self::ProjectEnvPathSeparatorInValue,
            "project_env_reserved_key" => Self::ProjectEnvReservedKey,
            "project_env_separator_edged_value" => Self::ProjectEnvSeparatorEdgedValue,
            "project_env_separator_on_non_list" => Self::ProjectEnvSeparatorOnNonList,
            "project_env_unknown_modifier" => Self::ProjectEnvUnknownModifier,
            "project_env_unknown_value_field" => Self::ProjectEnvUnknownValueField,
            "project_file_too_large" => Self::ProjectFileTooLarge,
            "project_internal_file" => Self::ProjectInternalFile,
            "project_io" => Self::ProjectIo,
            "project_load_failed" => Self::ProjectLoadFailed,
            "project_locked" => Self::ProjectLocked,
            "project_manifest_edit_diverged" => Self::ProjectManifestEditDiverged,
            "project_manifest_not_editable" => Self::ProjectManifestNotEditable,
            "project_registry_io" => Self::ProjectRegistryIo,
            "project_resolution_blocked" => Self::ProjectResolutionBlocked,
            "project_toml_invalid" => Self::ProjectTomlInvalid,
            "project_toml_serialize" => Self::ProjectTomlSerialize,
            "provenance_version_unsupported" => Self::ProvenanceVersionUnsupported,
            "prune_digest_tag" => Self::PruneDigestTag,
            "prune_index_stale" => Self::PruneIndexStale,
            "prune_no_index" => Self::PruneNoIndex,
            "prune_not_a_prerelease" => Self::PruneNotAPrerelease,
            "prune_package_not_bare" => Self::PrunePackageNotBare,
            "prune_refused_durable" => Self::PruneRefusedDurable,
            "prune_refused_pending" => Self::PruneRefusedPending,
            "prune_shared_version" => Self::PruneSharedVersion,
            "prune_tag_still_present" => Self::PruneTagStillPresent,
            "publisher_mismatch" => Self::PublisherMismatch,
            "publishers_invalid" => Self::PublishersInvalid,
            "publishers_required" => Self::PublishersRequired,
            "publishers_unrecognized" => Self::PublishersUnrecognized,
            "pull_request_unmergeable" => Self::PullRequestUnmergeable,
            "push_option_refused" => Self::PushOptionRefused,
            "record_exemption_refused" => Self::RecordExemptionRefused,
            "record_inputs_incomplete" => Self::RecordInputsIncomplete,
            "record_name_not_a_filename" => Self::RecordNameNotAFilename,
            "record_serialize_failed" => Self::RecordSerializeFailed,
            "record_sink_symlink" => Self::RecordSinkSymlink,
            "record_template_not_unique" => Self::RecordTemplateNotUnique,
            "record_template_unknown_placeholder" => Self::RecordTemplateUnknownPlaceholder,
            "record_write_failed" => Self::RecordWriteFailed,
            "records_required_without_sink" => Self::RecordsRequiredWithoutSink,
            "referrers_unsupported" => Self::ReferrersUnsupported,
            "registry_auth_failed" => Self::RegistryAuthFailed,
            "registry_delete_unsupported" => Self::RegistryDeleteUnsupported,
            "registry_proxy_auth_failed" => Self::RegistryProxyAuthFailed,
            "registry_transient" => Self::RegistryTransient,
            "registry_unavailable" => Self::RegistryUnavailable,
            "registry_unreachable" => Self::RegistryUnreachable,
            "rekor_inclusion_proof_absent" => Self::RekorInclusionProofAbsent,
            "rekor_set_absent_tsa_present" => Self::RekorSetAbsentTsaPresent,
            "rekor_set_invalid" => Self::RekorSetInvalid,
            "rekor_set_malformed" => Self::RekorSetMalformed,
            "rekor_upload_required_for_keyless" => Self::RekorUploadRequiredForKeyless,
            "removed_spelling" => Self::RemovedSpelling,
            "rendered_config_too_large" => Self::RenderedConfigTooLarge,
            "repository_escapes_index_home" => Self::RepositoryEscapesIndexHome,
            "repository_mismatch" => Self::RepositoryMismatch,
            "repository_not_found" => Self::RepositoryNotFound,
            "required_path_missing" => Self::RequiredPathMissing,
            "required_platform_invalid" => Self::RequiredPlatformInvalid,
            "required_platform_missing" => Self::RequiredPlatformMissing,
            "required_platform_without_arch" => Self::RequiredPlatformWithoutArch,
            "required_platforms_empty" => Self::RequiredPlatformsEmpty,
            "reserved_env_key" => Self::ReservedEnvKey,
            "reserved_group_name" => Self::ReservedGroupName,
            "resolve_timeout" => Self::ResolveTimeout,
            "retired_env" => Self::RetiredEnv,
            "root_document_digest_mismatch" => Self::RootDocumentDigestMismatch,
            "root_document_missing_field" => Self::RootDocumentMissingField,
            "root_document_not_found" => Self::RootDocumentNotFound,
            "root_document_not_object" => Self::RootDocumentNotObject,
            "root_document_parse" => Self::RootDocumentParse,
            "root_name_mismatch" => Self::RootNameMismatch,
            "root_references_unwritten_object" => Self::RootReferencesUnwrittenObject,
            "root_repository_mismatch" => Self::RootRepositoryMismatch,
            "rule_set_invalid" => Self::RuleSetInvalid,
            "same_filesystem_check_failed" => Self::SameFilesystemCheckFailed,
            "sbom_media_type_unsupported" => Self::SbomMediaTypeUnsupported,
            "secret_reference_invalid" => Self::SecretReferenceInvalid,
            "secret_reference_malformed" => Self::SecretReferenceMalformed,
            "secret_reference_unreadable" => Self::SecretReferenceUnreadable,
            "selection_ambiguous" => Self::SelectionAmbiguous,
            "self_fork_refused" => Self::SelfForkRefused,
            "self_release_unparseable" => Self::SelfReleaseUnparseable,
            "self_update_no_release" => Self::SelfUpdateNoRelease,
            "self_version_unparseable" => Self::SelfVersionUnparseable,
            "self_version_unreadable" => Self::SelfVersionUnreadable,
            "separator_edged_list_value" => Self::SeparatorEdgedListValue,
            "session_path_not_absolute" => Self::SessionPathNotAbsolute,
            "session_path_not_utf8" => Self::SessionPathNotUtf8,
            "session_path_unencodable" => Self::SessionPathUnencodable,
            "setup_bootstrap_failed" => Self::SetupBootstrapFailed,
            "setup_io" => Self::SetupIo,
            "setup_profile_subprocess" => Self::SetupProfileSubprocess,
            "shard_collision" => Self::ShardCollision,
            "shell_section_in_project" => Self::ShellSectionInProject,
            "shim_claim_unfulfilled" => Self::ShimClaimUnfulfilled,
            "shim_name_invalid" => Self::ShimNameInvalid,
            "shim_name_not_claimed" => Self::ShimNameNotClaimed,
            "shim_names_not_enumerable" => Self::ShimNamesNotEnumerable,
            "short_blob_read" => Self::ShortBlobRead,
            "sidecar_requires_signature" => Self::SidecarRequiresSignature,
            "signature_invalid" => Self::SignatureInvalid,
            "sigstore_authority_invalid" => Self::SigstoreAuthorityInvalid,
            "sigstore_proxy_auth_failed" => Self::SigstoreProxyAuthFailed,
            "sigstore_rekor_url_missing" => Self::SigstoreRekorUrlMissing,
            "sigstore_table_key_mismatch" => Self::SigstoreTableKeyMismatch,
            "sigstore_trusted_root_missing" => Self::SigstoreTrustedRootMissing,
            "simple_signing_claim_unsupported" => Self::SimpleSigningClaimUnsupported,
            "singleflight_abandoned" => Self::SingleflightAbandoned,
            "singleflight_capacity_exceeded" => Self::SingleflightCapacityExceeded,
            "singleflight_failed" => Self::SingleflightFailed,
            "singleflight_timeout" => Self::SingleflightTimeout,
            "ssrf_forbidden_target" => Self::SsrfForbiddenTarget,
            "statement_subject_absent" => Self::StatementSubjectAbsent,
            "statement_subject_mismatch" => Self::StatementSubjectMismatch,
            "statement_subject_weak_algorithm" => Self::StatementSubjectWeakAlgorithm,
            "statement_type_unsupported" => Self::StatementTypeUnsupported,
            "subject_digest_mismatch" => Self::SubjectDigestMismatch,
            "subject_digest_unsupported" => Self::SubjectDigestUnsupported,
            "symlink_not_found" => Self::SymlinkNotFound,
            "symlink_requires_tag" => Self::SymlinkRequiresTag,
            "symlink_walk_io" => Self::SymlinkWalkIo,
            "system_config_invalid" => Self::SystemConfigInvalid,
            "tag_not_an_image_index" => Self::TagNotAnImageIndex,
            "tag_not_found" => Self::TagNotFound,
            "target_not_an_image_index" => Self::TargetNotAnImageIndex,
            "target_not_found" => Self::TargetNotFound,
            "task_panicked" => Self::TaskPanicked,
            "telemetry_section_in_project" => Self::TelemetrySectionInProject,
            "template_ambiguous_dependency_ref" => Self::TemplateAmbiguousDependencyRef,
            "template_ambiguous_self_env_ref" => Self::TemplateAmbiguousSelfEnvRef,
            "template_dependency_not_installed" => Self::TemplateDependencyNotInstalled,
            "template_disallowed_token" => Self::TemplateDisallowedToken,
            "template_modifier_not_applicable" => Self::TemplateModifierNotApplicable,
            "template_undefined_self_env_ref" => Self::TemplateUndefinedSelfEnvRef,
            "template_unknown_dependency_ref" => Self::TemplateUnknownDependencyRef,
            "template_unknown_field" => Self::TemplateUnknownField,
            "template_unknown_modifier" => Self::TemplateUnknownModifier,
            "template_unknown_token" => Self::TemplateUnknownToken,
            "template_value_too_large" => Self::TemplateValueTooLarge,
            "terminal_output_refused" => Self::TerminalOutputRefused,
            "too_many_attestations" => Self::TooManyAttestations,
            "tool_skipped_on_platform" => Self::ToolSkippedOnPlatform,
            "toolchain_dir_group_or_world_writable" => Self::ToolchainDirGroupOrWorldWritable,
            "toolchain_dir_inaccessible" => Self::ToolchainDirInaccessible,
            "toolchain_dir_inside_global_toolchain_tree" => Self::ToolchainDirInsideGlobalToolchainTree,
            "toolchain_dir_is_containment_anchor" => Self::ToolchainDirIsContainmentAnchor,
            "toolchain_dir_no_containment_anchor" => Self::ToolchainDirNoContainmentAnchor,
            "toolchain_dir_not_a_directory" => Self::ToolchainDirNotADirectory,
            "toolchain_dir_not_owner_owned" => Self::ToolchainDirNotOwnerOwned,
            "toolchain_dir_outside_home" => Self::ToolchainDirOutsideHome,
            "toolchain_dir_parent_component" => Self::ToolchainDirParentComponent,
            "toolchain_dir_relative" => Self::ToolchainDirRelative,
            "toolchain_dir_system_prefix" => Self::ToolchainDirSystemPrefix,
            "toolchain_dir_unexpandable" => Self::ToolchainDirUnexpandable,
            "toolchain_name_control_character" => Self::ToolchainNameControlCharacter,
            "toolchain_name_empty" => Self::ToolchainNameEmpty,
            "toolchain_name_path_prefix" => Self::ToolchainNamePathPrefix,
            "toolchain_name_relative" => Self::ToolchainNameRelative,
            "toolchain_name_separator" => Self::ToolchainNameSeparator,
            "toolchain_name_trailing_dot_or_space" => Self::ToolchainNameTrailingDotOrSpace,
            "transparency_body_mismatch" => Self::TransparencyBodyMismatch,
            "transparency_log_binding_mismatch" => Self::TransparencyLogBindingMismatch,
            "transparency_log_key_unavailable" => Self::TransparencyLogKeyUnavailable,
            "transparency_log_response_invalid" => Self::TransparencyLogResponseInvalid,
            "transparency_log_unavailable" => Self::TransparencyLogUnavailable,
            "transparency_log_unreachable" => Self::TransparencyLogUnreachable,
            "traversal_limit_exceeded" => Self::TraversalLimitExceeded,
            "trust_policy_invalid" => Self::TrustPolicyInvalid,
            "trust_root_fetch_failed" => Self::TrustRootFetchFailed,
            "trust_root_load" => Self::TrustRootLoad,
            "trust_root_unavailable" => Self::TrustRootUnavailable,
            "trust_root_unreadable" => Self::TrustRootUnreadable,
            "trust_sigstore_retired" => Self::TrustSigstoreRetired,
            "trusted_root_invalid" => Self::TrustedRootInvalid,
            "trusted_root_read_failed" => Self::TrustedRootReadFailed,
            "unclaimed_package" => Self::UnclaimedPackage,
            "undeclared_binary" => Self::UndeclaredBinary,
            "undeclared_libc" => Self::UndeclaredLibc,
            "unexpected_artifact_type" => Self::UnexpectedArtifactType,
            "unexpected_layer_media_type" => Self::UnexpectedLayerMediaType,
            "unexpected_manifest_type" => Self::UnexpectedManifestType,
            "unfollowed_redirect" => Self::UnfollowedRedirect,
            "unknown_compare_status" => Self::UnknownCompareStatus,
            "unknown_env_modifier" => Self::UnknownEnvModifier,
            "unknown_group" => Self::UnknownGroup,
            "unknown_group_section" => Self::UnknownGroupSection,
            "unparseable_elf" => Self::UnparseableElf,
            "unrecognized_dynamic_loader" => Self::UnrecognizedDynamicLoader,
            "unresolved_tag" => Self::UnresolvedTag,
            "unsafe_destination" => Self::UnsafeDestination,
            "unsigned_rejected_by_policy" => Self::UnsignedRejectedByPolicy,
            "unsigned_type_unsupported" => Self::UnsignedTypeUnsupported,
            "unsupported_declaration_hash_version" => Self::UnsupportedDeclarationHashVersion,
            "unsupported_index_format" => Self::UnsupportedIndexFormat,
            "unsupported_key_backend" => Self::UnsupportedKeyBackend,
            "unsupported_lock_version" => Self::UnsupportedLockVersion,
            "unsupported_logo_format" => Self::UnsupportedLogoFormat,
            "unsupported_media_type" => Self::UnsupportedMediaType,
            "unsupported_transparency_log_entry_kind" => Self::UnsupportedTransparencyLogEntryKind,
            "unyank_tag_not_curated" => Self::UnyankTagNotCurated,
            "update_section_in_project" => Self::UpdateSectionInProject,
            "usage" => Self::Usage,
            "use_version_invalid" => Self::UseVersionInvalid,
            "use_version_loop" => Self::UseVersionLoop,
            "use_version_mismatch" => Self::UseVersionMismatch,
            "use_version_no_home" => Self::UseVersionNoHome,
            "use_version_not_applicable" => Self::UseVersionNotApplicable,
            "use_version_not_declared" => Self::UseVersionNotDeclared,
            "use_version_not_found" => Self::UseVersionNotFound,
            "use_version_not_installed" => Self::UseVersionNotInstalled,
            "use_version_single_platform" => Self::UseVersionSinglePlatform,
            "use_version_start_failed" => Self::UseVersionStartFailed,
            "use_version_too_old" => Self::UseVersionTooOld,
            "use_version_unreadable" => Self::UseVersionUnreadable,
            "users_api_unavailable" => Self::UsersApiUnavailable,
            "vendor_output_not_empty" => Self::VendorOutputNotEmpty,
            "vendor_path_unrepresentable" => Self::VendorPathUnrepresentable,
            "version_invalid" => Self::VersionInvalid,
            "walked_digest_mismatch" => Self::WalkedDigestMismatch,
            "writable_package_invalid" => Self::WritablePackageInvalid,
            "wrong_layer_count" => Self::WrongLayerCount,
            "yank_tag_not_curated" => Self::YankTagNotCurated,
            "yank_unyank_overlap" => Self::YankUnyankOverlap,
            "yanked_refused" => Self::YankedRefused,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ErrorDetail {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ErrorDetail {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorDetail {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ErrorDetail {}

impl Unknowns for ErrorDetail {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The document a failed invocation prints on stdout under `--format json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ErrorDocument {
    /// The command that failed, as its words (`"package sign"`); empty when the command line named
    /// none.
    pub command: String,
    /// The process exit code.
    pub exit_code: ExitCode,
    /// What failed.
    pub error: ErrorBody,
}

impl Sealed for ErrorDocument {}

impl Unknowns for ErrorDocument {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "command", &self.command);
        field(pointer, out, "exit_code", &self.exit_code);
        field(pointer, out, "error", &self.error);
    }
}

/// The process exit code.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExitCode {
    /// The command succeeded
    Success,
    /// The command failed and no more specific code applies
    Failure,
    /// The command line is invalid: unknown flag, wrong argument count or bad syntax
    UsageError,
    /// Input data is malformed or fails verification
    DataError,
    /// A required service is unavailable and rerunning will not help
    Unavailable,
    /// A filesystem read or write failed
    IoError,
    /// A transient failure; the same command may succeed on retry
    TempFail,
    /// The operation was refused for lack of permission
    PermissionDenied,
    /// Configuration is invalid or incomplete
    ConfigError,
    /// A named package, tag, file or resource does not exist
    NotFound,
    /// Authentication failed or credentials are missing
    AuthError,
    /// A local policy or safeguard refused the operation; loosen the flag or pass --force
    PolicyBlocked,
    /// The operation as requested is not supported or not enabled by this registry, forge or build;
    /// retrying will not help
    Unsupported,
    /// A --check found work pending; run the command without --check to apply it. A --check that
    /// could not run fails with the code of its cause instead
    PendingWork,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(i64),
}

impl ExitCode {
    /// The wire value.
    #[must_use]
    pub fn value(&self) -> i64 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::UsageError => 64,
            Self::DataError => 65,
            Self::Unavailable => 69,
            Self::IoError => 74,
            Self::TempFail => 75,
            Self::PermissionDenied => 77,
            Self::ConfigError => 78,
            Self::NotFound => 79,
            Self::AuthError => 80,
            Self::PolicyBlocked => 81,
            Self::Unsupported => 82,
            Self::PendingWork => 88,
            Self::Unknown(value) => *value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: i64) -> Self {
        match value {
            0 => Self::Success,
            1 => Self::Failure,
            64 => Self::UsageError,
            65 => Self::DataError,
            69 => Self::Unavailable,
            74 => Self::IoError,
            75 => Self::TempFail,
            77 => Self::PermissionDenied,
            78 => Self::ConfigError,
            79 => Self::NotFound,
            80 => Self::AuthError,
            81 => Self::PolicyBlocked,
            82 => Self::Unsupported,
            88 => Self::PendingWork,
            _ => Self::Unknown(value),
        }
    }
}

impl Serialize for ExitCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.value())
    }
}

impl<'de> Deserialize<'de> for ExitCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(i64::deserialize(deserializer)?))
    }
}

impl Sealed for ExitCode {}

impl Unknowns for ExitCode {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Whether this run wrote a platform's blobs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExportPlatformWord {
    /// The blobs were written by this run.
    Written,
    /// The directory held them already.
    Unchanged,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ExportPlatformWord {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Written => "written",
            Self::Unchanged => "unchanged",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "written" => Self::Written,
            "unchanged" => Self::Unchanged,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ExportPlatformWord {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ExportPlatformWord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ExportPlatformWord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ExportPlatformWord {}

impl Unknowns for ExportPlatformWord {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Result of `ocx package export` and `ocx export`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExportReport {
    /// The export directory, or the archive file under `--archive`; absolute.
    pub output_path: AbsolutePath,
    /// One entry per package, in request order.
    pub packages: Vec<ExportedPackageRow>,
    /// Blobs this run wrote.
    pub blob_count: i64,
    /// Bytes this run wrote.
    pub written_bytes: ByteSize,
}

impl Sealed for ExportReport {}

impl Unknowns for ExportReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "output_path", &self.output_path);
        field(pointer, out, "packages", &self.packages);
        field(pointer, out, "blob_count", &self.blob_count);
        field(pointer, out, "written_bytes", &self.written_bytes);
    }
}

/// One package of an export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExportedPackageRow {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_identifier: Option<PinnedPackageRef>,
    /// The digest of `pinned_identifier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// The tags written to the export's index; absent for a digest identifier and a lock pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<ExportedTag>>,
    /// One row per exported platform.
    pub manifests: Vec<ExportedPlatformRow>,
    /// Referrer manifests carried; 0 under `--no-referrers`.
    pub referrer_count: i64,
}

impl Sealed for ExportedPackageRow {}

impl Unknowns for ExportedPackageRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "tags", &self.tags);
        field(pointer, out, "manifests", &self.manifests);
        field(pointer, out, "referrer_count", &self.referrer_count);
    }
}

/// One platform of an exported package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExportedPlatformRow {
    /// The platform the manifest serves.
    pub platform: Platform,
    /// The platform manifest digest.
    pub digest: Digest,
    /// Whether this run wrote the blobs.
    pub status: ExportPlatformWord,
}

impl Sealed for ExportedPlatformRow {}

impl Unknowns for ExportedPlatformRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
    }
}

/// One tag of an exported root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExportedTag {
    /// The tag as the export's index pins it.
    pub tag: String,
    /// The image index digest the tag pins.
    pub digest: Digest,
    /// `added`, `replaced` or `unchanged`; an export never reports `skipped_conflict`.
    pub status: TagStatus,
}

impl Sealed for ExportedTag {}

impl Unknowns for ExportedTag {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
    }
}

/// The `OCX_EXTRA_CA_CERTS` persistence outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ExtraCaCertsEntry {
    /// What the run did with the extra CA roots.
    pub status: ExtraCaCertsStatusKind,
    /// How many certificates the resolved value holds; 0 on `not_configured` and `system_locked`.
    pub certificate_count: i64,
}

impl Sealed for ExtraCaCertsEntry {}

impl Unknowns for ExtraCaCertsEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "certificate_count", &self.certificate_count);
    }
}

/// What a run did with the extra CA roots.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ExtraCaCertsStatusKind {
    /// `OCX_EXTRA_CA_CERTS` is not set.
    NotConfigured,
    /// `config.toml` already holds the same roots.
    Unchanged,
    /// The roots were written to `config.toml`.
    Persisted,
    /// Dry run: the roots would be written to `config.toml`.
    WouldPersist,
    /// The system tier locks the setting, so nothing was validated or written.
    SystemLocked,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ExtraCaCertsStatusKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Unchanged => "unchanged",
            Self::Persisted => "persisted",
            Self::WouldPersist => "would_persist",
            Self::SystemLocked => "system_locked",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "not_configured" => Self::NotConfigured,
            "unchanged" => Self::Unchanged,
            "persisted" => Self::Persisted,
            "would_persist" => Self::WouldPersist,
            "system_locked" => Self::SystemLocked,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ExtraCaCertsStatusKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ExtraCaCertsStatusKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ExtraCaCertsStatusKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ExtraCaCertsStatusKind {}

impl Unknowns for ExtraCaCertsStatusKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One effective fact and its origin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FactOut {
    /// The fact name.
    pub name: String,
    /// The fact value.
    pub value: String,
    /// The layer reference that decided the fact.
    pub set_by: String,
    /// Lower-ranked sources that also set the fact.
    pub shadowed_values: Vec<ShadowedOut>,
}

impl Sealed for FactOut {}

impl Unknowns for FactOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "value", &self.value);
        field(pointer, out, "set_by", &self.set_by);
        field(pointer, out, "shadowed_values", &self.shadowed_values);
    }
}

/// Whether the recorded fingerprint still matches the watch set.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FingerprintStatus {
    /// The recorded fingerprint matches the watch set now.
    Current,
    /// The watch set changed since the fingerprint was recorded.
    Stale,
    /// There was nothing to compare.
    NotCompared,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl FingerprintStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Current => "current",
            Self::Stale => "stale",
            Self::NotCompared => "not_compared",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "current" => Self::Current,
            "stale" => Self::Stale,
            "not_compared" => Self::NotCompared,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for FingerprintStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for FingerprintStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for FingerprintStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for FingerprintStatus {}

impl Unknowns for FingerprintStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Flat view of the resolved dependency order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FlatDependencies {
    /// Every dependency in resolution order.
    pub items: Vec<FlatDependency>,
}

impl Sealed for FlatDependencies {}

impl Unknowns for FlatDependencies {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One dependency in the flat view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FlatDependency {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The dependency's resolved visibility; a requested root is `public`.
    pub visibility: Visibility,
}

impl Sealed for FlatDependency {}

impl Unknowns for FlatDependency {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "visibility", &self.visibility);
    }
}

/// The forge the run wrote to, after `--forge`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Forge {
    /// `GitHub.com` or a `GitHub` Enterprise Server instance.
    Github,
    /// `GitLab.com` or a self-managed `GitLab` instance.
    Gitlab,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Forge {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "github" => Self::Github,
            "gitlab" => Self::Gitlab,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Forge {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Forge {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Forge {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Forge {}

impl Unknowns for Forge {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Which consent clause granted activation, and therefore how much it granted.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Grant {
    /// Clause 1 — a valid stamp for this directory whose source set covers the lock's. A human
    /// ran one of the stamp-writing commands here.
    Stamp,
    /// Clause 2 — every repository the lock names resolves to a source matching
    /// `\[shell.consent\] namespaces`.
    Namespace,
    /// Clause 3 — the canonical directory is covered by `\[shell.consent\] paths`: by an entry
    /// naming it exactly, or by a trailing-`/*` entry naming it or an ancestor of it and granting
    /// that whole subtree. Opens the project `\[env\]` channel, also for a checkout the entry never
    /// named.
    Path,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Grant {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Stamp => "stamp",
            Self::Namespace => "namespace",
            Self::Path => "path",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "stamp" => Self::Stamp,
            "namespace" => Self::Namespace,
            "path" => Self::Path,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Grant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Grant {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Grant {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Grant {}

impl Unknowns for Grant {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One group's declarations. `default` is a group like any other: the top-level `\[tools\]` and
/// `\[env\]` tables in `ocx.toml` ARE its tools and env.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct GroupStatus {
    /// The group's bindings, keyed by binding name.
    pub tools: BTreeMap<String, ToolStatus>,
    /// This scope's `\[env\]` table alone — never merged with another scope's.
    pub env: BTreeMap<String, EnvValueOut>,
}

impl Sealed for GroupStatus {}

impl Unknowns for GroupStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tools", &self.tools);
        field(pointer, out, "env", &self.env);
    }
}

/// How the hand-off to the new binary's own `ocx self setup` ended, when it did not end cleanly.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum HandoffFailure {
    /// The new binary could not be started.
    SpawnFailed {
        /// The underlying error.
        message: String,
    },
    /// The new binary's setup exited non-zero; `81` means it left a user-edited profile alone.
    Exited {
        /// The setup's exit code.
        exit_code: i64,
    },
    /// The new binary's setup was killed by a signal (Unix only).
    Signalled {
        /// The signal number.
        signal: i64,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for HandoffFailure {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::SpawnFailed { message: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "spawn_failed")?;
                object.serialize_entry("message", field_0)?;
                object.end()
            }
            Self::Exited { exit_code: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "exited")?;
                object.serialize_entry("exit_code", field_0)?;
                object.end()
            }
            Self::Signalled { signal: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "signalled")?;
                object.serialize_entry("signal", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for HandoffFailure {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "spawn_failed" => {
                #[derive(Deserialize)]
                struct Fields {
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("spawn_failed", value)?;
                Ok(Self::SpawnFailed {
                    message: fields.message,
                })
            }
            "exited" => {
                #[derive(Deserialize)]
                struct Fields {
                    exit_code: i64,
                }
                let fields = payload::<Fields, D::Error>("exited", value)?;
                Ok(Self::Exited {
                    exit_code: fields.exit_code,
                })
            }
            "signalled" => {
                #[derive(Deserialize)]
                struct Fields {
                    signal: i64,
                }
                let fields = payload::<Fields, D::Error>("signalled", value)?;
                Ok(Self::Signalled { signal: fields.signal })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for HandoffFailure {}

impl Unknowns for HandoffFailure {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::SpawnFailed { message: field_0 } => {
                field(pointer, out, "message", field_0);
            }
            Self::Exited { exit_code: field_0 } => {
                field(pointer, out, "exit_code", field_0);
            }
            Self::Signalled { signal: field_0 } => {
                field(pointer, out, "signal", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// The hook's resolved enablement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HookEnabled {
    /// The hook runs.
    On,
    /// The hook is switched off.
    Off,
    /// Decided per shell at startup.
    Auto,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl HookEnabled {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "on" => Self::On,
            "off" => Self::Off,
            "auto" => Self::Auto,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for HookEnabled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for HookEnabled {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for HookEnabled {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for HookEnabled {}

impl Unknowns for HookEnabled {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The per-prompt hook's enablement, as its ladder resolved it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct HookStatus {
    /// The deciding rung, rendered the way a user spells it.
    pub rung: String,
    /// The config tier that **actually** set it; present only when rung 4 decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// The resolved answer; `auto` on rung 5, where it is decided shell-side by the shim's
    /// interactivity probe, which a diagnostic cannot observe.
    pub enabled: HookEnabled,
}

impl Sealed for HookStatus {}

impl Unknowns for HookStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "rung", &self.rung);
        field(pointer, out, "tier", &self.tier);
        field(pointer, out, "enabled", &self.enabled);
    }
}

/// Which rule produced an identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IdentitySource {
    /// The forge answered: its users API, or its own account behind the credential.
    Resolved,
    /// A `LOGIN:ID` pair was taken on the operator's word because the users API was unreachable.
    Asserted,
    /// The CI environment's variables named the identity.
    CiEnvironment,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl IdentitySource {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Resolved => "resolved",
            Self::Asserted => "asserted",
            Self::CiEnvironment => "ci_environment",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "resolved" => Self::Resolved,
            "asserted" => Self::Asserted,
            "ci_environment" => Self::CiEnvironment,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for IdentitySource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for IdentitySource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for IdentitySource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for IdentitySource {}

impl Unknowns for IdentitySource {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A key the candidate sets and the loader ignores, with the reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IgnoredKey {
    /// The ignored configuration key.
    pub key: String,
    /// Why the loader ignores the key.
    pub message: String,
}

impl Sealed for IgnoredKey {}

impl Unknowns for IgnoredKey {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "message", &self.message);
    }
}

/// A statement of the other patch world that this host ignores.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IgnoredOut {
    /// The ignored patch key.
    pub key: String,
    /// The tier that set the ignored key.
    pub tier: String,
}

impl Sealed for IgnoredOut {}

impl Unknowns for IgnoredOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "tier", &self.tier);
    }
}

/// Whether this run put a platform into the home.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImportPlatformWord {
    /// This run assembled the package in the home.
    Materialized,
    /// The home held it already.
    Unchanged,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ImportPlatformWord {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Materialized => "materialized",
            Self::Unchanged => "unchanged",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "materialized" => Self::Materialized,
            "unchanged" => Self::Unchanged,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ImportPlatformWord {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ImportPlatformWord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ImportPlatformWord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ImportPlatformWord {}

impl Unknowns for ImportPlatformWord {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Result of `ocx package import` and `ocx import`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ImportReport {
    /// One entry per package, in the order the export lists them.
    pub items: Vec<ImportedItem>,
}

impl Sealed for ImportReport {}

impl Unknowns for ImportReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One package of an import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ImportedItem {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_identifier: Option<PinnedPackageRef>,
    /// The digest of `pinned_identifier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// The tags the export lists; absent for a digest identifier and a root import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<ImportedTag>>,
    /// Platforms assembled for `added`, `unchanged` and `replaced` tags; a `skipped_conflict` tag
    /// adds none.
    pub manifests: Vec<ImportedPlatformRow>,
}

impl Sealed for ImportedItem {}

impl Unknowns for ImportedItem {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "tags", &self.tags);
        field(pointer, out, "manifests", &self.manifests);
    }
}

/// One platform of an imported package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ImportedPlatformRow {
    /// The platform the manifest serves.
    pub platform: Platform,
    /// The platform manifest digest.
    pub digest: Digest,
    /// Whether this run assembled it or the home held it already.
    pub status: ImportPlatformWord,
}

impl Sealed for ImportedPlatformRow {}

impl Unknowns for ImportedPlatformRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
    }
}

/// One tag of an imported package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ImportedTag {
    /// The tag as the export lists it.
    pub tag: String,
    /// The digest the export pins the tag to.
    pub digest: Digest,
    /// What the import did with the tag; `skipped_conflict` leaves the home's pin alone and exits
    /// 0.
    pub status: TagStatus,
    /// The digest the home pinned before (`replaced`) or still pins (`skipped_conflict`); absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_digest: Option<Digest>,
}

impl Sealed for ImportedTag {}

impl Unknowns for ImportedTag {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "home_digest", &self.home_digest);
    }
}

/// A disagreement between the registry graph and the public index that publishes it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum IndexFinding {
    /// The index committed a different digest than the alias points at today. Repair cannot fix
    /// this — announcing the tag can.
    Stale {
        /// The rolling tag.
        tag: AliasTag,
        /// The digest the index committed.
        committed_digest: Digest,
        /// The digest the alias points at today.
        observed_digest: Digest,
    },
    /// The registry carries the alias and the index has never recorded it.
    NotCommitted {
        /// The rolling tag.
        tag: AliasTag,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for IndexFinding {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Stale {
                tag: field_0,
                committed_digest: field_1,
                observed_digest: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "stale")?;
                object.serialize_entry("tag", field_0)?;
                object.serialize_entry("committed_digest", field_1)?;
                object.serialize_entry("observed_digest", field_2)?;
                object.end()
            }
            Self::NotCommitted { tag: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "not_committed")?;
                object.serialize_entry("tag", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for IndexFinding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "stale" => {
                #[derive(Deserialize)]
                struct Fields {
                    tag: AliasTag,
                    committed_digest: Digest,
                    observed_digest: Digest,
                }
                let fields = payload::<Fields, D::Error>("stale", value)?;
                Ok(Self::Stale {
                    tag: fields.tag,
                    committed_digest: fields.committed_digest,
                    observed_digest: fields.observed_digest,
                })
            }
            "not_committed" => {
                #[derive(Deserialize)]
                struct Fields {
                    tag: AliasTag,
                }
                let fields = payload::<Fields, D::Error>("not_committed", value)?;
                Ok(Self::NotCommitted { tag: fields.tag })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for IndexFinding {}

impl Unknowns for IndexFinding {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Stale {
                tag: field_0,
                committed_digest: field_1,
                observed_digest: field_2,
            } => {
                field(pointer, out, "tag", field_0);
                field(pointer, out, "committed_digest", field_1);
                field(pointer, out, "observed_digest", field_2);
            }
            Self::NotCommitted { tag: field_0 } => {
                field(pointer, out, "tag", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// What `ocx index sign` wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IndexSignReport {
    /// The catalog file that was rewritten with its new `expires_at`.
    pub catalog_path: AbsolutePath,
    /// The detached signature file beside it.
    pub signature_path: AbsolutePath,
    /// Digest of the catalog bytes the signature covers.
    pub catalog_digest: Digest,
    /// When the catalog stops being trusted.
    pub expires_at: Timestamp,
    /// Signing mechanism used: `"keyless-fulcio"`, or the key backend's own slug under a key.
    pub signer: String,
    /// Certificate SAN (identity) embedded in the Fulcio cert. Absent under a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer URL embedded in the Fulcio cert. Absent under a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Which key model produced this signature.
    pub key_backend: KeyBackendKind,
    /// The signing key's cosign hint, in key mode only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_hint: Option<String>,
    /// The Rekor transparency log index; absent when no upload happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency_log_index: Option<i64>,
}

impl Sealed for IndexSignReport {}

impl Unknowns for IndexSignReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "catalog_path", &self.catalog_path);
        field(pointer, out, "signature_path", &self.signature_path);
        field(pointer, out, "catalog_digest", &self.catalog_digest);
        field(pointer, out, "expires_at", &self.expires_at);
        field(pointer, out, "signer", &self.signer);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "key_backend", &self.key_backend);
        field(pointer, out, "public_key_hint", &self.public_key_hint);
        field(pointer, out, "transparency_log_index", &self.transparency_log_index);
    }
}

/// The report `ocx inspect` and `ocx package inspect` emit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InspectReport {
    /// The platform the run selected; absent when it selected none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    /// One entry per inspected package, in request order.
    pub packages: Vec<PackageInspect>,
    /// The composed project-tier environment in application order; empty when nothing applies.
    pub env: Vec<EnvEntry>,
}

impl Sealed for InspectReport {}

impl Unknowns for InspectReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "packages", &self.packages);
        field(pointer, out, "env", &self.env);
    }
}

/// A single install or select result entry for CLI output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct InstallEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The installed package's metadata.
    pub metadata: Metadata,
    /// The symlink written; absent when no host symlink was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Sealed for InstallEntry {}

impl Unknowns for InstallEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "metadata", &self.metadata);
        field(pointer, out, "path", &self.path);
    }
}

/// Installed or selected packages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Installs {
    /// One row per requested package, in request order.
    pub items: Vec<InstallEntry>,
}

impl Sealed for Installs {}

impl Unknowns for Installs {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One admitted integration contribution, attributed to the declaring package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IntegrationAttribution {
    /// The integration key the payload is keyed under.
    pub integration_key: String,
    /// The declaring package; absent when attribution is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The interpolated payload, emitted exactly as composed.
    pub payload: OpaqueJson,
}

impl Sealed for IntegrationAttribution {}

impl Unknowns for IntegrationAttribution {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "integration_key", &self.integration_key);
        field(pointer, out, "package", &self.package);
        field(pointer, out, "payload", &self.payload);
    }
}

/// A package's declared `integrations` map: namespace key → opaque payload.
pub type Integrations = BTreeMap<String, Value>;

/// What produced or verified a signature — the frozen `signatures\[\].key_backend` vocabulary.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum KeyBackendKind {
    /// A Fulcio-issued ephemeral certificate; no long-lived key.
    Keyless,
    /// A key read from the filesystem.
    File,
    /// A key PEM held in an environment variable.
    Env,
    /// AWS KMS.
    Awskms,
    /// Google Cloud KMS.
    Gcpkms,
    /// Azure Key Vault.
    Azurekms,
    /// `HashiCorp` Vault transit.
    Hashivault,
    /// A Kubernetes secret.
    K8s,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl KeyBackendKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Keyless => "keyless",
            Self::File => "file",
            Self::Env => "env",
            Self::Awskms => "awskms",
            Self::Gcpkms => "gcpkms",
            Self::Azurekms => "azurekms",
            Self::Hashivault => "hashivault",
            Self::K8s => "k8s",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "keyless" => Self::Keyless,
            "file" => Self::File,
            "env" => Self::Env,
            "awskms" => Self::Awskms,
            "gcpkms" => Self::Gcpkms,
            "azurekms" => Self::Azurekms,
            "hashivault" => Self::Hashivault,
            "k8s" => Self::K8s,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for KeyBackendKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for KeyBackendKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for KeyBackendKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for KeyBackendKind {}

impl Unknowns for KeyBackendKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One effective configuration key and the layer that decided it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct KeyOut {
    /// The configuration key, dotted.
    pub key: String,
    /// TOML inline rendering of the value, so the schema stays inside the `ocx_sdkgen` subset: a
    /// string value keeps its quotes (`"notify"`), a boolean or number does not. A
    /// `facts\[\].value` is the raw text.
    pub value: String,
    /// A config-layer reference or a tier name.
    pub set_by: String,
    /// Values from lower-ranked layers this key overrode.
    pub shadowed_values: Vec<ShadowedOut>,
}

impl Sealed for KeyOut {}

impl Unknowns for KeyOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "value", &self.value);
        field(pointer, out, "set_by", &self.set_by);
        field(pointer, out, "shadowed_values", &self.shadowed_values);
    }
}

/// A single layer descriptor from the inspected manifest (default mode) or the platform-selected
/// manifest (`--resolve`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Layer {
    /// The layer's digest.
    pub digest: Digest,
    /// The layer's media type.
    pub media_type: String,
    /// The layer's size; absent when the descriptor records a negative one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

impl Sealed for Layer {}

impl Unknowns for Layer {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "media_type", &self.media_type);
        field(pointer, out, "size", &self.size);
    }
}

/// Aggregate counts of layer-push outcomes for a single package push.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LayerCounts {
    /// Layers a cross-repository blob mount placed in the target repository without any upload.
    pub mounted_count: i64,
    /// Layers uploaded rather than mounted or verified.
    pub uploaded_count: i64,
    /// Layers referenced by digest and confirmed already present in the registry.
    pub verified_count: i64,
}

impl Sealed for LayerCounts {}

impl Unknowns for LayerCounts {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "mounted_count", &self.mounted_count);
        field(pointer, out, "uploaded_count", &self.uploaded_count);
        field(pointer, out, "verified_count", &self.verified_count);
    }
}

/// What a refresh did to one chain document.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LayerDrift {
    /// The document resolves to the same digest as before.
    Unchanged,
    /// The document's tag now resolves to a different digest.
    Moved,
    /// The document was not in the chain before this refresh.
    Added,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl LayerDrift {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Moved => "moved",
            Self::Added => "added",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "moved" => Self::Moved,
            "added" => Self::Added,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for LayerDrift {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for LayerDrift {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LayerDrift {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for LayerDrift {}

impl Unknowns for LayerDrift {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What a lazy advisory flags.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LazyAdvisoryKind {
    /// A `constant` or `list` variable interpolating `${self.installPath}`, which a tool may read
    /// before the package is materialized.
    InstallPathRootedNonPathVar,
    /// No `binaries` claim, so the deferred package's launcher names cannot be enumerated.
    UndeclaredBinaries,
    /// A `path` value combining `${self.installPath}` with anything else, which the launcher cannot
    /// substitute.
    CombinedPathValue,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl LazyAdvisoryKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::InstallPathRootedNonPathVar => "install_path_rooted_non_path_var",
            Self::UndeclaredBinaries => "undeclared_binaries",
            Self::CombinedPathValue => "combined_path_value",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "install_path_rooted_non_path_var" => Self::InstallPathRootedNonPathVar,
            "undeclared_binaries" => Self::UndeclaredBinaries,
            "combined_path_value" => Self::CombinedPathValue,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for LazyAdvisoryKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for LazyAdvisoryKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LazyAdvisoryKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for LazyAdvisoryKind {}

impl Unknowns for LazyAdvisoryKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One advisory raised while composing a **deferred** package, in wire shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LazyAdvisoryReport {
    /// What the advisory flags.
    pub kind: LazyAdvisoryKind,
    /// The deferred package the advisory concerns.
    pub package: String,
    /// The environment variable the advisory names; present for the two variable kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The human rendering of the advisory.
    pub message: String,
}

impl Sealed for LazyAdvisoryReport {}

impl Unknowns for LazyAdvisoryReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "package", &self.package);
        field(pointer, out, "key", &self.key);
        field(pointer, out, "message", &self.message);
    }
}

/// The legacy refresh and why it failed, when it did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LegacyRefreshOut {
    /// Whether the legacy refresh completed.
    pub status: LegacyRefreshStatus,
    /// Why the legacy refresh failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for LegacyRefreshOut {}

impl Unknowns for LegacyRefreshOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "message", &self.message);
    }
}

/// Outcome of the legacy-package refresh a `config.v2` host still runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LegacyRefreshStatus {
    /// The legacy refresh completed.
    Refreshed,
    /// The legacy refresh failed; `reason` says why.
    Failed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl LegacyRefreshStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Refreshed => "refreshed",
            Self::Failed => "failed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "refreshed" => Self::Refreshed,
            "failed" => Self::Failed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for LegacyRefreshStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for LegacyRefreshStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LegacyRefreshStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for LegacyRefreshStatus {}

impl Unknowns for LegacyRefreshStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One authoring lint of a rule document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LintOut {
    /// The lint rule identifier.
    pub rule: String,
    /// What the lint found.
    pub message: String,
}

impl Sealed for LintOut {}

impl Unknowns for LintOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "rule", &self.rule);
        field(pointer, out, "message", &self.message);
    }
}

/// Whether every examined candidate was listed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ListingStatus {
    /// Nothing was refused.
    Succeeded,
    /// At least one candidate was refused; see `refused`.
    PartialFailure,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ListingStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Succeeded => "succeeded",
            Self::PartialFailure => "partial_failure",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "succeeded" => Self::Succeeded,
            "partial_failure" => Self::PartialFailure,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ListingStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ListingStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ListingStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ListingStatus {}

impl Unknowns for ListingStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Which trust contract the whole listing was produced under.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ListingVerification {
    /// Signatures were checked against the resolved policies.
    Verified,
    /// Nothing was checked; every row is unverified.
    Unverified,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ListingVerification {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Verified => "verified",
            Self::Unverified => "unverified",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "verified" => Self::Verified,
            "unverified" => Self::Unverified,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ListingVerification {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ListingVerification {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ListingVerification {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ListingVerification {}

impl Unknowns for ListingVerification {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One located package: the directory `ocx package which` reports for it, and which kind of
/// directory that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LocatedPath {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The located directory.
    pub path: String,
    /// Whether `path` is a package root or a shim tree.
    pub kind: PathKind,
}

impl Sealed for LocatedPath {}

impl Unknowns for LocatedPath {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "path", &self.path);
        field(pointer, out, "kind", &self.kind);
    }
}

/// Located packages for `ocx package which`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LocatedPaths {
    /// One row per requested package, in request order.
    pub items: Vec<LocatedPath>,
}

impl Sealed for LocatedPaths {}

impl Unknowns for LocatedPaths {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One locked binding in the `ocx lock` report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LockEntry {
    /// The binding's key in `ocx.toml`.
    pub name: String,
    /// The owning group: `default` for the top-level `\[tools\]` table, else the `\[group.*\]` key.
    pub group: String,
    /// The host platform's leaf digest; absent when no leaf, or more than one, fits the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// Every leaf the lock records, keyed by the canonical platform string
    /// (`os/arch\[/variant\]\[+feature,…\]` or `any`).
    pub platform_digests: BTreeMap<String, Digest>,
}

impl Sealed for LockEntry {}

impl Unknowns for LockEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "platform_digests", &self.platform_digests);
    }
}

/// Report emitted by `ocx lock`, `ocx add` and `ocx remove`: every locked binding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LockReport {
    /// The locked bindings, in lock order.
    pub items: Vec<LockEntry>,
    /// The OCX version of the project; absent without `use-version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx: Option<LockedOcx>,
}

impl Sealed for LockReport {}

impl Unknowns for LockReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "ocx", &self.ocx);
    }
}

/// The `ocx.lock` header, plus whether the lock agrees with `ocx.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LockStatus {
    /// Whether an `ocx.lock` exists beside `ocx.toml`.
    pub present: bool,
    /// Why the lock could not be parsed. Its presence IS the unreadable state — no separate
    /// boolean, which could only ever repeat what this key already says. The header fields and
    /// every binding's `platform_digests` are absent alongside it: nothing was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Whether the lock binds to `ocx.toml`; `no_lock` when there is nothing readable to compare.
    pub current: LockVerdict,
    /// The lock file format version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_version: Option<i64>,
    /// The hash stored in `ocx.lock`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration_hash: Option<String>,
    /// The hash recomputed from `ocx.toml` — what the lock's stored hash would have to be for
    /// `current` to be `current`, so a consumer sees *why* it is `stale` without recomputing the
    /// project's canonicalization.
    pub declaration_hash_expected: String,
    /// The ocx version that wrote the lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_by: Option<String>,
    /// When the lock was written; absent when its recorded time is not an RFC 3339 instant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<Timestamp>,
}

impl Sealed for LockStatus {}

impl Unknowns for LockStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "present", &self.present);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "current", &self.current);
        field(pointer, out, "lock_version", &self.lock_version);
        field(pointer, out, "declaration_hash", &self.declaration_hash);
        field(
            pointer,
            out,
            "declaration_hash_expected",
            &self.declaration_hash_expected,
        );
        field(pointer, out, "generated_by", &self.generated_by);
        field(pointer, out, "generated_at", &self.generated_at);
    }
}

/// Whether `ocx.lock` agrees with `ocx.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LockVerdict {
    /// The lock binds to `ocx.toml`: its stored `declaration_hash` matches, every entry names its
    /// declared repository, and its `\[self\]` table fits `use-version`.
    Current,
    /// The lock is present and readable but does not bind to `ocx.toml`: the lock `ocx pull` and
    /// `ocx exec` refuse.
    Stale,
    /// There is no verdict: no `ocx.lock` exists, or it could not be parsed (`message` says why).
    NoLock,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl LockVerdict {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Current => "current",
            Self::Stale => "stale",
            Self::NoLock => "no_lock",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "current" => Self::Current,
            "stale" => Self::Stale,
            "no_lock" => Self::NoLock,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for LockVerdict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for LockVerdict {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LockVerdict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for LockVerdict {}

impl Unknowns for LockVerdict {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The OCX version that `ocx.lock` records for the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LockedOcx {
    /// The text of `use-version` in `ocx.toml`.
    pub declared: String,
    /// The OCX package that the lock holds, pinned by digest.
    pub pinned_identifier: PinnedPackageRef,
    /// The version that this OCX reports.
    pub version: String,
}

impl Sealed for LockedOcx {}

impl Unknowns for LockedOcx {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "declared", &self.declared);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "version", &self.version);
    }
}

/// Successful `ocx login` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LoginResult {
    /// The registry the credentials were stored for.
    pub registry: RegistryHost,
    /// The user name the credentials were stored under.
    pub username: String,
}

impl Sealed for LoginResult {}

impl Unknowns for LoginResult {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "registry", &self.registry);
        field(pointer, out, "username", &self.username);
    }
}

/// Successful `ocx logout` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LogoutResult {
    /// The registry whose credentials were removed.
    pub registry: RegistryHost,
}

impl Sealed for LogoutResult {}

impl Unknowns for LogoutResult {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "registry", &self.registry);
    }
}

/// The managed-config adoption outcome, shared by `ocx self setup` and `ocx config setup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ManagedConfigEntry {
    /// What the run did to the managed-config tier.
    pub status: ManagedConfigStatusKind,
    /// The adopted snapshot's digest, on every status that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// The digest the snapshot carried before a `refreshed` run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_digest: Option<Digest>,
    /// Why a `refresh_unavailable` run could not reach the registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for ManagedConfigEntry {}

impl Unknowns for ManagedConfigEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "previous_digest", &self.previous_digest);
        field(pointer, out, "message", &self.message);
    }
}

/// What a run did to the managed-config tier.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ManagedConfigStatusKind {
    /// No managed config is configured.
    NotConfigured,
    /// The snapshot was already adopted and current.
    Unchanged,
    /// A snapshot was fetched and adopted.
    Adopted,
    /// The adopted snapshot was replaced by a newer one.
    Refreshed,
    /// The registry could not be reached; the adopted snapshot is kept.
    RefreshUnavailable,
    /// The managed-config tier was removed.
    Cleared,
    /// The managed block in `config.toml` carried user edits and was left untouched.
    SkippedDirty,
    /// Dry run: a snapshot would be adopted.
    WouldAdopt,
    /// Dry run: the adopted snapshot would be refreshed.
    WouldRefresh,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ManagedConfigStatusKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Unchanged => "unchanged",
            Self::Adopted => "adopted",
            Self::Refreshed => "refreshed",
            Self::RefreshUnavailable => "refresh_unavailable",
            Self::Cleared => "cleared",
            Self::SkippedDirty => "skipped_dirty",
            Self::WouldAdopt => "would_adopt",
            Self::WouldRefresh => "would_refresh",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "not_configured" => Self::NotConfigured,
            "unchanged" => Self::Unchanged,
            "adopted" => Self::Adopted,
            "refreshed" => Self::Refreshed,
            "refresh_unavailable" => Self::RefreshUnavailable,
            "cleared" => Self::Cleared,
            "skipped_dirty" => Self::SkippedDirty,
            "would_adopt" => Self::WouldAdopt,
            "would_refresh" => Self::WouldRefresh,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ManagedConfigStatusKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ManagedConfigStatusKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ManagedConfigStatusKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ManagedConfigStatusKind {}

impl Unknowns for ManagedConfigStatusKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The machine's own `\[managed\]` tier posture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ManagedView {
    /// The effective managed-config source (env override, else the seed).
    pub source: String,
    /// Whether an absent or mismatched snapshot fails commands closed.
    pub required: bool,
}

impl Sealed for ManagedView {}

impl Unknowns for ManagedView {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source", &self.source);
        field(pointer, out, "required", &self.required);
    }
}

/// OCX package metadata.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Metadata {
    /// Bundle package metadata.
    Bundle {
        /// The version of the bundle metadata format. Reserved for future schema evolution.
        version: BundleMetadataVersion,
        /// Number of leading path components to strip when extracting the bundle. This is a
        /// convenient feature for archives not created by OCX, which often contain a single
        /// top-level directory. By default, OCX will not strip any components, and will extract the
        /// archive as-is.
        strip_components: Option<i64>,
        /// Environment variables the package declares, in declaration order.
        env: Option<Env>,
        /// Ordered list of package dependencies, pinned by digest. Array order defines environment
        /// import order.
        dependencies: Option<Dependencies>,
        /// Named entry points that `ocx install` generates launchers for.
        entrypoints: Option<Entrypoints>,
        /// Publisher-declared, unverified claim of interface-surface executable names exposed on
        /// `PATH` by this package. Absent means undeclared (predates this field); `\[\]` means the
        /// publisher asserts zero interface binaries. Deliberately distinct wire states.
        binaries: Option<Binaries>,
        /// Vendor-namespaced configuration blocks for tools OCX does not model. Keys are namespaces
        /// (`reverse-DNS` by convention, not enforced); values are opaque JSON OCX never
        /// interprets, merges, or validates the contents of. Absent and empty are the same state.
        integrations: Option<Integrations>,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for Metadata {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bundle {
                version: field_0,
                strip_components: field_1,
                env: field_2,
                dependencies: field_3,
                entrypoints: field_4,
                binaries: field_5,
                integrations: field_6,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "bundle")?;
                object.serialize_entry("version", field_0)?;
                if let Some(field_1) = field_1 {
                    object.serialize_entry("strip_components", field_1)?;
                }
                if let Some(field_2) = field_2 {
                    object.serialize_entry("env", field_2)?;
                }
                if let Some(field_3) = field_3 {
                    object.serialize_entry("dependencies", field_3)?;
                }
                if let Some(field_4) = field_4 {
                    object.serialize_entry("entrypoints", field_4)?;
                }
                if let Some(field_5) = field_5 {
                    object.serialize_entry("binaries", field_5)?;
                }
                if let Some(field_6) = field_6 {
                    object.serialize_entry("integrations", field_6)?;
                }
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Metadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "bundle" => {
                #[derive(Deserialize)]
                struct Fields {
                    version: BundleMetadataVersion,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    strip_components: Option<i64>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    env: Option<Env>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    dependencies: Option<Dependencies>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    entrypoints: Option<Entrypoints>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    binaries: Option<Binaries>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    integrations: Option<Integrations>,
                }
                let fields = payload::<Fields, D::Error>("bundle", value)?;
                Ok(Self::Bundle {
                    version: fields.version,
                    strip_components: fields.strip_components,
                    env: fields.env,
                    dependencies: fields.dependencies,
                    entrypoints: fields.entrypoints,
                    binaries: fields.binaries,
                    integrations: fields.integrations,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for Metadata {}

impl Unknowns for Metadata {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Bundle {
                version: field_0,
                strip_components: field_1,
                env: field_2,
                dependencies: field_3,
                entrypoints: field_4,
                binaries: field_5,
                integrations: field_6,
            } => {
                field(pointer, out, "version", field_0);
                field(pointer, out, "strip_components", field_1);
                field(pointer, out, "env", field_2);
                field(pointer, out, "dependencies", field_3);
                field(pointer, out, "entrypoints", field_4);
                field(pointer, out, "binaries", field_5);
                field(pointer, out, "integrations", field_6);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// How a declared value combines with the variable's existing value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModifierKind {
    /// Prepended to any existing value of the variable.
    Path,
    /// Replaces any existing value of the variable.
    Constant,
    /// Appended to any existing value of the variable, joined by its separator.
    List,
    /// Sets the variable only when it has no existing value.
    Default,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ModifierKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Path => "path",
            Self::Constant => "constant",
            Self::List => "list",
            Self::Default => "default",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "path" => Self::Path,
            "constant" => Self::Constant,
            "list" => Self::List,
            "default" => Self::Default,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ModifierKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ModifierKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ModifierKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ModifierKind {}

impl Unknowns for ModifierKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One integration key a closure node declares, attributed to the declaring package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct NamespaceAttribution {
    /// The integration key.
    pub integration_key: String,
    /// The declaring package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

impl Sealed for NamespaceAttribution {}

impl Unknowns for NamespaceAttribution {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "integration_key", &self.integration_key);
        field(pointer, out, "package", &self.package);
    }
}

/// A narrowing the header carries.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NarrowingName {
    /// No network.
    Offline,
    /// No index refresh.
    Frozen,
    /// No consent stamp is written.
    NoConsent,
    /// A credential helper child; implies offline.
    CredentialHelper,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl NarrowingName {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Offline => "offline",
            Self::Frozen => "frozen",
            Self::NoConsent => "no_consent",
            Self::CredentialHelper => "credential_helper",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "offline" => Self::Offline,
            "frozen" => Self::Frozen,
            "no_consent" => Self::NoConsent,
            "credential_helper" => Self::CredentialHelper,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for NarrowingName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for NarrowingName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for NarrowingName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for NarrowingName {}

impl Unknowns for NarrowingName {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A reason row that is not an inertness reason, because it does not make the shell inert on its
/// own: it explains an answer the user would otherwise get wrong.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Note {
    /// The CWD walk skipped a symlinked `ocx.toml` candidate and promoted an ancestor.
    SymlinkedCandidateSkipped {
        /// The symlinked candidate that was skipped.
        candidate: String,
        /// The ancestor project activated in its place.
        ancestor: String,
    },
    /// Active via a `paths` grant, which is unconditional: source-set drift is **not** tracked for
    /// path grants.
    ActiveViaPathsGrant {
        /// The granting entry.
        entry: String,
    },
    /// A project file was reachable but could not be resolved (an unparseable `ocx.toml`, a
    /// canonicalization failure).
    ProjectUnresolved {
        /// The resolution failure, rendered for a human.
        message: String,
    },
    /// A `paths` entry that would grant `canonical` if the compare folded ASCII case.
    PathsNearMiss {
        /// The entry that nearly matched.
        entry: String,
        /// The canonical project directory it was compared against.
        canonical: String,
    },
    /// A `\[shell.consent\] paths` entry that can never match any project by construction.
    PathsDefect {
        /// The malformed entry.
        entry: String,
        /// What is wrong with the entry, rendered for a human.
        message: String,
    },
    /// The `ocx.toml` that answers for the reported scope exists but will not parse.
    ToolchainManifestUnparsed {
        /// The `ocx.toml` that would not parse — `$OCX_HOME/ocx.toml` for the global toolchain,
        /// the project's own otherwise.
        manifest: String,
        /// The parse failure, rendered for a human.
        message: String,
    },
    /// Tools of the project that are not on this machine; the others apply.
    ToolsNotInstalled {
        /// Which tools, and what installs them.
        message: String,
    },
    /// `__OCX_ENV_STATE` is set and cannot be read, so its payload is ignored.
    EnvStateUnreadable {
        /// The major this ocx reads.
        major: i64,
        /// The major the header carries, when the header parsed.
        found_major: Option<i64>,
        /// Why the value was refused, as a stable slug.
        reason: String,
        /// The record or payload field that failed validation; present for `invalid` only.
        field: Option<String>,
    },
    /// The state is unreadable and the shell's hook skips every prompt until the value changes.
    EnvStateStoodDown,
    /// The state dropped data to fit the size cap.
    EnvStateTruncated {
        /// What was dropped.
        truncation: TruncationReport,
    },
    /// The inherited state carries settings that relax a protection.
    RelaxingPolicy {
        /// The relaxing settings that are set, sorted.
        names: Vec<String>,
    },
    /// The pinned `ocx` binary named by `OCX_BINARY_PIN` does not exist.
    BinaryPinMissing {
        /// The pinned path.
        path: String,
    },
    /// A config file the parent ocx recorded in its received `OCX_CONFIG` list no longer exists, so
    /// this report was built without it.
    ReceivedConfigMissing {
        /// The vanished entry's path, as the parent ocx recorded it.
        path: String,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for Note {
    #[allow(clippy::too_many_lines, reason = "a table with one arm per entry")]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::SymlinkedCandidateSkipped {
                candidate: field_0,
                ancestor: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "symlinked_candidate_skipped")?;
                object.serialize_entry("candidate", field_0)?;
                object.serialize_entry("ancestor", field_1)?;
                object.end()
            }
            Self::ActiveViaPathsGrant { entry: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "active_via_paths_grant")?;
                object.serialize_entry("entry", field_0)?;
                object.end()
            }
            Self::ProjectUnresolved { message: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "project_unresolved")?;
                object.serialize_entry("message", field_0)?;
                object.end()
            }
            Self::PathsNearMiss {
                entry: field_0,
                canonical: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "paths_near_miss")?;
                object.serialize_entry("entry", field_0)?;
                object.serialize_entry("canonical", field_1)?;
                object.end()
            }
            Self::PathsDefect {
                entry: field_0,
                message: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "paths_defect")?;
                object.serialize_entry("entry", field_0)?;
                object.serialize_entry("message", field_1)?;
                object.end()
            }
            Self::ToolchainManifestUnparsed {
                manifest: field_0,
                message: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "toolchain_manifest_unparsed")?;
                object.serialize_entry("manifest", field_0)?;
                object.serialize_entry("message", field_1)?;
                object.end()
            }
            Self::ToolsNotInstalled { message: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "tools_not_installed")?;
                object.serialize_entry("message", field_0)?;
                object.end()
            }
            Self::EnvStateUnreadable {
                major: field_0,
                found_major: field_1,
                reason: field_2,
                field: field_3,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "env_state_unreadable")?;
                object.serialize_entry("major", field_0)?;
                if let Some(field_1) = field_1 {
                    object.serialize_entry("found_major", field_1)?;
                }
                object.serialize_entry("reason", field_2)?;
                if let Some(field_3) = field_3 {
                    object.serialize_entry("field", field_3)?;
                }
                object.end()
            }
            Self::EnvStateStoodDown => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "env_state_stood_down")?;
                object.end()
            }
            Self::EnvStateTruncated { truncation: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "env_state_truncated")?;
                object.serialize_entry("truncation", field_0)?;
                object.end()
            }
            Self::RelaxingPolicy { names: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "relaxing_policy")?;
                object.serialize_entry("names", field_0)?;
                object.end()
            }
            Self::BinaryPinMissing { path: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "binary_pin_missing")?;
                object.serialize_entry("path", field_0)?;
                object.end()
            }
            Self::ReceivedConfigMissing { path: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "received_config_missing")?;
                object.serialize_entry("path", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Note {
    #[allow(clippy::too_many_lines, reason = "a table with one arm per entry")]
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "symlinked_candidate_skipped" => {
                #[derive(Deserialize)]
                struct Fields {
                    candidate: String,
                    ancestor: String,
                }
                let fields = payload::<Fields, D::Error>("symlinked_candidate_skipped", value)?;
                Ok(Self::SymlinkedCandidateSkipped {
                    candidate: fields.candidate,
                    ancestor: fields.ancestor,
                })
            }
            "active_via_paths_grant" => {
                #[derive(Deserialize)]
                struct Fields {
                    entry: String,
                }
                let fields = payload::<Fields, D::Error>("active_via_paths_grant", value)?;
                Ok(Self::ActiveViaPathsGrant { entry: fields.entry })
            }
            "project_unresolved" => {
                #[derive(Deserialize)]
                struct Fields {
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("project_unresolved", value)?;
                Ok(Self::ProjectUnresolved {
                    message: fields.message,
                })
            }
            "paths_near_miss" => {
                #[derive(Deserialize)]
                struct Fields {
                    entry: String,
                    canonical: String,
                }
                let fields = payload::<Fields, D::Error>("paths_near_miss", value)?;
                Ok(Self::PathsNearMiss {
                    entry: fields.entry,
                    canonical: fields.canonical,
                })
            }
            "paths_defect" => {
                #[derive(Deserialize)]
                struct Fields {
                    entry: String,
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("paths_defect", value)?;
                Ok(Self::PathsDefect {
                    entry: fields.entry,
                    message: fields.message,
                })
            }
            "toolchain_manifest_unparsed" => {
                #[derive(Deserialize)]
                struct Fields {
                    manifest: String,
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("toolchain_manifest_unparsed", value)?;
                Ok(Self::ToolchainManifestUnparsed {
                    manifest: fields.manifest,
                    message: fields.message,
                })
            }
            "tools_not_installed" => {
                #[derive(Deserialize)]
                struct Fields {
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("tools_not_installed", value)?;
                Ok(Self::ToolsNotInstalled {
                    message: fields.message,
                })
            }
            "env_state_unreadable" => {
                #[derive(Deserialize)]
                struct Fields {
                    major: i64,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    found_major: Option<i64>,
                    reason: String,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    field: Option<String>,
                }
                let fields = payload::<Fields, D::Error>("env_state_unreadable", value)?;
                Ok(Self::EnvStateUnreadable {
                    major: fields.major,
                    found_major: fields.found_major,
                    reason: fields.reason,
                    field: fields.field,
                })
            }
            "env_state_stood_down" => Ok(Self::EnvStateStoodDown),
            "env_state_truncated" => {
                #[derive(Deserialize)]
                struct Fields {
                    truncation: TruncationReport,
                }
                let fields = payload::<Fields, D::Error>("env_state_truncated", value)?;
                Ok(Self::EnvStateTruncated {
                    truncation: fields.truncation,
                })
            }
            "relaxing_policy" => {
                #[derive(Deserialize)]
                struct Fields {
                    names: Vec<String>,
                }
                let fields = payload::<Fields, D::Error>("relaxing_policy", value)?;
                Ok(Self::RelaxingPolicy { names: fields.names })
            }
            "binary_pin_missing" => {
                #[derive(Deserialize)]
                struct Fields {
                    path: String,
                }
                let fields = payload::<Fields, D::Error>("binary_pin_missing", value)?;
                Ok(Self::BinaryPinMissing { path: fields.path })
            }
            "received_config_missing" => {
                #[derive(Deserialize)]
                struct Fields {
                    path: String,
                }
                let fields = payload::<Fields, D::Error>("received_config_missing", value)?;
                Ok(Self::ReceivedConfigMissing { path: fields.path })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for Note {}

impl Unknowns for Note {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::SymlinkedCandidateSkipped {
                candidate: field_0,
                ancestor: field_1,
            } => {
                field(pointer, out, "candidate", field_0);
                field(pointer, out, "ancestor", field_1);
            }
            Self::ActiveViaPathsGrant { entry: field_0 } => {
                field(pointer, out, "entry", field_0);
            }
            Self::ProjectUnresolved { message: field_0 } | Self::ToolsNotInstalled { message: field_0 } => {
                field(pointer, out, "message", field_0);
            }
            Self::PathsNearMiss {
                entry: field_0,
                canonical: field_1,
            } => {
                field(pointer, out, "entry", field_0);
                field(pointer, out, "canonical", field_1);
            }
            Self::PathsDefect {
                entry: field_0,
                message: field_1,
            } => {
                field(pointer, out, "entry", field_0);
                field(pointer, out, "message", field_1);
            }
            Self::ToolchainManifestUnparsed {
                manifest: field_0,
                message: field_1,
            } => {
                field(pointer, out, "manifest", field_0);
                field(pointer, out, "message", field_1);
            }
            Self::EnvStateUnreadable {
                major: field_0,
                found_major: field_1,
                reason: field_2,
                field: field_3,
            } => {
                field(pointer, out, "major", field_0);
                field(pointer, out, "found_major", field_1);
                field(pointer, out, "reason", field_2);
                field(pointer, out, "field", field_3);
            }
            Self::EnvStateStoodDown => {}
            Self::EnvStateTruncated { truncation: field_0 } => {
                field(pointer, out, "truncation", field_0);
            }
            Self::RelaxingPolicy { names: field_0 } => {
                field(pointer, out, "names", field_0);
            }
            Self::BinaryPinMissing { path: field_0 } | Self::ReceivedConfigMissing { path: field_0 } => {
                field(pointer, out, "path", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// One live-session observation: which tool, and the signal that proved it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Observation {
    /// The tool observed live in this shell.
    pub tool: Tool,
    /// The env-var evidence, rendered for a human.
    pub signal: String,
}

impl Sealed for Observation {}

impl Unknowns for Observation {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tool", &self.tool);
        field(pointer, out, "signal", &self.signal);
    }
}

/// OCI registry location in the format 'registry/repository\[:tag\]\[@digest\]'.
pub type OciIdentifier = String;

/// The OCX version of the project before and after the update; equal when it stays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OcxChange {
    /// The text of `use-version` in `ocx.toml`.
    pub declared: String,
    /// The OCX package before the update; absent when the lock held none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_pinned_identifier: Option<PinnedPackageRef>,
    /// The OCX package after the update.
    pub to_pinned_identifier: PinnedPackageRef,
    /// The version of the old package; absent when the lock held none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    /// The version of the new package; absent when `--check` cannot tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_version: Option<String>,
}

impl Sealed for OcxChange {}

impl Unknowns for OcxChange {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "declared", &self.declared);
        field(pointer, out, "from_pinned_identifier", &self.from_pinned_identifier);
        field(pointer, out, "to_pinned_identifier", &self.to_pinned_identifier);
        field(pointer, out, "from_version", &self.from_version);
        field(pointer, out, "to_version", &self.to_version);
    }
}

/// What `ocx upgrade` did with `use-version`, the OCX version of the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OcxUpgrade {
    /// The tag `use-version` named before the upgrade; absent when it is a digest alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_tag: Option<String>,
    /// The tag `use-version` names after the upgrade; absent when it stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_tag: Option<String>,
    /// Why `use-version` stays; absent when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SkipReason>,
    /// The newest tag at the same precision in a higher major, which only `--major` moves to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest_tag: Option<String>,
}

impl Sealed for OcxUpgrade {}

impl Unknowns for OcxUpgrade {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "from_tag", &self.from_tag);
        field(pointer, out, "to_tag", &self.to_tag);
        field(pointer, out, "reason", &self.reason);
        field(pointer, out, "newest_tag", &self.newest_tag);
    }
}

/// Publisher-supplied JSON, passed through unchanged.
pub type OpaqueJson = Value;

/// Where a session record came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OriginReport {
    /// From `ocx.toml` groups or the global toolchain; refreshed each prompt.
    Composed,
    /// From `ocx shell --with` or `--env`; removed, never refreshed.
    Invocation,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl OriginReport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Composed => "composed",
            Self::Invocation => "invocation",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "composed" => Self::Composed,
            "invocation" => Self::Invocation,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for OriginReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for OriginReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OriginReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for OriginReport {}

impl Unknowns for OriginReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One forge account, as the claim root spells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct OwnerEntry {
    /// The forge's canonical login spelling.
    pub login: String,
    /// The forge's immutable numeric account id.
    pub id: i64,
}

impl Sealed for OwnerEntry {}

impl Unknowns for OwnerEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "login", &self.login);
        field(pointer, out, "id", &self.id);
    }
}

/// Who applied a record.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum OwnerReport {
    /// A shell instance of this session.
    Session,
    /// An outer frame; this process only inherits it.
    Inherited,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl OwnerReport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Session => "session",
            Self::Inherited => "inherited",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "session" => Self::Session,
            "inherited" => Self::Inherited,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for OwnerReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for OwnerReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OwnerReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for OwnerReport {}

impl Unknowns for OwnerReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What `cascade check` found, one entry per package in input order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageCascadeCheck {
    /// One report per package, in input order: its alias states, slot rows, index findings and
    /// ignored tags.
    pub items: Vec<CascadeReport>,
}

impl Sealed for PackageCascadeCheck {}

impl Unknowns for PackageCascadeCheck {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// What `cascade repair` did, one entry per package in input order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageCascadeRepair {
    /// One entry per package: the finding report, the planned writes, their outcomes and the `tags`
    /// this run left present.
    pub items: Vec<RepairEntry>,
    /// Where `--tags-file` was written; absent when the flag was not passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags_file: Option<String>,
}

impl Sealed for PackageCascadeRepair {}

impl Unknowns for PackageCascadeRepair {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "tags_file", &self.tags_file);
    }
}

/// One package's repository description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageDescription {
    /// The package as requested.
    pub identifier: PackageRef,
    /// Whether the repository publishes a description; when `false` the three fields below are
    /// absent.
    pub published: bool,
    /// The description's title annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description's one-line summary annotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The description's keywords annotation, as published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
}

impl Sealed for PackageDescription {}

impl Unknowns for PackageDescription {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "published", &self.published);
        field(pointer, out, "title", &self.title);
        field(pointer, out, "description", &self.description);
        field(pointer, out, "keywords", &self.keywords);
    }
}

/// The descriptions of every requested package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageDescriptions {
    /// One row per requested package, in request order.
    pub items: Vec<PackageDescription>,
}

impl Sealed for PackageDescriptions {}

impl Unknowns for PackageDescriptions {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One inspected package. `pinned_identifier` and `digest` appear together, only when the entry
/// pinned one artifact. The other keys come from one shape: `candidates` (an image index or an
/// `ocx.lock` binding), `metadata` + `layers` (a manifest), or `platform` + `metadata` + `layers` +
/// `resolution` (a resolved package); `closure` joins the last two under `--closure`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageInspect {
    /// The package as the caller addressed it.
    pub name: String,
    /// The platform children of an image index, or the platforms an `ocx.lock` binding pins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<CandidateOut>>,
    /// The platform `--resolve` selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    /// The package metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    /// The selected manifest's layers, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<Layer>>,
    /// The OCI annotations of the inspected manifest or image index; omitted when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<BTreeMap<String, String>>,
    /// The resolution walk `--resolve` took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
    /// The dependency closure `--closure` computed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closure: Option<ClosureOut>,
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_identifier: Option<PinnedPackageRef>,
    /// The digest of `pinned_identifier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
}

impl Sealed for PackageInspect {}

impl Unknowns for PackageInspect {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "candidates", &self.candidates);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "metadata", &self.metadata);
        field(pointer, out, "layers", &self.layers);
        field(pointer, out, "annotations", &self.annotations);
        field(pointer, out, "resolution", &self.resolution);
        field(pointer, out, "closure", &self.closure);
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
    }
}

/// Report emitted by `ocx package receipt`: what `ocx package create` recorded beside a bundle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageReceipt {
    /// The `--platform` the bundle was built for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    /// The `--identifier` the bundle was built to be pushed as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<PackageRef>,
}

impl Sealed for PackageReceipt {}

impl Unknowns for PackageReceipt {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "identifier", &self.identifier);
    }
}

/// An identifier in the format 'registry/repository\[:tag\]\[@digest\]'.
pub type PackageRef = String;

/// Per-package resolve-time policy from `\[package."<id>"\]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PackageSettingsOut {
    /// Whether `no_patches` excludes the package from patch overlays.
    pub no_patches: bool,
}

impl Sealed for PackageSettingsOut {}

impl Unknowns for PackageSettingsOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "no_patches", &self.no_patches);
    }
}

/// An OCX package version, e.g. `3.28.1`, a rolling `3.28`, `0.5.0-canary` or a variant
/// `debug-3.12.5`.
pub type PackageVersion = String;

/// Report emitted by `ocx \[--global\] patch freeze`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchFreezeReport {
    /// Number of companion packages pinned by the snapshot.
    pub companion_count: i64,
    /// Number of descriptor blobs pinned by the snapshot.
    pub descriptor_count: i64,
    /// Absolute path of the written `patches.snapshot.json` file.
    pub path: String,
    /// The snapshot file's own `version` (2 or 3), reported as `snapshot_version`; omitted until
    /// the freeze reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_version: Option<i64>,
    /// The patch world the snapshot pins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<PatchWorld>,
}

impl Sealed for PatchFreezeReport {}

impl Unknowns for PatchFreezeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "companion_count", &self.companion_count);
        field(pointer, out, "descriptor_count", &self.descriptor_count);
        field(pointer, out, "path", &self.path);
        field(pointer, out, "snapshot_version", &self.snapshot_version);
        field(pointer, out, "world", &self.world);
    }
}

/// A rule source the configuration names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchSourceOut {
    /// The rule source reference.
    pub source: String,
    /// The layer reference that names the source.
    pub set_by: String,
}

impl Sealed for PatchSourceOut {}

impl Unknowns for PatchSourceOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source", &self.source);
        field(pointer, out, "set_by", &self.set_by);
    }
}

/// Report emitted by `ocx \[--global\] patch sync`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchSyncReport {
    /// Number of installed bases (plus global root) that were checked.
    pub checked_base_count: i64,
    /// Number of descriptor blobs where the upstream digest advanced.
    pub updated_descriptor_count: i64,
    /// Number of companion packages installed or re-installed.
    pub installed_companion_count: i64,
    /// One row per configured rule source; omitted when the host names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_sets: Option<Vec<RuleSetOut>>,
}

impl Sealed for PatchSyncReport {}

impl Unknowns for PatchSyncReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "checked_base_count", &self.checked_base_count);
        field(pointer, out, "updated_descriptor_count", &self.updated_descriptor_count);
        field(
            pointer,
            out,
            "installed_companion_count",
            &self.installed_companion_count,
        );
        field(pointer, out, "rule_sets", &self.rule_sets);
    }
}

/// A single composed environment variable entry shown by `ocx patch test`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchTestEntry {
    /// The variable name.
    pub key: String,
    /// The composed value.
    pub value: String,
    /// How the value folds into the environment.
    pub kind: ModifierKind,
    /// The separator a `list` entry folds with; omitted for every other `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// Provenance for a companion overlay entry; `None` for base-native entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

impl Sealed for PatchTestEntry {}

impl Unknowns for PatchTestEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "value", &self.value);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "separator", &self.separator);
        field(pointer, out, "source", &self.source);
    }
}

/// Report emitted by `ocx patch test` (env-inspection mode, no script/command).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchTestReport {
    /// The base identifier the file was tried on.
    pub base: String,
    /// Companion identifiers that matched the base under the file's rules.
    pub companions: Vec<String>,
    /// Composed env entries: the base's interface surface (private under `--self`), then the
    /// companion overlay.
    pub items: Vec<PatchTestEntry>,
    /// How each rule of the document applied to the base; JSON only, omitted under `--legacy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<RuleOut>>,
    /// Base identities that carry no version annotation; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unannotated_bases: Option<Vec<String>>,
}

impl Sealed for PatchTestReport {}

impl Unknowns for PatchTestReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "base", &self.base);
        field(pointer, out, "companions", &self.companions);
        field(pointer, out, "items", &self.items);
        field(pointer, out, "rules", &self.rules);
        field(pointer, out, "unannotated_bases", &self.unannotated_bases);
    }
}

/// A single env var an infrastructure-patch companion contributes to a base.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchWhyEntry {
    /// The env var name.
    pub key: String,
    /// The descriptor rule `match` glob that admitted the companion.
    pub rule: String,
    /// The companion that produced the var.
    pub companion: String,
}

impl Sealed for PatchWhyEntry {}

impl Unknowns for PatchWhyEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "rule", &self.rule);
        field(pointer, out, "companion", &self.companion);
    }
}

/// `ocx patch why <base>`: each env var a companion contributes to `base`, with the matching rule
/// and companion. Empty is never an error: either no companion applies, or those that apply add
/// nothing to this surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchWhyReport {
    /// One entry per contributed variable; empty when no companion applies or none adds a var here.
    pub items: Vec<PatchWhyEntry>,
    /// The patch world that answered; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<PatchWorld>,
    /// The tier name, or `snapshot`, that decided; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<String>,
    /// Statements of the other world this host ignores; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored_statements: Option<Vec<IgnoredOut>>,
    /// Why the configuration fell back to an earlier tier; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Every rule set consulted, with its rules; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_sets: Option<Vec<RuleSetWhyOut>>,
    /// Base identities that carry no version annotation; JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unannotated_bases: Option<Vec<String>>,
}

impl Sealed for PatchWhyReport {}

impl Unknowns for PatchWhyReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "world", &self.world);
        field(pointer, out, "decided_by", &self.decided_by);
        field(pointer, out, "ignored_statements", &self.ignored_statements);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "rule_sets", &self.rule_sets);
        field(pointer, out, "unannotated_bases", &self.unannotated_bases);
    }
}

/// Which patch world answered: the version 1 descriptors or the version 2 rule sets.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PatchWorld {
    /// The version 1 patch descriptors answered.
    V1,
    /// The version 2 rule sets answered.
    V2,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PatchWorld {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "v1" => Self::V1,
            "v2" => Self::V2,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PatchWorld {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PatchWorld {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PatchWorld {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PatchWorld {}

impl Unknowns for PatchWorld {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The `\[patches\]` tier as it would resolve after the candidate merges — defaults applied, so
/// an omitted field is reported as the value that would actually apply rather than as absent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PatchesView {
    /// The `\[patches\] registry` value: the registry, and optionally a repository prefix, hosting
    /// patch descriptors.
    pub repository_prefix: String,
    /// Path template for per-package patch repositories, placeholders intact.
    pub path_template: String,
    /// Whether an unavailable companion fails the launch.
    pub required: bool,
}

impl Sealed for PatchesView {}

impl Unknowns for PatchesView {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "repository_prefix", &self.repository_prefix);
        field(pointer, out, "path_template", &self.path_template);
        field(pointer, out, "required", &self.required);
    }
}

/// A resolved package and its package root, the parent of `content/` and `launchers/`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PathEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The package root.
    pub path: String,
}

impl Sealed for PathEntry {}

impl Unknowns for PathEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "path", &self.path);
    }
}

/// What kind of directory a reported `path` names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PathKind {
    /// The package root: the parent of `content/` and `launchers/`.
    Package,
    /// The generated shim directory of a deferred package. Its `bin/` holds one launcher per
    /// declared name; the package directory does not exist yet.
    Shim,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PathKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Package => "package",
            Self::Shim => "shim",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "package" => Self::Package,
            "shim" => Self::Shim,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PathKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PathKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PathKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PathKind {}

impl Unknowns for PathKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Resolved package roots for `ocx package pull`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Paths {
    /// One row per requested package, in request order.
    pub items: Vec<PathEntry>,
}

impl Sealed for Paths {}

impl Unknowns for Paths {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// A version pin that replaced another document's digest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PinOut {
    /// `registry/repository` of the pinned layer.
    pub repository: String,
    /// The document or rule that set the pin.
    pub pinned_by: String,
    /// Absent when the replaced entry's tag could not be resolved at the last refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_digest: Option<Digest>,
    /// The document whose entry the pin replaced.
    pub replaced_in: String,
}

impl Sealed for PinOut {}

impl Unknowns for PinOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "repository", &self.repository);
        field(pointer, out, "pinned_by", &self.pinned_by);
        field(pointer, out, "replaced_digest", &self.replaced_digest);
        field(pointer, out, "replaced_in", &self.replaced_in);
    }
}

/// A pinned identifier with a required digest and an optional advisory tag:
/// 'registry/repository\[:tag\]@digest'.
pub type PinnedPackageRef = String;

/// One alias index to write, recomputed whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PlannedWrite {
    /// The rolling tag to write.
    pub tag: AliasTag,
    /// The complete index to PUT at `tag`.
    pub image_index: Value,
    /// The digest the alias points at now — absent when the alias does not exist yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_digest: Option<Digest>,
    /// Every child manifest digest `index` references, deduped. Apply preflights each one so a
    /// missing child refuses the alias instead of publishing a dangling pointer.
    pub referenced_digests: Vec<String>,
    /// The digest of the build index `index` is a verbatim copy of, when one build owns the whole
    /// alias. Apply then writes that index's stored bytes, so the alias digest equals this one
    /// whatever serialiser produced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_digest: Option<Digest>,
    /// The rows that justify the write — what the user is being told changed.
    pub rows: Vec<SlotRow>,
}

impl Sealed for PlannedWrite {}

impl Unknowns for PlannedWrite {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "image_index", &self.image_index);
        field(pointer, out, "observed_digest", &self.observed_digest);
        field(pointer, out, "referenced_digests", &self.referenced_digests);
        field(pointer, out, "source_digest", &self.source_digest);
        field(pointer, out, "rows", &self.rows);
    }
}

/// An OCI image-spec platform object. `Platform::Any` writes os and architecture as "any".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Platform {
    /// CPU architecture (`amd64`, `arm64`, …).
    pub architecture: String,
    /// Operating system (`linux`, `darwin`, `windows`, …).
    pub os: String,
    /// Operating system version the image requires.
    #[serde(rename = "os.version", default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    /// Features the image requires of the host (`libc.glibc`, …).
    #[serde(rename = "os.features", default, skip_serializing_if = "Option::is_none")]
    pub os_features: Option<Vec<String>>,
    /// CPU variant (`v7`, `v8`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl Sealed for Platform {}

impl Unknowns for Platform {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "architecture", &self.architecture);
        field(pointer, out, "os", &self.os);
        field(pointer, out, "os.version", &self.os_version);
        field(pointer, out, "os.features", &self.os_features);
        field(pointer, out, "variant", &self.variant);
    }
}

/// The inherited settings; same names as the state's `policy`. A flag the parent did not record is
/// `false`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools, reason = "a document with one flag per field")]
#[non_exhaustive]
pub struct PolicyReport {
    /// `OCX_REMOTE`; `false` when the parent did not record it.
    pub remote: bool,
    /// `OCX_NO_PROJECT`; `false` when the parent did not record it.
    pub no_project: bool,
    /// `OCX_NO_CONFIG_REFRESH`; `false` when the parent did not record it.
    pub no_config_refresh: bool,
    /// `OCX_NO_UPDATE_CHECK`; `false` when the parent did not record it.
    pub no_update_check: bool,
    /// The config files the parent named, in order: `OCX_CONFIG`'s list and/or `--config`. Omitted
    /// when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_paths: Option<Vec<AbsolutePath>>,
    /// `OCX_NO_CONFIG`; `false` when the parent did not record it.
    pub no_config: bool,
    /// `OCX_INDEX`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_dir: Option<AbsolutePath>,
    /// `OCX_TOOLCHAIN_DIR`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain_dir: Option<AbsolutePath>,
    /// `OCX_MIRRORS`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirrors: Option<String>,
    /// `OCX_PATCHES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patches: Option<String>,
    /// `OCX_PATCH_SNAPSHOT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_snapshot_path: Option<AbsolutePath>,
    /// `OCX_MANAGED_CONFIG`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_config: Option<String>,
    /// `OCX_NO_VERIFY`; `false` when the parent did not record it.
    pub no_verify: bool,
    /// `OCX_RECORDS_DIR`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub records_dir: Option<AbsolutePath>,
    /// `OCX_RECORDS_NAME`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub records_name: Option<String>,
    /// `OCX_ALLOW_YANKED`; `false` when the parent did not record it.
    pub allow_yanked: bool,
    /// `OCX_DEFAULT_REGISTRY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_registry: Option<String>,
    /// `OCX_INSECURE_REGISTRIES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insecure_registries: Option<String>,
    /// The blob directories the parent named, in order: `OCX_BLOB_DIR` and/or `--blob-dir`. Omitted
    /// when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob_dirs: Option<Vec<AbsolutePath>>,
    /// `OCX_CACHE_DIR`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<AbsolutePath>,
}

impl Sealed for PolicyReport {}

impl Unknowns for PolicyReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "remote", &self.remote);
        field(pointer, out, "no_project", &self.no_project);
        field(pointer, out, "no_config_refresh", &self.no_config_refresh);
        field(pointer, out, "no_update_check", &self.no_update_check);
        field(pointer, out, "config_paths", &self.config_paths);
        field(pointer, out, "no_config", &self.no_config);
        field(pointer, out, "index_dir", &self.index_dir);
        field(pointer, out, "toolchain_dir", &self.toolchain_dir);
        field(pointer, out, "mirrors", &self.mirrors);
        field(pointer, out, "patches", &self.patches);
        field(pointer, out, "patch_snapshot_path", &self.patch_snapshot_path);
        field(pointer, out, "managed_config", &self.managed_config);
        field(pointer, out, "no_verify", &self.no_verify);
        field(pointer, out, "records_dir", &self.records_dir);
        field(pointer, out, "records_name", &self.records_name);
        field(pointer, out, "allow_yanked", &self.allow_yanked);
        field(pointer, out, "default_registry", &self.default_registry);
        field(pointer, out, "insecure_registries", &self.insecure_registries);
        field(pointer, out, "blob_dirs", &self.blob_dirs);
        field(pointer, out, "cache_dir", &self.cache_dir);
    }
}

/// What a variable held before ocx set it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PriorReport {
    /// The variable did not exist; reverting removes it.
    Unset,
    /// The variable held a value; reverting restores it.
    Value {
        /// The exact string the variable held.
        value: String,
    },
    /// The prior was not UTF-8; it is never restored.
    Withheld,
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for PriorReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unset => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "unset")?;
                object.end()
            }
            Self::Value { value: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "value")?;
                object.serialize_entry("value", field_0)?;
                object.end()
            }
            Self::Withheld => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "withheld")?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for PriorReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "unset" => Ok(Self::Unset),
            "value" => {
                #[derive(Deserialize)]
                struct Fields {
                    value: String,
                }
                let fields = payload::<Fields, D::Error>("value", value)?;
                Ok(Self::Value { value: fields.value })
            }
            "withheld" => Ok(Self::Withheld),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for PriorReport {}

impl Unknowns for PriorReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Unset | Self::Withheld => {}
            Self::Value { value: field_0 } => {
                field(pointer, out, "value", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// Whether the project scope still holds the prior for one constant it owns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PriorStatus {
    /// The constant's env key, as the carrier records it.
    pub key: String,
    /// Whether a prior is still recorded for it.
    pub intact: bool,
}

impl Sealed for PriorStatus {}

impl Unknowns for PriorStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "key", &self.key);
        field(pointer, out, "intact", &self.intact);
    }
}

/// One shell profile and what this run did to its managed block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ProfileEntry {
    /// The profile file.
    pub path: String,
    /// What this run did to the profile's managed block.
    pub status: ProfileOutcomeKind,
}

impl Sealed for ProfileEntry {}

impl Unknowns for ProfileEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "path", &self.path);
        field(pointer, out, "status", &self.status);
    }
}

/// What a run did to one profile's managed block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProfileOutcomeKind {
    /// The managed block was written or upgraded.
    Written,
    /// The managed block was already current.
    Unchanged,
    /// The managed block carried user edits and was left untouched.
    SkippedDirty,
    /// The profile could not be written and was left untouched.
    SkippedUnwritable,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ProfileOutcomeKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Written => "written",
            Self::Unchanged => "unchanged",
            Self::SkippedDirty => "skipped_dirty",
            Self::SkippedUnwritable => "skipped_unwritable",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "written" => Self::Written,
            "unchanged" => Self::Unchanged,
            "skipped_dirty" => Self::SkippedDirty,
            "skipped_unwritable" => Self::SkippedUnwritable,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ProfileOutcomeKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ProfileOutcomeKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ProfileOutcomeKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ProfileOutcomeKind {}

impl Unknowns for ProfileOutcomeKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The final state of one selected tag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PruneAction {
    /// This run deleted it.
    Deleted,
    /// Nothing to delete: the registry already has no such tag.
    Unchanged,
    /// A dry run would delete it.
    WouldDelete,
    /// Selected, then kept by `--keep-builds`.
    Kept,
    /// The safeguard refused it.
    Refused,
    /// Never reached: an earlier refusal or error stopped the run.
    NotAttempted,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PruneAction {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Deleted => "deleted",
            Self::Unchanged => "unchanged",
            Self::WouldDelete => "would_delete",
            Self::Kept => "kept",
            Self::Refused => "refused",
            Self::NotAttempted => "not_attempted",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "deleted" => Self::Deleted,
            "unchanged" => Self::Unchanged,
            "would_delete" => Self::WouldDelete,
            "kept" => Self::Kept,
            "refused" => Self::Refused,
            "not_attempted" => Self::NotAttempted,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PruneAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PruneAction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PruneAction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PruneAction {}

impl Unknowns for PruneAction {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The index a run read, as reported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PruneIndexReport {
    /// Where the served root was read from.
    pub url: String,
    /// sha256 of the root bytes as served.
    pub root_digest: Digest,
}

impl Sealed for PruneIndexReport {}

impl Unknowns for PruneIndexReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "url", &self.url);
        field(pointer, out, "root_digest", &self.root_digest);
    }
}

/// What a run did, in processing order; printed whether or not the run failed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PruneOutcome {
    /// The package as named, without tag or digest.
    pub package: OciIdentifier,
    /// The repository the tags live in: the index's pointer, else `package`.
    pub repository: OciIdentifier,
    /// Which tags the run considered.
    pub selection: PruneSelection,
    /// Whether `--force` overrode the index safeguard.
    pub force: bool,
    /// The index the safeguard judged; absent for a namespace with no configured index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<PruneIndexReport>,
    /// One row per selected tag, in processing order.
    pub tags: Vec<PruneTag>,
}

impl Sealed for PruneOutcome {}

impl Unknowns for PruneOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "package", &self.package);
        field(pointer, out, "repository", &self.repository);
        field(pointer, out, "selection", &self.selection);
        field(pointer, out, "force", &self.force);
        field(pointer, out, "index", &self.index);
        field(pointer, out, "tags", &self.tags);
    }
}

/// Why a tag was kept or refused.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PruneReason {
    /// One of the newest `--keep-builds` builds.
    Newest,
    /// The pre-release's own tag, kept under `--keep-builds`.
    Rolling,
    /// The index lists it without the ephemeral marker.
    Durable,
    /// The registry has it but the index does not list it.
    NotInIndex,
    /// The version carrying it also carries a tag outside the selection.
    SharedVersion,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PruneReason {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Newest => "newest",
            Self::Rolling => "rolling",
            Self::Durable => "durable",
            Self::NotInIndex => "not_in_index",
            Self::SharedVersion => "shared_version",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "newest" => Self::Newest,
            "rolling" => Self::Rolling,
            "durable" => Self::Durable,
            "not_in_index" => Self::NotInIndex,
            "shared_version" => Self::SharedVersion,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PruneReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PruneReason {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PruneReason {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PruneReason {}

impl Unknowns for PruneReason {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Which tags a run considers.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PruneSelection {
    /// Exactly these tags, deduplicated, in input order.
    Tags {
        /// The named tags.
        tags: Vec<String>,
    },
    /// Every build of one pre-release, plus its rolling tag.
    Prerelease {
        /// A pre-release without a build, e.g. `0.5.0-canary`.
        prerelease: PackageVersion,
        /// Keep the newest this many builds and the rolling tag; 0 selects every build.
        keep_build_count: i64,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for PruneSelection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Tags { tags: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "tags")?;
                object.serialize_entry("tags", field_0)?;
                object.end()
            }
            Self::Prerelease {
                prerelease: field_0,
                keep_build_count: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "prerelease")?;
                object.serialize_entry("prerelease", field_0)?;
                object.serialize_entry("keep_build_count", field_1)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for PruneSelection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "tags" => {
                #[derive(Deserialize)]
                struct Fields {
                    tags: Vec<String>,
                }
                let fields = payload::<Fields, D::Error>("tags", value)?;
                Ok(Self::Tags { tags: fields.tags })
            }
            "prerelease" => {
                #[derive(Deserialize)]
                struct Fields {
                    prerelease: PackageVersion,
                    keep_build_count: i64,
                }
                let fields = payload::<Fields, D::Error>("prerelease", value)?;
                Ok(Self::Prerelease {
                    prerelease: fields.prerelease,
                    keep_build_count: fields.keep_build_count,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for PruneSelection {}

impl Unknowns for PruneSelection {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Tags { tags: field_0 } => {
                field(pointer, out, "tags", field_0);
            }
            Self::Prerelease {
                prerelease: field_0,
                keep_build_count: field_1,
            } => {
                field(pointer, out, "prerelease", field_0);
                field(pointer, out, "keep_build_count", field_1);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// One row of the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PruneTag {
    /// The selected tag.
    pub tag: String,
    /// The root row's content, else the digest the registry served; absent when neither is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// The tag's final state.
    pub status: PruneAction,
    /// Why the tag was kept or refused; absent for every other action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<PruneReason>,
}

impl Sealed for PruneTag {}

impl Unknowns for PruneTag {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "reason", &self.reason);
    }
}

/// Preview of what `ocx pull` would do without writing to the store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PullDryRun {
    /// One entry per locked tool, in lock-file order.
    pub items: Vec<DryRunEntry>,
}

impl Sealed for PullDryRun {}

impl Unknowns for PullDryRun {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// Whether a locked tool is already in the object store or would be pulled by a real `ocx pull`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PullStatus {
    /// Already in the object store.
    Unchanged,
    /// A real `ocx pull` would download it.
    WouldPull,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PullStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::WouldPull => "would_pull",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "would_pull" => Self::WouldPull,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PullStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PullStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PullStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PullStatus {}

impl Unknowns for PullStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The push credential's kind; absent when the `api` transport pushed nothing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PushCredentialKind {
    /// The push secret is this environment's own `CI_JOB_TOKEN`.
    JobToken,
    /// A push secret ocx injected but cannot classify further.
    Token,
    /// Nothing was injected; git's own credential helpers are in charge.
    GitHelper,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PushCredentialKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::JobToken => "job_token",
            Self::Token => "token",
            Self::GitHelper => "git_helper",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "job_token" => Self::JobToken,
            "token" => Self::Token,
            "git_helper" => Self::GitHelper,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PushCredentialKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PushCredentialKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PushCredentialKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PushCredentialKind {}

impl Unknowns for PushCredentialKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What a push published (an open set).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PushKind {
    /// An ordinary package.
    Package,
    /// A `config.v2` document.
    ConfigV2,
    /// A `patch.v2` rule set.
    PatchV2,
    /// A version 1 patch descriptor.
    PatchDescriptor,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PushKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Package => "package",
            Self::ConfigV2 => "config_v2",
            Self::PatchV2 => "patch_v2",
            Self::PatchDescriptor => "patch_descriptor",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "package" => Self::Package,
            "config_v2" => Self::ConfigV2,
            "patch_v2" => Self::PatchV2,
            "patch_descriptor" => Self::PatchDescriptor,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PushKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PushKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PushKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PushKind {}

impl Unknowns for PushKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Result of a successful `ocx package push`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PushReport {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// Outcome of the push.
    pub status: PushStatus,
    /// Rolling cascade tags written in addition to the primary version tag (e.g. `3.28`, `3`,
    /// `latest`). Empty for a non-cascade push.
    pub rolling_tags_written: Vec<String>,
    /// Digest-named `__ocx.keep.<algorithm>-<hex>` tags this push wrote, in push order, one per
    /// distinct platform manifest — platforms whose manifest is identical share a single tag, so
    /// this does not zip against the pushed platform list. Empty under `--no-keep-tag`. Reports
    /// what reached the registry, not what was requested.
    pub keep_tags_written: Vec<String>,
    /// Counts of layer-push outcomes (mounted/uploaded/verified), summed over every platform this
    /// push fanned out to. Layer blobs only — the config blob and manifest are not layers.
    pub layer_counts: LayerCounts,
    /// Platform manifest digests this push produced, keyed by the canonical platform string
    /// (`os/arch\[/variant\]\[+feature,…\]`), sorted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_digests: Option<BTreeMap<String, String>>,
    /// Every OCI annotation this push wrote onto the index of each tag it touched — the
    /// `--ci-annotations` set with the explicit `--annotation` pairs laid over it. Empty (and
    /// omitted) for a push that annotates nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Vec<AnnotationRow>>,
    /// The un-prefixed track tags `--default` aliased onto this push, bare version first (`1.2.3`,
    /// then `1.2`, `1`, `latest` under `--cascade`). Empty (and omitted) without the flag, and for
    /// a push whose tag carries no variant. JSON only. Each alias is an index write onto manifests
    /// this push already uploaded, never a second upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_tags_written: Option<Vec<String>>,
    /// One row per platform manifest `--sign` signed inline, in push order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signatures: Option<Vec<SignedPlatformReport>>,
    /// Absent unless `--sbom` was passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation: Option<AttestationOutcome>,
    /// What was pushed; absent for a package push. JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<PushKind>,
    /// Every tag this push wrote, the primary tag included; omitted for a package push. JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags_written: Option<Vec<String>>,
    /// Bases of the chain that name a successor, found while resolving a document push. JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_bases: Option<Vec<SupersededBase>>,
    /// The `requires` value this push changed relative to the tag it replaced. JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_change: Option<RequiresChanged>,
    /// Authoring lints of a `patch push`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lints: Option<Vec<LintOut>>,
    /// The signature a `--sign` document push wrote; absent without `--sign`. JSON only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<SignatureReport>,
}

impl Sealed for PushReport {}

impl Unknowns for PushReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "rolling_tags_written", &self.rolling_tags_written);
        field(pointer, out, "keep_tags_written", &self.keep_tags_written);
        field(pointer, out, "layer_counts", &self.layer_counts);
        field(pointer, out, "platform_digests", &self.platform_digests);
        field(pointer, out, "annotations", &self.annotations);
        field(pointer, out, "default_tags_written", &self.default_tags_written);
        field(pointer, out, "signatures", &self.signatures);
        field(pointer, out, "attestation", &self.attestation);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "tags_written", &self.tags_written);
        field(pointer, out, "superseded_bases", &self.superseded_bases);
        field(pointer, out, "requires_change", &self.requires_change);
        field(pointer, out, "lints", &self.lints);
        field(pointer, out, "signature", &self.signature);
    }
}

/// Outcome of a push.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PushStatus {
    /// The push landed; the registry merge is idempotent, so a repeat push lands too.
    Pushed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl PushStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Pushed => "pushed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "pushed" => Self::Pushed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for PushStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for PushStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PushStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for PushStatus {}

impl Unknowns for PushStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Why a shell is not active — the enumerated set `ocx shell state` renders.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Reason {
    /// No valid stamp and no matching grant — with the project's derived source set and the
    /// grants it was tested against, so the user can see what to add. Also surfaces a `paths`
    /// **near-miss**: an entry differing from the canonical directory only by ASCII case.
    NoStampNoGrant {
        /// The source set derived from `ocx.lock`.
        derived_sources: Vec<String>,
        /// The `paths` entries compared against the canonical directory.
        paths_tested: Vec<String>,
        /// The `namespaces` patterns the derived sources were matched against.
        namespaces_tested: Vec<String>,
    },
    /// A stamp exists but the current lock's source set is not a subset of it — **naming the
    /// source that is new**.
    SourceSetDrift {
        /// Sources present in the lock and absent from the stamp.
        new_sources: Vec<String>,
    },
    /// The hook is disabled — naming which of the five enablement rungs decided it and the tier
    /// that set it, including the managed tier winning over a user's own file.
    HookDisabled {
        /// The deciding rung, rendered (`--no-hook`, `OCX_NO_HOOK`, `\[shell\] hook`, …).
        rung: String,
        /// The config tier that set it; present only when rung 4 decided.
        tier: Option<String>,
    },
    /// Yielded to another live per-prompt hook — naming the **live signal observed**. One row per
    /// observed tool.
    YieldedTo {
        /// The tool observed live in this shell.
        tool: Tool,
        /// The env-var evidence, rendered for a human.
        signal: String,
    },
    /// The state's payload exceeded the cap and this scope was abandoned, its record lost rather
    /// than repaired.
    StateOverCap {
        /// The scope whose payload was dropped.
        scope: ScopeId,
    },
    /// The carrier is absent, truncated, or carries an unrecognised envelope tag —
    /// **distinguishing** the first prompt of a shell (nothing applied, nothing to repair) from a
    /// corrupt carrier (a scope was applied and its record is gone).
    StateUnreadable {
        /// `true` for the ordinary first-prompt absence.
        first_prompt: bool,
    },
    /// `ocx.lock` is absent, unreadable or unparseable.
    LockUnavailable,
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for Reason {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::NoStampNoGrant {
                derived_sources: field_0,
                paths_tested: field_1,
                namespaces_tested: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "no_stamp_no_grant")?;
                object.serialize_entry("derived_sources", field_0)?;
                object.serialize_entry("paths_tested", field_1)?;
                object.serialize_entry("namespaces_tested", field_2)?;
                object.end()
            }
            Self::SourceSetDrift { new_sources: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "source_set_drift")?;
                object.serialize_entry("new_sources", field_0)?;
                object.end()
            }
            Self::HookDisabled {
                rung: field_0,
                tier: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "hook_disabled")?;
                object.serialize_entry("rung", field_0)?;
                if let Some(field_1) = field_1 {
                    object.serialize_entry("tier", field_1)?;
                }
                object.end()
            }
            Self::YieldedTo {
                tool: field_0,
                signal: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "yielded_to")?;
                object.serialize_entry("tool", field_0)?;
                object.serialize_entry("signal", field_1)?;
                object.end()
            }
            Self::StateOverCap { scope: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "state_over_cap")?;
                object.serialize_entry("scope", field_0)?;
                object.end()
            }
            Self::StateUnreadable { first_prompt: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "state_unreadable")?;
                object.serialize_entry("first_prompt", field_0)?;
                object.end()
            }
            Self::LockUnavailable => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "lock_unavailable")?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Reason {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "no_stamp_no_grant" => {
                #[derive(Deserialize)]
                struct Fields {
                    derived_sources: Vec<String>,
                    paths_tested: Vec<String>,
                    namespaces_tested: Vec<String>,
                }
                let fields = payload::<Fields, D::Error>("no_stamp_no_grant", value)?;
                Ok(Self::NoStampNoGrant {
                    derived_sources: fields.derived_sources,
                    paths_tested: fields.paths_tested,
                    namespaces_tested: fields.namespaces_tested,
                })
            }
            "source_set_drift" => {
                #[derive(Deserialize)]
                struct Fields {
                    new_sources: Vec<String>,
                }
                let fields = payload::<Fields, D::Error>("source_set_drift", value)?;
                Ok(Self::SourceSetDrift {
                    new_sources: fields.new_sources,
                })
            }
            "hook_disabled" => {
                #[derive(Deserialize)]
                struct Fields {
                    rung: String,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    tier: Option<String>,
                }
                let fields = payload::<Fields, D::Error>("hook_disabled", value)?;
                Ok(Self::HookDisabled {
                    rung: fields.rung,
                    tier: fields.tier,
                })
            }
            "yielded_to" => {
                #[derive(Deserialize)]
                struct Fields {
                    tool: Tool,
                    signal: String,
                }
                let fields = payload::<Fields, D::Error>("yielded_to", value)?;
                Ok(Self::YieldedTo {
                    tool: fields.tool,
                    signal: fields.signal,
                })
            }
            "state_over_cap" => {
                #[derive(Deserialize)]
                struct Fields {
                    scope: ScopeId,
                }
                let fields = payload::<Fields, D::Error>("state_over_cap", value)?;
                Ok(Self::StateOverCap { scope: fields.scope })
            }
            "state_unreadable" => {
                #[derive(Deserialize)]
                struct Fields {
                    first_prompt: bool,
                }
                let fields = payload::<Fields, D::Error>("state_unreadable", value)?;
                Ok(Self::StateUnreadable {
                    first_prompt: fields.first_prompt,
                })
            }
            "lock_unavailable" => Ok(Self::LockUnavailable),
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for Reason {}

impl Unknowns for Reason {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::NoStampNoGrant {
                derived_sources: field_0,
                paths_tested: field_1,
                namespaces_tested: field_2,
            } => {
                field(pointer, out, "derived_sources", field_0);
                field(pointer, out, "paths_tested", field_1);
                field(pointer, out, "namespaces_tested", field_2);
            }
            Self::SourceSetDrift { new_sources: field_0 } => {
                field(pointer, out, "new_sources", field_0);
            }
            Self::HookDisabled {
                rung: field_0,
                tier: field_1,
            } => {
                field(pointer, out, "rung", field_0);
                field(pointer, out, "tier", field_1);
            }
            Self::YieldedTo {
                tool: field_0,
                signal: field_1,
            } => {
                field(pointer, out, "tool", field_0);
                field(pointer, out, "signal", field_1);
            }
            Self::StateOverCap { scope: field_0 } => {
                field(pointer, out, "scope", field_0);
            }
            Self::StateUnreadable { first_prompt: field_0 } => {
                field(pointer, out, "first_prompt", field_0);
            }
            Self::LockUnavailable => {}
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// One candidate that was examined and refused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RefusedEntry {
    /// The package whose candidate was refused. Unpinned: only the refused referrer's digest is
    /// known.
    pub identifier: PackageRef,
    /// The referrer's digest as the registry listed it. Absent when no well-formed digest names the
    /// candidate: a budget-stop row, or a registry listing a malformed digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer_digest: Option<Digest>,
    /// Why this candidate was refused, as prose for a human. Registry-sourced either way: several
    /// kinds quote a field read off the wire.
    pub message: String,
    /// The same refusal as a frozen slug.
    pub detail: String,
}

impl Sealed for RefusedEntry {}

impl Unknowns for RefusedEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "detail", &self.detail);
    }
}

/// One registry's drift-repair outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RegenerateEntry {
    /// The registry whose catalog was rebuilt.
    pub registry: RegistryHost,
    /// The root documents the `p/` walk found.
    pub root_document_count: i64,
    /// Packages the catalog gained.
    pub added: Vec<String>,
    /// Packages whose catalog row was rewritten.
    pub corrected: Vec<String>,
    /// Packages the catalog lost.
    pub removed: Vec<String>,
}

impl Sealed for RegenerateEntry {}

impl Unknowns for RegenerateEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "registry", &self.registry);
        field(pointer, out, "root_document_count", &self.root_document_count);
        field(pointer, out, "added", &self.added);
        field(pointer, out, "corrected", &self.corrected);
        field(pointer, out, "removed", &self.removed);
    }
}

/// What `ocx index regenerate <REGISTRIES>...` changed, per registry, in argument order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RegenerateReport {
    /// One entry per registry, in argument order.
    pub items: Vec<RegenerateEntry>,
}

impl Sealed for RegenerateReport {}

impl Unknowns for RegenerateReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// Registry authority, `host\[:port\]`.
pub type RegistryHost = String;

/// Results of an uninstall or deselect; `path` gets no plain column since it names something now
/// gone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Removed {
    /// One entry per package, in request order.
    pub items: Vec<RemovedEntry>,
}

impl Sealed for Removed {}

impl Unknowns for Removed {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// A single uninstall or deselect result entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RemovedEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_identifier: Option<PinnedPackageRef>,
    /// The digest of `pinned_identifier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// What happened to it.
    pub status: RemovedStatus,
    /// What was removed; absent when nothing was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Sealed for RemovedEntry {}

impl Unknowns for RemovedEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "path", &self.path);
    }
}

/// Whether the resource was actually removed, purged, or was already gone.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RemovedStatus {
    /// The symlink was removed.
    Removed,
    /// The package's object directory was deleted.
    Purged,
    /// Nothing was there to remove, so nothing changed.
    Unchanged,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl RemovedStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Removed => "removed",
            Self::Purged => "purged",
            Self::Unchanged => "unchanged",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "removed" => Self::Removed,
            "purged" => Self::Purged,
            "unchanged" => Self::Unchanged,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for RemovedStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RemovedStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RemovedStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for RemovedStatus {}

impl Unknowns for RemovedStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One package's repair run: what was wrong, what the run planned, and what the registry accepted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepairEntry {
    /// What the run did for this package.
    pub status: RepairStatus,
    /// The package's findings, the same report `cascade check` prints.
    pub report: CascadeReport,
    /// The alias writes this run planned.
    pub planned: Vec<PlannedWrite>,
    /// Empty for a preview run: nothing was attempted.
    pub outcomes: Vec<RepairOutcome>,
    /// The rolling tags this run left present in the registry - the same lines written to
    /// `--tags-file`, echoed here so a JSON consumer gets them without reading the file back.
    pub tags: Vec<String>,
}

impl Sealed for RepairEntry {}

impl Unknowns for RepairEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "report", &self.report);
        field(pointer, out, "planned", &self.planned);
        field(pointer, out, "outcomes", &self.outcomes);
        field(pointer, out, "tags", &self.tags);
    }
}

/// What happened to one rolling tag in a repair run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepairOutcome {
    /// The rolling tag.
    pub tag: AliasTag,
    /// What the write did.
    pub result: WriteOutcome,
}

impl Sealed for RepairOutcome {}

impl Unknowns for RepairOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "result", &self.result);
    }
}

/// What a repair run did, or in a preview would do, for one package.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RepairStatus {
    /// At least one alias write landed.
    Repaired,
    /// A preview that planned at least one alias write; nothing was written.
    WouldRepair,
    /// Nothing was written: no alias needed a write, or every write was refused, raced or failed.
    Unchanged,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl RepairStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Repaired => "repaired",
            Self::WouldRepair => "would_repair",
            Self::Unchanged => "unchanged",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "repaired" => Self::Repaired,
            "would_repair" => Self::WouldRepair,
            "unchanged" => Self::Unchanged,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for RepairStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RepairStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RepairStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for RepairStatus {}

impl Unknowns for RepairStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// How many replay records the state carries; the records themselves are not published.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ReplayCounts {
    /// Environment values launchers re-apply.
    pub env_count: i64,
    /// Package identities launchers match patch rules by.
    pub launch_identity_count: i64,
}

impl Sealed for ReplayCounts {}

impl Unknowns for ReplayCounts {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "env_count", &self.env_count);
        field(pointer, out, "launch_identity_count", &self.launch_identity_count);
    }
}

/// One repository resolved to two or more distinct digests on the interface projection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepositoryConflictOut {
    /// The contested repository.
    pub repository: String,
    /// Every digest it resolved to.
    pub digests: Vec<Digest>,
}

impl Sealed for RepositoryConflictOut {}

impl Unknowns for RepositoryConflictOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "repository", &self.repository);
        field(pointer, out, "digests", &self.digests);
    }
}

/// A change of the `requires` header between the replaced tag and this push.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RequiresChanged {
    /// The `requires` header of the replaced tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The `requires` header of this push.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

impl Sealed for RequiresChanged {}

impl Unknowns for RequiresChanged {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "from", &self.from);
        field(pointer, out, "to", &self.to);
    }
}

/// The OCI resolution chain for the selected platform. Carries only the walk (`index` →
/// `manifest` → `config`); the platform-selected manifest's layers are rendered alongside the
/// metadata, not inside the chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Resolution {
    /// The resolved artifact, digest-pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The blobs walked, in order: index when there is one, manifest, config.
    pub chain: Vec<ChainOut>,
}

impl Sealed for Resolution {}

impl Unknowns for Resolution {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "chain", &self.chain);
    }
}

/// One rule and how it applied to a base.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RuleOut {
    /// The rule name.
    pub name: String,
    /// The rule's declared `mode` (an open set).
    pub mode: String,
    /// How the rule applied to the base.
    pub status: RuleOutcome,
    /// The condition that decided the rule; absent when none did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deciding_condition: Option<DecidingOut>,
    /// The stable reason a rule could not be evaluated (an open set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Free text for people; carries no promise.
    pub message: String,
    /// Companion packages the rule adds.
    pub packages: Vec<String>,
}

impl Sealed for RuleOut {}

impl Unknowns for RuleOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "mode", &self.mode);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "deciding_condition", &self.deciding_condition);
        field(pointer, out, "detail", &self.detail);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "packages", &self.packages);
    }
}

/// How a rule ended up deciding a base.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RuleOutcome {
    /// The rule matched the base.
    Matched,
    /// The rule did not match the base.
    NotMatched,
    /// The rule matched but an exclusion removed the base.
    Excluded,
    /// A condition could not be evaluated for the base.
    CannotEvaluate,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl RuleOutcome {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Matched => "matched",
            Self::NotMatched => "not_matched",
            Self::Excluded => "excluded",
            Self::CannotEvaluate => "cannot_evaluate",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "matched" => Self::Matched,
            "not_matched" => Self::NotMatched,
            "excluded" => Self::Excluded,
            "cannot_evaluate" => Self::CannotEvaluate,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for RuleOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RuleOutcome {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RuleOutcome {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for RuleOutcome {}

impl Unknowns for RuleOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One rule source in a `patch sync` or `config update` report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RuleSetOut {
    /// The rule source reference.
    pub source: String,
    /// Digest of the rule set's manifest, when it was resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// The version annotation, when the rule set carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// What the sync did with this rule set.
    pub status: RuleSetStatus,
    /// Signers that verified the rule set; absent when unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_identities: Option<Vec<String>>,
    /// Rules the running ocx cannot evaluate.
    pub unsupported_rules: Vec<UnsupportedRuleOut>,
    /// Why the rule set failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Stable machine slug naming why the rule set failed: the `error.detail` an error document
    /// carries for the same failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Sealed for RuleSetOut {}

impl Unknowns for RuleSetOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source", &self.source);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "version", &self.version);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "signer_identities", &self.signer_identities);
        field(pointer, out, "unsupported_rules", &self.unsupported_rules);
        field(pointer, out, "message", &self.message);
        field(pointer, out, "detail", &self.detail);
    }
}

/// What a sync did to one rule source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RuleSetStatus {
    /// A new digest was admitted and pinned.
    Pinned,
    /// The pinned digest still matches the registry.
    Unchanged,
    /// The source could not be admitted.
    Failed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl RuleSetStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Pinned => "pinned",
            Self::Unchanged => "unchanged",
            Self::Failed => "failed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "pinned" => Self::Pinned,
            "unchanged" => Self::Unchanged,
            "failed" => Self::Failed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for RuleSetStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RuleSetStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RuleSetStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for RuleSetStatus {}

impl Unknowns for RuleSetStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One rule set and the rules it contributed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RuleSetWhyOut {
    /// The rule source reference.
    pub source: String,
    /// Digest of the rule set's manifest.
    pub digest: Digest,
    /// The version annotation, when the rule set carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Signers that verified the rule set; absent when unverified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer_identities: Option<Vec<String>>,
    /// The rules the set contributed.
    pub rules: Vec<RuleOut>,
}

impl Sealed for RuleSetWhyOut {}

impl Unknowns for RuleSetWhyOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "source", &self.source);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "version", &self.version);
        field(pointer, out, "signer_identities", &self.signer_identities);
        field(pointer, out, "rules", &self.rules);
    }
}

/// Surfaced `RunResult` fields for the script's terminal/top-level `ocx.run`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RunSummary {
    /// Child exit code (or `128 + signal` when signal-killed).
    pub exit_code: i64,
    /// Captured stdout (possibly truncated).
    pub stdout: String,
    /// Captured stderr (possibly truncated).
    pub stderr: String,
    /// Wall-clock duration in milliseconds.
    pub duration_ms: i64,
    /// `true` iff stdout or stderr hit the capture cap.
    pub truncated: bool,
}

impl Sealed for RunSummary {}

impl Unknowns for RunSummary {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "exit_code", &self.exit_code);
        field(pointer, out, "stdout", &self.stdout);
        field(pointer, out, "stderr", &self.stderr);
        field(pointer, out, "duration_ms", &self.duration_ms);
        field(pointer, out, "truncated", &self.truncated);
    }
}

/// One attestation, verified or not: `digest` and `pinned_identifier` are proven by the signed
/// statement only when `verified` is true, and claimed by the referrer otherwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SbomEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// `predicateType`. Read out of the **signed** payload when `verified`; derived from the
    /// referrer's `artifactType` otherwise, since an unsigned referrer states its type nowhere
    /// else.
    pub predicate_type: String,
    /// Whether a signature was verified over this document.
    pub verified: bool,
    /// `true` when a platform-level SBOM of the **same `predicateType**` supersedes this
    /// index-level one. A shadowed entry stays listed under `--format json`; only the human default
    /// collapses to the preferred one.
    pub shadowed: bool,
    /// What carried the document — **not always a manifest**.
    pub referrer_digest: Digest,
    /// Certificate SAN (identity) embedded in the Fulcio cert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer embedded in the Fulcio cert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Rekor integrated time. Absent when no transparency record exists or its time is
    /// unrepresentable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_at: Option<Timestamp>,
    /// Populated only under `--summary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<SbomSummaryOut>,
}

impl Sealed for SbomEntry {}

impl Unknowns for SbomEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "predicate_type", &self.predicate_type);
        field(pointer, out, "verified", &self.verified);
        field(pointer, out, "shadowed", &self.shadowed);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "signed_at", &self.signed_at);
        field(pointer, out, "summary", &self.summary);
    }
}

/// Every verified attestation a package carries, plus what was refused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SbomListingReport {
    /// Whether any candidate was refused.
    pub status: ListingStatus,
    /// Which trust contract produced this listing: `verified` or `unverified`.
    pub verification: ListingVerification,
    /// One-glance counts, so a consumer branches on a field instead of measuring an array.
    pub candidate_counts: CandidateCounts,
    /// One entry per listed attestation, in listing order.
    pub attestations: Vec<SbomEntry>,
    /// Every candidate examined and refused, in listing order. Never truncated in JSON.
    pub refused: Vec<RefusedEntry>,
}

impl Sealed for SbomListingReport {}

impl Unknowns for SbomListingReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "verification", &self.verification);
        field(pointer, out, "candidate_counts", &self.candidate_counts);
        field(pointer, out, "attestations", &self.attestations);
        field(pointer, out, "refused", &self.refused);
    }
}

/// What `--summary` reports for one `CycloneDX` document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SbomSummaryOut {
    /// The document's own `specVersion`, verbatim.
    pub spec_version: String,
    /// `serialNumber`, when the document carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    /// Length of the top-level `components` array.
    pub component_count: i64,
    /// `metadata.component.name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_level_component: Option<String>,
}

impl Sealed for SbomSummaryOut {}

impl Unknowns for SbomSummaryOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "spec_version", &self.spec_version);
        field(pointer, out, "serial_number", &self.serial_number);
        field(pointer, out, "component_count", &self.component_count);
        field(pointer, out, "top_level_component", &self.top_level_component);
    }
}

/// A session record's scope.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScopeId {
    /// The global toolchain.
    Global,
    /// The project in effect.
    Project,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ScopeId {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "global" => Self::Global,
            "project" => Self::Project,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ScopeId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ScopeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScopeId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ScopeId {}

impl Unknowns for ScopeId {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// The scope a session record belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScopeIdReport {
    /// The global toolchain.
    Global,
    /// The project in effect.
    Project,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ScopeIdReport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "global" => Self::Global,
            "project" => Self::Project,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ScopeIdReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ScopeIdReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScopeIdReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ScopeIdReport {}

impl Unknowns for ScopeIdReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A scope an outer frame composed.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ScopeReport {
    /// The global toolchain.
    Global,
    /// A project, by the root it was composed from.
    Project {
        /// The project directory as the state recorded it.
        project_dir: AbsolutePath,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for ScopeReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Global => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "global")?;
                object.end()
            }
            Self::Project { project_dir: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "project")?;
                object.serialize_entry("project_dir", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ScopeReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "global" => Ok(Self::Global),
            "project" => {
                #[derive(Deserialize)]
                struct Fields {
                    project_dir: AbsolutePath,
                }
                let fields = payload::<Fields, D::Error>("project", value)?;
                Ok(Self::Project {
                    project_dir: fields.project_dir,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for ScopeReport {}

impl Unknowns for ScopeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Global => {}
            Self::Project { project_dir: field_0 } => {
                field(pointer, out, "project_dir", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// The `--script` result envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScriptRunReport {
    /// Overall status (the structured mirror of the exit code).
    pub status: ScriptStatus,
    /// The terminating assertion record; absent unless the run failed on one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assertion: Option<AssertionRecord>,
    /// Surfaced `RunResult` fields; absent unless a terminal `ocx.run` is reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunSummary>,
}

impl Sealed for ScriptRunReport {}

impl Unknowns for ScriptRunReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "assertion", &self.assertion);
        field(pointer, out, "run", &self.run);
    }
}

/// Overall outcome of a scripted test run. Mirrors `ocx_script::ScriptOutcomeKind` at the
/// `OCX-facing` level.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScriptStatus {
    /// Script ran to completion; all assertions passed.
    Passed,
    /// An assertion failed, `expect.fail`/`fail()`, or a host-fn failure.
    Failed,
    /// The script could not be used as given (unreadable script file).
    Usage,
    /// Syntax / arity / type error in the script source.
    ScriptError,
    /// A sandboxed filesystem operation failed for I/O reasons.
    Io,
    /// The wall-clock budget elapsed before the script finished.
    Timeout,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ScriptStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Usage => "usage",
            Self::ScriptError => "script_error",
            Self::Io => "io",
            Self::Timeout => "timeout",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "passed" => Self::Passed,
            "failed" => Self::Failed,
            "usage" => Self::Usage,
            "script_error" => Self::ScriptError,
            "io" => Self::Io,
            "timeout" => Self::Timeout,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ScriptStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ScriptStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScriptStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ScriptStatus {}

impl Unknowns for ScriptStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What the invocation that wrote the state selected.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SelectionReport {
    /// Follow the working directory; nothing is pinned.
    FollowCwd,
    /// Pinned to a project's groups.
    PinnedProject {
        /// The project directory as the state recorded it.
        project_dir: AbsolutePath,
        /// The pinned groups.
        groups: Vec<String>,
        /// `--with` identifiers as typed.
        with_packages: Option<Vec<String>>,
        /// `--env` keys; never their values.
        env_keys: Option<Vec<String>>,
    },
    /// Pinned to the global toolchain's groups.
    PinnedGlobal {
        /// The pinned groups.
        groups: Vec<String>,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for SelectionReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::FollowCwd => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "follow_cwd")?;
                object.end()
            }
            Self::PinnedProject {
                project_dir: field_0,
                groups: field_1,
                with_packages: field_2,
                env_keys: field_3,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "pinned_project")?;
                object.serialize_entry("project_dir", field_0)?;
                object.serialize_entry("groups", field_1)?;
                if let Some(field_2) = field_2 {
                    object.serialize_entry("with_packages", field_2)?;
                }
                if let Some(field_3) = field_3 {
                    object.serialize_entry("env_keys", field_3)?;
                }
                object.end()
            }
            Self::PinnedGlobal { groups: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "pinned_global")?;
                object.serialize_entry("groups", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SelectionReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "follow_cwd" => Ok(Self::FollowCwd),
            "pinned_project" => {
                #[derive(Deserialize)]
                struct Fields {
                    project_dir: AbsolutePath,
                    groups: Vec<String>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    with_packages: Option<Vec<String>>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    env_keys: Option<Vec<String>>,
                }
                let fields = payload::<Fields, D::Error>("pinned_project", value)?;
                Ok(Self::PinnedProject {
                    project_dir: fields.project_dir,
                    groups: fields.groups,
                    with_packages: fields.with_packages,
                    env_keys: fields.env_keys,
                })
            }
            "pinned_global" => {
                #[derive(Deserialize)]
                struct Fields {
                    groups: Vec<String>,
                }
                let fields = payload::<Fields, D::Error>("pinned_global", value)?;
                Ok(Self::PinnedGlobal { groups: fields.groups })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for SelectionReport {}

impl Unknowns for SelectionReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::FollowCwd => {}
            Self::PinnedProject {
                project_dir: field_0,
                groups: field_1,
                with_packages: field_2,
                env_keys: field_3,
            } => {
                field(pointer, out, "project_dir", field_0);
                field(pointer, out, "groups", field_1);
                field(pointer, out, "with_packages", field_2);
                field(pointer, out, "env_keys", field_3);
            }
            Self::PinnedGlobal { groups: field_0 } => {
                field(pointer, out, "groups", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// Report of `ocx self setup`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SelfSetupData {
    /// The run's overall outcome; `skipped_dirty` when a managed block was left dirty.
    pub status: SelfSetupStatus,
    /// Whether this run installed ocx into its own object store.
    pub bootstrap: BootstrapEntry,
    /// The env files this run wrote.
    pub env_files: Vec<String>,
    /// One entry per shell profile this run considered.
    pub profiles: Vec<ProfileEntry>,
    /// One entry per `session-PATH` store this host owns, the skipped ones included; empty only
    /// where the platform has no `session-PATH` facility.
    pub session_path_stores: Vec<SessionPathEntry>,
    /// Profiles skipped because the user edited the managed block; present iff status =
    /// `skipped_dirty`. Carried separately for a script to `case` on without scanning the
    /// `profiles` list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirty_profiles: Option<Vec<String>>,
    /// Windows execution-policy `Restricted` advisory, if applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec_policy_warning: Option<String>,
    /// An `ocx` on `PATH` ahead of the directory the shim prepends, if found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicting_ocx: Option<String>,
    /// Whether this run changed a PATH surface that the user must act on: a shim or managed profile
    /// block (re-source the shell), or a `session-PATH` store (log out and back in, so programs
    /// started outside a shell see it too).
    pub reload_hint: bool,
    /// Result of adopting/clearing the `--managed-config` tier.
    pub managed_config: ManagedConfigEntry,
    /// Result of persisting `OCX_EXTRA_CA_CERTS` into `config.toml`.
    pub extra_ca_certs: ExtraCaCertsEntry,
}

impl Sealed for SelfSetupData {}

impl Unknowns for SelfSetupData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "bootstrap", &self.bootstrap);
        field(pointer, out, "env_files", &self.env_files);
        field(pointer, out, "profiles", &self.profiles);
        field(pointer, out, "session_path_stores", &self.session_path_stores);
        field(pointer, out, "dirty_profiles", &self.dirty_profiles);
        field(pointer, out, "exec_policy_warning", &self.exec_policy_warning);
        field(pointer, out, "conflicting_ocx", &self.conflicting_ocx);
        field(pointer, out, "reload_hint", &self.reload_hint);
        field(pointer, out, "managed_config", &self.managed_config);
        field(pointer, out, "extra_ca_certs", &self.extra_ca_certs);
    }
}

/// The overall outcome of an `ocx self setup` run; `skipped_dirty` exits 81, every other status 0.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SelfSetupStatus {
    /// Env files and/or profiles were written or upgraded.
    Written,
    /// Nothing changed — every env file and profile was already current.
    Unchanged,
    /// At least one profile carried user edits and was left untouched.
    SkippedDirty,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SelfSetupStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Written => "written",
            Self::Unchanged => "unchanged",
            Self::SkippedDirty => "skipped_dirty",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "written" => Self::Written,
            "unchanged" => Self::Unchanged,
            "skipped_dirty" => Self::SkippedDirty,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SelfSetupStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SelfSetupStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SelfSetupStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SelfSetupStatus {}

impl Unknowns for SelfSetupStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Result of `ocx self update`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SelfUpdateData {
    /// What the update did.
    pub status: SelfUpdateStatus,
    /// Previously installed version; present on `installed` and `pulled` when the old binary's
    /// version query succeeded. Absent when that query was not available (binary absent, non-zero
    /// exit, malformed JSON output).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Newly downloaded version; present iff status is `installed` or `pulled`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// How the hand-off to the new binary's own `ocx self setup` ended, when it did not end
    /// cleanly. Present on `installed` (the swap landed, some setup surface may not have been
    /// written) and on `pulled` (nothing was activated); absent whenever the child completed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<HandoffFailure>,
}

impl Sealed for SelfUpdateData {}

impl Unknowns for SelfUpdateData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "from", &self.from);
        field(pointer, out, "to", &self.to);
        field(pointer, out, "handoff", &self.handoff);
    }
}

/// Outcome of an update check or a self-update.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SelfUpdateStatus {
    /// The installed version is the latest.
    Unchanged,
    /// A newer version is available (`--check`).
    UpdateAvailable,
    /// A newer version was pulled and activated.
    Installed,
    /// The release was downloaded but nothing was activated — `current` still names the
    /// previously installed binary.
    Pulled,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SelfUpdateStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::UpdateAvailable => "update_available",
            Self::Installed => "installed",
            Self::Pulled => "pulled",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "update_available" => Self::UpdateAvailable,
            "installed" => Self::Installed,
            "pulled" => Self::Pulled,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SelfUpdateStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SelfUpdateStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SelfUpdateStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SelfUpdateStatus {}

impl Unknowns for SelfUpdateStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One `session-PATH` store and what this run did to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SessionPathEntry {
    /// Where the store lives: a file, or a registry location on Windows.
    pub location: String,
    /// What this run did to the store.
    pub status: SessionPathOutcomeKind,
}

impl Sealed for SessionPathEntry {}

impl Unknowns for SessionPathEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "location", &self.location);
        field(pointer, out, "status", &self.status);
    }
}

/// What a run did to one `session-PATH` store.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SessionPathOutcomeKind {
    /// The ocx directories were written to the store.
    Written,
    /// The store already held the ocx directories.
    Unchanged,
    /// The ocx directories were removed from the store.
    Removed,
    /// Skipped: PATH modification is opted out.
    SkippedOptOut,
    /// Skipped: this host has no such store.
    SkippedUnsupported,
    /// Writing the store failed; the run warned and carried on.
    Failed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SessionPathOutcomeKind {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Written => "written",
            Self::Unchanged => "unchanged",
            Self::Removed => "removed",
            Self::SkippedOptOut => "skipped_opt_out",
            Self::SkippedUnsupported => "skipped_unsupported",
            Self::Failed => "failed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "written" => Self::Written,
            "unchanged" => Self::Unchanged,
            "removed" => Self::Removed,
            "skipped_opt_out" => Self::SkippedOptOut,
            "skipped_unsupported" => Self::SkippedUnsupported,
            "failed" => Self::Failed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SessionPathOutcomeKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SessionPathOutcomeKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SessionPathOutcomeKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SessionPathOutcomeKind {}

impl Unknowns for SessionPathOutcomeKind {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A value a higher layer overrode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ShadowedOut {
    /// TOML inline rendering of the shadowed value.
    pub value: String,
    /// The layer reference or tier name that set the shadowed value.
    pub set_by: String,
}

impl Sealed for ShadowedOut {}

impl Unknowns for ShadowedOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "value", &self.value);
        field(pointer, out, "set_by", &self.set_by);
    }
}

/// What `ocx shell state` reports: all derived, none of it mutating.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools, reason = "a document with one flag per field")]
#[non_exhaustive]
pub struct ShellStateReport {
    /// `$OCX_HOME`.
    pub ocx_home: AbsolutePath,
    /// Whether `$OCX_HOME` exists on disk.
    pub ocx_home_present: bool,
    /// Whether `ocx self setup` has ever wired this machine's shell.
    pub shell_integration_installed: bool,
    /// The **resolved toolchain tree**, a machine-readable contract field.
    pub toolchain_tree: AbsolutePath,
    /// The **PATH-facing trampoline directory** for the same tier, which a consumer outside ocx
    /// puts on `PATH`.
    pub toolchain_bin: String,
    /// The **effective** `activate` mode, past the whole ladder.
    pub activate: ActivateMode,
    /// The **effective** `pinned` value, resolved through the same ladder.
    pub pinned: bool,
    /// Why composition refuses the project, when it does, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_refusal: Option<String>,
    /// Whether the `__OCX_ENV_STATE` carrier is set at all.
    pub carrier_present: bool,
    /// The carrier's encoded length in bytes, measured against the carrier cap.
    pub carrier_bytes: ByteSize,
    /// The decoded execution state, **rendered as fields, never as base64**.
    pub env_state: EnvStateReport,
    /// The `ocx` binary generated launchers re-enter, and whether it is still there.
    pub binary_pin: BinaryPinReport,
    /// Whether the state's recorded `fp` still matches the watch set on disk now.
    pub fingerprint_current: FingerprintStatus,
    /// The watch set, with each member's presence, size and modification time.
    pub watch_set: Vec<WatchMember>,
    /// The project the CWD walk resolved, canonicalized; absent when none resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<AbsolutePath>,
    /// The 16-hex state key of `project_dir`; absent with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_key: Option<String>,
    /// Whether a usable consent stamp exists for that key; an unusable stamp counts as absent.
    pub project_stamped: bool,
    /// **Which clause activated this project**; absent when it is inert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Grant>,
    /// When the consent stamp was written, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp_written_at: Option<Timestamp>,
    /// Prior intactness for each constant the project scope owns.
    pub priors: Vec<PriorStatus>,
    /// The hook's enablement and the rung that decided it.
    pub hook: HookStatus,
    /// Every coexisting tool observed live in this shell.
    pub yielded_to: Vec<Observation>,
    /// Why the shell is not active, when it is not — **the command's reason to exist**. Absent
    /// when the project is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inert_reason: Option<Reason>,
    /// Reason rows that explain an answer without being an inertness verdict of their own.
    pub notes: Vec<Note>,
}

impl Sealed for ShellStateReport {}

impl Unknowns for ShellStateReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx_home", &self.ocx_home);
        field(pointer, out, "ocx_home_present", &self.ocx_home_present);
        field(
            pointer,
            out,
            "shell_integration_installed",
            &self.shell_integration_installed,
        );
        field(pointer, out, "toolchain_tree", &self.toolchain_tree);
        field(pointer, out, "toolchain_bin", &self.toolchain_bin);
        field(pointer, out, "activate", &self.activate);
        field(pointer, out, "pinned", &self.pinned);
        field(pointer, out, "lock_refusal", &self.lock_refusal);
        field(pointer, out, "carrier_present", &self.carrier_present);
        field(pointer, out, "carrier_bytes", &self.carrier_bytes);
        field(pointer, out, "env_state", &self.env_state);
        field(pointer, out, "binary_pin", &self.binary_pin);
        field(pointer, out, "fingerprint_current", &self.fingerprint_current);
        field(pointer, out, "watch_set", &self.watch_set);
        field(pointer, out, "project_dir", &self.project_dir);
        field(pointer, out, "project_key", &self.project_key);
        field(pointer, out, "project_stamped", &self.project_stamped);
        field(pointer, out, "grant", &self.grant);
        field(pointer, out, "stamp_written_at", &self.stamp_written_at);
        field(pointer, out, "priors", &self.priors);
        field(pointer, out, "hook", &self.hook);
        field(pointer, out, "yielded_to", &self.yielded_to);
        field(pointer, out, "inert_reason", &self.inert_reason);
        field(pointer, out, "notes", &self.notes);
    }
}

/// One discovered, verified signature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignatureEntry {
    /// Which cosign wire shape carried this signature.
    pub signature_format: SignatureFormat,
    /// How the signature was found.
    pub discovery_method: DiscoveryMethod,
    /// What produced it: `keyless`, `file`, or a key-backend scheme.
    pub key_backend: KeyBackendKind,
    /// Digest of the referrer manifest or sidecar layer carrying it.
    pub referrer_digest: Digest,
    /// Certificate SAN (identity) embedded in the Fulcio cert. Absent under a key — a legal
    /// shape, not malformed input. Registry-served, so it is untrusted input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer embedded in the Fulcio cert. Absent under a key. Registry-served, so
    /// it is untrusted input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Rekor `integratedTime`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_at: Option<Timestamp>,
    /// Rekor log index, the dedup key when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency_log_index: Option<i64>,
}

impl Sealed for SignatureEntry {}

impl Unknowns for SignatureEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "signature_format", &self.signature_format);
        field(pointer, out, "discovery_method", &self.discovery_method);
        field(pointer, out, "key_backend", &self.key_backend);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "signed_at", &self.signed_at);
        field(pointer, out, "transparency_log_index", &self.transparency_log_index);
    }
}

/// Which cosign wire shape a signature is written in, and which shape a verify pins.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SignatureFormat {
    /// An OCI 1.1 referrer carrying a Sigstore bundle v0.3. The default, and the only shape `cosign
    /// sign` v3 produces against a registry that implements the Referrers API.
    Bundle,
    /// The cosign `sha256-<hex>.sig` sidecar tag, whose layers carry simplesigning payloads.
    Simplesigning,
    /// Write both shapes.
    Both,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SignatureFormat {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Bundle => "bundle",
            Self::Simplesigning => "simplesigning",
            Self::Both => "both",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "bundle" => Self::Bundle,
            "simplesigning" => Self::Simplesigning,
            "both" => Self::Both,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SignatureFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SignatureFormat {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SignatureFormat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SignatureFormat {}

impl Unknowns for SignatureFormat {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One wire shape's outcome, as reported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignatureLegReport {
    /// The shape: `bundle` or `simplesigning`.
    pub signature_format: SignatureFormat,
    /// Digest of the signed payload blob — the Sigstore bundle under `bundle`, the simplesigning
    /// claim under `simplesigning`. Absent when the leg failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_digest: Option<Digest>,
    /// Digest of the manifest the payload hangs from — the OCI referrer under `bundle`, the
    /// `sha256-<hex>.sig` sidecar under `simplesigning`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_digest: Option<Digest>,
    /// Why the leg failed, when it did. `None` means it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for SignatureLegReport {}

impl Unknowns for SignatureLegReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "signature_format", &self.signature_format);
        field(pointer, out, "payload_digest", &self.payload_digest);
        field(pointer, out, "manifest_digest", &self.manifest_digest);
        field(pointer, out, "message", &self.message);
    }
}

/// Summary of a signing operation, keyless or under a key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignatureReport {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// One entry per wire shape that was written or attempted, in write order.
    pub legs: Vec<SignatureLegReport>,
    /// The `--platform` the run narrowed into; absent when none was given and the run signed
    /// whatever the identifier resolved to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    /// Signing mechanism used: `"keyless-fulcio"`, or the key backend's own slug under a key.
    pub signer: String,
    /// Certificate SAN (identity) embedded in the Fulcio cert. Absent under a key, and when no leg
    /// was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer URL embedded in the Fulcio cert. Absent under a key, and when no leg
    /// was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Which key model produced this signature: `keyless`, `file`, or a key-backend scheme.
    pub key_backend: KeyBackendKind,
    /// The signing key's cosign hint, in key mode only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key_hint: Option<String>,
    /// The Rekor log index of the transparency record this run created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transparency_log_index: Option<i64>,
}

impl Sealed for SignatureReport {}

impl Unknowns for SignatureReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "legs", &self.legs);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "signer", &self.signer);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "key_backend", &self.key_backend);
        field(pointer, out, "public_key_hint", &self.public_key_hint);
        field(pointer, out, "transparency_log_index", &self.transparency_log_index);
    }
}

/// What a `--tags` / `--tags-file` sweep did, one row per swept tag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignatureReportSweep {
    /// One row per swept tag, in the order the tags were given.
    pub items: Vec<SignatureReportSweptTag>,
}

impl Sealed for SignatureReportSweep {}

impl Unknowns for SignatureReportSweep {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One swept tag's row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignatureReportSweptTag {
    /// The tag as the caller spelled it, so the report names what was asked for rather than what it
    /// resolved to.
    pub tag: String,
    /// What the sweep did to this tag.
    pub status: SweptStatus,
    /// The per-reference report, verbatim. Present for every tag whose run produced one, which
    /// includes a `failed` row carrying a partial report: a `--signature-format both` tag where one
    /// leg landed and one did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<SignatureReport>,
    /// The error's category: the `error.kind` its error document would carry. Present exactly when
    /// `status` is `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The error's slug: the `error.detail` its error document would carry. Present on a `failed`
    /// row whose error has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Human-readable cause, sanitized for the terminal (CWE-150). Present exactly when `status` is
    /// `failed` or `covered` — for a `covered` row it names the tag whose run wrote the referrer,
    /// not a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for SignatureReportSweptTag {}

impl Unknowns for SignatureReportSweptTag {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "report", &self.report);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "detail", &self.detail);
        field(pointer, out, "message", &self.message);
    }
}

/// One platform manifest's inline-signing row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SignedPlatformReport {
    /// The platform whose manifest was signed; its canonical spelling keys `platform_digests`.
    pub platform: Platform,
    /// What the inline signing did to this platform.
    pub status: SweptStatus,
    /// That platform's own sign report, verbatim. Present for every platform whose run produced
    /// one, `failed` rows included: a `--signature-format both` platform where one leg landed and
    /// one did not is a failure that still carries the leg that landed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<SignatureReport>,
    /// The error's category: the `error.kind` its error document would carry. Present exactly when
    /// `status` is `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The error's slug: the `error.detail` its error document would carry. Present on a `failed`
    /// row whose error has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Human-readable cause, sanitized for the terminal (CWE-150). Present exactly when `status` is
    /// `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for SignedPlatformReport {}

impl Unknowns for SignedPlatformReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "report", &self.report);
        field(pointer, out, "kind", &self.kind);
        field(pointer, out, "detail", &self.detail);
        field(pointer, out, "message", &self.message);
    }
}

/// Why `ocx upgrade` leaves a binding's tag where it is; a report row, never an error.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SkipReason {
    /// The binding names a digest, so there is no tag to move.
    DigestPinned,
    /// The binding tracks `latest`, which already follows every release.
    Latest,
    /// The tag is not a version (`nightly`, a bare variant name).
    NotAVersion,
    /// The tag carries a prerelease or build suffix, which pins one exact artifact.
    PrereleaseOrBuild,
    /// No newer release exists within the policy.
    UpToDate,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SkipReason {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::DigestPinned => "digest_pinned",
            Self::Latest => "latest",
            Self::NotAVersion => "not_a_version",
            Self::PrereleaseOrBuild => "prerelease_or_build",
            Self::UpToDate => "up_to_date",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "digest_pinned" => Self::DigestPinned,
            "latest" => Self::Latest,
            "not_a_version" => Self::NotAVersion,
            "prerelease_or_build" => Self::PrereleaseOrBuild,
            "up_to_date" => Self::UpToDate,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SkipReason {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SkipReason {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SkipReason {}

impl Unknowns for SkipReason {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One binding `ocx upgrade` left alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SkippedBinding {
    /// Local binding name (the `ocx.toml` key).
    pub name: String,
    /// Owning group — `default` for the top-level `\[tools\]` table.
    pub group: String,
    /// The declared tag; absent when the binding spells none (a bare name or a digest).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Why the tag did not move.
    pub reason: SkipReason,
}

impl Sealed for SkippedBinding {}

impl Unknowns for SkippedBinding {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "reason", &self.reason);
    }
}

/// One row of the diff: what one alias holds for one platform versus what the fold says it should
/// hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlotRow {
    /// The rolling tag this slot belongs to.
    pub tag: AliasTag,
    /// The slot's platform.
    pub platform: Platform,
    /// The slot's verdict.
    pub status: SlotStatus,
    /// The digest the alias carries for this platform; absent when it carries none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<String>,
    /// The digest the fold expects; absent when it expects none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// The version the expectation was folded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_version: Option<PackageVersion>,
    /// The version the observed digest belongs to, when the observed content is recognisable as
    /// some published version's — absent when the alias points at content no observed leaf
    /// carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_source: Option<PackageVersion>,
}

impl Sealed for SlotRow {}

impl Unknowns for SlotRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "tag", &self.tag);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "observed", &self.observed);
        field(pointer, out, "expected", &self.expected);
        field(pointer, out, "source_version", &self.source_version);
        field(pointer, out, "observed_source", &self.observed_source);
    }
}

/// The verdict for one (alias, platform) slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SlotStatus {
    /// The alias carries exactly the expected entry.
    Unchanged,
    /// The alias should carry a platform it does not carry at all.
    Missing,
    /// The alias carries this platform, but not the expected content.
    Stale,
    /// The alias carries a platform nothing folds into it — a leftover from an earlier cascade.
    /// Reported always; removed only when the entry it points at no longer exists.
    Orphan,
    /// The alias carries more than one entry for this platform. Only the last one resolves, so a
    /// shadowed entry is invisible to every consumer while still being published — including when
    /// the surviving one is exactly what the fold expects. One row per shadowed entry, beside the
    /// row for the entry that wins.
    Duplicate,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SlotStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Missing => "missing",
            Self::Stale => "stale",
            Self::Orphan => "orphan",
            Self::Duplicate => "duplicate",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "missing" => Self::Missing,
            "stale" => Self::Stale,
            "orphan" => Self::Orphan,
            "duplicate" => Self::Duplicate,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SlotStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SlotStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SlotStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SlotStatus {}

impl Unknowns for SlotStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Source position of a script failure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SourceLocation {
    /// The label the script source was parsed under.
    pub file: String,
    /// 1-indexed line.
    pub line: i64,
    /// 1-indexed column.
    pub column: i64,
}

impl Sealed for SourceLocation {}

impl Unknowns for SourceLocation {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "file", &self.file);
        field(pointer, out, "line", &self.line);
        field(pointer, out, "column", &self.column);
    }
}

/// Report emitted by `ocx status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct StatusReport {
    /// Absolute path of the `ocx.toml` this report describes.
    pub project: String,
    /// The `ocx.lock` header and whether it agrees with `ocx.toml`.
    pub lock: LockStatus,
    /// Every group's declarations, keyed by group name.
    pub groups: BTreeMap<String, GroupStatus>,
    /// `\[package."<id>"\]` resolve-time policy, keyed by the canonical author string. Reported
    /// here because it is excluded from `declaration_hash`, so nothing lock-derived can surface it.
    pub package_settings: BTreeMap<String, PackageSettingsOut>,
}

impl Sealed for StatusReport {}

impl Unknowns for StatusReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "project", &self.project);
        field(pointer, out, "lock", &self.lock);
        field(pointer, out, "groups", &self.groups);
        field(pointer, out, "package_settings", &self.package_settings);
    }
}

/// The successor a refresh found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SuccessorOut {
    /// Whether a successor is offered, blocked or absent.
    pub status: SuccessorStatus,
    /// The successor root reference, when one is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Why the successor is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for SuccessorOut {}

impl Unknowns for SuccessorOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "source", &self.source);
        field(pointer, out, "message", &self.message);
    }
}

/// Whether a successor is offered to the host.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SuccessorStatus {
    /// A successor is available and the host may follow it.
    Offered,
    /// A successor exists but policy or trust blocks it.
    Blocked,
    /// No successor is named.
    NoSuccessor,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SuccessorStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Offered => "offered",
            Self::Blocked => "blocked",
            Self::NoSuccessor => "no_successor",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "offered" => Self::Offered,
            "blocked" => Self::Blocked,
            "no_successor" => Self::NoSuccessor,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SuccessorStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SuccessorStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SuccessorStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SuccessorStatus {}

impl Unknowns for SuccessorStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// A base document and the successor it names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SupersededBase {
    /// The base document reference.
    pub base: String,
    /// The successor the base names.
    pub successor: String,
}

impl Sealed for SupersededBase {}

impl Unknowns for SupersededBase {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "base", &self.base);
        field(pointer, out, "successor", &self.successor);
    }
}

/// One projected surface — binaries/entry points/env/integrations admitted on a single axis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SurfaceOut {
    /// Admitted `binaries` claims on this axis, attributed to their packages.
    pub binaries: Vec<BinaryAttribution>,
    /// Admitted `entrypoints` claims on this axis, attributed to their packages.
    pub entrypoints: Vec<BinaryAttribution>,
    /// Env keys each admitted node exposes on this axis, attributed to the declaring package
    /// (`package`), with the author's value text (`value`), `${installPath}`-style keys unexpanded:
    /// they are only concrete after install.
    pub env: Vec<EnvVarAttribution>,
    /// Integration keys each admitted node declares, attributed to the declaring package.
    /// Payload-free — a closure node is not installed, so `${installPath}` has no value and the
    /// payload would be a half-truth, the same reason `env` omits values.
    pub integrations: Vec<NamespaceAttribution>,
    /// `false` iff any admitted node has undeclared `binaries` ("couldn't determine \u{2260}
    /// determined zero"). Entry points have no such flag — the entry point map keys are always
    /// authoritative.
    pub binaries_complete: bool,
}

impl Sealed for SurfaceOut {}

impl Unknowns for SurfaceOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "binaries", &self.binaries);
        field(pointer, out, "entrypoints", &self.entrypoints);
        field(pointer, out, "env", &self.env);
        field(pointer, out, "integrations", &self.integrations);
        field(pointer, out, "binaries_complete", &self.binaries_complete);
    }
}

/// The two symmetric surface projections of a closure — "what binaries / entry points / env keys
/// would land, and on which axis, if this were installed", without installing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SurfacesOut {
    /// Consumer-facing: what reaches someone installing the root.
    pub interface: SurfaceOut,
    /// Internal: what is visible on the package's own private axis. Public entries appear in both
    /// surfaces (public crosses both axes).
    pub private: SurfaceOut,
}

impl Sealed for SurfacesOut {}

impl Unknowns for SurfacesOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "interface", &self.interface);
        field(pointer, out, "private", &self.private);
    }
}

/// What the sweep did to one tag; one vocabulary for both verbs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SweptStatus {
    /// The tag's index was acted on; `report` carries the outcome.
    Succeeded,
    /// The tag resolved to a bare manifest, so the sweep left it alone.
    Skipped,
    /// The tag names the index another tag in this same sweep already acted on, so one referrer
    /// covers both and nothing was written for this tag.
    Covered,
    /// This tag failed. The sweep carried on to the rest and the run exits non-zero at the end.
    Failed,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl SweptStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Skipped => "skipped",
            Self::Covered => "covered",
            Self::Failed => "failed",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "succeeded" => Self::Succeeded,
            "skipped" => Self::Skipped,
            "covered" => Self::Covered,
            "failed" => Self::Failed,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for SweptStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for SweptStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SweptStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for SweptStatus {}

impl Unknowns for SweptStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What a run did with one tag of an exported or imported root.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TagStatus {
    /// The tag was not pinned before this run and is now.
    Added,
    /// The tag was pinned to the digest it carries here already.
    Unchanged,
    /// The tag was pinned to another digest and moved; `home_digest` names the old one. Only for a
    /// named package.
    Replaced,
    /// The tag is pinned to another digest and was kept; `home_digest` names it. Import only, never
    /// for a named package.
    SkippedConflict,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl TagStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Added => "added",
            Self::Unchanged => "unchanged",
            Self::Replaced => "replaced",
            Self::SkippedConflict => "skipped_conflict",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "added" => Self::Added,
            "unchanged" => Self::Unchanged,
            "replaced" => Self::Replaced,
            "skipped_conflict" => Self::SkippedConflict,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for TagStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for TagStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TagStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for TagStatus {}

impl Unknowns for TagStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One binding whose declared tag moved in `ocx.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TagUpgrade {
    /// Local binding name (the `ocx.toml` key).
    pub name: String,
    /// Owning group — `default` for the top-level `\[tools\]` table.
    pub group: String,
    /// The tag declared before the upgrade.
    pub from_tag: String,
    /// The tag declared after the upgrade.
    pub to_tag: String,
}

impl Sealed for TagUpgrade {}

impl Unknowns for TagUpgrade {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "group", &self.group);
        field(pointer, out, "from_tag", &self.from_tag);
        field(pointer, out, "to_tag", &self.to_tag);
    }
}

/// Tag listing for one or more packages, optionally including platform or variant details.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Tags {
    /// One entry per requested package, in request order; a repeated argument gives a repeated
    /// entry.
    pub items: Vec<TagsEntry>,
}

impl Sealed for Tags {}

impl Unknowns for Tags {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
    }
}

/// One package's listing; exactly one of `tags`, `platforms` and `variants` is present, chosen by
/// the flag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TagsEntry {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_identifier: Option<PinnedPackageRef>,
    /// The digest of `pinned_identifier`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<Digest>,
    /// Its tags, sorted; present without `--platforms` and `--variants`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The platforms of the listed tag, sorted; present under `--platforms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<Platform>>,
    /// Its variant names, sorted, `""` naming the default variant; present under `--variants`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<Vec<String>>,
}

impl Sealed for TagsEntry {}

impl Unknowns for TagsEntry {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "tags", &self.tags);
        field(pointer, out, "platforms", &self.platforms);
        field(pointer, out, "variants", &self.variants);
    }
}

/// RFC 3339 instant in UTC (`Z`), whole seconds.
pub type Timestamp = String;

/// A coexisting per-prompt environment manager.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Tool {
    /// Yielded on `DIRENV_DIR` **naming the resolved project's canonical directory**. A
    /// `DIRENV_DIR` naming a *different* directory is treated as absent — direnv is active for
    /// some ancestor, not for this project.
    Direnv,
    /// Yielded on `MISE_SHELL` **or** `__MISE_ORIG_PATH` being present.
    Mise,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Tool {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Direnv => "direnv",
            Self::Mise => "mise",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "direnv" => Self::Direnv,
            "mise" => Self::Mise,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Tool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Tool {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Tool {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Tool {}

impl Unknowns for Tool {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One tool binding, as the two files describe it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToolStatus {
    /// The `ocx.toml` value for this binding, verbatim (`ocx.sh/go-task:3`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<String>,
    /// EVERY platform leaf the lock records, not the host's, keyed by the canonical platform
    /// string; `ocx inspect` picks the host leaf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_digests: Option<BTreeMap<String, Digest>>,
    /// Whether the binding's `platforms` list leaves this host out, so no command uses it here.
    pub skipped: bool,
}

impl Sealed for ToolStatus {}

impl Unknowns for ToolStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "declared", &self.declared);
        field(pointer, out, "platform_digests", &self.platform_digests);
        field(pointer, out, "skipped", &self.skipped);
    }
}

/// One path from a requested root to the target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TracePath {
    /// The packages on the path as declared, root first.
    pub identifiers: Vec<PackageRef>,
}

impl Sealed for TracePath {}

impl Unknowns for TracePath {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifiers", &self.identifiers);
    }
}

/// The write transport the run used.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Transport {
    /// The forge's REST API.
    Api,
    /// A local `git` clone and one authenticated push.
    Git,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Transport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Api => "api",
            Self::Git => "git",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "api" => Self::Api,
            "git" => Self::Git,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Transport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Transport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Transport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Transport {}

impl Unknowns for Transport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// What the encoder dropped to fit the size cap.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TruncationReport {
    /// Records received from an outer frame were dropped.
    InheritedDropped,
    /// Every applied record was dropped.
    AllAppliedDropped,
    /// The whole payload was dropped; only the header remains.
    PayloadDropped,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl TruncationReport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::InheritedDropped => "inherited_dropped",
            Self::AllAppliedDropped => "all_applied_dropped",
            Self::PayloadDropped => "payload_dropped",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "inherited_dropped" => Self::InheritedDropped,
            "all_applied_dropped" => Self::AllAppliedDropped,
            "payload_dropped" => Self::PayloadDropped,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for TruncationReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for TruncationReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TruncationReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for TruncationReport {}

impl Unknowns for TruncationReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Something check found that no repair can fix without new content being published.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Unrepairable {
    /// A planned entry points at a child manifest the registry no longer holds, so writing the
    /// alias would publish a dangling pointer.
    ChildManifestMissing {
        /// The rolling tag.
        tag: AliasTag,
        /// The missing child manifest.
        digest: Digest,
    },
    /// A planned entry names a digest algorithm this build cannot address, so whether the child is
    /// still there could not be checked at all. Distinct from `child_manifest_missing`: nothing was
    /// observed to be gone — the alias is refused because the check could not be made.
    ChildDigestUnaddressable {
        /// The rolling tag.
        tag: AliasTag,
        /// The child digest exactly as the index writes it; no `Digest`, since this build cannot
        /// parse it.
        digest_text: String,
    },
    /// Repairing the alias would leave it with no entries at all. Refused: an empty index is worse
    /// than a stale one.
    WouldEmptyIndex {
        /// The rolling tag.
        tag: AliasTag,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for Unrepairable {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::ChildManifestMissing {
                tag: field_0,
                digest: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "child_manifest_missing")?;
                object.serialize_entry("tag", field_0)?;
                object.serialize_entry("digest", field_1)?;
                object.end()
            }
            Self::ChildDigestUnaddressable {
                tag: field_0,
                digest_text: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "child_digest_unaddressable")?;
                object.serialize_entry("tag", field_0)?;
                object.serialize_entry("digest_text", field_1)?;
                object.end()
            }
            Self::WouldEmptyIndex { tag: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "would_empty_index")?;
                object.serialize_entry("tag", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Unrepairable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "child_manifest_missing" => {
                #[derive(Deserialize)]
                struct Fields {
                    tag: AliasTag,
                    digest: Digest,
                }
                let fields = payload::<Fields, D::Error>("child_manifest_missing", value)?;
                Ok(Self::ChildManifestMissing {
                    tag: fields.tag,
                    digest: fields.digest,
                })
            }
            "child_digest_unaddressable" => {
                #[derive(Deserialize)]
                struct Fields {
                    tag: AliasTag,
                    digest_text: String,
                }
                let fields = payload::<Fields, D::Error>("child_digest_unaddressable", value)?;
                Ok(Self::ChildDigestUnaddressable {
                    tag: fields.tag,
                    digest_text: fields.digest_text,
                })
            }
            "would_empty_index" => {
                #[derive(Deserialize)]
                struct Fields {
                    tag: AliasTag,
                }
                let fields = payload::<Fields, D::Error>("would_empty_index", value)?;
                Ok(Self::WouldEmptyIndex { tag: fields.tag })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for Unrepairable {}

impl Unknowns for Unrepairable {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::ChildManifestMissing {
                tag: field_0,
                digest: field_1,
            } => {
                field(pointer, out, "tag", field_0);
                field(pointer, out, "digest", field_1);
            }
            Self::ChildDigestUnaddressable {
                tag: field_0,
                digest_text: field_1,
            } => {
                field(pointer, out, "tag", field_0);
                field(pointer, out, "digest_text", field_1);
            }
            Self::WouldEmptyIndex { tag: field_0 } => {
                field(pointer, out, "tag", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// A rule the running ocx cannot evaluate, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UnsupportedRuleOut {
    /// The rule name.
    pub name: String,
    /// The stable machine reason (an open set).
    pub detail: String,
}

impl Sealed for UnsupportedRuleOut {}

impl Unknowns for UnsupportedRuleOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "name", &self.name);
        field(pointer, out, "detail", &self.detail);
    }
}

/// Result of `ocx self update --check`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UpdateCheckData {
    /// What the check found.
    pub status: SelfUpdateStatus,
    /// Identifier of the available update; present iff status = `update_available`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<PackageRef>,
}

impl Sealed for UpdateCheckData {}

impl Unknowns for UpdateCheckData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "status", &self.status);
        field(pointer, out, "identifier", &self.identifier);
    }
}

/// One chain document after a refresh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UpdateLayerOut {
    /// The document's repository reference.
    pub reference: String,
    /// Digest of the document's manifest after the refresh.
    pub manifest_digest: Digest,
    /// The version annotation, when the document carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The version annotation before the refresh, when it differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_version: Option<String>,
    /// What the refresh did to this document.
    pub status: LayerDrift,
    /// Why the document is blocked, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Sealed for UpdateLayerOut {}

impl Unknowns for UpdateLayerOut {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "reference", &self.reference);
        field(pointer, out, "manifest_digest", &self.manifest_digest);
        field(pointer, out, "version", &self.version);
        field(pointer, out, "previous_version", &self.previous_version);
        field(pointer, out, "status", &self.status);
        field(pointer, out, "message", &self.message);
    }
}

/// Report emitted by `ocx update` (and by `ocx update --check` before it exits 88).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UpdateReport {
    /// The OCX version of the project; absent when the command cannot move it, or without
    /// `use-version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx: Option<OcxChange>,
    /// Pins whose pull identifier differs between the two locks, ordered by `(group, name,
    /// platform)`.
    pub changes: Vec<BindingChange>,
    /// Bindings this run examined and found unchanged, in the same order.
    pub unchanged: Vec<BindingState>,
    /// Whether the load-bearing lock metadata moved — `declaration_hash`,
    /// `declaration_hash_version` or `lock_version`. Advisory metadata (`generated_at`,
    /// `generated_by`) is deliberately ignored: it moves on every write and would make every
    /// `--check` fail.
    pub metadata_changed: bool,
}

impl Sealed for UpdateReport {}

impl Unknowns for UpdateReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx", &self.ocx);
        field(pointer, out, "changes", &self.changes);
        field(pointer, out, "unchanged", &self.unchanged);
        field(pointer, out, "metadata_changed", &self.metadata_changed);
    }
}

/// Report emitted by `ocx upgrade` (and by `ocx upgrade --check` before it exits 88).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct UpgradeReport {
    /// The `use-version` of the project; absent when the command leaves it alone, or without the
    /// key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx: Option<OcxUpgrade>,
    /// Bindings whose declared tag moved (or, under `--check`, would move).
    pub upgrades: Vec<TagUpgrade>,
    /// Bindings left alone, each with its reason.
    pub skipped: Vec<SkippedBinding>,
    /// Bindings with a newer release beyond their major.
    pub beyond_major: Vec<BeyondMajor>,
    /// What the re-lock moved in `ocx.lock`.
    pub lock: UpdateReport,
}

impl Sealed for UpgradeReport {}

impl Unknowns for UpgradeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx", &self.ocx);
        field(pointer, out, "upgrades", &self.upgrades);
        field(pointer, out, "skipped", &self.skipped);
        field(pointer, out, "beyond_major", &self.beyond_major);
        field(pointer, out, "lock", &self.lock);
    }
}

/// How an applied value combines with the variable's existing value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueKindReport {
    /// A path-list element, prepended.
    Path,
    /// A list element joined by a separator.
    List,
    /// The whole value.
    Constant,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl ValueKindReport {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Path => "path",
            Self::List => "list",
            Self::Constant => "constant",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "path" => Self::Path,
            "list" => Self::List,
            "constant" => Self::Constant,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for ValueKindReport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ValueKindReport {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ValueKindReport {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for ValueKindReport {}

impl Unknowns for ValueKindReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// An environment variable declaration.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Var {
    /// A path variable is prepended to any existing value of the environment variable.
    Path {
        /// The environment variable name (e.g. `PATH`, `JAVA_HOME`).
        key: String,
        /// Visibility on the entry axis — controls which exec surface (interface vs private) sees
        /// this entry. Defaults to `private` — publishers explicitly mark contract entries as
        /// `public` or `interface` to expose them to consumers. `"sealed"` is rejected at parse
        /// time.
        visibility: VarVisibility,
        /// Whether the resolved path must exist on disk. If `true` and the path is missing,
        /// installation fails. Defaults to `false`.
        required: bool,
        /// The value template. `${self.installPath}` — or its alias `${installPath}` — is this
        /// package's content directory, `${deps.NAME.installPath}` a declared dependency's, and
        /// `${self.env.KEY}` the resolved value of a variable declared earlier in this same list.
        /// Append `:native` or `:posix` to pick the path style.
        value: String,
    },
    /// A constant variable replaces any existing value of the environment variable.
    Constant {
        /// The environment variable name (e.g. `PATH`, `JAVA_HOME`).
        key: String,
        /// Visibility on the entry axis — controls which exec surface (interface vs private) sees
        /// this entry. Defaults to `private` — publishers explicitly mark contract entries as
        /// `public` or `interface` to expose them to consumers. `"sealed"` is rejected at parse
        /// time.
        visibility: VarVisibility,
        /// The value template. `${self.installPath}` — or its alias `${installPath}` — is this
        /// package's content directory, `${deps.NAME.installPath}` a declared dependency's, and
        /// `${self.env.KEY}` the resolved value of a variable declared earlier in this same list.
        /// Append `:native` or `:posix` to pick the path style.
        value: String,
    },
    /// A default variable supplies its value only when the caller has not set the environment
    /// variable.
    Default {
        /// The environment variable name (e.g. `PATH`, `JAVA_HOME`).
        key: String,
        /// Visibility on the entry axis — controls which exec surface (interface vs private) sees
        /// this entry. Defaults to `private` — publishers explicitly mark contract entries as
        /// `public` or `interface` to expose them to consumers. `"sealed"` is rejected at parse
        /// time.
        visibility: VarVisibility,
        /// The value template, used only when the variable is unset; an empty value counts as set.
        /// `${self.installPath}`, or its alias `${installPath}`, is this package's content
        /// directory, `${deps.NAME.installPath}` a declared dependency's, and `${self.env.KEY}` the
        /// resolved value of a variable declared earlier in this same list.
        value: String,
    },
    /// A list variable is appended to any existing value of the environment variable, joined by its
    /// own separator, with earlier occurrences of the same contribution removed.
    List {
        /// The environment variable name (e.g. `PATH`, `JAVA_HOME`).
        key: String,
        /// Visibility on the entry axis — controls which exec surface (interface vs private) sees
        /// this entry. Defaults to `private` — publishers explicitly mark contract entries as
        /// `public` or `interface` to expose them to consumers. `"sealed"` is rejected at parse
        /// time.
        visibility: VarVisibility,
        /// The string joining this contribution to the variable's existing value — a single space
        /// for `JDK_JAVA_OPTIONS`, a comma for `GODEBUG`.
        separator: String,
        /// The value template. `${self.installPath}` — or its alias `${installPath}` — is this
        /// package's content directory, `${deps.NAME.installPath}` a declared dependency's, and
        /// `${self.env.KEY}` the resolved value of a variable declared earlier in this same list.
        /// Append `:native` or `:posix` to pick the path style.
        value: String,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for Var {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Path {
                key: field_0,
                visibility: field_1,
                required: field_2,
                value: field_3,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "path")?;
                object.serialize_entry("key", field_0)?;
                object.serialize_entry("visibility", field_1)?;
                object.serialize_entry("required", field_2)?;
                object.serialize_entry("value", field_3)?;
                object.end()
            }
            Self::Constant {
                key: field_0,
                visibility: field_1,
                value: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "constant")?;
                object.serialize_entry("key", field_0)?;
                object.serialize_entry("visibility", field_1)?;
                object.serialize_entry("value", field_2)?;
                object.end()
            }
            Self::Default {
                key: field_0,
                visibility: field_1,
                value: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "default")?;
                object.serialize_entry("key", field_0)?;
                object.serialize_entry("visibility", field_1)?;
                object.serialize_entry("value", field_2)?;
                object.end()
            }
            Self::List {
                key: field_0,
                visibility: field_1,
                separator: field_2,
                value: field_3,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "list")?;
                object.serialize_entry("key", field_0)?;
                object.serialize_entry("visibility", field_1)?;
                object.serialize_entry("separator", field_2)?;
                object.serialize_entry("value", field_3)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Var {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "path" => {
                #[derive(Deserialize)]
                struct Fields {
                    key: String,
                    visibility: VarVisibility,
                    required: bool,
                    value: String,
                }
                let fields = payload::<Fields, D::Error>("path", value)?;
                Ok(Self::Path {
                    key: fields.key,
                    visibility: fields.visibility,
                    required: fields.required,
                    value: fields.value,
                })
            }
            "constant" => {
                #[derive(Deserialize)]
                struct Fields {
                    key: String,
                    visibility: VarVisibility,
                    value: String,
                }
                let fields = payload::<Fields, D::Error>("constant", value)?;
                Ok(Self::Constant {
                    key: fields.key,
                    visibility: fields.visibility,
                    value: fields.value,
                })
            }
            "default" => {
                #[derive(Deserialize)]
                struct Fields {
                    key: String,
                    visibility: VarVisibility,
                    value: String,
                }
                let fields = payload::<Fields, D::Error>("default", value)?;
                Ok(Self::Default {
                    key: fields.key,
                    visibility: fields.visibility,
                    value: fields.value,
                })
            }
            "list" => {
                #[derive(Deserialize)]
                struct Fields {
                    key: String,
                    visibility: VarVisibility,
                    separator: String,
                    value: String,
                }
                let fields = payload::<Fields, D::Error>("list", value)?;
                Ok(Self::List {
                    key: fields.key,
                    visibility: fields.visibility,
                    separator: fields.separator,
                    value: fields.value,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for Var {}

impl Unknowns for Var {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Path {
                key: field_0,
                visibility: field_1,
                required: field_2,
                value: field_3,
            } => {
                field(pointer, out, "key", field_0);
                field(pointer, out, "visibility", field_1);
                field(pointer, out, "required", field_2);
                field(pointer, out, "value", field_3);
            }
            Self::Constant {
                key: field_0,
                visibility: field_1,
                value: field_2,
            }
            | Self::Default {
                key: field_0,
                visibility: field_1,
                value: field_2,
            } => {
                field(pointer, out, "key", field_0);
                field(pointer, out, "visibility", field_1);
                field(pointer, out, "value", field_2);
            }
            Self::List {
                key: field_0,
                visibility: field_1,
                separator: field_2,
                value: field_3,
            } => {
                field(pointer, out, "key", field_0);
                field(pointer, out, "visibility", field_1);
                field(pointer, out, "separator", field_2);
                field(pointer, out, "value", field_3);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// Visibility on the entry axis — controls which exec surface (interface vs private) sees this
/// entry. Defaults to `private` — publishers explicitly mark contract entries as `public` or
/// `interface` to expose them to consumers. `"sealed"` is rejected at parse time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VarVisibility {
    /// Visible to the package's own runtime only.
    Private,
    /// Visible to the package's own runtime and to consumers.
    Public,
    /// Visible to consumers only.
    Interface,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl VarVisibility {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Private => "private",
            Self::Public => "public",
            Self::Interface => "interface",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "private" => Self::Private,
            "public" => Self::Public,
            "interface" => Self::Interface,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for VarVisibility {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for VarVisibility {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for VarVisibility {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for VarVisibility {}

impl Unknowns for VarVisibility {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Whether the run wrote package content.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VendorContentWord {
    /// Package content and launchers were written.
    Present,
    /// Only `manifest.json` was written.
    Absent,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl VendorContentWord {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "present" => Self::Present,
            "absent" => Self::Absent,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for VendorContentWord {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for VendorContentWord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for VendorContentWord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for VendorContentWord {}

impl Unknowns for VendorContentWord {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// Result of `ocx vendor` and `ocx package vendor`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VendorReport {
    /// The `ocx` that wrote the directory.
    pub ocx_version: String,
    /// The vendor directory, absolute.
    pub output_path: AbsolutePath,
    /// The written `manifest.json`, absolute.
    pub manifest_path: AbsolutePath,
    /// `present`, or `absent` under `--manifest-only`.
    pub content: VendorContentWord,
    /// The platform the set was resolved for.
    pub platform: Platform,
    /// One entry per package, in manifest order.
    pub packages: Vec<VendoredPackageRow>,
    /// Launchers the manifest lists; 0 under `--manifest-only`.
    pub launcher_count: i64,
    /// Bytes this run wrote.
    pub written_bytes: ByteSize,
}

impl Sealed for VendorReport {}

impl Unknowns for VendorReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx_version", &self.ocx_version);
        field(pointer, out, "output_path", &self.output_path);
        field(pointer, out, "manifest_path", &self.manifest_path);
        field(pointer, out, "content", &self.content);
        field(pointer, out, "platform", &self.platform);
        field(pointer, out, "packages", &self.packages);
        field(pointer, out, "launcher_count", &self.launcher_count);
        field(pointer, out, "written_bytes", &self.written_bytes);
    }
}

/// One package of a vendored set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VendoredPackageRow {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
}

impl Sealed for VendoredPackageRow {}

impl Unknowns for VendoredPackageRow {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
    }
}

/// What `ocx shell state` reports: all derived, none of it mutating.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools, reason = "a document with one flag per field")]
#[non_exhaustive]
pub struct VerboseShellState {
    /// `$OCX_HOME`.
    pub ocx_home: AbsolutePath,
    /// Whether `$OCX_HOME` exists on disk.
    pub ocx_home_present: bool,
    /// Whether `ocx self setup` has ever wired this machine's shell.
    pub shell_integration_installed: bool,
    /// The **resolved toolchain tree**, a machine-readable contract field.
    pub toolchain_tree: AbsolutePath,
    /// The **PATH-facing trampoline directory** for the same tier, which a consumer outside ocx
    /// puts on `PATH`.
    pub toolchain_bin: String,
    /// The **effective** `activate` mode, past the whole ladder.
    pub activate: ActivateMode,
    /// The **effective** `pinned` value, resolved through the same ladder.
    pub pinned: bool,
    /// Why composition refuses the project, when it does, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_refusal: Option<String>,
    /// Whether the `__OCX_ENV_STATE` carrier is set at all.
    pub carrier_present: bool,
    /// The carrier's encoded length in bytes, measured against the carrier cap.
    pub carrier_bytes: ByteSize,
    /// The decoded execution state, **rendered as fields, never as base64**.
    pub env_state: EnvStateReport,
    /// The `ocx` binary generated launchers re-enter, and whether it is still there.
    pub binary_pin: BinaryPinReport,
    /// Whether the state's recorded `fp` still matches the watch set on disk now.
    pub fingerprint_current: FingerprintStatus,
    /// The watch set, with each member's presence, size and modification time.
    pub watch_set: Vec<WatchMember>,
    /// The project the CWD walk resolved, canonicalized; absent when none resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<AbsolutePath>,
    /// The 16-hex state key of `project_dir`; absent with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_key: Option<String>,
    /// Whether a usable consent stamp exists for that key; an unusable stamp counts as absent.
    pub project_stamped: bool,
    /// **Which clause activated this project**; absent when it is inert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<Grant>,
    /// When the consent stamp was written, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp_written_at: Option<Timestamp>,
    /// Prior intactness for each constant the project scope owns.
    pub priors: Vec<PriorStatus>,
    /// The hook's enablement and the rung that decided it.
    pub hook: HookStatus,
    /// Every coexisting tool observed live in this shell.
    pub yielded_to: Vec<Observation>,
    /// Why the shell is not active, when it is not — **the command's reason to exist**. Absent
    /// when the project is active.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inert_reason: Option<Reason>,
    /// Reason rows that explain an answer without being an inertness verdict of their own.
    pub notes: Vec<Note>,
}

impl Sealed for VerboseShellState {}

impl Unknowns for VerboseShellState {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx_home", &self.ocx_home);
        field(pointer, out, "ocx_home_present", &self.ocx_home_present);
        field(
            pointer,
            out,
            "shell_integration_installed",
            &self.shell_integration_installed,
        );
        field(pointer, out, "toolchain_tree", &self.toolchain_tree);
        field(pointer, out, "toolchain_bin", &self.toolchain_bin);
        field(pointer, out, "activate", &self.activate);
        field(pointer, out, "pinned", &self.pinned);
        field(pointer, out, "lock_refusal", &self.lock_refusal);
        field(pointer, out, "carrier_present", &self.carrier_present);
        field(pointer, out, "carrier_bytes", &self.carrier_bytes);
        field(pointer, out, "env_state", &self.env_state);
        field(pointer, out, "binary_pin", &self.binary_pin);
        field(pointer, out, "fingerprint_current", &self.fingerprint_current);
        field(pointer, out, "watch_set", &self.watch_set);
        field(pointer, out, "project_dir", &self.project_dir);
        field(pointer, out, "project_key", &self.project_key);
        field(pointer, out, "project_stamped", &self.project_stamped);
        field(pointer, out, "grant", &self.grant);
        field(pointer, out, "stamp_written_at", &self.stamp_written_at);
        field(pointer, out, "priors", &self.priors);
        field(pointer, out, "hook", &self.hook);
        field(pointer, out, "yielded_to", &self.yielded_to);
        field(pointer, out, "inert_reason", &self.inert_reason);
        field(pointer, out, "notes", &self.notes);
    }
}

/// Report emitted by `ocx update` (and by `ocx update --check` before it exits 88).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VerboseUpdateReport {
    /// The OCX version of the project; absent when the command cannot move it, or without
    /// `use-version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx: Option<OcxChange>,
    /// Pins whose pull identifier differs between the two locks, ordered by `(group, name,
    /// platform)`.
    pub changes: Vec<BindingChange>,
    /// Bindings this run examined and found unchanged, in the same order.
    pub unchanged: Vec<BindingState>,
    /// Whether the load-bearing lock metadata moved — `declaration_hash`,
    /// `declaration_hash_version` or `lock_version`. Advisory metadata (`generated_at`,
    /// `generated_by`) is deliberately ignored: it moves on every write and would make every
    /// `--check` fail.
    pub metadata_changed: bool,
}

impl Sealed for VerboseUpdateReport {}

impl Unknowns for VerboseUpdateReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx", &self.ocx);
        field(pointer, out, "changes", &self.changes);
        field(pointer, out, "unchanged", &self.unchanged);
        field(pointer, out, "metadata_changed", &self.metadata_changed);
    }
}

/// Report emitted by `ocx upgrade` (and by `ocx upgrade --check` before it exits 88).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VerboseUpgradeReport {
    /// The `use-version` of the project; absent when the command leaves it alone, or without the
    /// key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocx: Option<OcxUpgrade>,
    /// Bindings whose declared tag moved (or, under `--check`, would move).
    pub upgrades: Vec<TagUpgrade>,
    /// Bindings left alone, each with its reason.
    pub skipped: Vec<SkippedBinding>,
    /// Bindings with a newer release beyond their major.
    pub beyond_major: Vec<BeyondMajor>,
    /// What the re-lock moved in `ocx.lock`.
    pub lock: UpdateReport,
}

impl Sealed for VerboseUpgradeReport {}

impl Unknowns for VerboseUpgradeReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "ocx", &self.ocx);
        field(pointer, out, "upgrades", &self.upgrades);
        field(pointer, out, "skipped", &self.skipped);
        field(pointer, out, "beyond_major", &self.beyond_major);
        field(pointer, out, "lock", &self.lock);
    }
}

/// Version information reported by `ocx version`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VerboseVersionData {
    /// The version ocx reports for itself.
    pub version: String,
    /// The crate version, when it differs from `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_pkg_version: Option<String>,
    /// The release channel the binary was built for (`dev`, `stable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The git commit the binary was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitInfo>,
    /// The build environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// The CI run that built the binary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiInfo>,
    /// The machine-interface versions this binary speaks.
    pub contract: ContractVersions,
}

impl Sealed for VerboseVersionData {}

impl Unknowns for VerboseVersionData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "version", &self.version);
        field(pointer, out, "cargo_pkg_version", &self.cargo_pkg_version);
        field(pointer, out, "channel", &self.channel);
        field(pointer, out, "commit", &self.commit);
        field(pointer, out, "build", &self.build);
        field(pointer, out, "ci", &self.ci);
        field(pointer, out, "contract", &self.contract);
    }
}

/// Summary of a successful Sigstore verification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VerificationReport {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// What carried the verified signature — **not always a manifest**.
    pub referrer_digest: Digest,
    /// Certificate SAN (identity) embedded in the Fulcio cert. Absent under a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer embedded in the Fulcio cert. Absent under a key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Rekor integrated time of the signature entry. Absent when no transparency record exists (a
    /// key without a Rekor upload) or its time is unrepresentable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_at: Option<Timestamp>,
    /// Every verified signature discovered for the subject, the passing one first; never empty,
    /// since a verification that passed has at least one.
    pub signatures: Vec<SignatureEntry>,
}

impl Sealed for VerificationReport {}

impl Unknowns for VerificationReport {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "referrer_digest", &self.referrer_digest);
        field(pointer, out, "certificate_identity", &self.certificate_identity);
        field(pointer, out, "certificate_oidc_issuer", &self.certificate_oidc_issuer);
        field(pointer, out, "signed_at", &self.signed_at);
        field(pointer, out, "signatures", &self.signatures);
    }
}

/// Version information reported by `ocx version`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct VersionData {
    /// The version ocx reports for itself.
    pub version: String,
    /// The crate version, when it differs from `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_pkg_version: Option<String>,
    /// The release channel the binary was built for (`dev`, `stable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The git commit the binary was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<CommitInfo>,
    /// The build environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// The CI run that built the binary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<CiInfo>,
    /// The machine-interface versions this binary speaks.
    pub contract: ContractVersions,
}

impl Sealed for VersionData {}

impl Unknowns for VersionData {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "version", &self.version);
        field(pointer, out, "cargo_pkg_version", &self.cargo_pkg_version);
        field(pointer, out, "channel", &self.channel);
        field(pointer, out, "commit", &self.commit);
        field(pointer, out, "build", &self.build);
        field(pointer, out, "ci", &self.ci);
        field(pointer, out, "contract", &self.contract);
    }
}

/// Two-axis visibility of a dependency edge or env entry: whether it reaches the package's own
/// runtime, its consumers, both or neither.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Visibility {
    /// Visible to neither the package's own runtime nor its consumers.
    Sealed,
    /// Visible to the package's own runtime only.
    Private,
    /// Visible to the package's own runtime and to consumers.
    Public,
    /// Visible to consumers only.
    Interface,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl Visibility {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Sealed => "sealed",
            Self::Private => "private",
            Self::Public => "public",
            Self::Interface => "interface",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "sealed" => Self::Sealed,
            "private" => Self::Private,
            "public" => Self::Public,
            "interface" => Self::Interface,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for Visibility {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for Visibility {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Visibility {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for Visibility {}

impl Unknowns for Visibility {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}

/// One pre-warmed tool: what `ocx pull` put on disk for it, and which kind of directory that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WarmedPath {
    /// The package as the caller addressed it, without a digest.
    pub identifier: PackageRef,
    /// The one artifact the identity pinned.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The directory that now exists for the tool.
    pub path: String,
    /// Whether `path` is a package root or a shim tree.
    pub kind: PathKind,
}

impl Sealed for WarmedPath {}

impl Unknowns for WarmedPath {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "identifier", &self.identifier);
        field(pointer, out, "pinned_identifier", &self.pinned_identifier);
        field(pointer, out, "digest", &self.digest);
        field(pointer, out, "path", &self.path);
        field(pointer, out, "kind", &self.kind);
    }
}

/// Pre-warmed tools, one per locked tool in scope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WarmedPaths {
    /// One row per pre-warmed tool, in lock order.
    pub items: Vec<WarmedPath>,
    /// Advisories for the deferred packages this run pre-warmed, in the shape `ocx env` emits; also
    /// written to stderr.
    pub advisories: Vec<LazyAdvisoryReport>,
}

impl Sealed for WarmedPaths {}

impl Unknowns for WarmedPaths {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "items", &self.items);
        field(pointer, out, "advisories", &self.advisories);
    }
}

/// One member of the fingerprint watch set, as it stands on disk right now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct WatchMember {
    /// The watched path.
    pub path: String,
    /// Whether it exists right now.
    pub present: bool,
    /// Size in bytes; absent when the member is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
    /// When it was last modified, at the whole-second granularity the per-prompt fast path
    /// compares; absent when the member is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<Timestamp>,
}

impl Sealed for WatchMember {}

impl Unknowns for WatchMember {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        field(pointer, out, "path", &self.path);
        field(pointer, out, "present", &self.present);
        field(pointer, out, "size", &self.size);
        field(pointer, out, "modified_at", &self.modified_at);
    }
}

/// The result of attempting one alias index write.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum WriteOutcome {
    /// The index was written. `verified` is false when the post-write read-back returned a
    /// different digest — a concurrent writer, which is a warning rather than a failure: this
    /// run's write did land.
    Written {
        /// The digest of the index written.
        digest: Digest,
        /// Whether the post-write read-back returned the same digest.
        verified: bool,
        /// The dead child digests dropped from the planned index before it went on the wire, each
        /// backing nothing but orphan slots; absent when empty, as on every ordinary write.
        dropped: Option<Vec<String>>,
    },
    /// Refused before any write, because applying it would publish something broken.
    Refused {
        /// Why the alias was refused.
        reason: Unrepairable,
    },
    /// The alias moved between the gather this plan was computed from and the write, so nothing was
    /// written. Not a fault and not unrepairable: a publish landed in the middle of the run, and
    /// re-running the repair against the new state is the whole fix.
    Raced {
        /// The digest the plan expected; absent when the plan expected no alias.
        observed_digest: Option<Digest>,
        /// The digest the alias holds now; absent when the alias is gone.
        live_digest: Option<Digest>,
    },
    /// The registry rejected the write, with the rendered cause.
    Failed {
        /// The rendered cause.
        message: String,
    },
    /// A variant this SDK was not generated for: the whole object, as sent.
    Unknown(Value),
}

impl Serialize for WriteOutcome {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Written {
                digest: field_0,
                verified: field_1,
                dropped: field_2,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "written")?;
                object.serialize_entry("digest", field_0)?;
                object.serialize_entry("verified", field_1)?;
                if let Some(field_2) = field_2 {
                    object.serialize_entry("dropped", field_2)?;
                }
                object.end()
            }
            Self::Refused { reason: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "refused")?;
                object.serialize_entry("reason", field_0)?;
                object.end()
            }
            Self::Raced {
                observed_digest: field_0,
                live_digest: field_1,
            } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "raced")?;
                if let Some(field_0) = field_0 {
                    object.serialize_entry("observed_digest", field_0)?;
                }
                if let Some(field_1) = field_1 {
                    object.serialize_entry("live_digest", field_1)?;
                }
                object.end()
            }
            Self::Failed { message: field_0 } => {
                let mut object = serializer.serialize_map(None)?;
                object.serialize_entry("type", "failed")?;
                object.serialize_entry("message", field_0)?;
                object.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WriteOutcome {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(tag) = value.get("type").and_then(Value::as_str) else {
            return Err(D::Error::custom("a union object needs a string `type`"));
        };
        match tag {
            "written" => {
                #[derive(Deserialize)]
                struct Fields {
                    digest: Digest,
                    verified: bool,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    dropped: Option<Vec<String>>,
                }
                let fields = payload::<Fields, D::Error>("written", value)?;
                Ok(Self::Written {
                    digest: fields.digest,
                    verified: fields.verified,
                    dropped: fields.dropped,
                })
            }
            "refused" => {
                #[derive(Deserialize)]
                struct Fields {
                    reason: Unrepairable,
                }
                let fields = payload::<Fields, D::Error>("refused", value)?;
                Ok(Self::Refused { reason: fields.reason })
            }
            "raced" => {
                #[derive(Deserialize)]
                struct Fields {
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    observed_digest: Option<Digest>,
                    #[serde(default, skip_serializing_if = "Option::is_none")]
                    live_digest: Option<Digest>,
                }
                let fields = payload::<Fields, D::Error>("raced", value)?;
                Ok(Self::Raced {
                    observed_digest: fields.observed_digest,
                    live_digest: fields.live_digest,
                })
            }
            "failed" => {
                #[derive(Deserialize)]
                struct Fields {
                    message: String,
                }
                let fields = payload::<Fields, D::Error>("failed", value)?;
                Ok(Self::Failed {
                    message: fields.message,
                })
            }
            _ => Ok(Self::Unknown(value)),
        }
    }
}

impl Sealed for WriteOutcome {}

impl Unknowns for WriteOutcome {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        match self {
            Self::Written {
                digest: field_0,
                verified: field_1,
                dropped: field_2,
            } => {
                field(pointer, out, "digest", field_0);
                field(pointer, out, "verified", field_1);
                field(pointer, out, "dropped", field_2);
            }
            Self::Refused { reason: field_0 } => {
                field(pointer, out, "reason", field_0);
            }
            Self::Raced {
                observed_digest: field_0,
                live_digest: field_1,
            } => {
                field(pointer, out, "observed_digest", field_0);
                field(pointer, out, "live_digest", field_1);
            }
            Self::Failed { message: field_0 } => {
                field(pointer, out, "message", field_0);
            }
            Self::Unknown(_) => out.push(pointer.clone()),
        }
    }
}

/// Whether a forge write moved anything.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WriteStatus {
    /// The committed or proposed content already matched, so nothing was written.
    Unchanged,
    /// The run created or moved the content.
    Updated,
    /// A value this SDK was not generated for, kept as sent.
    Unknown(String),
}

impl WriteStatus {
    /// The wire value.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Unchanged => "unchanged",
            Self::Updated => "updated",
            Self::Unknown(value) => value,
        }
    }

    /// The entry for a wire value; one the SDK does not know becomes `Unknown`.
    #[must_use]
    pub fn from_value(value: String) -> Self {
        match value.as_str() {
            "unchanged" => Self::Unchanged,
            "updated" => Self::Updated,
            _ => Self::Unknown(value),
        }
    }
}

impl std::fmt::Display for WriteStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for WriteStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WriteStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(String::deserialize(deserializer)?))
    }
}

impl Sealed for WriteStatus {}

impl Unknowns for WriteStatus {
    fn collect_unknowns(&self, pointer: &mut String, out: &mut Vec<String>) {
        if matches!(self, Self::Unknown(_)) {
            out.push(pointer.clone());
        }
    }
}
