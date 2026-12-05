// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The record inputs and the payload built from them.

use std::time::{Duration, SystemTime};

use opentelemetry::InstrumentationScope;
use opentelemetry::logs::{AnyValue, LogRecord, Logger, LoggerProvider, Severity};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::{SdkLogRecord, SdkLoggerProvider};
use serde_json::{Map, Value, json};

use crate::keys;
use crate::resource::{self, ResourceInputs};

/// What the command did, as the CLI knows it when the outcome is final.
#[derive(Debug, Clone)]
pub struct CommandOutcome {
    /// The command path joined by spaces, for example `package install`.
    pub name: String,
    /// Entry of the run to outcome known.
    pub duration: Duration,
    /// The process exit code.
    pub exit_code: u8,
    /// Whether the command returned an error; a child's non-zero exit code is not one.
    pub result: CommandResult,
}

/// How the command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandResult {
    /// No error was returned.
    Succeeded,
    /// The command returned an error.
    Failed {
        /// The error's `error.detail` slug; `None` when no slug classified it.
        detail: Option<String>,
    },
}

/// What happened to a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageAction {
    /// Installed with a candidate link.
    Installed,
    /// Pulled into the store.
    Pulled,
    /// Removed.
    Removed,
}

/// How the operation on a package ended, with the keys only that ending carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageOutcome {
    /// The operation completed.
    Success {
        /// The package was already in the store.
        store_hit: bool,
        /// Layer bytes this package fetched; `None` for a store hit.
        download_size: Option<u64>,
        /// Time spent resolving.
        resolve: Option<Duration>,
        /// Layer phase wall time.
        download: Option<Duration>,
        /// Assembly time.
        extract: Option<Duration>,
    },
    /// The setup failed after the package resolved.
    Failure {
        /// The `error.detail` slug of the leader's error, or [`keys::UNCLASSIFIED_ERROR`] when none classified it.
        error_type: String,
    },
}

/// A package's part in the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageRole {
    /// Named by the command.
    Root,
    /// Pulled in by a root.
    Dependency,
    /// Pulled as a patch companion of a root.
    Companion,
}

/// One package record's inputs.
#[derive(Debug, Clone)]
pub struct PackageRecordInput {
    /// The `pkg:oci` purl.
    pub purl: String,
    /// `<registry>/<repository>`: the package without digest, tag or platform.
    pub repository_url: String,
    /// What happened.
    pub action: PackageAction,
    /// How it ended.
    pub outcome: PackageOutcome,
    /// Root, dependency or companion.
    pub role: PackageRole,
}

/// The records of one export, as one JSON document: the debug line is this value printed and the
/// wire records are built from it, so the two cannot disagree. Keys are inserted in sorted order.
#[derive(Debug, Clone)]
pub(crate) struct Payload {
    document: Value,
    timestamp: SystemTime,
}

impl Payload {
    /// The document on one line, keys sorted, durations in seconds, without the shared timestamp.
    pub(crate) fn to_json_line(&self) -> String {
        self.document.to_string()
    }

    /// The line the debug log carries: `telemetry payload <json>`.
    pub(crate) fn audit_line(&self) -> String {
        format!("telemetry payload {}", self.to_json_line())
    }

    /// The records and resource in the OpenTelemetry SDK's types, ready for one export. Read back
    /// from the same document as [`Payload::to_json_line`], every record stamped with the
    /// timestamp taken when the payload was built.
    pub(crate) fn to_wire(&self) -> WireRecords {
        let scope = {
            let scope = &self.document["scope"];
            let builder = InstrumentationScope::builder(scope["name"].as_str().unwrap_or(keys::SCOPE_NAME).to_owned())
                .with_schema_url(keys::SCHEMA_URL);
            match scope["version"].as_str() {
                Some(version) => builder.with_version(version.to_owned()),
                None => builder,
            }
            .build()
        };
        // A provider without processors only mints records: nothing is emitted or exported through it.
        let logger = SdkLoggerProvider::builder().build().logger_with_scope(scope.clone());
        let records = self.document["records"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|record| {
                let mut wire = logger.create_log_record();
                wire.set_event_name(match record["event_name"].as_str()? {
                    keys::COMMAND_EVENT => keys::COMMAND_EVENT,
                    keys::PACKAGE_EVENT => keys::PACKAGE_EVENT,
                    _ => return None,
                });
                wire.set_timestamp(self.timestamp);
                wire.set_observed_timestamp(self.timestamp);
                wire.set_severity_number(Severity::Info);
                wire.set_severity_text("INFO");
                for (key, value) in record["attributes"].as_object()? {
                    if let Some(value) = any_value(value) {
                        wire.add_attribute(key.clone(), value);
                    }
                }
                Some(wire)
            })
            .collect();
        let attributes = self.document["resource"]
            .as_object()
            .map(|map| map.iter().map(|(key, value)| (key.clone(), value.clone())).collect())
            .unwrap_or_default();
        WireRecords {
            resource: resource::to_otel(&attributes),
            scope,
            records,
        }
    }
}

fn any_value(value: &Value) -> Option<AnyValue> {
    Some(match value {
        Value::String(text) => AnyValue::from(text.clone()),
        Value::Bool(flag) => AnyValue::from(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(int) => AnyValue::from(int),
            None => AnyValue::from(number.as_f64()?),
        },
        _ => return None,
    })
}

/// The SDK form of a [`Payload`]. Owns the records, the scope and the resource, so a batch can
/// borrow from it for as long as the export runs.
#[derive(Debug)]
pub(crate) struct WireRecords {
    resource: Resource,
    scope: InstrumentationScope,
    records: Vec<SdkLogRecord>,
}

impl WireRecords {
    /// The resource every record shares; hand it to the exporter's `set_resource`.
    pub(crate) fn resource(&self) -> &Resource {
        &self.resource
    }

    /// The pairs `LogBatch::new` takes. The result borrows `self`: keep this value alive until the
    /// export future resolves.
    pub(crate) fn batch_data(&self) -> Vec<(&SdkLogRecord, &InstrumentationScope)> {
        self.records.iter().map(|record| (record, &self.scope)).collect()
    }
}

/// The command record followed by the package records in input order, with the resource every
/// record shares. `installation_id` is `None` when the id file could not be read or created.
pub(crate) fn build(
    resource: &ResourceInputs,
    installation_id: Option<&str>,
    outcome: &CommandOutcome,
    packages: &[PackageRecordInput],
) -> Payload {
    let records: Vec<Value> = std::iter::once(command_record(outcome))
        .chain(packages.iter().map(package_record))
        .collect();
    let resource_attributes: Map<String, Value> = resource::attributes(resource, installation_id).into_iter().collect();
    let document = json!({
        "records": records,
        "resource": resource_attributes,
        "scope": { "name": keys::SCOPE_NAME, "version": resource.version },
    });
    Payload {
        document,
        timestamp: SystemTime::now(),
    }
}

fn record(event: &'static str, attributes: Map<String, Value>) -> Value {
    // The map keeps insertion order, and the debug line must be byte-stable.
    let attributes: Map<String, Value> = attributes
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect();
    json!({ "attributes": attributes, "event_name": event, "severity": "INFO" })
}

fn command_record(outcome: &CommandOutcome) -> Value {
    let mut attributes = Map::new();
    if let CommandResult::Failed { detail } = &outcome.result {
        attributes.insert(
            keys::ERROR_TYPE.to_owned(),
            detail.as_deref().unwrap_or(keys::UNCLASSIFIED_ERROR).into(),
        );
    }
    attributes.insert(keys::EXIT_CODE.to_owned(), outcome.exit_code.into());
    attributes.insert(keys::COMMAND_DURATION.to_owned(), outcome.duration.as_secs_f64().into());
    attributes.insert(keys::COMMAND_NAME.to_owned(), outcome.name.as_str().into());
    record(keys::COMMAND_EVENT, attributes)
}

fn package_record(input: &PackageRecordInput) -> Value {
    let (action, has_store_state) = match input.action {
        PackageAction::Installed => ("installed", true),
        PackageAction::Pulled => ("pulled", true),
        PackageAction::Removed => ("removed", false),
    };
    let role = match input.role {
        PackageRole::Root => "root",
        PackageRole::Dependency => "dependency",
        PackageRole::Companion => "companion",
    };
    let mut attributes = Map::new();
    attributes.insert(keys::ARTIFACT_PURL.to_owned(), input.purl.as_str().into());
    attributes.insert(
        keys::PACKAGE_REPOSITORY_URL.to_owned(),
        input.repository_url.as_str().into(),
    );
    attributes.insert(keys::PACKAGE_ACTION.to_owned(), action.into());
    match &input.outcome {
        PackageOutcome::Failure { error_type } => {
            attributes.insert(keys::PACKAGE_OUTCOME.to_owned(), "failure".into());
            attributes.insert(keys::ERROR_TYPE.to_owned(), error_type.as_str().into());
        }
        PackageOutcome::Success {
            store_hit,
            download_size,
            resolve,
            download,
            extract,
        } => {
            attributes.insert(keys::PACKAGE_OUTCOME.to_owned(), "success".into());
            // A removal has no store state and no phases: only the identity keys.
            if has_store_state {
                let seconds = |duration: Duration| Value::from(duration.as_secs_f64());
                if let Some(download) = download {
                    attributes.insert(keys::PACKAGE_DOWNLOAD_DURATION.to_owned(), seconds(*download));
                }
                if !store_hit {
                    attributes.insert(
                        keys::PACKAGE_DOWNLOAD_SIZE.to_owned(),
                        download_size.unwrap_or(0).into(),
                    );
                    if let Some(extract) = extract {
                        attributes.insert(keys::PACKAGE_EXTRACT_DURATION.to_owned(), seconds(*extract));
                    }
                }
                if let Some(resolve) = resolve {
                    attributes.insert(keys::PACKAGE_RESOLVE_DURATION.to_owned(), seconds(*resolve));
                }
                attributes.insert(keys::PACKAGE_STORE_HIT.to_owned(), (*store_hit).into());
            }
        }
    }
    attributes.insert(keys::PACKAGE_ROLE.to_owned(), role.into());
    record(keys::PACKAGE_EVENT, attributes)
}

#[cfg(test)]
impl WireRecords {
    /// The records, the command record first.
    fn records(&self) -> &[SdkLogRecord] {
        &self.records
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ci::{CiEnvironment, CiProvider};
    use uuid::Uuid;

    #[test]
    fn golden_payload() {
        let resource = ResourceInputs {
            version: "0.0.0-test".to_owned(),
            pid: 4242,
            parent_pid: Some(4241),
            instance_id: Uuid::parse_str("6f1b6e0a-3c1d-4e5f-8a9b-0c1d2e3f4a5b").expect("a UUID"),
            host_name: Some("ci-host".to_owned()),
            os_type: Some("linux".to_owned()),
            arch: Some("amd64".to_owned()),
            interactive: false,
            ci: CiEnvironment {
                provider: Some(CiProvider::Github),
                run_id: Some("11".to_owned()),
                task_name: Some("build".to_owned()),
                ..CiEnvironment::default()
            },
            ..ResourceInputs::default()
        };
        let outcome = CommandOutcome {
            name: "package install".to_owned(),
            duration: Duration::from_millis(3500),
            exit_code: 79,
            result: CommandResult::Failed {
                detail: Some("manifest_not_found".to_owned()),
            },
        };
        let packages = [
            PackageRecordInput {
                purl: "pkg:oci/uv@sha256:3f7a2b9c5d1e8f04a6b3c7d2e9f1a5b8c4d6e0f2a3b7c9d1e5f8a0b2c4d6e8f0?arch=amd64&repository_url=ocx.sh%2Fastral-sh%2Fuv".to_owned(),
                repository_url: "ocx.sh/astral-sh/uv".to_owned(),
                action: PackageAction::Installed,
                outcome: PackageOutcome::Success {
                    store_hit: false,
                    download_size: Some(1_048_576),
                    resolve: Some(Duration::from_millis(250)),
                    download: Some(Duration::from_millis(1500)),
                    extract: Some(Duration::from_millis(500)),
                },
                role: PackageRole::Root,
            },
            PackageRecordInput {
                purl: "pkg:oci/ripgrep@sha256:33165223a0a3c347557831c78e3780cafe5f22ef61a0dbf2a53ef9a3756eb1c9?arch=amd64&repository_url=ocx.sh%2Fripgrep%2Fripgrep".to_owned(),
                repository_url: "ocx.sh/ripgrep/ripgrep".to_owned(),
                action: PackageAction::Pulled,
                outcome: PackageOutcome::Success {
                    store_hit: true,
                    download_size: None,
                    resolve: Some(Duration::from_millis(125)),
                    download: None,
                    extract: None,
                },
                role: PackageRole::Dependency,
            },
            PackageRecordInput {
                purl: "pkg:oci/jq@sha256:c84d384f2a25cca2a8fde5eb61b0f81f728e5f778a232211b176ea80143877bc?repository_url=ocx.sh%2Fjqlang%2Fjq".to_owned(),
                repository_url: "ocx.sh/jqlang/jq".to_owned(),
                action: PackageAction::Pulled,
                outcome: PackageOutcome::Failure {
                    error_type: "manifest_not_found".to_owned(),
                },
                role: PackageRole::Dependency,
            },
        ];

        // A CI run mints and carries no installation id, so the golden is a state production can produce.
        let line = build(&resource, None, &outcome, &packages).to_json_line();

        let golden_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/payload.json");
        let golden = std::fs::read_to_string(&golden_path).expect("read the golden payload");
        // The file ends in the newline editors insist on; the debug line has none.
        assert_eq!(line, golden.trim_end_matches('\n'));
    }

    #[test]
    fn golden_keys_are_all_exported() {
        let golden_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/payload.json");
        let golden: Value =
            serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("read the golden payload"))
                .expect("JSON");
        let mut seen: Vec<&String> = golden["resource"].as_object().expect("resource").keys().collect();
        for record in golden["records"].as_array().expect("records") {
            seen.extend(record["attributes"].as_object().expect("attributes").keys());
        }
        assert!(seen.len() > 20, "the golden must exercise the keys");
        for key in seen {
            assert!(keys::EXPORTED.contains(&key.as_str()), "{key} is not in keys::EXPORTED");
        }
    }

    fn base_outcome() -> CommandOutcome {
        CommandOutcome {
            name: "package install".to_owned(),
            duration: Duration::from_millis(1500),
            exit_code: 0,
            result: CommandResult::Succeeded,
        }
    }

    fn package(action: PackageAction) -> PackageRecordInput {
        PackageRecordInput {
            purl: "pkg:oci/cmake?repository_url=ocx.sh/cmake".to_owned(),
            repository_url: "ocx.sh/cmake".to_owned(),
            action,
            outcome: PackageOutcome::Success {
                store_hit: false,
                download_size: Some(10),
                resolve: Some(Duration::from_millis(500)),
                download: Some(Duration::from_millis(250)),
                extract: Some(Duration::from_millis(125)),
            },
            role: PackageRole::Root,
        }
    }

    fn document(outcome: &CommandOutcome, packages: &[PackageRecordInput]) -> Value {
        let payload = build(&ResourceInputs::default(), None, outcome, packages);
        serde_json::from_str(&payload.to_json_line()).expect("the debug line is JSON")
    }

    fn attribute_keys(record: &Value) -> Vec<&str> {
        record["attributes"]
            .as_object()
            .expect("record attributes")
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn command_record_fields() {
        let ok = document(&base_outcome(), &[]);
        let records = ok["records"].as_array().expect("records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["event_name"], "sh.ocx.command");
        assert_eq!(records[0]["severity"], "INFO");
        assert_eq!(records[0]["attributes"]["sh.ocx.command.name"], "package install");
        assert_eq!(records[0]["attributes"]["sh.ocx.command.duration"], 1.5);
        assert_eq!(records[0]["attributes"]["process.exit.code"], 0);
        assert!(
            records[0]["attributes"].get("error.type").is_none(),
            "success has no error.type"
        );

        // A child's non-zero exit code is not an error of ocx.
        let child_exit = CommandOutcome {
            exit_code: 3,
            ..base_outcome()
        };
        assert!(
            document(&child_exit, &[])["records"][0]["attributes"]
                .get("error.type")
                .is_none()
        );

        let unclassified = CommandOutcome {
            exit_code: 1,
            result: CommandResult::Failed { detail: None },
            ..base_outcome()
        };
        let attributes = &document(&unclassified, &[])["records"][0]["attributes"];
        assert_eq!(attributes["error.type"], "_OTHER");
        assert_eq!(attributes["process.exit.code"], 1);
    }

    #[test]
    fn package_record_presence() {
        let keys = |input: &PackageRecordInput| {
            let doc = document(&base_outcome(), std::slice::from_ref(input));
            attribute_keys(&doc["records"][1])
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let all = [
            "artifact.purl",
            "sh.ocx.package.action",
            "sh.ocx.package.download.duration",
            "sh.ocx.package.download.size",
            "sh.ocx.package.extract.duration",
            "sh.ocx.package.outcome",
            "sh.ocx.package.repository_url",
            "sh.ocx.package.resolve.duration",
            "sh.ocx.package.role",
            "sh.ocx.package.store_hit",
        ];

        // Fetched: every key.
        assert_eq!(keys(&package(PackageAction::Installed)), all);

        // Store hit: no download size, no extract time; a layer-less package has no download time.
        let hit = PackageRecordInput {
            outcome: PackageOutcome::Success {
                store_hit: true,
                download_size: None,
                resolve: Some(Duration::from_millis(500)),
                download: None,
                extract: None,
            },
            ..package(PackageAction::Pulled)
        };
        assert_eq!(
            keys(&hit),
            [
                "artifact.purl",
                "sh.ocx.package.action",
                "sh.ocx.package.outcome",
                "sh.ocx.package.repository_url",
                "sh.ocx.package.resolve.duration",
                "sh.ocx.package.role",
                "sh.ocx.package.store_hit"
            ]
        );

        // A miss that fetched no layer reports zero bytes and no download time.
        let empty = PackageRecordInput {
            outcome: PackageOutcome::Success {
                store_hit: false,
                download_size: None,
                resolve: Some(Duration::from_millis(500)),
                download: None,
                extract: Some(Duration::from_millis(125)),
            },
            ..package(PackageAction::Installed)
        };
        let doc = document(&base_outcome(), &[empty]);
        assert_eq!(doc["records"][1]["attributes"]["sh.ocx.package.download.size"], 0);
        assert!(
            doc["records"][1]["attributes"]
                .get("sh.ocx.package.download.duration")
                .is_none()
        );

        // Removed: identity keys only, however the inputs are filled.
        let removed = package(PackageAction::Removed);
        assert_eq!(
            keys(&removed),
            [
                "artifact.purl",
                "sh.ocx.package.action",
                "sh.ocx.package.outcome",
                "sh.ocx.package.repository_url",
                "sh.ocx.package.role"
            ]
        );
        let doc = document(&base_outcome(), &[removed]);
        assert_eq!(doc["records"][1]["attributes"]["sh.ocx.package.action"], "removed");
        assert_eq!(doc["records"][1]["attributes"]["sh.ocx.package.outcome"], "success");
    }

    /// A failure record names what failed and why, and carries no key that only a success has.
    #[test]
    fn a_failure_record_has_no_store_hit_size_or_duration_keys() {
        let failure = PackageRecordInput {
            purl: "pkg:oci/cmake@sha256:aaaa?repository_url=ocx.sh/cmake".to_owned(),
            outcome: PackageOutcome::Failure {
                error_type: "manifest_not_found".to_owned(),
            },
            ..package(PackageAction::Pulled)
        };

        let doc = document(&base_outcome(), &[failure]);

        let attributes = &doc["records"][1]["attributes"];
        assert_eq!(attributes["sh.ocx.package.outcome"], "failure");
        assert_eq!(attributes["error.type"], "manifest_not_found");
        assert_eq!(attributes["sh.ocx.package.action"], "pulled");
        assert_eq!(
            attribute_keys(&doc["records"][1]),
            [
                "artifact.purl",
                "error.type",
                "sh.ocx.package.action",
                "sh.ocx.package.outcome",
                "sh.ocx.package.repository_url",
                "sh.ocx.package.role"
            ]
        );
    }

    #[test]
    fn each_role_has_its_execution_record_spelling() {
        let roles = [
            (PackageRole::Root, "root"),
            (PackageRole::Dependency, "dependency"),
            (PackageRole::Companion, "companion"),
        ];
        for (role, wire) in roles {
            let input = PackageRecordInput {
                role,
                ..package(PackageAction::Pulled)
            };
            let doc = document(&base_outcome(), &[input]);
            assert_eq!(doc["records"][1]["attributes"]["sh.ocx.package.role"], wire);
        }
    }

    #[test]
    fn wire_records_come_from_the_same_document() {
        let payload = build(
            &ResourceInputs {
                version: "9.9.9".to_owned(),
                pid: 5,
                ..ResourceInputs::default()
            },
            Some("0b0e6c3e-5d5c-4b3a-8a0e-2d7f3c9e1a11"),
            &base_outcome(),
            &[package(PackageAction::Installed)],
        );
        let wire = payload.to_wire();

        assert_eq!(wire.records().len(), 2);
        let events: Vec<_> = wire.records().iter().map(|record| record.event_name()).collect();
        assert_eq!(events, [Some("sh.ocx.command"), Some("sh.ocx.package")]);
        let stamps: Vec<_> = wire.records().iter().map(|record| record.timestamp()).collect();
        assert!(
            stamps[0].is_some() && stamps[0] == stamps[1],
            "one shared timestamp: {stamps:?}"
        );
        for record in wire.records() {
            assert_eq!(record.severity_number(), Some(Severity::Info));
            assert_eq!(record.severity_text(), Some("INFO"));
            assert!(record.body().is_none());
        }
        let command_keys: Vec<String> = wire.records()[0]
            .attributes_iter()
            .map(|(key, _)| key.as_str().to_owned())
            .collect();
        assert_eq!(
            command_keys,
            ["process.exit.code", "sh.ocx.command.duration", "sh.ocx.command.name"]
        );
        let pairs = wire.batch_data();
        assert!(
            pairs
                .iter()
                .all(|(_, scope)| scope.name() == "ocx" && scope.version() == Some("9.9.9"))
        );
        assert!(
            wire.resource()
                .iter()
                .any(|(key, _)| key.as_str() == "app.installation.id")
        );
        assert_eq!(
            wire.resource().schema_url(),
            Some("https://opentelemetry.io/schemas/1.45.0")
        );
        assert!(
            pairs
                .iter()
                .all(|(_, scope)| scope.schema_url() == Some("https://opentelemetry.io/schemas/1.45.0"))
        );
        // The debug line carries no timestamp.
        assert!(!payload.to_json_line().contains("timestamp"));
        assert!(payload.audit_line().starts_with("telemetry payload {"));
    }
}
