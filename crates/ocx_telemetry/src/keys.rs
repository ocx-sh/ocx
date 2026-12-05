// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Every attribute name, event name, the scope name, the schema URL and version, the typed-key
//! table and the execution-record join table the exporter uses; the builders read these, so a
//! rename is one edit. Tests hold the builders to [`EXPORTED`]; no runtime filter checks it.
//!
//! Bump [`SCHEMA_VERSION_VALUE`] on a removed key, a rename, a changed type, unit or meaning, a
//! changed presence rule of an existing key, a new value in a frozen set (`action`, `outcome`,
//! `role`), or a change of purpose, recipient or retention. A new optional key serving a listed
//! purpose, a new value in an open set (`command.name`, `error.type`, `ci.provider`) and a new
//! provider mapping for the `cicd.*` or attempt keys are no bump.

/// Event name of the one command record.
pub const COMMAND_EVENT: &str = "sh.ocx.command";
/// Event name of a package record.
pub const PACKAGE_EVENT: &str = "sh.ocx.package";
/// Instrumentation scope name.
pub const SCOPE_NAME: &str = "ocx";
/// OpenTelemetry schema URL of the scope and the resource.
pub const SCHEMA_URL: &str = "https://opentelemetry.io/schemas/1.45.0";
/// Resource key: the version of this record schema.
pub const SCHEMA_VERSION: &str = "sh.ocx.schema.version";
/// Value of [`SCHEMA_VERSION`].
pub const SCHEMA_VERSION_VALUE: i64 = 1;

/// Resource key: the service name.
pub const SERVICE_NAME: &str = "service.name";
/// Resource key: the ocx version.
pub const SERVICE_VERSION: &str = "service.version";
/// Resource key: this process's id.
pub const PROCESS_PID: &str = "process.pid";
/// Resource key: the parent process id.
pub const PROCESS_PARENT_PID: &str = "process.parent_pid";
/// Resource key: the host name.
pub const HOST_NAME: &str = "host.name";
/// Resource key: the operating system type.
pub const OS_TYPE: &str = "os.type";
/// Resource key: the architecture of the running binary.
pub const HOST_ARCH: &str = "host.arch";
/// Resource key: whether stderr is a terminal.
pub const INTERACTIVE: &str = "sh.ocx.interactive";
/// Resource key: the installation id.
pub const INSTALLATION_ID: &str = "app.installation.id";
/// Resource key: the per-process invocation id, a random UUID v4 minted in `resource.rs`.
pub const SERVICE_INSTANCE_ID: &str = "service.instance.id"; // lint-allow: minted in resource.rs
/// Resource key: the detected CI provider.
pub const CI_PROVIDER: &str = "sh.ocx.ci.provider";
/// Resource key: the CI pipeline run id.
pub const CICD_PIPELINE_RUN_ID: &str = "cicd.pipeline.run.id";
/// Resource key: the CI task (job) name.
pub const CICD_PIPELINE_TASK_NAME: &str = "cicd.pipeline.task.name";
/// Resource key: the CI task run id.
pub const CICD_PIPELINE_TASK_RUN_ID: &str = "cicd.pipeline.task.run.id";
/// Resource key: the 1-based attempt of the CI run.
pub const CI_RUN_ATTEMPT: &str = "sh.ocx.ci.run.attempt";
/// Resource key: the 1-based attempt of the CI job.
pub const CI_JOB_ATTEMPT: &str = "sh.ocx.ci.job.attempt";

/// Command record key: the command path.
pub const COMMAND_NAME: &str = "sh.ocx.command.name";
/// Command record key: seconds from entry to outcome.
pub const COMMAND_DURATION: &str = "sh.ocx.command.duration";
/// Command record key: the process exit code.
pub const EXIT_CODE: &str = "process.exit.code";
/// Command and package record key: the `error.detail` slug of a failed command, or of a failed package setup.
pub const ERROR_TYPE: &str = "error.type";
/// The `error.type` value when an error has no `error.detail` slug.
pub const UNCLASSIFIED_ERROR: &str = "_OTHER";

/// Package record key: the package `pkg:oci` purl.
pub const ARTIFACT_PURL: &str = "artifact.purl";
/// Package record key: `<registry>/<repository>`, the package identity without digest, tag or platform.
pub const PACKAGE_REPOSITORY_URL: &str = "sh.ocx.package.repository_url";
/// Package record key: whether the package is a root, a dependency or a companion.
pub const PACKAGE_ROLE: &str = "sh.ocx.package.role";
/// Package record key: whether the operation succeeded.
pub const PACKAGE_OUTCOME: &str = "sh.ocx.package.outcome";
/// Package record key: the operation that produced the record.
pub const PACKAGE_ACTION: &str = "sh.ocx.package.action";
/// Package record key: whether the package was already in the store.
pub const PACKAGE_STORE_HIT: &str = "sh.ocx.package.store_hit";
/// Package record key: layer bytes fetched.
pub const PACKAGE_DOWNLOAD_SIZE: &str = "sh.ocx.package.download.size";
/// Package record key: resolve wall time in seconds.
pub const PACKAGE_RESOLVE_DURATION: &str = "sh.ocx.package.resolve.duration";
/// Package record key: layer phase wall time in seconds.
pub const PACKAGE_DOWNLOAD_DURATION: &str = "sh.ocx.package.download.duration";
/// Package record key: assembly into the store in seconds.
pub const PACKAGE_EXTRACT_DURATION: &str = "sh.ocx.package.extract.duration";

/// The type an operator-supplied value of a typed key is coerced to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValueType {
    /// A base-10 integer.
    Int,
    /// `true` or `false`, any ASCII case.
    Bool,
}

/// The resource keys whose value is not a string; an operator value that does not parse as the
/// type is skipped.
pub(crate) const TYPED: [(&str, ValueType); 5] = [
    (PROCESS_PID, ValueType::Int),
    (PROCESS_PARENT_PID, ValueType::Int),
    (CI_RUN_ATTEMPT, ValueType::Int),
    (CI_JOB_ATTEMPT, ValueType::Int),
    (INTERACTIVE, ValueType::Bool),
];

/// Telemetry key paired with the key path of its counterpart in an execution record, `/`-separated
/// and `[]` for a step through an array. The `repository_url` row joins on the percent-decoded
/// `repository_url` qualifier of the `uri` it names, not on the whole value.
pub const JOIN_TABLE: [(&str, &str); 9] = [
    (PROCESS_PID, "process/pid"),
    (PROCESS_PARENT_PID, "process/parent/pid"),
    (HOST_ARCH, "process/arch"),
    (HOST_NAME, "host/name"),
    (OS_TYPE, "os/type"),
    (SERVICE_VERSION, "ocx/version"),
    (ARTIFACT_PURL, "packages[]/uri"),
    (PACKAGE_REPOSITORY_URL, "packages[]/uri"),
    (PACKAGE_ROLE, "packages[]/annotations/sh.ocx.role"),
];

/// Every key ocx itself writes, resource and record alike; operator-supplied resource attributes
/// are the only keys outside it. A test checks the builders against it; nothing filters at runtime.
pub const EXPORTED: [&str; 31] = [
    SERVICE_NAME,
    SERVICE_VERSION,
    SERVICE_INSTANCE_ID,
    SCHEMA_VERSION,
    PROCESS_PID,
    PROCESS_PARENT_PID,
    HOST_NAME,
    OS_TYPE,
    HOST_ARCH,
    INTERACTIVE,
    INSTALLATION_ID,
    CI_PROVIDER,
    CICD_PIPELINE_RUN_ID,
    CICD_PIPELINE_TASK_NAME,
    CICD_PIPELINE_TASK_RUN_ID,
    CI_RUN_ATTEMPT,
    CI_JOB_ATTEMPT,
    COMMAND_NAME,
    COMMAND_DURATION,
    EXIT_CODE,
    ERROR_TYPE,
    ARTIFACT_PURL,
    PACKAGE_REPOSITORY_URL,
    PACKAGE_ROLE,
    PACKAGE_OUTCOME,
    PACKAGE_ACTION,
    PACKAGE_STORE_HIT,
    PACKAGE_DOWNLOAD_SIZE,
    PACKAGE_RESOLVE_DURATION,
    PACKAGE_DOWNLOAD_DURATION,
    PACKAGE_EXTRACT_DURATION,
];
