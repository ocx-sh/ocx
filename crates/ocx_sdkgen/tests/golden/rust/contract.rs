// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The contract versions this SDK was generated for, and decoding by root name.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::runtime::{Error, check_version};
use super::types::{
    About, AnnounceReport, AttestationReport, AttestationReportSweep, CachePrune, Catalog, CatalogPreview, ClaimReport,
    Clean, ConfigHistoryUndoReport, ConfigSetupData, ConfigTestData, ConfigUpdateData, ConfigUpgradeReport,
    ConfigWhyReport, CopyReport, DependenciesTrace, DependencyTree, EnvVars, ErrorDocument, ExportReport,
    FlatDependencies, ImportReport, IndexSignReport, InspectReport, Installs, LocatedPaths, LockReport, LoginResult,
    LogoutResult, PackageCascadeCheck, PackageCascadeRepair, PackageDescriptions, PackageReceipt, PatchFreezeReport,
    PatchSyncReport, PatchTestReport, PatchWhyReport, Paths, PruneOutcome, PullDryRun, PushReport, RegenerateReport,
    Removed, SbomListingReport, ScriptRunReport, SelfSetupData, SelfUpdateData, ShellStateReport, SignatureReport,
    SignatureReportSweep, StatusReport, Tags, UpdateCheckData, UpdateReport, UpgradeReport, VendorReport,
    VerboseShellState, VerboseUpdateReport, VerboseUpgradeReport, VerboseVersionData, VerificationReport, VersionData,
    WarmedPaths,
};
use super::wire::Unknowns;

/// The oldest `ocx` release known to publish the contract.
pub const MINIMUM_OCX: &str = "0.7.0";

/// The `schema_version` of the error document.
pub const ERRORS: u32 = 2;

/// Each command's contract version, keyed by its words below `ocx`, sorted.
pub const COMMANDS: &[(&str, u32)] = &[
    ("about", 1),
    ("add", 1),
    ("cache prune", 1),
    ("clean", 1),
    ("config history undo", 1),
    ("config push", 2),
    ("config setup", 1),
    ("config test", 1),
    ("config update", 1),
    ("config upgrade", 1),
    ("config why", 1),
    ("direnv export", 1),
    ("direnv init", 1),
    ("env", 2),
    ("exec", 2),
    ("export", 1),
    ("import", 1),
    ("index catalog", 1),
    ("index list", 2),
    ("index regenerate", 1),
    ("index sign", 1),
    ("index sync", 1),
    ("index update", 1),
    ("init", 1),
    ("inspect", 1),
    ("launcher exec", 2),
    ("launcher shim", 1),
    ("lock", 2),
    ("login", 1),
    ("logout", 1),
    ("package announce", 2),
    ("package attest", 1),
    ("package cascade check", 1),
    ("package cascade repair", 1),
    ("package claim", 1),
    ("package copy", 1),
    ("package create", 1),
    ("package deps", 1),
    ("package description pull", 1),
    ("package description push", 1),
    ("package deselect", 1),
    ("package env", 2),
    ("package exec", 2),
    ("package export", 1),
    ("package import", 1),
    ("package inspect", 1),
    ("package install", 2),
    ("package prune", 1),
    ("package pull", 2),
    ("package push", 3),
    ("package receipt", 1),
    ("package sbom", 3),
    ("package select", 1),
    ("package sign", 2),
    ("package test", 1),
    ("package uninstall", 1),
    ("package vendor", 1),
    ("package verify", 3),
    ("package which", 1),
    ("patch freeze", 1),
    ("patch push", 1),
    ("patch sync", 1),
    ("patch test", 2),
    ("patch why", 1),
    ("pull", 2),
    ("remove", 1),
    ("self activate", 1),
    ("self setup", 2),
    ("self update", 2),
    ("shell", 1),
    ("shell allow", 1),
    ("shell completion", 1),
    ("shell revoke", 1),
    ("shell state", 1),
    ("status", 1),
    ("update", 2),
    ("upgrade", 2),
    ("vendor", 1),
    ("version", 1),
];

/// The commands that hand stdio to a child program, which then owns stdout and the exit; a retry never reruns one.
pub const PASSTHROUGH: &[&str] = &[
    "exec",
    "launcher exec",
    "launcher shim",
    "package exec",
    "package test",
    "patch test",
    "shell",
];

/// The commands for which a blind retry is unsafe: a repeat can leave another state or a second external effect.
pub const MUTATING: &[&str] = &[
    "cache prune",
    "clean",
    "config history undo",
    "config push",
    "config setup",
    "config update",
    "config upgrade",
    "direnv init",
    "export",
    "import",
    "index regenerate",
    "index sign",
    "init",
    "login",
    "logout",
    "package announce",
    "package attest",
    "package cascade repair",
    "package claim",
    "package copy",
    "package create",
    "package description push",
    "package deselect",
    "package export",
    "package import",
    "package prune",
    "package push",
    "package select",
    "package sign",
    "package uninstall",
    "package vendor",
    "patch freeze",
    "patch push",
    "patch sync",
    "remove",
    "self setup",
    "self update",
    "shell allow",
    "shell revoke",
    "vendor",
];

/// Each report root's `schema_version`, keyed by the root name the command grammar uses, sorted.
pub const REPORTS: &[(&str, u32)] = &[
    ("About", 2),
    ("AnnounceReport", 2),
    ("AttestationReport", 3),
    ("CachePrune", 1),
    ("Catalog", 1),
    ("CatalogPreview", 1),
    ("ClaimReport", 2),
    ("Clean", 2),
    ("ConfigHistoryUndoReport", 1),
    ("ConfigSetupData", 2),
    ("ConfigTestData", 2),
    ("ConfigUpdateData", 2),
    ("ConfigUpgradeReport", 1),
    ("ConfigWhyReport", 1),
    ("CopyReport", 2),
    ("Dependencies", 2),
    ("DependenciesTrace", 2),
    ("EnvVars", 2),
    ("ExportReport", 1),
    ("FlatDependencies", 2),
    ("ImportReport", 1),
    ("IndexSignReport", 1),
    ("InspectReport", 2),
    ("Installs", 2),
    ("LocatedPaths", 2),
    ("LockReport", 2),
    ("LoginResult", 1),
    ("LogoutResult", 1),
    ("PackageCascadeCheck", 2),
    ("PackageCascadeRepair", 2),
    ("PackageDescriptions", 2),
    ("PackagePrune", 2),
    ("PackageReceipt", 1),
    ("PatchFreezeReport", 2),
    ("PatchSyncReport", 2),
    ("PatchTestReport", 1),
    ("PatchWhyReport", 2),
    ("Paths", 2),
    ("PullDryRun", 2),
    ("PushReport", 3),
    ("RegenerateReport", 2),
    ("Removed", 2),
    ("SbomListingReport", 3),
    ("ScriptRunReport", 1),
    ("SelfSetupData", 2),
    ("SelfUpdateData", 2),
    ("ShellStateReport", 2),
    ("SignatureReport", 3),
    ("StatusReport", 2),
    ("SweepReport<AttestationReport>", 3),
    ("SweepReport<SignatureReport>", 3),
    ("Tags", 2),
    ("UpdateCheckData", 2),
    ("UpdateReport", 2),
    ("UpgradeReport", 2),
    ("VendorReport", 1),
    ("VerboseShellState", 2),
    ("VerboseUpdateReport", 2),
    ("VerboseUpgradeReport", 2),
    ("VerboseVersionData", 2),
    ("VerificationReport", 3),
    ("VersionData", 2),
    ("WarmedPaths", 2),
];

/// The version of command `command`; 0 for one this SDK does not know, which no binary reports.
#[must_use]
pub fn command_version(command: &str) -> u32 {
    lookup(COMMANDS, command)
}

/// The `schema_version` of report root `root`; 0 for one this SDK does not know.
#[must_use]
pub fn report_version(root: &str) -> u32 {
    lookup(REPORTS, root)
}

fn lookup(table: &[(&str, u32)], key: &str) -> u32 {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map_or(0, |(_, version)| *version)
}

/// A decoded report root, for callers that pick the root by name at run time. Sealed through [`Unknowns`]: only the
/// generated report types are one.
pub trait Decoded: Unknowns {
    /// The report as JSON again: every unset optional field absent, every enum value as sent.
    ///
    /// # Errors
    ///
    /// [`serde_json::Error`] when a value cannot be written as JSON.
    fn to_value(&self) -> Result<Value, serde_json::Error>;

    /// The JSON pointers of every value that landed in an `Unknown` arm.
    fn unknowns(&self) -> Vec<String>;
}

impl<T: Serialize + Unknowns> Decoded for T {
    fn to_value(&self) -> Result<Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    fn unknowns(&self) -> Vec<String> {
        self.unknown_pointers()
    }
}

/// Decodes `document` as the report root `root`, after its `schema_version` matches; `None` for a root the
/// contract does not publish.
///
/// # Errors
///
/// [`Error::ContractMismatch`] on another `schema_version`, [`Error::Decode`] when the document is not that root.
#[must_use]
pub fn decode_root(root: &str, document: &Value) -> Option<Result<Box<dyn Decoded>, Error>> {
    Some(match root {
        "About" => decode::<About>(root, document),
        "AnnounceReport" => decode::<AnnounceReport>(root, document),
        "AttestationReport" => decode::<AttestationReport>(root, document),
        "CachePrune" => decode::<CachePrune>(root, document),
        "Catalog" => decode::<Catalog>(root, document),
        "CatalogPreview" => decode::<CatalogPreview>(root, document),
        "ClaimReport" => decode::<ClaimReport>(root, document),
        "Clean" => decode::<Clean>(root, document),
        "ConfigHistoryUndoReport" => decode::<ConfigHistoryUndoReport>(root, document),
        "ConfigSetupData" => decode::<ConfigSetupData>(root, document),
        "ConfigTestData" => decode::<ConfigTestData>(root, document),
        "ConfigUpdateData" => decode::<ConfigUpdateData>(root, document),
        "ConfigUpgradeReport" => decode::<ConfigUpgradeReport>(root, document),
        "ConfigWhyReport" => decode::<ConfigWhyReport>(root, document),
        "CopyReport" => decode::<CopyReport>(root, document),
        "Dependencies" => decode::<DependencyTree>(root, document),
        "DependenciesTrace" => decode::<DependenciesTrace>(root, document),
        "EnvVars" => decode::<EnvVars>(root, document),
        "ErrorDocument" => decode::<ErrorDocument>(root, document),
        "ExportReport" => decode::<ExportReport>(root, document),
        "FlatDependencies" => decode::<FlatDependencies>(root, document),
        "ImportReport" => decode::<ImportReport>(root, document),
        "IndexSignReport" => decode::<IndexSignReport>(root, document),
        "InspectReport" => decode::<InspectReport>(root, document),
        "Installs" => decode::<Installs>(root, document),
        "LocatedPaths" => decode::<LocatedPaths>(root, document),
        "LockReport" => decode::<LockReport>(root, document),
        "LoginResult" => decode::<LoginResult>(root, document),
        "LogoutResult" => decode::<LogoutResult>(root, document),
        "PackageCascadeCheck" => decode::<PackageCascadeCheck>(root, document),
        "PackageCascadeRepair" => decode::<PackageCascadeRepair>(root, document),
        "PackageDescriptions" => decode::<PackageDescriptions>(root, document),
        "PackagePrune" => decode::<PruneOutcome>(root, document),
        "PackageReceipt" => decode::<PackageReceipt>(root, document),
        "PatchFreezeReport" => decode::<PatchFreezeReport>(root, document),
        "PatchSyncReport" => decode::<PatchSyncReport>(root, document),
        "PatchTestReport" => decode::<PatchTestReport>(root, document),
        "PatchWhyReport" => decode::<PatchWhyReport>(root, document),
        "Paths" => decode::<Paths>(root, document),
        "PullDryRun" => decode::<PullDryRun>(root, document),
        "PushReport" => decode::<PushReport>(root, document),
        "RegenerateReport" => decode::<RegenerateReport>(root, document),
        "Removed" => decode::<Removed>(root, document),
        "SbomListingReport" => decode::<SbomListingReport>(root, document),
        "ScriptRunReport" => decode::<ScriptRunReport>(root, document),
        "SelfSetupData" => decode::<SelfSetupData>(root, document),
        "SelfUpdateData" => decode::<SelfUpdateData>(root, document),
        "ShellStateReport" => decode::<ShellStateReport>(root, document),
        "SignatureReport" => decode::<SignatureReport>(root, document),
        "StatusReport" => decode::<StatusReport>(root, document),
        "SweepReport<AttestationReport>" => decode::<AttestationReportSweep>(root, document),
        "SweepReport<SignatureReport>" => decode::<SignatureReportSweep>(root, document),
        "Tags" => decode::<Tags>(root, document),
        "UpdateCheckData" => decode::<UpdateCheckData>(root, document),
        "UpdateReport" => decode::<UpdateReport>(root, document),
        "UpgradeReport" => decode::<UpgradeReport>(root, document),
        "VendorReport" => decode::<VendorReport>(root, document),
        "VerboseShellState" => decode::<VerboseShellState>(root, document),
        "VerboseUpdateReport" => decode::<VerboseUpdateReport>(root, document),
        "VerboseUpgradeReport" => decode::<VerboseUpgradeReport>(root, document),
        "VerboseVersionData" => decode::<VerboseVersionData>(root, document),
        "VerificationReport" => decode::<VerificationReport>(root, document),
        "VersionData" => decode::<VersionData>(root, document),
        "WarmedPaths" => decode::<WarmedPaths>(root, document),
        _ => return None,
    })
}

fn decode<T>(root: &str, document: &Value) -> Result<Box<dyn Decoded>, Error>
where
    T: DeserializeOwned + Serialize + Unknowns + 'static,
{
    let expected = if root == "ErrorDocument" {
        ERRORS
    } else {
        report_version(root)
    };
    check_version(&format!("report `{root}`"), expected, document)?;
    let report = T::deserialize(document).map_err(Error::Decode)?;
    Ok(Box::new(report))
}
