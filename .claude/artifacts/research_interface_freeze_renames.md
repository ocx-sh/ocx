# Research: interface freeze rename list

## Metadata

**Date:** 2026-12-12
**Domain:** cli
**Triggered by:** the 0.7.0 interface freeze ([`plan_interface_freeze.md`](./plan_interface_freeze.md))
**Expires:** at the 0.7.0 tag

The rescan result under the naming rule in
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md) Part 1.
Section 4 of the plan overrides single rows; the consolidated table at the top of this file
applies those corrections once it exists.

## Consolidated table

This table applies the corrections of section 4 of [`plan_interface_freeze.md`](./plan_interface_freeze.md) to the rows of the rescan below. A package executes only its own rows. It holds **198 rows**, of which **24 are `error.detail` slug renames** (package S1; 21 of them released, 3 not). Fourteen later rulings follow them as rows q01 to q14.

How the 198 rows follow from the 192 rescan rows:

- **Dropped, 5 rows.** `a243` (`self_view`, a released positional id; correction 6). `a059` and `c02_from_to_source:m01` (`SupersededBase.successor` stays; correction 8). `a055`: only its `PatchSourceOut.reference` half renames, and `c02_from_to_source:x01` already holds that row; `PatchPublishReport.reference` and `UpdateLayerOut.reference` stay. `s01`: it names two old slugs, which `s04` and `s25` already carry.
- **Added by splitting, 10 rows.** A row whose types belong to different packages becomes one row per package, with the package id appended to the uid (`a054.f11`, `a054.f5`; likewise `a120`, `a123`, `a125`, `a128`, `a129` into three, `a033`, `a159`, `a214`).
- **Added by correction 14, 1 row.** `corr14:ConfigUpdateStatus.checked` to `would_update`; `a219` `integration_key` stands.
- **Corrections 2, 6, 8, 9 and 11.** The slug rows carry package S1 and the errors document goes to v2 (2). Positional ids: only `a242` and the unreleased `c11_cli_env:m01` rename (6). `a044` and `a251` end `toolchain_tree`, `a274` ends `link_target`, `PruneOutcome.package` stays, and the key `relaxing_policy` stays (8). Booleans stay plain and always emitted; a third state becomes an enum (9). Every report-field rename is a wire rename: `#[serde(rename)]` or `wire_words!`, the Rust identifier stays unless it is local to the package (11); the note column marks `#11` where a type is reached from two or more roots.

Columns. `uid`: the row id of the rescan below. `released`: the old name is in the v0.6.8 baseline. `old` and `final`: one name each; a final of `identifier + pinned_identifier + digest` is the shared identity type. `package`: one id from F1 to F9, F10a, F10b, F11 (JSON families), S1 (slugs), WS1, WS2, WS3, WS4, WS6 (state files), C-POS, C-DEPR, C-TOMB (command line); C-TOMB owns no rename row. `root(s)`: every report root of the `reports` golden that reaches the renamed type, or the file or document for a state, manifest or slug row.

Not rows of this table: the owner rulings of 2026-12-11 and 2026-12-12 that the 192-row source never held, recorded in `adr_interface_freeze.md` under Decided renames. They are `skipped_dry_run` to `would_copy` (`DescriptionOutcome::SkippedDryRun` in `api/data/package_copy.rs`, F5), `SelfSetupStatus.skipped` to `skipped_dirty` (`api/data/self_setup.rs`, F10b), `ConfigUpgradeStatus.offered` to `would_move` (`config_upgrade.rs`, F7), `none` to `no_successor` on two enums (`SuccessorStatus` in `config_upgrade.rs` and `config_update.rs`, F7), vendor manifest `link_mode` to `link_modes` (`LinkModes` in `ocx_package/src/vendor.rs`, F1), `written_size` to `written_bytes` (`api/data/export.rs`, F9; `api/data/vendor.rs`, F1), the launch record tag `kind` to `type`, pause file `paused_until` to `pause_ends_at`, and `index sign --expires-in-days` to `--expires-in`.

| UID | Where | Released | Old | Final | Package | Root(s) | Note |
|---|---|---|---|---|---|---|---|
| a052 | ClaimReport.name | yes | `name` | `removed` | F9 | ClaimReport | key removed; the value folds into identifier, see a072 |
| a053 | RefusedEntry.package, SbomEntry.package | yes | `package` | `identifier` | F6 | SbomListingReport | #8: PruneOutcome.package stays package; EnvEntry.package and NamespaceAttribution.package stay package. Only RefusedEntry and SbomEntry rename |
| a054.f11 | RemovedEntry.package | yes | `package` | `identifier` | F11 | Removed |  |
| a054.f5 | TagsEntry.package | yes | `package` | `identifier` | F5 | Tags |  |
| a061 | PatchTestReport.unannotated, PatchWhyReport.unannotated | no | `unannotated` | `unannotated_bases` | F8 | PatchTestReport, PatchWhyReport | #11 |
| a062 | SelectionReport.with_names | yes | `with_names` | `with_packages` | F10a | ShellStateReport, VerboseShellState | #11 |
| a064 | LockEntry.binding | yes | `binding` | `name` | F4 | LockReport |  |
| a072 | AnnounceReport.package, ClaimReport.package | yes | `package` | `identifier` | F9 | AnnounceReport, ClaimReport | #11 |
| p01 | BindingChange.from | yes | `from` | `from_pinned_identifier` | F4 | UpdateReport, UpgradeReport, VerboseUpdateReport, VerboseUpgradeReport | #11 |
| p02 | BindingChange.to | yes | `to` | `to_pinned_identifier` | F4 | UpdateReport, UpgradeReport, VerboseUpdateReport, VerboseUpgradeReport | #11 |
| p03 | CandidateOut.pinned | yes | `pinned` | `pinned_identifier` | F1 | InspectReport |  |
| p04 | BindingState.identifier | yes | `identifier` | `pinned_identifier` | F4 | UpdateReport, UpgradeReport, VerboseUpdateReport, VerboseUpgradeReport | #11 |
| p05 | ClosureDepOut.identifier | yes | `identifier` | `identifier + pinned_identifier + digest` | F1 | InspectReport |  |
| p06 | DependencyNode.identifier | yes | `identifier` | `identifier + pinned_identifier + digest` | F4 | Dependencies |  |
| p07 | DryRunEntry.package | yes | `package` | `identifier + pinned_identifier + digest` | F3 | PullDryRun |  |
| p09 | FlatDependency.identifier | yes | `identifier` | `identifier + pinned_identifier + digest` | F4 | FlatDependencies |  |
| p10 | InstallEntry.identifier | yes | `identifier` | `identifier + pinned_identifier + digest` | F3 | Installs |  |
| p13 | Resolution.pinned | yes | `pinned` | `pinned_identifier` | F1 | InspectReport |  |
| p14 | VendoredPackageRow.identifier | no | `identifier` | `identifier + pinned_identifier + digest` | F1 | VendorReport |  |
| p15 | WarmedPath.package (serde(skip) today) | yes | `package` | `identifier + pinned_identifier + digest` | F3 | WarmedPaths |  |
| c01_identity_names:x01 | PackageInspect.pinned_digest | yes | `pinned_digest` | `digest` | F1 | InspectReport, vendor-manifest.json |  |
| c01_identity_names:x03 | ClosureEdgeOut.identifier | yes | `identifier` | `pinned_identifier` | F1 | InspectReport |  |
| c01_identity_names:x04 | VendorPackage.identifier (vendor manifest.json) | no | `identifier` | `identifier + pinned_identifier + digest` | F1 | vendor-manifest.json |  |
| c01_identity_names:x05 | LocatedPath.package, PathEntry.package | yes | `package` | `identifier` | F3 | LocatedPaths | the serde(skip) package field becomes the identifier of each row of the items array |
| c01_identity_names:x08 | ocx_launch launch record PackageRow.identifier, DependencyRow.identifier | no | `identifier` | `pinned_identifier` | WS3 | launch record | PackageRow.identifier and DependencyRow.identifier; unreleased private file |
| c01_identity_names:m01 | ocx_launch DeferredRecord.identifier | no | `identifier` | `pinned_identifier` | WS3 | launch record | unreleased private file |
| a098 | PatchFreezeReport.format_version | no | `format_version` | `snapshot_version` | F8 | PatchFreezeReport |  |
| a100 | DroppedPolicyOut.from, ShadowedOut.from | no | `from` | `set_by` | F7 | ConfigWhyReport |  |
| a103 | ConfigUpdateData.pinned | yes | `pinned` | `pinned_version` | F7 | ConfigUpdateData |  |
| a110 | AliasState.source, SlotRow.source | yes | `source` | `source_version` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a113 | BuildInfo.timestamp | yes | `timestamp` | `built_at` | F10b | About, VerboseVersionData, VersionData | #11; whole-second Timestamp |
| a114 | CommitInfo.timestamp | yes | `timestamp` | `committed_at` | F10b | About, VerboseVersionData, VersionData | #11; whole-second Timestamp |
| a210 | KeyOut.from, FactOut.from | no | `from` | `set_by` | F7 | ConfigWhyReport |  |
| a211 | IgnoredOut.from | no | `from` | `tier` | F8 | PatchWhyReport |  |
| a212 | PatchSourceOut.from | no | `from` | `set_by` | F8 | ConfigWhyReport |  |
| a225 | DroppedPolicyOut.scope | no | `scope` | `key` | F7 | ConfigWhyReport |  |
| a227 | AppliedReport.source | yes | `source` | `origin` | F10a | ShellStateReport, VerboseShellState | #11 |
| a229 | BuildInfo.target | yes | `target` | `target_triple` | F10b | About, VerboseVersionData, VersionData | #11 |
| a232 | PatchWhyEntry.variable | yes | `variable` | `key` | F8 | PatchWhyReport |  |
| c02_from_to_source:x01 | PatchSourceOut.reference | no | `reference` | `source` | F8 | ConfigWhyReport | also covers a055; PatchPublishReport.reference and UpdateLayerOut.reference stay reference |
| a078 | AttestationReport.bundle_digest (also AttestationReportRoot) | yes | `bundle_digest` | `payload_digest` | F6 | AttestationReport, SweepReport<AttestationReport> | #11 |
| a080 | PlannedWrite.copy_of | yes | `copy_of` | `source_digest` | F2 | PackageCascadeRepair |  |
| a081 | AliasState.diverged.digest | yes | `digest` | `observed_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a086 | WriteOutcome.raced.expected (SlotRow.expected stays, see x03a) | yes | `expected` | `observed_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a087 | IndexFinding.stale.live (WriteOutcome.raced.live stays, see x03b) | yes | `live` | `observed_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a089 | PruneIndexReport.root_sha256 | yes | `root_sha256` | `root_digest` | F11 | PackagePrune |  |
| a209 | SignatureLegReport.format | yes | `format` | `signature_format` | F6 | PushReport, SignatureReport, SweepReport<SignatureReport> | #11 |
| a224 | SignatureEntry.rekor_log_index | yes | `rekor_log_index` | `transparency_log_index` | F6 | VerificationReport |  |
| a230 | IndexSignReport.tlog_index (also IndexSignReportRoot) | no | `tlog_index` | `transparency_log_index` | F9 | IndexSignReport |  |
| c03_digests:x03c | AliasState.not_an_index.digest | yes | `digest` | `observed_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a117 | PruneTag.action | yes | `action` | `status` | F11 | PackagePrune |  |
| a118 | UpdateLayerOut.blocked | no | `blocked` | `message` | F7 | ConfigUpdateData |  |
| a119 | ConfigUpdateData.chain_unusable | no | `chain_unusable` | `message` | F7 | ConfigUpdateData |  |
| a120.f9 | CapabilityCheckEntry.detail | yes | `detail` | `message` | F9 | AnnounceReport, ClaimReport | #11 |
| a120.f10b | HandoffFailure.detail, SkippedReason.detail | yes | `detail` | `message` | F10b | SelfUpdateData, UpdateCheckData | #11 |
| a121 | CopiedPlatformRow.disposition | yes | `disposition` | `status` | F5 | CopyReport |  |
| a122 | UpdateLayerOut.drift | no | `drift` | `status` | F7 | ConfigUpdateData |  |
| a123.f4 | LockStatus.error | yes | `error` | `message` | F4 | StatusReport |  |
| a123.f6 | SignatureLegReport.error | yes | `error` | `message` | F6 | PushReport, SignatureReport, SweepReport<SignatureReport> | #11 |
| a125.f7 | ConfigWhyReport.fallback | no | `fallback` | `message` | F7 | ConfigWhyReport |  |
| a125.f8 | PatchWhyReport.fallback | no | `fallback` | `message` | F8 | PatchWhyReport |  |
| a127 | RuleOut.mark, UnsupportedRuleOut.mark | no | `mark` | `detail` | F8 | ConfigUpdateData, PatchSyncReport, PatchTestReport, PatchWhyReport | #11; RuleOut.mark and UnsupportedRuleOut.mark |
| a128.f10b | ProfileEntry.outcome, SessionPathEntry.outcome | yes | `outcome` | `status` | F10b | SelfSetupData |  |
| a128.f8 | RuleOut.outcome | no | `outcome` | `status` | F8 | PatchTestReport, PatchWhyReport | #11 |
| a129.f7 | ConfigUpgradeReport.reason, IgnoredKey.reason, LegacyRefreshOut.reason, ManagedConfigEntry.reason, SuccessorOut.reason | partly | `reason` | `message` | F7 | ConfigSetupData, ConfigTestData, ConfigUpdateData, ConfigUpgradeReport, SelfSetupData | #11; prose reason becomes message |
| a129.f8 | RuleOut.reason, RuleSetOut.reason | no | `reason` | `message` | F8 | ConfigUpdateData, PatchSyncReport, PatchTestReport, PatchWhyReport | #11; prose reason becomes message |
| a129.f6 | RefusedEntry.reason | yes | `reason` | `message` | F6 | SbomListingReport | prose reason becomes message; reason_kind becomes detail in a130 |
| a130 | RefusedEntry.reason_kind | yes | `reason_kind` | `detail` | F6 | SbomListingReport |  |
| a181 | Note::PathsDefect.defect | yes | `defect` | `message` | F10a | ShellStateReport, VerboseShellState | #11 |
| a183 | Note::ProjectUnresolved.detail, Note::ToolchainManifestUnparsed.detail | yes | `detail` | `message` | F10a | ShellStateReport, VerboseShellState | #11 |
| a202 | Note::EnvStateTruncated.truncated | yes | `truncated` | `truncation` | F10a | ShellStateReport, VerboseShellState | #11 |
| c04_status_message:x401 | AttestationReportSweptTag.kind, SignatureReportSweptTag.kind, SignedPlatformReport.kind | yes | `kind` | `detail` | F6 | PushReport, SweepReport<AttestationReport>, SweepReport<SignatureReport> | #11; semantic split: kind keeps the error.kind category and is present on a failed row only; the error.detail slug moves to detail; message exists already |
| c04_status_message:m01 | CopyReport.description | yes | `description` | `description_status` | F5 | CopyReport | enum DescriptionOutcome; PackageDescription.description stays a string |
| a169 | RemovedStatus::absent, PruneAction::absent | yes | `absent` | `unchanged` | F11 | PackagePrune, Removed | #11 |
| a170 | ManagedConfigStatusKind::already_adopted | yes | `already_adopted` | `unchanged` | F7 | ConfigSetupData, SelfSetupData | #11 |
| a171 | ConfigUpdateStatus::already_current | yes | `already_current` | `unchanged` | F7 | ConfigUpdateData |  |
| a172 | BootstrapStatus::already_present | yes | `already_present` | `unchanged` | F10b | SelfSetupData |  |
| a174 | PullStatus::cached | yes | `cached` | `unchanged` | F3 | PullDryRun |  |
| a177 | SweptStatus::completed (AttestationReportSweptTag.status, SignatureReportSweptTag.status, SignedPlatformReport.status) | yes | `completed` | `succeeded` | F6 | PushReport, SweepReport<AttestationReport>, SweepReport<SignatureReport> | #11 |
| a178 | ProfileOutcomeKind::completed, SelfSetupStatus::completed | yes | `completed` | `written` | F10b | SelfSetupData |  |
| a179 | ImportedTag.status (TagStatus::conflict) | no | `conflict` | `skipped_conflict` | F9 | ExportReport, ImportReport | #11 |
| a185 | ManagedConfigStatusKind::dirty | yes | `dirty` | `skipped_dirty` | F7 | ConfigSetupData, SelfSetupData | #11 |
| a188 | CleanKind::launchers | no | `launchers` | `launcher` | F11 | Clean |  |
| a191 | LayerDrift::new | no | `new` | `added` | F7 | ConfigUpdateData |  |
| a192 | ProfileOutcomeKind::no_op, SelfSetupStatus::no_op | yes | `no_op` | `unchanged` | F10b | SelfSetupData |  |
| a193 | ConfigUpgradeStatus::not_moved | no | `not_moved` | `unchanged` | F7 | ConfigUpgradeReport |  |
| a194 | LegacyRefreshStatus::ok | no | `ok` | `refreshed` | F7 | ConfigUpdateData |  |
| a197 | CopyStatus::planned | yes | `planned` | `would_copy` | F5 | CopyReport |  |
| a198 | ExportPlatformWord::present, ImportPlatformWord::present | no | `present` | `unchanged` | F9 | ExportReport, ImportReport | #11 |
| a200 | ListingStatus::success | yes | `success` | `succeeded` | F6 | SbomListingReport |  |
| a203 | PullStatus::would_fetch | yes | `would_fetch` | `would_pull` | F3 | PullDryRun |  |
| c05_enum_values:x01 | SelfUpdateStatus::up_to_date (SelfUpdateData.status, UpdateCheckData.status) | yes | `up_to_date` | `unchanged` | F10b | SelfUpdateData, UpdateCheckData | #11 |
| a000 | PatchSyncReport.bases_checked | yes | `bases_checked` | `checked_base_count` | F8 | PatchSyncReport |  |
| a001 | CopyReport.blobs | yes | `blobs` | `blob_counts` | F5 | CopyReport |  |
| a002 | ExtraCaCertsEntry.certificates | yes | `certificates` | `certificate_count` | F10b | SelfSetupData |  |
| a003 | PatchFreezeReport.companions | yes | `companions` | `companion_count` | F8 | PatchFreezeReport |  |
| a004 | PatchSyncReport.companions_installed | yes | `companions_installed` | `installed_companion_count` | F8 | PatchSyncReport |  |
| a005 | PatchFreezeReport.descriptors | yes | `descriptors` | `descriptor_count` | F8 | PatchFreezeReport |  |
| a006 | PatchSyncReport.descriptors_updated | yes | `descriptors_updated` | `updated_descriptor_count` | F8 | PatchSyncReport |  |
| a007 | PruneSelection.keep_builds | yes | `keep_builds` | `keep_build_count` | F11 | PackagePrune |  |
| a008 | PushReport.layers | yes | `layers` | `layer_counts` | F5 | PushReport |  |
| a009 | BlobSummary.mounted, LayerCounts.mounted | yes | `mounted` | `mounted_count` | F5 | CopyReport, PushReport | #11 |
| a010 | BlobSummary.present | yes | `present` | `present_count` | F5 | CopyReport |  |
| a011 | CopyReport.referrers_copied | yes | `referrers_copied` | `copied_referrer_count` | F5 | CopyReport |  |
| a012 | ListingSummary.refused | yes | `refused` | `refused_count` | F6 | SbomListingReport |  |
| a014 | EnvStateReport.replay | yes | `replay` | `replay_counts` | F10a | ShellStateReport, VerboseShellState | #11 |
| a015 | RegenerateEntry.roots | yes | `roots` | `root_document_count` | F9 | RegenerateReport |  |
| a016 | PatchPublishReport.rules | yes | `rules` | `rule_count` | F5 | PatchPublishReport |  |
| a017 | CopyReport.sidecars_copied | yes | `sidecars_copied` | `copied_sidecar_count` | F5 | CopyReport |  |
| a018 | VendorReport.tool_count | no | `tool_count` | `launcher_count` | F1 | VendorReport |  |
| a019 | ListingSummary.total | yes | `total` | `total_count` | F6 | SbomListingReport |  |
| a021 | ListingSummary.unverified | yes | `unverified` | `unverified_count` | F6 | SbomListingReport |  |
| a023 | BlobSummary.uploaded, LayerCounts.uploaded | yes | `uploaded` | `uploaded_count` | F5 | CopyReport, PushReport | #11 |
| a024 | LayerCounts.verified | yes | `verified` | `verified_count` | F5 | PushReport |  |
| a025 | ListingSummary.verified | yes | `verified` | `verified_count` | F6 | SbomListingReport |  |
| c06_counts:x01 | SbomListingReport.summary (type ListingSummary) | yes | `summary` | `candidate_counts` | F6 | SbomListingReport | candidate_counts holds total_count, verified_count, unverified_count, refused_count; status and verification move to the SbomListingReport root |
| a033.f10b | About.home, AboutRoot.home | yes | `home` | `ocx_home` | F10b | About |  |
| a033.f10a | EnvStateReport.home | yes | `home` | `ocx_home` | F10a | ShellStateReport, VerboseShellState | #11 |
| a035 | ExportReport.output_dir | no | `output_dir` | `output_path` | F9 | ExportReport |  |
| a040 | ScopeReport.root (variant project) | yes | `root` | `project_dir` | F10a | ShellStateReport, VerboseShellState | #11 |
| a041 | SelfSetupData.shims | yes | `shims` | `env_files` | F10b | SelfSetupData |  |
| a044 | ShellStateReport.toolchain_home, VerboseShellState.toolchain_home | yes | `toolchain_home` | `toolchain_tree` | F10a | ShellStateReport, VerboseShellState | #11; #8: toolchain_tree, not toolchain_dir |
| c07a_paths:x02 | VendorReport.output_dir | no | `output_dir` | `output_path` | F1 | VendorReport |  |
| c07a_paths:m03 | EnvStateReport.relaxing_policy values and Note.names (variant relaxing_policy): the list value `home` | yes | `home` | `ocx_home` | F10a | ShellStateReport, VerboseShellState | #11; #8: the key relaxing_policy stays; only the listed value changes, following a033 |
| a136 | RuleOut.deciding | no | `deciding` | `deciding_condition` | F8 | PatchTestReport, PatchWhyReport | #11 |
| a137 | ConfigWhyReport.deduplicated | no | `deduplicated` | `deduplicated_repositories` | F7 | ConfigWhyReport |  |
| a139 | PatchWhyReport.ignored | no | `ignored` | `ignored_statements` | F8 | PatchWhyReport |  |
| a144 | Installs.packages | yes | `packages` | `items` | F3 | Installs | map keyed by identifier as given becomes an array of rows; each row carries the identity triple |
| a145 | Paths.paths, WarmedPaths.paths | yes | `paths` | `items` | F3 | Paths, WarmedPaths | #11; map from identifier to path becomes an array of rows |
| a151 | PushReport.requires_changed | no | `requires_changed` | `requires_change` | F5 | PushReport |  |
| a153 | KeyOut.shadowed, FactOut.shadowed | no | `shadowed` | `shadowed_values` | F7 | ConfigWhyReport |  |
| a156 | EnvStateReport.truncated | yes | `truncated` | `truncation` | F10a | ShellStateReport, VerboseShellState | #11 |
| a159.f7 | ConfigLayerOut.verified_by, ConfigUpgradeReport.verified_by | no | `verified_by` | `signer_identities` | F7 | ConfigUpgradeReport, ConfigWhyReport | #11 |
| a159.f8 | RuleSetOut.verified_by, RuleSetWhyOut.verified_by | no | `verified_by` | `signer_identities` | F8 | ConfigUpdateData, PatchSyncReport, PatchWhyReport | #11 |
| a163 | BinaryPinReport.exists | yes | `exists` | `present` | F10a | ShellStateReport, VerboseShellState | #11; #9: plain boolean, always emitted |
| c07b_lists_bools:x01 | LocatedPaths.paths (ocx package which) | yes | `paths` | `items` | F3 | LocatedPaths | map from identifier to path and kind becomes an array of rows |
| c07b_lists_bools:x02 | PackageDescriptions.descriptions (ocx package describe) | yes | `descriptions` | `items` | F3 | PackageDescriptions | map from identifier to description becomes an array of rows |
| c07b_lists_bools:m4 | RuleOut.reason | no | `reason` | `message` | F8 | PatchTestReport, PatchWhyReport | #11 |
| a204 | CascadeReport.aliases | yes | `aliases` | `rolling_tags` | F2 | PackageCascadeCheck, PackageCascadeRepair | #11 |
| a205 | PushReport.aliases_written | yes | `aliases_written` | `default_tags_written` | F5 | PushReport |  |
| a206 | CopyReport.cascade_tags_written, PushReport.cascade_tags_written | yes | `cascade_tags_written` | `rolling_tags_written` | F5 | CopyReport, PushReport | #11 |
| a214.f1 | ChainOut.role (value) | yes | `index` | `image_index` | F1 | InspectReport |  |
| a214.f2 | PlannedWrite.index | yes | `index` | `image_index` | F2 | PackageCascadeRepair |  |
| a219 | IntegrationAttribution.namespace, NamespaceAttribution.namespace | yes | `namespace` | `integration_key` | F1 | EnvVars, InspectReport | #11; #14: stands |
| a220 | ConfigUpdateData.policy (and ConfigUpdateDataRoot) | yes | `policy` | `refresh` | F7 | ConfigUpdateData |  |
| a221 | PlannedWrite.reasons | yes | `reasons` | `rows` | F2 | PackageCascadeRepair |  |
| a222 | About.registry, AboutRoot.registry | yes | `registry` | `default_registry` | F10b | About |  |
| a223 | ConfigTestData.registry_default | yes | `registry_default` | `default_registry` | F7 | ConfigTestData |  |
| c08_terms:x1 | DecidingOut.index | no | `index` | `position` | F8 | PatchTestReport, PatchWhyReport | #11 |
| a244 | state/config-chain/current.toml ChainLayerState.also_via | no | `also_via` | `other_paths` | WS1 | state/config-chain/current.toml |  |
| a247 | index CatalogDocument.expires and ocx_sign detached.rs reader | no | `expires` | `expires_at` | WS4 | index catalog document |  |
| a248 | state/index_catalog/<sha256>.json HighWater.expires_high_water | no | `expires_high_water` | `highest_expires_at` | WS4 | state/index_catalog/SHA256.json |  |
| a250 | state/config-chain/current.toml ChainState.format | no | `format` | `schema_version` | WS1 | state/config-chain/current.toml |  |
| a251 | RenderStampV2.home (legacy RenderStamp.home unchanged) | no | `home` | `toolchain_tree` | WS2 | state/projects/KEY/render_stamp.v2.json | #8: toolchain_tree, not toolchain_dir; legacy RenderStamp.home unchanged |
| a255 | launch record ToolchainRecord.ocx | no | `ocx` | `ocx_path` | WS3 | launch record |  |
| a259 | vendor-manifest HardlinkGroup.paths | no | `paths` | `files` | F1 | vendor-manifest.json |  |
| a261 | config-chain state ChainLayerState.pinned_path | no | `pinned_path` | `digest_pinned` | WS1 | state/config-chain/current.toml | #9: plain boolean, always emitted |
| a262 | RenderStampV2.previous_shell_dir | no | `previous_shell_dir` | `previous_render_dir_name` | WS2 | state/projects/KEY/render_stamp.v2.json |  |
| a263 | launch record ToolchainRecord.project_root | no | `project_root` | `project_dir` | WS3 | launch record |  |
| a265 | state/projects/<key>/render_stamp.v2.json and state/render_stamp.v2.json | partly | `render_stamp.v2.json` | `render_marker.json` | WS2 | state/projects/KEY/render_stamp.v2.json | file rename; a file written by v0.6.8 is discarded and rebuilt |
| a269 | RenderStampV2.shell_dir | no | `shell_dir` | `render_dir_name` | WS2 | state/projects/KEY/render_stamp.v2.json |  |
| a274 | vendor-manifest SymlinkEntry.target | no | `target` | `link_target` | F1 | vendor-manifest.json | #8: link_target, not link_target_path |
| a276 | launch record DirectRecord.unset | no | `unset` | `unset_keys` | WS3 | launch record |  |
| a278 | RenderStampV2.v (legacy RenderStamp v unchanged) | no | `v` | `schema_version` | WS2 | state/projects/KEY/render_stamp.v2.json |  |
| a279 | config-chain state ChainLayerState.verified_by | no | `verified_by` | `signer_identities` | WS1 | state/config-chain/current.toml |  |
| a280 | host capabilities state/host/capabilities.json HostCapabilityRecord.version | yes | `version` | `schema_version` | WS6 | state/host/capabilities.json |  |
| a282 | config-chain state ChainState.written_by | no | `written_by` | `ocx_version` | WS1 | state/config-chain/current.toml |  |
| s00 | error.detail slug | yes | `integration_namespace_invalid` | `integration_key_invalid` | S1 | errors | #2: errors document v2 |
| s02 | error.detail slug | yes | `tlog_binding_mismatch` | `transparency_log_binding_mismatch` | S1 | errors | #2: errors document v2 |
| s03 | error.detail slug | yes | `unsupported_tlog_entry_kind` | `unsupported_transparency_log_entry_kind` | S1 | errors | #2: errors document v2 |
| s04 | error.detail slug | yes | `digest_missing` | `pinned_identifier_missing_digest` | S1 | errors | #2: errors document v2; also covers s01 digest_missing and missing_digest |
| s06 | error.detail slug | yes | `toolchain_home_not_absolute` | `project_dir_not_absolute` | S1 | errors | #2: errors document v2 |
| s07 | error.detail slug | yes | `entrypoint_collision` | `entry_point_collision` | S1 | errors | #2: errors document v2 |
| s08 | error.detail slug | yes | `ci_file_write` | `ci_output_file_write` | S1 | errors | #2: errors document v2 |
| s09 | error.detail slug | no | `index_root_digest_mismatch` | `root_document_digest_mismatch` | S1 | errors | #2: errors document v2 |
| s10 | error.detail slug | yes | `index_root_missing_field` | `root_document_missing_field` | S1 | errors | #2: errors document v2 |
| s11 | error.detail slug | no | `index_root_not_found` | `root_document_not_found` | S1 | errors | #2: errors document v2 |
| s12 | error.detail slug | yes | `index_root_not_object` | `root_document_not_object` | S1 | errors | #2: errors document v2 |
| s13 | error.detail slug | yes | `index_root_parse` | `root_document_parse` | S1 | errors | #2: errors document v2 |
| s14 | error.detail slug | yes | `toolchain_dir_inside_global_home` | `toolchain_dir_inside_global_toolchain_tree` | S1 | errors | #2: errors document v2 |
| s16 | error.detail slug | yes | `unrecognized_interpreter` | `unrecognized_dynamic_loader` | S1 | errors | #2: errors document v2 |
| s17 | error.detail slug | yes | `ambiguous_host_leaf` | `ambiguous_host_platform_manifest` | S1 | errors | #2: errors document v2 |
| s18 | error.detail slug | yes | `no_host_leaf` | `no_host_platform_manifest` | S1 | errors | #2: errors document v2 |
| s19 | error.detail slug | yes | `dependency_pinned_to_index` | `dependency_pinned_to_image_index` | S1 | errors | #2: errors document v2 |
| s20 | error.detail slug | yes | `target_not_an_index` | `target_not_an_image_index` | S1 | errors | #2: errors document v2 |
| s21 | error.detail slug | yes | `index_named_by_digest` | `image_index_named_by_digest` | S1 | errors | #2: errors document v2 |
| s22 | error.detail slug | yes | `invalid_trust_policy` | `trust_policy_invalid` | S1 | errors | #2: errors document v2 |
| s25 | error.detail slug | yes | `missing_digest` | `pinned_identifier_missing_digest` | S1 | errors | #2: errors document v2; also covers s01 |
| s27 | error.detail slug | yes | `package_manager_serialization` | `package_serialization` | S1 | errors | #2: errors document v2 |
| s28 | error.detail slug | no | `lookup_io` | `blob_dir_io` | S1 | errors | #2: errors document v2 |
| c10_error_slugs:x00 | error.detail slug | yes | `binding_not_declared` | `binding_not_found` | S1 | errors | #2: errors document v2 |
| a242 | flag:launcher exec <pkg_root> | yes | `pkg_root (positional id)` | `package_root` | C-POS | cli.json | #6: the one released positional id renamed |
| d001 | flag:login --verify / --no-verify | yes | `--verify / --no-verify` | `--probe / --no-probe` | C-DEPR | cli.json |  |
| c11_cli_env:m01 | flag:patch push <file>  vs  flag:patch test --rules | no | `file (positional id on patch push)` | `rules` | F5 | cli.json | #6: unreleased id; the package owning the command file renames it |
| new:CleanEntry.dry_run | CleanEntry.dry_run | yes | `dry_run` | `status` | F11 | Clean | dry_run removed; status takes deleted or would_delete |
| new:PruneOutcome.dry_run | PruneOutcome.dry_run | yes | `dry_run` | `status` | F11 | PackagePrune | dry_run removed; PruneTag.status would_delete carries it |
| new:PackageCascadeRepair.dry_run | PackageCascadeRepair.dry_run | yes | `dry_run` | `status` | F2 | PackageCascadeRepair | dry_run removed; RepairEntry.status takes repaired, would_repair or unchanged |
| corr14:ConfigUpdateStatus.checked | ConfigUpdateStatus::checked | yes | `checked` | `would_update` | F7 | ConfigUpdateData | #14: --check that detected drift is a dry-run status (R5); the glossary wins (R1) |
| q01 | AnnounceReport.desc_status | yes | `desc_status` | `description_status` | F9 | AnnounceReport | ruled in phase 1 planning; same WriteStatus type and values, only the name changes |
| q02 | PushReport.annotations_written | yes | `annotations_written` | `annotations` | F5 | PushReport | ruled in phase 1 planning; a list of `{key, value}` rows, so the old name never returns with a new shape |
| q03 | DependenciesTrace.paths | yes | `paths` | `items` | F4 | DependenciesTrace | ruled in phase 1 planning; list root, each item holds `identifiers` |
| q04 | DependenciesTrace item identifier list | no | `paths` (inner list of package references) | `identifiers` | F4 | DependenciesTrace | ruled in phase 1 planning; root first; the identity lint accepts the plural on an array |
| q05 | CascadeReport.logical | yes | `logical` | `logical_identifier` | F2 | PackageCascadeCheck, PackageCascadeRepair | ruled in phase 1 planning |
| q06 | IndexFinding.stale.committed | yes | `committed` | `committed_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | ruled in phase 1 planning |
| q07 | WriteOutcome.raced.live | yes | `live` | `live_digest` | F2 | PackageCascadeCheck, PackageCascadeRepair | ruled in phase 1 planning; `raced.expected` ends `observed_digest` by row a086 |
| q08 | SlotStatus::ok | yes | `ok` | `unchanged` | F2 | PackageCascadeCheck, PackageCascadeRepair | ruled in phase 1 planning; enum value |
| q09 | RepairOutcome.outcome | yes | `outcome` | `result` | F2 | PackageCascadeCheck, PackageCascadeRepair | ruled in phase 1 planning; the value is the write outcome union |
| q10 | CleanEntry.status value of a held entry on a dry run | no | `would_delete` | `skipped_held` | F11 | Clean | ruled in phase 1 planning; `held_by` stays |
| q11 | HookStatus.enabled | yes | `enabled` (boolean) | `enabled` (enum `on`, `off`, `auto`) | F10a | ShellStateReport, VerboseShellState | ruled in phase 1 planning; a third state is an enum, ledger kind semantic |
| q12 | ShellStateReport.fingerprint_current, VerboseShellState.fingerprint_current | yes | `fingerprint_current` (boolean) | `fingerprint_current` (enum `current`, `stale`, `not_compared`) | F10a | ShellStateReport, VerboseShellState | ruled in phase 1 planning; ledger kind semantic |
| q13 | LockStatus.current | yes | `current` (boolean) | `current` (enum `current`, `stale`, `no_lock`) | F10a | StatusReport | ruled in phase 1 planning; ledger kind semantic |
| q14 | flag:index sign <dir> | no | `dir` (positional id) | `index_dir` | WS4 | cli.json | ruled in phase 1 planning; value name `INDEX_DIR`; a directory is named dir |

Rows q01 to q14 follow the 198 rows above. Phase 1 planning ruled them on 2026-12-12; the Released column was checked against the v0.6.8 baseline.

## Root versions

One row per report root of the `reports` golden (62), plus the errors document. `baseline v0.6.8` is the `schema_version` const of the root in `crates/ocx_schema/contract/baseline/reports.json`; `absent` marks a root the baseline lacks, which stays 1. `expected` is the baseline plus 1 exactly when a package renames a field or an enum value of that root (the packages named in the last column, from the root column of the consolidated table above), else the baseline. The compat gate checks that equality (`version_violations`, the `bumped` closure in `crates/ocx_sdkgen/src/compat.rs`). A root in the baseline at 2 goes to 3; `SelfSetupData`, `ShellStateReport` and `VerboseShellState` are baseline 1 and the golden already reads 2, so they stay 2.

| root | baseline v0.6.8 | expected | package |
|---|---|---|---|
| `About` | 1 | 2 | F10b (baseline 1 +1) |
| `AnnounceReport` | 1 | 2 | F9 (baseline 1 +1) |
| `AttestationReport` | 2 | 3 | F6 (baseline 2 +1) |
| `Catalog` | 1 | 1 | none |
| `CatalogPreview` | 1 | 1 | none |
| `ClaimReport` | 1 | 2 | F9 (baseline 1 +1) |
| `Clean` | 1 | 2 | F11 (baseline 1 +1) |
| `ConfigSetupData` | 1 | 2 | F7 (baseline 1 +1) |
| `ConfigTestData` | 1 | 2 | F7 (baseline 1 +1) |
| `ConfigUpdateData` | 1 | 2 | F7, F8 (baseline 1 +1) |
| `ConfigUpgradeReport` | absent | 1 | F7 (new root, absent from the v0.6.8 baseline) |
| `ConfigWhyReport` | absent | 1 | F7, F8 (new root, absent from the v0.6.8 baseline) |
| `CopyReport` | 1 | 2 | F5 (baseline 1 +1) |
| `Dependencies` | 1 | 2 | F4 (baseline 1 +1) |
| `DependenciesTrace` | 1 | 2 | F4 (baseline 1 +1; row q03) |
| `EnvVars` | 1 | 2 | F1 (baseline 1 +1) |
| `ExportReport` | absent | 1 | F9 (new root, absent from the v0.6.8 baseline) |
| `FlatDependencies` | 1 | 2 | F4 (baseline 1 +1) |
| `ImportReport` | absent | 1 | F9 (new root, absent from the v0.6.8 baseline) |
| `IndexSignReport` | absent | 1 | F9 (new root, absent from the v0.6.8 baseline) |
| `InspectReport` | 1 | 2 | F1 (baseline 1 +1) |
| `Installs` | 1 | 2 | F3 (baseline 1 +1) |
| `LocatedPaths` | 1 | 2 | F3 (baseline 1 +1) |
| `LockReport` | 1 | 2 | F4 (baseline 1 +1) |
| `LoginResult` | 1 | 1 | none |
| `LogoutResult` | 1 | 1 | none |
| `PackageCascadeCheck` | 1 | 2 | F2 (baseline 1 +1) |
| `PackageCascadeRepair` | 1 | 2 | F2 (baseline 1 +1) |
| `PackageDescriptions` | 1 | 2 | F3 (baseline 1 +1) |
| `PackagePrune` | 1 | 2 | F11 (baseline 1 +1) |
| `PackageReceipt` | 1 | 1 | none |
| `PatchFreezeReport` | 1 | 2 | F8 (baseline 1 +1) |
| `PatchPublishReport` | 1 | 2 | F5 (baseline 1 +1) |
| `PatchSyncReport` | 1 | 2 | F8 (baseline 1 +1) |
| `PatchTestReport` | 1 | 1 | none (F8 only adds names the baseline lacks) |
| `PatchWhyReport` | 1 | 2 | F8 (baseline 1 +1) |
| `Paths` | 1 | 2 | F3 (baseline 1 +1) |
| `PullDryRun` | 1 | 2 | F3 (baseline 1 +1) |
| `PushReport` | 2 | 3 | F5, F6 (baseline 2 +1) |
| `RegenerateReport` | 1 | 2 | F9 (baseline 1 +1) |
| `Removed` | 1 | 2 | F11 (baseline 1 +1) |
| `SbomListingReport` | 2 | 3 | F6 (baseline 2 +1) |
| `ScriptRunReport` | 1 | 1 | none |
| `SelfSetupData` | 1 | 2 | F7, F10b (baseline 1 +1; golden already 2) |
| `SelfUpdateData` | 1 | 2 | F10b (baseline 1 +1) |
| `ShellStateReport` | 1 | 2 | F10a (baseline 1 +1; golden already 2) |
| `SignatureReport` | 2 | 3 | F6 (baseline 2 +1) |
| `StatusReport` | 1 | 2 | F4 (baseline 1 +1) |
| `SweepReport<AttestationReport>` | 2 | 3 | F6 (baseline 2 +1) |
| `SweepReport<SignatureReport>` | 2 | 3 | F6 (baseline 2 +1) |
| `Tags` | 1 | 2 | F5 (baseline 1 +1) |
| `UpdateCheckData` | 1 | 2 | F10b (baseline 1 +1) |
| `UpdateReport` | 1 | 2 | F4 (baseline 1 +1) |
| `UpgradeReport` | 1 | 2 | F4 (baseline 1 +1) |
| `VendorReport` | absent | 1 | F1 (new root, absent from the v0.6.8 baseline) |
| `VerboseShellState` | 1 | 2 | F10a (baseline 1 +1; golden already 2) |
| `VerboseUpdateReport` | 1 | 2 | F4 (baseline 1 +1) |
| `VerboseUpgradeReport` | 1 | 2 | F4 (baseline 1 +1) |
| `VerboseVersionData` | 1 | 2 | F10b (baseline 1 +1) |
| `VerificationReport` | 2 | 3 | F6 (baseline 2 +1) |
| `VersionData` | 1 | 2 | F10b (baseline 1 +1) |
| `WarmedPaths` | 1 | 2 | F3 (baseline 1 +1) |
| errors document (`errors.json`) | 1 | 2 | S1 (the `error.detail` slug renames; correction 2) |

## Rescan result

Result of the final rescan under the agreed naming rule (Part 1 of the alignment research). Every row was settled by one agent, checked by a second against schema, code and the v0.6.8 baseline, then checked across clusters. Research only: nothing in the repository was changed.

- Planned changes: **192 rows** (130 on released names, 57 on names new in 0.7, 5 mixed). 19 of them change shape, not only a name.
- No wire change (descriptions, schema type names): 6 rows.
- Optional, low confidence, not planned: 8 rows.
- Checked and kept as they are: 198 rows.

### Owner rulings after the rescan (2026-12-11)

- **Timestamps:** `BuildInfo.timestamp` becomes `built_at` and `CommitInfo.timestamp` becomes `committed_at`. An instant ends `_at` everywhere, released or not. Both rows are planned and are no longer in the "now kept" section's intent.
- **Shared package identity on 15 more report types:** accepted. See "R7 package-identity row set" under follow-up candidates. Needs a second check during planning.
- **5 more status values and 1 manifest key:** accepted. `skipped_dry_run` to `would_copy`, `SelfSetupStatus.skipped` to `skipped_dirty`, `ConfigUpgradeStatus.offered` to `would_move`, `none` to `no_successor` on `ConfigUpgradeStatus` and `SuccessorStatus`, vendor manifest `link_mode` to `link_modes`. Needs a second check during planning.
- **Launch record tag:** `kind` becomes `type`. Unreleased private file.
- **8 low-confidence renames:** not taken. They stay in the "Optional" section as a record.

Calls made in synthesis, not by the owner: `Note.ancestor`, `Note.canonical`, `StatusReport.project` and `Note.manifest` keep their names (released, accurate, replacement term not in the glossary). The launch record keeps a flat `project_dir`; the scope-object restructure is not planned.

Columns: Released = present in the v0.6.8 baseline (a rename is a consumer break). Conf = confidence after the second check.


### Dry-run booleans (decided) (3)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| CleanEntry.dry_run | `dry_run` | `dry_run removed; status = deleted \| would_delete` | yes | medium | Decided rename: dry_run booleans become would_<verb> status values. |
| PackageCascadeRepair.dry_run | `dry_run` | `dry_run removed; RepairEntry.status = repaired \| would_repair \| unchanged` | yes | medium | Decided rename; outcomes[] empty is not a status. |
| PruneOutcome.dry_run | `dry_run` | `dry_run removed; PruneTag.status would_delete carries it` | yes | medium | Decided rename; per-tag status already says it. |

### Package identity and names (27)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| AnnounceReport.package, ClaimReport.package | `package` | `identifier` | yes | medium | Value is request.package.repository(), a registry-less path, so it is not a package identifier and fails the R7 test for `package`. The row is about the package itself, so it takes `identifier` holding the registry-qualified Packa |
| BindingChange.from | `from` | `from_pinned_identifier` | yes | medium | Siblings from_version and to_version make bare `from` read two ways, and `from` holds versions, layer references and requires headers elsewhere. Value is the lock pin (registry/repository@digest): PinnedPackageRef. The row is a bi |
| BindingChange.to | `to` | `to_pinned_identifier` | yes | medium | Symmetric with from_pinned_identifier; same type change to PinnedPackageRef. |
| BindingState.identifier | `identifier` | `pinned_identifier` | yes | medium | Always built by pin_untagged, so it is digest-pinned by contract and must read as the same key and type as BindingChange from/to_pinned_identifier (the docs say the two arrays are comparable). Key `identifier` disappears; no new i |
| CandidateOut.pinned | `pinned` | `pinned_identifier` | yes | high | `pinned` holds an identifier here, a version spec in ConfigUpdateData and a boolean in ShellStateReport; PackageInspect already spells this pinned_identifier. A candidate is a platform child, not a package row: it keeps `digest` a |
| ClaimReport.name | `name` | `(key removed; ClaimReport.package becomes identifier, see a072)` | yes | medium | root_name() returns registry/repository without tag or digest, which is exactly the claimed package's identifier, so `name` and `package` spell one concept twice. One key `identifier` (registry-qualified PackageRef) replaces both; |
| ClosureDepOut.identifier | `identifier` | `identifier + pinned_identifier + digest` | yes | medium | Package row of a resolved node. Old pinned `identifier` (PinnedPackageRef) becomes `pinned_identifier`; new `identifier` (PackageRef, advisory tag kept, digest stripped) and bare `digest` derive from it. The doc sentence 'no separ |
| ClosureEdgeOut.identifier | `identifier` | `pinned_identifier` | yes | high | ClosureEdgeOut.identifier is a PinnedPackageRef; `identifier` must stay PackageRef (R2, R7). |
| DependencyNode.identifier | `identifier` | `identifier + pinned_identifier + digest` | yes | medium | Tree node, filled from InstallInfo.identifier() (PinnedPackageRef). Same triple as ClosureDepOut; the old digest-pinned `identifier` is now `pinned_identifier`. The elements of DependenciesTrace.paths stay bare pinned strings (ret |
| DryRunEntry.package | `package` | `identifier + pinned_identifier + digest` | yes | medium | A dry-run row is a package row (its status is would_fetch/cached), not provenance, so `package` goes. Old value (strip_advisory pin) becomes `pinned_identifier`; `identifier` is the locked tool's repository without digest; `digest |
| FlatDependency.identifier | `identifier` | `identifier + pinned_identifier + digest` | yes | medium | Same shape and source as DependencyNode: built from a pinned ref. Old digest-pinned `identifier` becomes `pinned_identifier`; new `identifier` (digest stripped) and `digest` added. |
| InstallEntry.identifier | `identifier` | `identifier + pinned_identifier + digest` | yes | high | With Installs.packages becoming an items array, `identifier` is the identifier as given (the old map key); the old value (resolved pin) becomes `pinned_identifier`, and `digest` is bare. The old `identifier` changes meaning from p |
| LocatedPath.package, PathEntry.package (serde(skip) today, become the items-array identifier) | `package` | `identifier` | yes | medium | Owner-decided: map keys become `identifier` in each row of find and pull reports. Value is the identifier as given; no pin is carried today, so no pinned_identifier or digest is invented. |
| LockEntry.binding | `binding` | `name` | yes | high | Five report defs and the ocx.lock tool key say `name` for the binding's local name; LockEntry alone says `binding`, and the value is the name, not the binding (glossary: a name plus an identifier). One rename on one def. |
| PackageInspect.pinned_digest | `pinned_digest` | `digest` | yes | high | Owner-decided: the shared identity type owns `digest`, bare. It is the digest of pinned_identifier. |
| RemovedEntry.package, TagsEntry.package | `package` | `identifier` | yes | high | Both hold the package as the caller named it, the concept every other report spells `identifier`. Retype from bare string to PackageRef. |
| Resolution.pinned | `pinned` | `pinned_identifier` | yes | high | Same key and type as PackageInspect.pinned_identifier, which wraps this object. The row is the resolution walk, not a package row: no identifier or digest added (ChainOut carries the digests). |
| SelectionReport.with_names | `with_names` | `with_packages` | yes | medium | False for the value: the strings are the `--with` identifiers as typed, not names. `with_packages` follows the flag and the glossary term with no type word. Same key in the env-state wire (ocx_config Pinned); it is display-only wi |
| WarmedPath.package (serde(skip) today) | `package` | `identifier + pinned_identifier + digest` | yes | medium | The map key (report_key = pin without advisory tag) disappears with the items array. Row gets `identifier` (locked tool's repository, digest stripped), `pinned_identifier` (the old key value) and bare `digest`. The skipped `packag |
| EnvEntry.package, NamespaceAttribution.package, PruneOutcome.package, RefusedEntry.package, SbomEntry.package | `package` | `EnvEntry.package, NamespaceAttribution.package keep package; PruneOutcome.package, RefusedEntry.package, SbomEntry.package become identifier` | partly | medium | `package` stays only where it names the declaring package as provenance. Where the row is about the package itself (prune target, refused candidate, SBOM subject) the concept is `identifier`, as in AttestationReport/SignatureRepor |
| PatchPublishReport.reference, PatchSourceOut.reference, UpdateLayerOut.reference | `reference` | `PatchPublishReport.reference, UpdateLayerOut.reference keep reference; PatchSourceOut.reference becomes source` | partly | medium | Value is an OCI reference to a document (config or patch rule set), not a package, so glossary 'identifier' (names a package) does not fit; `reference` is the OCI word and collides with no sibling. ConfigLayerOut and ConfigTestLay |
| PatchTestReport.unannotated, PatchWhyReport.unannotated | `unannotated` | `unannotated_bases` | no | high | R4: a list is a plural noun; `unannotated` is an adjective. Values are base package identifiers (the report's `base` concept), so the plural noun is bases. Unreleased, so R1-R5 apply freely. |
| SupersededBase.successor | `successor` | `successor_source` | no | medium | ConfigUpdateData.successor is an object (SuccessorOut), this one a string: same name, two value types. The string is what SuccessorOut calls `source`, so it takes that word with the thing prefix. ConfigUpdateData.successor stays t |
| VendorPackage.identifier (vendor manifest.json) | `identifier` | `identifier + pinned_identifier + digest` | no | medium | The manifest row holds the pinned identifier under `identifier` while VendoredPackageRow will hold the digest-stripped form there: same package row, same three keys. Manifest is new in 0.7.0, so no on-disk state to migrate. |
| VendoredPackageRow.identifier | `identifier` | `identifier + pinned_identifier + digest` | no | medium | Today `identifier` is the node's pinned form and `digest` its digest. Adopt the triple: old identifier value becomes `pinned_identifier`, `identifier` is the digest-stripped form, `digest` stays. Unreleased, free. VendorPackage in |
| ocx_launch DeferredRecord.identifier | `identifier` | `pinned_identifier` | no | medium | Same pinned-identifier concept as PackageRow.identifier (x08); value is the one pinned package the deferred launcher installs. Unreleased. |
| ocx_launch launch record PackageRow.identifier, DependencyRow.identifier | `identifier` | `PackageRow.pinned_identifier and DependencyRow.pinned_identifier` | no | low | One concept in one launch record; DependencyRow is not the published metadata type. |

### from / to / source / target (13)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| AliasState.source, SlotRow.source | `source` | `source_version` | yes | medium | Here `source` holds a version, while elsewhere it holds a reference string, an enum or an object, so the bare word reads two ways. `source_version` matches the sibling `source_digest` in AliasState and is one name for one concept  |
| AppliedReport.source | `source` | `origin` | yes | medium | `source` is a string reference in six defs, an object in EnvEntry and an enum here, so it breaks R2. The field's own description already says origin. The enum type `SourceReport` should follow to `OriginReport`. |
| BuildInfo.target | `target` | `target_triple` | yes | medium | Bare `target` is a resolved OCI reference in CopyReport.target but a Rust target triple here, so it reads two ways. `target_triple` is the exact, stable word for the value. |
| ConfigUpdateData.pinned | `pinned` | `pinned_version` | yes | high | `pinned` is a boolean in ShellStateReport and a pinned package reference in CandidateOut/Resolution (those become `pinned_identifier` under R7), so the string version spec breaks R2. `pinned_version` is already the field name in t |
| PatchWhyEntry.variable | `variable` | `key` | yes | high | The environment variable name is `key` in seven other defs and in the published package metadata Var.key (R11); `variable` is the only outlier, so it breaks R2. `AppliedReport.key` stays. |
| DroppedPolicyOut.from, ShadowedOut.from | `from` | `set_by` | no | medium | These `from` fields mean provenance (the layer reference, tier name or compiled-in default that set the value), not a before/after transition, so the bare word reads two ways. One role name `set_by` covers all six provenance field |
| DroppedPolicyOut.scope | `scope` | `key` | no | high | The value is a dropped config key such as `trust.policy`, not a scope; `scope` is a ScopeId elsewhere. `key` is what KeyOut and IgnoredKey call a config key. |
| IgnoredOut.from | `from` | `tier` | no | medium | The value is always a config tier (or the `OCX_PATCHES` env statement), and `tier` already names the config tier that set a value in the released HookStatus and Reason, and in the library's IgnoredPatchStatement. |
| KeyOut.from, FactOut.from | `from` | `set_by` | no | medium | Provenance: the layer reference, tier name or `compiled-in default` that decided the key or fact; `layer` would be false for tiers. Same name as the other provenance fields (a100, a212). |
| PatchFreezeReport.format_version | `format_version` | `snapshot_version` | no | medium | A document's format version is `schema_version` everywhere (config-chain `format` is becoming it), but the report root already owns `schema_version`, so a sibling collision forces one word. `format_version` is the published index- |
| PatchSourceOut.from | `from` | `set_by` | no | medium | The layer or tier that names the rule source is the same provenance concept as the other five fields; `named_by` would add a second role word for the same idea. |
| PatchSourceOut.reference | `reference` | `source` | no | medium | The same rule source reference is `source` in RuleSetOut and RuleSetWhyOut, so one concept has two names. It is a source that may be several forms, so it takes no type word. |
| SupersededBase.successor (PushReport.superseded_bases) | `successor` | `successor_source` | no | medium | R3: no type word on a multi-form reference; a059 already says successor_source. |

### Digests and signatures (10)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| AliasState.diverged.digest | `digest` | `observed_digest` | yes | medium | Verified in code: it is the gather-time alias digest (observation.tags.get(alias).digest), the same value as IndexFinding.live, PlannedWrite.observed_digest and WriteOutcome.expected. One name for it everywhere is observed_digest; |
| AliasState.not_an_index.digest | `digest` | `observed_digest` | yes | medium | Same field and value as AliasState.diverged.digest (the digest the tag resolves to at gather); the two variants of one def must not spell it differently, and a bare `digest` there is the manifest digest of the alias, the same conc |
| AttestationReport.bundle_digest (also AttestationReportRoot) | `bundle_digest` | `payload_digest` | yes | high | Code (attestation.rs:83) fills it from the leg's `payload_digest`, the same value SignatureLegReport already calls `payload_digest`. On an unsigned attach it is the raw SBOM, not a bundle, and `bundle` is the glossary's build-outp |
| IndexFinding.stale.live (WriteOutcome.raced.live stays, see x03b) | `live` | `observed_digest` | yes | medium | IndexFinding.live is the gather-time alias digest (graph.rs:620), the same value as AliasState.digest and PlannedWrite.observed_digest, so it takes observed_digest. WriteOutcome.live is different: apply re-reads the alias just bef |
| PlannedWrite.copy_of | `copy_of` | `source_digest` | yes | medium | Same value as AliasState.diverged.source_digest: both are `owner.digest`, the digest of the one build whose own index the alias is or will be a copy of (graph.rs whole_owner). `source_digest` carries a type word because bare `sour |
| PruneIndexReport.root_sha256 | `root_sha256` | `root_digest` | yes | medium | Type is the generic Digest (`sha256:<hex>`); the name spells the algorithm where the glossary term and every other digest field say digest. Bare `root` would mean the root document, so the type word is needed here. |
| SignatureEntry.rekor_log_index | `rekor_log_index` | `transparency_log_index` | yes | high | Confirmed one concept: the Rekor log index (uint64) of a signature's transparency record, spelled transparency_log_index in the released AttestationReport and SignatureReport. Majority and released spelling wins; the tool-neutral  |
| SignatureLegReport.format | `format` | `signature_format` | yes | high | The same @SignatureFormat is `signature_format` in SignatureEntry and the flag is `--signature-format`. Bare `format` also collides with `--format` (the output format). |
| WriteOutcome.raced.expected (SlotRow.expected stays, see x03a) | `expected` | `observed_digest` | yes | medium | WriteOutcome.expected is the plan's gather-time alias digest (apply.rs:292 copies write.observed_digest), so it is the same value as PlannedWrite.observed_digest. SlotRow.expected is another thing, the leaf digest the fold wants,  |
| IndexSignReport.tlog_index (also IndexSignReportRoot) | `tlog_index` | `transparency_log_index` | no | high | Same concept and type as the released transparency_log_index fields; unreleased, so it simply adopts that spelling. `tlog` is an abbreviation no other report uses. |

### Status and message fields (17)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| AttestationReportSweptTag.kind, SignatureReportSweptTag.kind, SignedPlatformReport.kind | `kind` | `kind (ErrorCategory, present on a failed row) + detail (error.detail slug, optional) + message` | yes | medium | The field holds the error.detail slug, else the error.kind category: two value types in one name, and `kind` means the category in the error document. Split it to mirror the error document next to the existing `message`. Meaning o |
| CapabilityCheckEntry.detail, HandoffFailure.detail, SkippedReason.detail | `detail` | `message` | yes | high | `detail` is the stable slug (error.detail, RuleSetOut.detail, and RefusedEntry.reason_kind after its rename); these three hold prose, so one name has two meanings. None of the three defs has a message sibling. |
| CopiedPlatformRow.disposition | `disposition` | `status` | yes | high | Per-row outcome enum spelled `status` everywhere else. Values added/unchanged/replaced/kept_not_in_source already fit R5; CopiedPlatformRow has no `status`. Only use of `disposition` in any report. |
| CopyReport.description (enum DescriptionOutcome) vs PackageDescription.description (string) | `description` | `description_status` | yes | medium | One name holds two value types in reports.json: an enum on CopyReport and a string annotation on PackageDescription. The enum is a per-row outcome (copied, absent, skipped_dry_run) of one part of the copy, not a description. CopyR |
| LockStatus.error, SignatureLegReport.error | `error` | `message` | yes | high | `error` is the object key of the error document (ErrorBody) and a string here, so the same name holds two value types. Failure prose is `message` (SignedPlatformReport, WriteOutcome). Neither def has a message already; LockStatus  |
| Note::EnvStateTruncated.truncated | `truncated` | `truncation` | yes | high | `truncated` is an object (TruncationReport) here and on EnvStateReport but a boolean on RunSummary, one name with two types. The boolean is the natural adjective (R4), so the object takes the noun `truncation`, matching its type.  |
| Note::PathsDefect.defect | `defect` | `message` | yes | high | Holds prose ('rendered for a human') and sits beside two other Note variants whose prose is detail, which becomes message too. Variant paths_defect already says it is a defect, so `message` loses nothing. Variant has no other mess |
| Note::ProjectUnresolved.detail, Note::ToolchainManifestUnparsed.detail | `detail` | `message` | yes | high | Prose rendered for a human, while `detail` is the stable slug elsewhere. Neither variant has a message already. |
| PruneTag.action | `action` | `status` | yes | high | Per-row outcome enum is `status` in every other report; `action` is the only spelling of that concept here, and PruneTag has no `status` already. Values (deleted, absent, would_delete, kept, refused, not_attempted) already follow  |
| RefusedEntry.reason_kind | `reason_kind` | `detail` | yes | high | The value is the error.detail slug (crate::exit::detail_slug(kind_detail(..))), so it is `detail`, exactly as RuleSetOut.detail. RefusedEntry then reads package, message, detail like an error document. |
| ConfigUpdateData.chain_unusable | `chain_unusable` | `message` | no | medium | Unreleased string of failure prose, named like a boolean flag. Same pattern as DependenciesTrace.message ('Why no path was found; present only when paths is empty'). ConfigUpdateData has no other message. |
| ConfigUpgradeReport, IgnoredKey, LegacyRefreshOut, ManagedConfigEntry, RefusedEntry, RuleOut, RuleSetOut, SuccessorOut .reason | `reason` | `message` | partly | high | In these 8 defs `reason` is prose, while it is an enum or slug in PruneTag, SkippedBinding, Note, WriteOutcome. Prose is `message`. No def has a message already. RefusedEntry loses `reason` entirely (reason_kind becomes detail), s |
| ConfigWhyReport.fallback, PatchWhyReport.fallback | `fallback` | `message` | no | medium | Unreleased string of prose that reads like the fallback target. Same value as ConfigUpdateData.chain_unusable (ChainUnusable::to_string). Prose is `message`; neither report has one. |
| ProfileEntry.outcome, RuleOut.outcome, SessionPathEntry.outcome | `outcome` | `status` | partly | high | Per-row outcome enum is `status`. `outcome` stays only where the value is the WriteOutcome union object (RepairOutcome.outcome), so the two names never share a value type. None of the three defs has a status already. |
| RuleOut.mark, UnsupportedRuleOut.mark | `mark` | `RuleOut.mark, UnsupportedRuleOut.mark -> detail` | no | medium | R5 slug is detail; matches c07b m5 and RuleSetOut.detail; keeps RuleOut.reason->message free of a slug. |
| UpdateLayerOut.blocked | `blocked` | `message` | no | medium | `blocked` is a boolean on ConfigUpdateData and a string here, so one name holds two types (R2). The value is the refusal prose from the `requires` gate, so it is `message`. UpdateLayerOut has no other message; ConfigUpdateData.blo |
| UpdateLayerOut.drift | `drift` | `status` | no | high | `drift` is a boolean on released ConfigUpdateData and an enum here (R2); the enum is the per-row outcome (unchanged, moved, unreachable, not_found, new), so `status`. The boolean is renamed `drifted` in c07b (a162), which removes  |

### Status values (19)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| BootstrapStatus::already_present | `already_present` | `unchanged` | yes | high | Requested ocx already installed: nothing to do. After: unchanged, pulled, would_pull. Internal ocx_setup enum follows. |
| ConfigUpdateStatus::already_current | `already_current` | `unchanged` | yes | medium | This is the verdict of a registry probe and mirrors `ocx self update --check`, whose released value is `up_to_date` (SelfUpdateStatus); `unchanged` would blur with `checked` under --check. After: not_configured, up_to_date, update |
| CopyStatus::planned | `planned` | `would_copy` | yes | high | A dry run is a `would_<verb>` status value. After: copied, would_copy. Update CopyReport.status description and package.rs/package_copy.rs help text. |
| ListingStatus::success | `success` | `succeeded` | yes | medium | Run-level verdict, not a per-row verb outcome, so `succeeded` (a participle `listed` would also be true under partial_failure). After: succeeded, partial_failure. |
| ManagedConfigStatusKind::already_adopted | `already_adopted` | `unchanged` | yes | high | Snapshot already adopted and current is the nothing-to-do outcome. After: not_configured, unchanged, adopted, refreshed, refresh_unavailable, cleared, skipped_dirty, would_adopt, would_refresh. |
| ManagedConfigStatusKind::dirty | `dirty` | `skipped_dirty` | yes | high | Same outcome (managed block carried user edits, left untouched) is already `skipped_dirty` in ProfileOutcomeKind; `dirty` is also a boolean elsewhere. See a170 for the full value list after rename. |
| ProfileOutcomeKind::completed, SelfSetupStatus::completed | `completed` | `written` | yes | medium | Single verb (write the managed block, shims or profiles); participle `written` matches SessionPathOutcomeKind.written in the same report. ProfileOutcomeKind after: written, unchanged, skipped_dirty, skipped_unwritable. SelfSetupSt |
| ProfileOutcomeKind::no_op, SelfSetupStatus::no_op | `no_op` | `unchanged` | yes | high | Nothing-to-do spelled `no_op` vs `unchanged` in SessionPathOutcomeKind next to it. ProfileOutcomeKind after: written, unchanged, skipped_dirty, skipped_unwritable. SelfSetupStatus after: written, unchanged, skipped. |
| PullStatus::cached | `cached` | `unchanged` | yes | medium | Dry-run preview row where a real pull would do nothing; `path` still tells it is in the store. After: unchanged, would_pull. |
| PullStatus::would_fetch | `would_fetch` | `would_pull` | yes | high | Verb is `pull`; BootstrapStatus already says `would_pull` for the same command. After: unchanged (a174), would_pull. |
| RemovedStatus::absent, PruneAction::absent | `absent` | `unchanged` | yes | medium | Both mean the target was already gone, so nothing to do; R5 spells that `unchanged`. RemovedStatus after: removed, purged, unchanged. PruneAction after: deleted, unchanged, would_delete, kept, refused, not_attempted (`kept` stays  |
| SelfUpdateStatus::up_to_date (SelfUpdateData.status, UpdateCheckData.status) | `up_to_date` | `unchanged` | yes | medium | Verdict of a version check, paired with `update_available`; `unchanged` would read oddly there. Sets the name ConfigUpdateStatus joins (a171). SkipReason.up_to_date (a reason) also stays. After: up_to_date, skipped, update_availab |
| SweptStatus::completed (AttestationReportSweptTag.status, SignatureReportSweptTag.status, SignedPlatformReport.status) | `completed` | `succeeded` | yes | high | The enum spans two verbs (sign and attest, "one vocabulary for both verbs"), so R5 says `succeeded`/`failed`. After: succeeded, skipped, covered, failed. Same enum is reused for push's inline per-platform signing. |
| CleanKind::launchers | `launchers` | `launcher` | no | high | Kind values are singular nouns for the resource (object, temp, consent); `launcher` is the glossary term. Unreleased. After: object, temp, consent, launcher. |
| ConfigUpgradeStatus::not_moved | `not_moved` | `unchanged` | no | high | `--revert` with no recorded move is the nothing-to-do outcome. After: moved, offered, none, blocked, unreadable, reverted, unchanged. Unreleased. |
| ExportPlatformWord::present, ImportPlatformWord::present | `present` | `unchanged` | no | high | The directory or home already held it: nothing to do. Export after: written, unchanged. Import after: materialized, unchanged. Unreleased. |
| ImportedTag.status (TagStatus::conflict) | `conflict` | `skipped_conflict` | no | medium | Pin kept, nothing applied, import exits 0: R5's `skipped_<reason>` form with the reason kept. After: added, unchanged, replaced, skipped_conflict. Alternative `refused` would drop the reason. |
| LayerDrift::new | `new` | `added` | no | high | Disposition and TagStatus already spell 'was not there before' as `added`. After: unchanged, moved, unreachable, not_found, added. |
| LegacyRefreshStatus::ok | `ok` | `refreshed` | no | high | Single verb (legacy refresh), so the participle; the code already maps it from LegacyRefresh::Refreshed. Same final as a195. After: refreshed, failed. |

### Counts (24)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| BlobSummary.mounted, LayerCounts.mounted | `mounted` | `mounted_count` | yes | high | Same meaning and type in both objects, so one name in both. |
| BlobSummary.present | `present` | `present_count` | yes | high | Integer here, but boolean in LockStatus.present and WatchMember.present: one name, two types. present_count is a different key from the booleans. |
| BlobSummary.uploaded, LayerCounts.uploaded | `uploaded` | `uploaded_count` | yes | high | Same meaning and type in both objects, so one name in both. |
| CopyReport.blobs | `blobs` | `blob_counts` | yes | high | The value is a BlobSummary object grouping counts, so it takes <noun>_counts. Distinct from ExportReport.blob_count (an integer), so no R2 clash. |
| CopyReport.referrers_copied | `referrers_copied` | `copied_referrer_count` | yes | high | usize of referrer manifests carried over. Modifier, then singular noun, then _count: the order every existing _count field uses. ExportedPackageRow.referrer_count is the export-side sibling and stays bare. |
| CopyReport.sidecars_copied | `sidecars_copied` | `copied_sidecar_count` | yes | high | usize of sidecar tags carried over; the copied modifier also separates it from the sidecar_conflicts list beside it. |
| EnvStateReport.replay | `replay` | `replay_counts` | yes | high | The value is a ReplayCounts object grouping counts, so it takes <noun>_counts. Its inner env_count and launch_identity_count already follow the field-level rule and set the precedent. |
| ExtraCaCertsEntry.certificates | `certificates` | `certificate_count` | yes | high | Optional usize 'how many certificates the resolved value holds'; plural noun reads as a list, so it needs _count. No other bare `certificates` field exists. |
| LayerCounts.verified | `verified` | `verified_count` | yes | medium | Overturns the present_count hint. This counts LayerRef::Digest layers confirmed by HEAD, a different outcome from BlobSummary.present (an uploaded layer the registry already held also counts as uploaded). The plain table prints ve |
| ListingSummary.refused | `refused` | `refused_count` | yes | high | Integer here, but SbomListingReport.refused is a list of RefusedEntry: one name, two types. The object it sits in is candidate_counts, so the noun is already supplied and refused_candidate_count only repeats it. |
| ListingSummary.total | `total` | `total_count` | yes | high | usize equal to attestations.len() + refused.len(). Beside verified_count, unverified_count and refused_count, total_count reads as the sum of the other three. |
| ListingSummary.unverified | `unverified` | `unverified_count` | yes | high | usize of documents no signature was checked for. Bare `unverified` is not used elsewhere, and the suffix keeps it parallel to verified_count and refused_count. |
| ListingSummary.verified | `verified` | `verified_count` | yes | high | Integer here, but boolean in SbomEntry.verified and WriteOutcome.verified: one name, two types. verified_count is a different key and reads as the count of verified rows. |
| PatchFreezeReport.companions | `companions` | `companion_count` | yes | high | Integer here, but PatchTestReport.companions is a list of identifiers: one name, two value types. companion_count settles both the R2 clash and the missing suffix. |
| PatchFreezeReport.descriptors | `descriptors` | `descriptor_count` | yes | high | Integer counting descriptor blobs pinned; the plural noun reads as a list. No `patch_` word: the report is already patch-scoped and R3 adds no qualifier unless the bare word collides. |
| PatchPublishReport.rules | `rules` | `rule_count` | yes | high | Integer here, but PatchTestReport.rules and RuleSetWhyOut.rules are lists of RuleOut: one name, two types. |
| PatchSyncReport.bases_checked | `bases_checked` | `checked_base_count` | yes | high | The global root is counted too, so `package` is false; matches c06 concept table. |
| PatchSyncReport.companions_installed | `companions_installed` | `installed_companion_count` | yes | high | usize of companions installed or re-installed; same word order as the other participle counts. Keeps the released words and adds _count. |
| PatchSyncReport.descriptors_updated | `descriptors_updated` | `updated_descriptor_count` | yes | high | usize of descriptor blobs whose upstream digest advanced; modifier, singular noun, _count. |
| PruneSelection.keep_builds | `keep_builds` | `keep_build_count` | yes | medium | u32 retention limit 'keep the newest this many builds' is an integer count and must end _count. The flag --keep-builds is a separate R9 name and stays; the report spelling then differs from the flag. |
| PushReport.layers | `layers` | `layer_counts` | yes | high | LayerCounts object here, while PackageInspect.layers is a list of Layer: one name, two types. layer_counts fixes the clash and the R4 object rule. |
| RegenerateEntry.roots | `roots` | `root_document_count` | yes | high | Counts root documents, a glossary term. Bare `root` means chain root, package root or trust root, and ConfigWhyReport.root and ScopeReport.root are strings, so the glossary word is the true name. |
| SbomListingReport.summary (type ListingSummary) | `summary` | `candidate_counts (total_count, verified_count, unverified_count, refused_count); status and verification move to the SbomListingReport root` | yes | medium | The object groups counts, so R4 asks for <noun>_counts. `summary` also names a second shape on SbomEntry.summary (SbomSummaryOut) in the same document, and a `_counts` object must not hold status or verification. Fallback if the o |
| VendorReport.tool_count | `tool_count` | `launcher_count` | no | high | The value is manifest.vendor.launchers.len(), so the counted thing is a launcher; `tool` names a different thing (a binding). The field is unreleased, so R1 applies freely. |

### Paths (7)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| About.home, AboutRoot.home, EnvStateReport.home | `home` | `ocx_home` | yes | medium | One concept (the OCX home) is spelled `home` here and `ocx_home` in ShellStateReport and VerboseShellState, all released, so R2 forces one name. `ocx_home` is the glossary term, and bare `home` also reads as the user home director |
| EnvStateReport.relaxing_policy values and Note.names (variant relaxing_policy): the list value `home` | `home` | `ocx_home` | yes | medium | The list holds report field names plus `home` (shell_state.rs:1648, 1735; test line 3940). Once EnvStateReport.home becomes ocx_home (a033), the list would name a key that no longer exists. The carrier's own `home` key (ocx_config |
| ScopeReport.root (variant project) | `root` | `project_dir` | yes | high | Same concept as SelectionReport.project_dir (the project directory as the state recorded it) and ShellStateReport.project_dir, spelled `root`. Bare `root` also means a root document in ConfigWhyReport. The report maps the internal |
| SelfSetupData.shims | `shims` | `env_files` | yes | high | The values are the env files `ocx self setup` writes (glossary env file), but glossary `shim` is the launcher of a deferred package, so `shims` is false for the value. The bare noun is the glossary term; no type word is added. |
| ShellStateReport.toolchain_home, VerboseShellState.toolchain_home | `toolchain_home` | `toolchain_tree` | yes | medium | Glossary `toolchain tree` lists `toolchain home` as an avoid form, so this released name is banned. The bare glossary term is enough: it already means a directory and nothing in the object collides. Its description must also chang |
| ExportReport.output_dir | `output_dir` | `output_path` | no | high | Unreleased and false for part of its values: under `--archive` it is a file, not a directory. `path` is the widest word that stays true. |
| VendorReport.output_dir | `output_dir` | `output_path` | no | low | Same concept as ExportReport.output_path (the `--output` destination, IC-12) and unreleased, so one name; `path` is true for both. Keeping `output_dir` here is defensible because vendor output is only ever a directory, but that le |

### Lists, objects and booleans (13)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| BinaryPinReport.exists | `exists` | `present` | yes | high | Same concept (the file is on disk) is `present` in WatchMember and LockStatus and is `exists` here, both released. One concept, one name: the minority spelling moves. |
| EnvStateReport.truncated | `truncated` | `truncation` | yes | high | Both released. `truncated` is a boolean in RunSummary (an adjective, correct) and an enum string (inherited_dropped, all_applied_dropped, payload_dropped) here and in Note: an R2 break. The two enum sites move; the boolean keeps i |
| Installs.packages | `packages (map keyed by identifier as given)` | `items (array of rows)` | yes | high | Decided: keyed map becomes an `items` array (the established list key in Catalog, Removed, Tags, LockReport). Row keys: `identifier` (as requested, the former map key), `pinned_identifier` and `digest` (R7, from the old entry.iden |
| LocatedPaths.paths (ocx package which) | `paths (map identifier to {path, kind})` | `items (array of rows)` | yes | high | Same decided map-to-array change as a144 and a145; the input missed it. Row keys: `identifier` (as given), `path`, `kind`. |
| PackageDescriptions.descriptions (ocx package describe) | `descriptions (map identifier to PackageDescription)` | `items (array of rows)` | yes | high | Decided for the describe report; the input missed it. Row keys: `identifier`, `published`, `title`, `description`, `keywords`. |
| Paths.paths, WarmedPaths.paths | `paths (map identifier to path)` | `items (array of rows)` | yes | high | Decided. Paths rows: `identifier` (as given), `path`. WarmedPaths rows: `identifier` (pulled identifier), `path`, `kind`. `path` stays: widest true word, matches LocatedPath and WarmedPath, and no sibling collides. |
| ConfigLayerOut.verified_by, ConfigUpgradeReport.verified_by, RuleSetOut.verified_by, RuleSetWhyOut.verified_by | `verified_by` | `signer_identities` | no | medium | Glossary 'signer identity'; same name as config-chain state (a279, c09 m2). |
| ConfigWhyReport.deduplicated | `deduplicated` | `deduplicated_repositories` | no | medium | Unreleased. A list must be a plural noun, and a bare participle does not name the rows; each row is a repository with its one digest and the paths that reached it. |
| KeyOut.shadowed, FactOut.shadowed | `shadowed` | `shadowed_values` | no | high | Unreleased lists collide with released boolean SbomEntry.shadowed (R2). The unreleased side moves: both lists hold ShadowedOut rows {value, from}, so a plural noun fits. |
| PatchWhyReport.ignored | `ignored` | `ignored_statements` | no | medium | ignored_keys is already [IgnoredKey] on ConfigTestData; avoids a one-name-two-types clash. |
| PushReport.requires_changed | `requires_changed` | `requires_change` | no | medium | Unreleased. A participle reads as a boolean under R4, but the value is an object {from, to} describing the change of the requires header; the noun names the thing. |
| RuleOut.deciding | `deciding` | `deciding_condition` | no | medium | Unreleased. A bare participle on an object reads as a boolean under R4 and does not say what the thing is; the value is the condition (list, index) that decided the rule. |
| RuleOut.reason | `reason` | `message` | no | medium | Unreleased; field doc says 'Free text for people; carries no promise'. R5: reason is an enum of reasons, prose is message. The sibling `mark` is the stable slug. |

### Glossary terms (10)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| About.registry, AboutRoot.registry | `registry` | `default_registry` | yes | high | Glossary term is 'default registry' and the description says 'default registry a bare identifier resolves against'; bare registry means the credential or catalog registry in LoginResult, CatalogPreviewEntry and others, and PolicyR |
| CascadeReport.aliases | `aliases` | `rolling_tags` | yes | medium | The keys are rolling tags (AliasTag, e.g. 3.28, 3, latest); the glossary avoids the 'alias tag' / 'rolling alias' / 'cascade alias' family and the same concept is spelled cascade_tags_written elsewhere. Bare 'aliases' is not itsel |
| ChainOut.role (value), PlannedWrite.index | `index` | `image_index` | yes | high | Glossary 'index' is the catalog (PruneOutcome.index) and 'image index' is the OCI manifest list; PlannedWrite.index (an ImageIndex document) and the ChainOut.role value 'index' both mean the latter, and bare index is also an integ |
| ConfigTestData.registry_default | `registry_default` | `default_registry` | yes | high | Same default-registry concept, spelled in reverse word order. It echoes the authored [registry] default, a nested key, so the flat report field takes the glossary word order used by About and PolicyReport. |
| ConfigUpdateData.policy (and ConfigUpdateDataRoot) | `policy` | `refresh` | yes | medium | policy is a string here and the @PolicyReport object in EnvStateReport, and trust policy is another concept, so one name holds two value types; the code type is RefreshPolicy. The authored key is [managed] refresh, but echoing it  |
| CopyReport.cascade_tags_written, PushReport.cascade_tags_written | `cascade_tags_written` | `rolling_tags_written` | yes | medium | Its own description says 'Rolling tags written'; the glossary term is rolling tag, and with CascadeReport.aliases becoming rolling_tags the concept ends with one spelling. Not a glossary avoid form, so this is only justified by R2 |
| IntegrationAttribution.namespace, NamespaceAttribution.namespace | `namespace` | `integration_key` | yes | high | The glossary term is 'integration key' (avoids 'integration namespace') and reserves bare 'namespace' for the repository path prefix, which other reports (announce, claim, prune) use in that sense; the field is false under that te |
| PlannedWrite.reasons | `reasons` | `rows` | yes | medium | R5 says reason(s) is an enum of reasons; this holds SlotRow objects, the same type CascadeReport.rows holds, so one concept gets one name. 'rows' is a subset of the report's rows, and the description says which ones justify the wr |
| PushReport.aliases_written | `aliases_written` | `default_tags_written` | yes | medium | Holds the un-prefixed tags --default writes: the default variant's track (versioning.mdx 'default variant's tags carry no prefix'), bare 1.2.3 included, which is not rolling. The cascade code calls rolling tags 'aliases' (AliasTag |
| DecidingOut.index | `index` | `position` | no | high | Bare index holds an integer here, an OCI image index object in PlannedWrite and a catalog object in PruneOutcome; one name must not hold two value types. position is the zero-based place in the list named by list. |

### State and manifest files OCX writes (18)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| host capabilities state/host/capabilities.json HostCapabilityRecord.version | `version` | `schema_version` | yes | medium | Released, but the name breaks R2: `version` holds a package version string in 14 report fields and a record-format integer here. A rename is free: the record is `deny_unknown_fields`, fail-open and 1 h TTL, so an old file is a cle |
| RenderStampV2.home (legacy RenderStamp.home unchanged) | `home` | `toolchain_tree` | no | high | The value is the toolchain tree root (`home.root()`), while bare `home` means the OCX home in About, AboutRoot and EnvStateReport. `toolchain tree` is the glossary term; `toolchain home` and `toolchain directory` are avoid forms,  |
| RenderStampV2.previous_shell_dir | `previous_shell_dir` | `previous_render_dir_name` | no | medium | The value is a bare directory name (`default-<hex>`, `default`, or empty), not a path, so `_dir` alone is false. The docs call it the render directory. Same word set as `render_dir_name`. Unreleased stamp. |
| RenderStampV2.shell_dir | `shell_dir` | `render_dir_name` | no | medium | The doc comment says the value is the name of the directory under `shells/`, not a path, so `_dir` alone is false; `name` is the true type word. The docs call these render directories. Read by the prompt gate and by `ocx clean` to |
| RenderStampV2.v (legacy RenderStamp v unchanged) | `v` | `schema_version` | no | high | New file, so it follows `schema_version` used by launch records, vendor manifest and the chain pointer. The legacy v1 stamp stays `v`: released and read-only. Costs one re-render on a dev host. |
| config-chain state ChainLayerState.pinned_path | `pinned_path` | `digest_pinned` | no | medium | A bool beside `first_path: Vec<String>` reads as a path value, and R4 wants an adjective. The meaning is that every determining edge from the seed is digest-pinned; `pinned_by` is a different thing (a version pin). Loader gates re |
| config-chain state ChainLayerState.verified_by | `verified_by` | `signer_identities` | no | medium | A list must be a plural noun, and the chain state writes the same concept as ConfigLayerOut.verified_by, so both take one name. `signers` would clash with IndexSignReport.signer (a mechanism string). The tail of the key (Option) i |
| config-chain state ChainState.written_by | `written_by` | `ocx_version` | no | high | The value is a version string, and VendorReport.ocx_version already names the same concept (the ocx that wrote the output). Diagnostics only; a dev pointer without it reads as torn and the chain is re-resolved. |
| index CatalogDocument.expires and ocx_sign detached.rs reader | `expires` | `expires_at` | no | high | An instant ends `_at`; IndexSignReport already writes `expires_at`. The signer, `index_sign` and both readers in `wire.rs` and `detached.rs` change together. New since v0.6.8, so no file on disk is bound to it. |
| launch record DirectRecord.unset | `unset` | `unset_keys` | no | medium | A list is a plural noun (R4); `unset` is a verb. Its siblings in the record validation errors are called keys. The launcher reads it, so the shim blobs are rebuilt together with the `project_dir` change; vendor directories from de |
| launch record ToolchainRecord.ocx | `ocx` | `ocx_path` | no | medium | No report or sibling field is called `ocx`, so the bare word reads one way: the ocx the trampoline starts. R3 adds a type word only on a collision. Env twin `OCX_BINARY_PIN` is unaffected. |
| launch record ToolchainRecord.project_root | `project_root` | `project_dir` | no | high | Owner-decided simple rename. The scope-object restructure of the launch record is an idea only, not planned. |
| state/config-chain/current.toml ChainLayerState.also_via | `also_via` | `other_paths` | no | medium | A list must be a plural noun (R4); `also_via` is a preposition phrase. It holds every non-first route, and `first_path` is its sibling. Unreleased; a dev-build pointer without the new key reads as torn and the chain is re-resolved |
| state/config-chain/current.toml ChainState.format | `format` | `schema_version` | no | high | `format` is an integer here and a signature-format enum in the reports; `schema_version` is already the version key of launch and vendor records. An old pointer without the key reads as torn, so a dev host re-resolves its chain. |
| state/index_catalog/<sha256>.json HighWater.expires_high_water | `expires_high_water` | `highest_expires_at` | no | medium | It holds an instant, so it ends `_at`, and it is the highest `expires_at` verified. Existing files fail to parse; the reader logs a notice and the rollback bound restarts from the next verified catalog (read-side fail-open), so on |
| state/projects/<key>/render_stamp.v2.json and state/render_stamp.v2.json | `render_stamp.v2.json` | `render_marker.json` | partly | medium | Glossary lists `render stamp` as an avoid form for `render marker`, and the docs already say marker. The v1 `render_stamp.json` is released, read-only legacy and keeps its name; renaming it would only orphan stamps older releases  |
| vendor-manifest HardlinkGroup.paths | `paths` | `files` | no | medium | Bare `paths` holds [[string]] and [[PackageRef]] in other reports, so a flat string list under the same name breaks R2. A hard link is always a regular file, so the narrow word stays true. Vendor manifest is a preview feature abse |
| vendor-manifest SymlinkEntry.target | `target` | `link_target` | no | medium | Bare `target` is a triple in BuildInfo and an identifier or reference in CopyReport and ErrorContext. The value is the raw link text, which may be relative to the link or dangling, so a qualified noun is truer than `target_path`.  |

### Error slugs (25)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| error.detail slug | `integration_namespace_invalid` | `integration_key_invalid` | yes | high | Glossary integration-key lists 'integration namespace' as avoid, and the slug is that phrase verbatim; the summary already says 'integration key'. Files mentioning old slug: test 0, website 1 (reference/exit-codes.md). |
| error.detail slug | `digest_missing, missing_digest` | `pinned_identifier_missing_digest` | yes | medium | Merge: both slugs name the same failure as pinned_identifier_missing_digest (see s04, s25, s26); one slug stays, two go. Files: see s04 and s25. |
| error.detail slug | `tlog_binding_mismatch` | `transparency_log_binding_mismatch` | yes | medium | Siblings spell the concept transparency_log_* and the report field is transparency_log_index; 'tlog' is a second spelling of one concept. Files: test 0, website 1. |
| error.detail slug | `unsupported_tlog_entry_kind` | `unsupported_transparency_log_entry_kind` | yes | medium | Same 'tlog' second spelling as s02; the Rust message already says 'transparency-log entry kind'. Files: test 0, website 1. |
| error.detail slug | `digest_missing` | `pinned_identifier_missing_digest` | yes | medium | Same failure as the other two: package-manager sites do PinnedPackageRef::try_from(..).map_err(\|_\| DigestMissing), re-wrapping the very PinnedIdentifierError that carries pinned_identifier_missing_digest; same exit 65. One slug, s |
| error.detail slug | `toolchain_home_not_absolute` | `project_dir_not_absolute` | yes | high | False for the value: the baked value is the project directory (TrampolineTarget::Project, the launch-record key project_root becoming project_dir), not a toolchain home; 'toolchain home' is also a glossary avoid form. Fix summary  |
| error.detail slug | `entrypoint_collision` | `entry_point_collision` | yes | high | Glossary entry-point lists 'entrypoint' as avoid; the slug is not a published-format key (R11 covers only metadata keys such as entrypoints), and the failure is about declared entry points, not launchers. Files: test 0, website 1. |
| error.detail slug | `ci_file_write` | `ci_output_file_write` | yes | high | Glossary ci-output-file lists 'CI file' as avoid and the slug contains it; keep sibling ci_export_write (pathless stdout stream, no file, no avoid form). Fix summary 'CI export file' to 'CI output file'. Files: test 0, website 1. |
| error.detail slug | `index_root_missing_field` | `root_document_missing_field` | yes | high | Contains the glossary avoid form 'index root'; one family with s09, s11-s13. Exit 1 differs from malformed_root_document (65), so no merge. Files: test 0, website 1. |
| error.detail slug | `index_root_not_object` | `root_document_not_object` | yes | high | Contains the glossary avoid form 'index root'. Files: test 0, website 1. |
| error.detail slug | `index_root_parse` | `root_document_parse` | yes | high | Contains the glossary avoid form 'index root'. Files: test 0, website 1. |
| error.detail slug | `toolchain_dir_inside_global_home` | `toolchain_dir_inside_global_toolchain_tree` | yes | medium | 'global_home' is the Rust 'global toolchain home' (glossary avoid 'toolchain home' for toolchain tree) and reads as OCX home, yet sibling toolchain_dir_outside_home treats OCX home as allowed; the refused place is the global toolc |
| error.detail slug | `unrecognized_interpreter` | `unrecognized_dynamic_loader` | yes | medium | The value is the PT_INTERP dynamic loader; glossary dynamic-loader bans 'ELF interpreter' and bare 'interpreter' also reads as a script interpreter; docs and the summary say 'dynamic loader'. Files: test 0, website 1. |
| error.detail slug | `ambiguous_host_leaf` | `ambiguous_host_platform_manifest` | yes | medium | 'leaf' is the avoid family of platform manifest (lock entries name a platform manifest digest); the strict 'host_platform' loses the manifest. Files: test 0, website 1. |
| error.detail slug | `no_host_leaf` | `no_host_platform_manifest` | yes | medium | Same as s17; pairs with it. Files: test 1, website 1. |
| error.detail slug | `dependency_pinned_to_index` | `dependency_pinned_to_image_index` | yes | high | Bare 'index' is the catalog in the glossary and in most slugs; this value is an OCI image index, spelled in full by nested_image_index, invalid_image_index, tag_not_an_image_index. Files: test 0, website 1. |
| error.detail slug | `target_not_an_index` | `target_not_an_image_index` | yes | high | Same index homonym as s19; sibling tag_not_an_image_index. Two raising sites (sign, verify) share it. Files: test 4, website 1. |
| error.detail slug | `index_named_by_digest` | `image_index_named_by_digest` | yes | high | The 'index_' prefix is the catalog family; the value is an image index. Files: test 0, website 1. |
| error.detail slug | `invalid_trust_policy` | `trust_policy_invalid` | yes | medium | Same failure as trust_policy_invalid: both wrap ocx_trust::TrustPolicyError, exit 78. Merge onto the subject-first form (the dominant *_invalid shape); the rows then need one identical summary. Files: test 0, website 1. |
| error.detail slug | `missing_digest` | `pinned_identifier_missing_digest` | yes | medium | Same failure as s04 (store's temp_store requires a pinned identifier, exit 65); merge onto the shared slug. Files: test 0, website 1. |
| error.detail slug | `package_manager_serialization` | `package_serialization` | yes | medium | Same failure (serde_json error, DataError 65) and identical summary as package_serialization; the slug names a crate. Shared slug. Files: test 0, website 1. |
| error.detail slug | `binding_not_declared` | `binding_not_found` | yes | medium | Second spelling of binding_not_found (same missing-binding failure, NotFound 79); merge, rows need one identical summary. Files: test 0, website 1. |
| error.detail slug | `index_root_digest_mismatch` | `root_document_digest_mismatch` | no | high | Glossary root-document lists 'index root' as avoid; not in v0.6.8, so free. Summary 'A package root' should read 'A root document' (package root is another glossary term). Files: test 2 (test/e2e/test_index_signature_public.py, te |
| error.detail slug | `index_root_not_found` | `root_document_not_found` | no | high | Contains the glossary avoid form 'index root'; not in v0.6.8, so free. Files: test 1, website 1. |
| error.detail slug | `lookup_io` | `blob_dir_io` | no | high | Unreleased (absent from v0.6.8), so free: 'lookup' is an internal module name; the failure is a blob directory read/write and follows the <subject>_io pattern (archive_io, config_io) next to blob_dir_not_found. Files: test 0, webs |

### Flags and argument ids (4)

| Where | Now | New | Released | Conf | Why |
|---|---|---|---|---|---|
| arg id self_view on package test/exec/deps/env, patch test/why | `self_view` | `private_surface` | yes | high | self_view is the underscore spelling of the glossary avoid form 'self view' (term: private surface). Only the arg id and Rust field change; the user types --self and never sees the id (a switch has no value name), it shows only in |
| flag:launcher exec <pkg_root> | `pkg_root (positional id)` | `package_root` | yes | high | pkg_root is the underscore spelling of the glossary avoid form pkg-root for `package root`. The id is visible as <PKG_ROOT> in `ocx launcher exec --help` (hidden command, clap derives the value name from the field) and as SDK fiel |
| flag:login --verify / --no-verify | `--verify / --no-verify` | `--probe / --no-probe` | yes | high | Owner-ruled. On login the switch only pings the registry (GET /v2/) with the credential; the same spelling means Sigstore signature verification on package install/pull/sbom and signed-catalog check on index catalog/list/update/sy |
| flag:patch push <file>  vs  flag:patch test --rules | `file (positional id on patch push)` | `rules` | no | medium | The same thing, the authored rule document, is spelled `--rules` on patch test and `file` on patch push. `file` is a bare type word with no sibling collision on patch push (R3 forbids a type word that is not needed) and names the  |

### No wire change (6)

| Where | Now | New |
|---|---|---|
| PathKind::shim, LazyAdvisoryKind::undeclared_binaries, WarmedPaths.advisories (descriptions) | descriptions say 'deferred tool' | descriptions say 'deferred package' (values shim, undeclared_binaries unchanged) |
| execution-record.json description of the shim frame kind (source execution_record.rs:141 and :632) | descriptions say 'deferred tool' | descriptions say 'deferred package' |
| SelfSetupStatus::skipped description | 'At least one profile carried user edits and was left untouched' | description: 'A profile or the managed block carried user edits and was left untouched' |
| SurfaceOut.integrations | integrations: [@NamespaceAttribution] | integrations: [@IntegrationKeyAttribution] |
| SlotRow.tag, Unrepairable.tag, PlannedWrite.tag (also IndexFinding.tag, RepairOutcome.tag) | tag: @AliasTag | tag: @RollingTag |
| CascadeReport.aliases value def AliasState | AliasState | RollingTagState |

### Optional, low confidence, not planned (8)

| Where | Now | Proposed | Released | Why it is doubtful |
|---|---|---|---|---|
| PackageInspect.name | `name` | `name (binding name only; absent under ocx package inspect)` | yes | Confidence medium: inspect.rs:147 passes tool.binding, package_inspect.rs:88 passes raw typed text, vendor.rs:245/256 passes binding or typed. Two concepts under one key is real; the vendor manifest embeds PackageInspect, so its rows follow the same rule. |
| InspectReport.packages, ExportReport.packages, VendorReport.packages (array of row objects) | `packages` | `items (InspectReport.packages, ExportReport.packages, VendorReport.packages, plus VendorTree.packages in vendor-manifest)` | partly | These reports are not list roots (they carry platform/env/other keys), so IC-03 `items` does not apply; `items` is for the decided install/find/pull/warm/describe reports. Flag only because EntrypointConflictOut.packages and RuleOut.packages hold strings under |
| EnvEntry.source, PatchTestEntry.source | `source` | `provenance` | yes | `source` here is a tagged object (package or patch with rule and companion), while the canonical `source` is a string reference. Both descriptions already say provenance, and `origin` is taken by the AppliedReport enum, so the two types keep two names. |
| WriteOutcome.reason (variant refused) | `reason` | `refusal` | yes | This is a real R2 violation that the keep hides. WriteOutcome.reason is an object ($ref Unrepairable, a oneOf tagged by type) while `reason` is a string everywhere else: PruneTag, SkippedBinding, Note, and RuleOut after a127. R6(b) allows the rename of this re |
| ConfigUpdateStatus::checked | `checked` | `update_available` | yes | Value means '--check ran and detected drift' (derive_layers_status returns Checked only when a layer Moved or NotFound). That is the same concept as SelfUpdateStatus.update_available; `checked` reads as 'the check ran', which is also true of already_current/ch |
| SelectionReport.groups vs StatusReport.groups | `groups` | `group_names` | yes | Not a keep. SelectionReport.groups [string] and StatusReport.groups {str:GroupStatus} are both released and give one name two value types, an R2 break (R6(b) allows the rename). `group` is the authored key and `groups` is not, so R10 gives no cover. Rename the |
| AliasState variant tag `not_an_index` and Unrepairable variant tag `would_empty_index` | `not_an_index / would_empty_index` | `not_an_image_index / would_empty_image_index` | yes | Glossary 'index' is the catalog, so these released union tags are false under the glossary. They mean an OCI image index (description: 'resolves to a bare image manifest', 'an empty index is worse than a stale one'). It is consistent with a214. Precedent: the  |
| error.detail slug | `transparency_body_mismatch` | `transparency_log_body_mismatch` | yes | Both DataError 65 and both say the transparency-log entry does not belong to the subject. transparency_body_mismatch is the sidecar signature path (verify/error.rs:217), tlog_binding_mismatch the DSSE body check (dsse.rs). Different artifact and different chec |

### Shown as planned earlier, now kept (45)

| Where | Name that stays | Why |
|---|---|---|
| PatchTestReport.companions | `companions` | List of matched companion identifiers; plural noun, glossary word. The R2 clash is with PatchFreezeReport.companions (uint count), and that side changes to companion_count under R4(d) (not this row). |
| PruneOutcome.repository | `repository` | Physical repository the tags live in (the index pointer, else the package); true and glossary-aligned. Released, no cause. Registry-qualified here vs registry-less in CatalogEntry is an open question. |
| CopyReport.source | `source` | The package reference to copy from; thing-first, no type word. The other string and object holders of `source` are settled in the source cluster. Retype to PackageRef (IC-07). |
| RuleSetOut.source, RuleSetWhyOut.source, SuccessorOut.source | `source` | Glossary 'rule source' is the rule set named under patches.sources, and R3 forbids a type word on a source reference. Echoes the authored `sources` key, so the authored spelling stays. All three are strings. |
| CopyReport.target | `target` | Resolved package reference the copy writes to; ErrorContext.target is the same concept. The R2 clash is BuildInfo.target (target triple), and that side takes target_triple in the term cluster. ErrorContext description 'the reposit |
| AppliedReport.key | `key` | Env variable name, spelled `key` in seven released defs (EnvEntry, EnvVarAttribution, Var, PatchTestEntry, LazyAdvisoryReport, PriorStatus, AppliedReport). The odd ones are the unreleased config-key holders (IgnoredKey, KeyOut, Ig |
| BindingChange.name, BindingState.name | `name` | Binding name, same as BeyondMajor, SkippedBinding, TagUpgrade and the ocx.lock tool key. It is the spelling LockEntry converges to (a064). |
| ClosureDepOut.name | `name` | Value is the repository's last path segment, which the glossary calls the package name; released and true. ClosureEdgeOut.name is the declared dependency name (a published-metadata mirror), a different concept told apart by descri |
| CatalogPreviewEntry.packages | `packages` | List of repository paths of one registry; a repository holds one package, so `packages` is true. Under R2 read at JSON kind, array against array raises no clash. Fix description to say repository paths. |
| RegenerateEntry.removed | `removed` | Part of the change-kind partition; AnnounceReport.removed (tags) is another report's concept with the same JSON type, so no R2 break. |
| CatalogEntry.repository | `repository` | Repository name within one registry, exactly the glossary sense of 'repository' (nodejs/node). Released, true. Registry-qualified uses elsewhere are an open question. |
| error.context (ErrorContext.source) | `source` | Package a copy failure reads from; same concept and spelling as CopyReport.source. Released error document. |
| error.context (ErrorContext.target) | `target` | Same concept as CopyReport.target. Description is wrong ('the repository ... writes to'): the value is a full PackageRef, tag allowed. Fix the text. The BuildInfo.target clash is resolved on the triple side. |
| ShellStateReport.carrier_bytes, VerboseShellState.carrier_bytes | `carrier_bytes` | R4 lets a size carry its unit or the size convention; `_bytes` is the unit, the name is not false and is unique, so no R6 cause. The strict-era `carrier_size` is only a spelling preference. |
| ConfigUpgradeReport.from | `from` | After the provenance `from` fields are renamed to `set_by`/`tier`, `from`/`to` mean one concept everywhere: the value before and after the change the report is about. No sibling collides. |
| SelfUpdateData.from | `from` | Released and accurate: the previously installed version in a before/after pair. It is the same transition concept as the other `from`/`to` pairs, so no R6 cause. |
| ConfigWhyReport.root | `root` | It is the chain's root document reference. The only other report `root` was ScopeReport.root (a directory), which is renamed to `project_dir` (x02), so the bare word is then unambiguous. If x02 is refused, this needs a word, for e |
| ConfigUpdateData.source | `source` | A source that may be a file, URL or OCI reference takes no type word (R3), and it mirrors the authored [managed].source key and `OCX_MANAGED_CONFIG` (R10). It is the canonical `source`: the string-reference form is shared by CopyR |
| BuildInfo.timestamp | `timestamp` | Released; R6 has no cause for R4 `_at` on an instant. |
| CommitInfo.timestamp | `timestamp` | Released; R6 has no cause for R4 `_at` on an instant. |
| ConfigUpgradeReport.to | `to` | Pair of `from`: the successor root the host moves to. Same transition concept as BindingChange, SelfUpdateData and RequiresChanged, so no word is needed. |
| SelfUpdateData.to | `to` | Released and accurate: the newly downloaded version. No R6 cause. |
| RequiresChanged.from | `from` | Before/after pair inside a record named for the change; the `requires` header text is what changed. `from_requirement` is a forced type word that R3 no longer wants. |
| RequiresChanged.to | `to` | Pair of `from`; the requires header of this push. |
| ShellStateReport.lock_refusal, VerboseShellState.lock_refusal | `lock_refusal` | Released and accurate: names the thing (the lock's refusal) on a wide diagnostic report where a bare `message` would be ambiguous. The type-word suffix of the strict era is gone, so nothing is left to change. Contrast with the unr |
| WriteOutcome.type | `type` | It is the union tag of a oneOf whose variants carry different payloads (written, refused, raced, failed), not a status enum. The union tag is `type` on every tagged def; `status` would also break IC-09 (status is an enum). |
| Note::ToolchainManifestUnparsed.manifest | `manifest` | Variant tag toolchain_manifest_unparsed already says which manifest; replacement term not in glossary. |
| AttestationStatus::succeeded | `succeeded` | Same push report's signing rows become `succeeded` (a177), so one name for the sign/attest step; released and accurate. Single value; a later `skipped` would not break it. Participle alternative would be `published`. |
| ConfigTestData.candidate | `candidate` | Value is always a config file path (positional PathBuf), but bare `candidate` is the glossary install symlink and `Note.candidate` is a skipped ocx.toml symlink, so the bare word reads three ways. Widest true word is `path` (not ` |
| SourceLocation.file | `file` | Overturns the `path` proposal: the value is a label (the verbatim `--script` path or `<stdin>`), and `file` with `line` and `column` is the established diagnostic-location triple (rustc, gcc, Starlark's own location type). Not fal |
| SbomListingReport.refused | `refused` | The list keeps its released name. The R2 clash is the integer ListingSummary.refused, which becomes refused_count under R4 (see x04), after which `refused` is only the list. |
| EnvStateReport.relaxing_policy | `relaxing_policy` | Released, and it is not false: the names come from field_classes of the inherited-policy fields, and the Note variant of the same slug uses the same word. `home` is a documented extra, so no R6 cause applies. |
| AnnounceReport.removed | `removed` | Released. AnnounceReport.removed (tags) and RegenerateEntry.removed (packages) are both [string] lists of different things, so R2 on value type is not broken. |
| ShellStateReport.yielded_to, VerboseShellState.yielded_to | `yielded_to` | Released. The list is the live observations and inert_reason yields to the first entry, so the name is true; hook_disabled only wins the ladder, it does not make it false. The Reason slug `yielded_to` is an enum value, not a field |
| ConfigUpdateData.drift | `drift` | Released boolean. The clash is the unreleased LayerDrift enum on UpdateLayerOut.drift, which moves to `status` (x06); then `drift` is boolean only. |
| ClosureOut.deps | `deps` | Rename creates a same-name, different-element-type clash with ClosureDepOut.dependencies and has no R6 cause; `deps` is established OCX vocabulary. |
| CapabilityCheckEntry.name | `name` | Released and true: it is the row's key, typed by the Capability enum like status by CapabilityStatus. A closed vocabulary in a name slot is not an R2 value-type clash (both JSON strings), and a rename would add only specificity. |
| consent stamp state/projects/<key>/consent.json ConsentStamp.v | `v` | Released at v0.6.8 and not false for its value. The type has `deny_unknown_fields`, so a rename would make every stamp unreadable and every project would need consent again. R12 allows a released state key to change only when its  |
| error.detail slug | `index_dispatch_digest_mismatch` | Fetched-from-index twin of the store-side dispatch_object_digest_mismatch; distinct failure (remote versus on-disk), 'dispatch' is not a glossary avoid form, and a missing type word is never a cause. |
| error.detail slug | `integration_too_large` | Distinct failure from integrations_too_large (one key's payload versus the whole block); accurate, no avoid form. Plural drift is not a R6 cause. |
| error.detail slug | `list_separator_invalid` | False for its values (Conflict: two valid separators disagree; EdgedValue: value edges the settled separator) and the word-order mirror of invalid_list_separator, a different failure (one unusable separator). Weakest cause in the  |
| error.detail slug | `binding_not_found` | Merge target: same failure as binding_not_declared (named binding absent from ocx.toml, both NotFound 79); the *_not_found family (22 slugs, exit 79) dominates and is the only spelling with that many siblings. binding_not_declared |
| error.detail slug | `pinned_identifier_missing_digest` | Survivor of the three: states what is missing, uses the R7 term pinned identifier, and keeping an existing slug costs two breaks, not three. The two other layers keep their own message and cause context. |
| error.detail slug | `shim_name_not_claimed` | Not an avoid form or a second spelling; glossary 'claim' (index registration) is a different sense but the shim_ prefix scopes it, and a possible homonym alone is no R6 cause. |
| error.detail slug | `shim_claim_unfulfilled` | Same as s29: accurate for 'metadata claims a name, no executable materialized', no avoid form. |

### Follow-up candidates, one pass, not double-checked


#### CLI flag and positional sweep: 191 long flags, ~60 positional ids, 100 env names (3 change candidates)

Verdict: beyond login --verify to --probe, the CLI needs one more rename, `launcher exec` positional `pkg_root` to `package_root`. That one is a glossary avoid form, and a positional rename changes no argv. I also found one optional, unreleased rename, `patch push` positional `file` to `rules`, which is a thing-first call and not an R9 cause, so the owner can drop it. Everything the owner suspected is a real distinction or a justified keep, not a synonym. That covers --ci, --ci-annotations and --forge, the blob-dir pair, the three link modes, the keep- family, --rm versus --purge and --index versus --index-repo. The one real two-meanings case is -g, root --global versus subcommand --group, and the code documents it as deliberate. Env twins all follow OCX_ plus flag, and no long flag name carries two value types. No R9 clause justifies a plain style rename anywhere else. Not checked: positional help text such as 'deferred tool' on `launcher shim`, which is prose and not a name.

| Where | Now | Proposed | Why |
|---|---|---|---|
| ocx login --verify / --no-verify | --verify / --no-verify | --probe / --no-probe | Already decided. R9 false name and two meanings: on login it checks the registry accepts the credential, while on package install/pull/sbom and index list/sync it verifies a Sigstore signature or catalog. Hidden alias -- |
| ocx launcher exec, positional id | pkg_root (value name PKG_ROOT) | package_root | R9 / glossary avoid form: 'package root' lists 'pkg-root' under avoid. The id is the underscore spelling of that banned word. Hidden command, and a positional rename leaves argv grammar and already-generated launchers wo |
| ocx patch push, positional id | file | rules | R9 'a flag names the thing; a type word only tells siblings apart'. 'file' is a bare type word with no sibling to disambiguate. The same artifact is `patch test --rules`, and the sibling `config push` positional is named |

#### R7 package-identity row set: 34 defs carry a package identity, 15 have no cluster row (28 change candidates)

Shared type, new file in crates/ocx_cli/src/api/data/ and flattened into every row: `PackageIdentity { identifier: PackageRef, pinned_identifier: Option<PinnedPackageRef>, digest: Option<Digest> }`. Rule for rows born pinned: `identifier` is the package as named (repository[:tag]), `pinned_identifier` the digest form, `digest` the bare digest of that package's manifest. This is how the c01 p-rows adopt R7. The p-rows' `package_pinned_identifier` and `from_pinned_identifier` spellings are superseded by this.

Defs with NO cluster row (R7 additions only, no rename today): PushReport, SignatureReport, AttestationReport, PackageReceipt (no digest to add), ExportedPackageRow, ImportedItem, UpdateCheckData, VendoredPackageRow, VendorPackage (vendor-manifest.json), SbomEntry, RefusedEntry, VerificationReport (has no identity key at all), SignedPlatformReport (inherits SignatureReport), PatchPublishReport (c01 a055 renames its `reference` only), and the missing key on LockEntry. Defs c01/c03 name but R7 changes the target: p-rows (`pinned_identifier` becomes `identifier` + `pinned_identifier` + `digest`), a054, a053, a050/a051.

R2 collisions on bare `digest` (it would not be the package manifest digest): ExportedPackageRow (tags[].digest = image-index digest per tag, manifests[].digest = platform manifest), ImportedItem (the same plus ImportedTag.home_digest), CopyReport (only per-platform digests), CascadeReport (AliasState.digest is the alias's index), PruneOutcome (PruneTag.diges

| Where | Now | Proposed | Why |
|---|---|---|---|
| PushReport (+PushReportRoot) | identifier PackageRef (carries the written tag); manifest_digest Digest = pushed index digest (released); platform_diges | identifier, pinned_identifier, digest (manifest_digest renamed to digest); platform_digests keeps its name | No c01/c03 row. R7 adds pinned_identifier; manifest_digest is the package digest, and the name is used for 4 different manifests (PushReport index, SignatureLegReport referrer, PatchPublishReport patch artifact, Config/U |
| VerificationReport | NO identity key; subject_digest, referrer_digest, signatures[] | add identifier + pinned_identifier; keep subject_digest | Only report of the sign/verify family that does not name the package; the digest is known (subject_digest). No cluster row. Rust: ocx_cli/src/api/data/verification.rs VerificationReport. errors.json ErrorContext.identifi |
| SbomEntry | package PackageRef (new key, not in v0.6.8); subject_digest = target digest, referrer_digest | identifier, pinned_identifier, subject_digest (kept) | c01 a053 renames package to package_identifier, which R7 supersedes: `identifier` is the key. Unreleased, so it follows R1 to R5 freely. R2 note: subject_digest is the target digest and may be an index or platform manife |
| RefusedEntry | package PackageRef (new, unreleased); referrer_digest optional | identifier (package digest not known: only the referrer's) | a053 proposes package_identifier; R7 says `identifier`. No pinned_identifier or digest because only the refused referrer's digest is known. Rust: sbom.rs:160. |
| ExportedPackageRow | identifier PackageRef (as named; a lock pin carries @sha256); tags[].digest = image-index digest per tag; manifests[].di | identifier; digest/pinned_identifier only on rows that name one image (digest identifier or lock pin); tags[] and manifests[] keep `digest` | No cluster row. R2 collision: ExportedTag.digest (index) vs ExportedPlatformRow.digest (platform) vs a row-level package digest. A tag identifier has several digests, so a row-level digest is only well defined for a dige |
| ImportedItem | identifier PackageRef (lock pin reads @sha256); tags[] ImportedTag.digest (a082 -> export_digest) + home_digest; manifes | identifier; same digest treatment as ExportedPackageRow; ImportedTag.digest follows the a082 decision | No identity row. Same R2 collision as ExportedPackageRow, plus home_digest. Mirror the export row exactly so the export/import pair match. Rust: ocx_cli/src/api/data/import.rs ImportedItem. |
| VendoredPackageRow | identifier PackageRef (pinned by digest, as resolved); digest Digest = platform manifest digest; unreleased | identifier (repository[:tag]), pinned_identifier, digest | No cluster row. Digest is known and already named `digest`; the pinned form is folded into `identifier`, so R7 splits it into identifier + pinned_identifier. Not an R2 collision: the lock pin's digest is the platform man |
| VendorPackage (vendor-manifest.json packages[]) | identifier String 'Pinned identifier registry/repository[:tag]@sha256:<hex>'; no digest key; unreleased (absent from v0. | identifier, pinned_identifier, digest | State file OCX writes. R12: free to change as unreleased. Typed as String where the report row is PackageRef (R2 value-type split). Rust: ocx_package/src/vendor.rs:66 VendorPackage; vendor-manifest.json. |
| PackageInspect (+vendor-manifest.json copy) | identifier PackageRef (expanded request); pinned_identifier PinnedPackageRef; pinned_digest Digest; name string (as addr | identifier, pinned_identifier, digest (pinned_digest renamed) | Decided in the rule (PackageInspect.pinned_digest -> digest). This is the reference shape for the shared type. Rust: ocx_package/src/report.rs:95; the same def is embedded in vendor-manifest.json. |
| CandidateOut | digest Digest (candidate manifest); pinned PinnedPackageRef (c01 p03 -> pinned_identifier) | pinned_identifier, digest (no identifier: the entry's identifier is on the parent PackageInspect) | Cluster p03. The digest is known and already `digest`. `identifier` would repeat the parent, so a candidate carries pinned_identifier + digest only. Rust: ocx_package/src/report.rs:269. |
| Resolution | pinned PinnedPackageRef (c01 p13); chain[].digest per blob | pinned_identifier; the digest is in chain[].digest, no top-level digest | Cluster p13. R2: ChainOut.digest is a blob digest, so a def-level `digest` here would be a different digest. Rust: ocx_package/src/report.rs:293. |
| ClosureDepOut | identifier PinnedPackageRef (c01 p05 -> pinned_identifier); description says 'There is no separate digest key because th | identifier (repository[:tag]), pinned_identifier, digest | Cluster p05. The in-code comment arguing against a digest key contradicts R7 and must go. Rust: ocx_package/src/report.rs:146. |
| ClosureEdgeOut | identifier PinnedPackageRef, name (declared name) | identifier, pinned_identifier, digest | No cluster row (p05 covers only ClosureDepOut). Same shape and reason. Rust: ocx_package/src/report.rs:177. |
| DependencyNode (Dependency in deps.rs, tree view) | identifier PackageRef documented 'digest-pinned' | identifier, pinned_identifier, digest | Cluster p06 (-> pinned_identifier); R7 refines it. Rust: ocx_cli/src/api/data/deps.rs:25 Dependency (schemars rename DependencyNode). Not the metadata Dependency def in package metadata (R11). |
| FlatDependency | identifier PackageRef documented 'digest-pinned' | identifier, pinned_identifier, digest | Cluster p09, same refinement. Rust: ocx_cli/src/api/data/deps.rs:98. |
| Installs.packages -> items[] InstallEntry | map keyed by identifier as given -> value InstallEntry.identifier PackageRef ('pinned identifier the package resolved to | items[] with identifier (as given), pinned_identifier, digest | Decided map-to-items change; p10 (-> pinned_identifier) is refined by R7: row key `identifier` is the as-given key, the resolved form is pinned_identifier + digest. Rust: ocx_cli/src/api/data/install.rs InstallEntry, Ins |
| LocatedPaths.paths -> items[] LocatedPath | map keyed by identifier as given; LocatedPath has kind, path only | items[] with identifier (+ pinned_identifier + digest if resolved) | Decided map-to-items change (find). Today the identifier is only the map key; there is no cluster row for the row-field. Rust: ocx_cli/src/api/data/paths.rs LocatedPath, LocatedPaths. |
| WarmedPaths.paths -> items[] WarmedPath | map keyed by pulled identifier; WarmedPath.package is serde(skip) today | items[] with identifier (+ pinned_identifier + digest: a lock pin always carries one) | Cluster p15 (-> pinned_identifier) refined by R7. Rust: ocx_cli/src/api/data/warmed_paths.rs WarmedPath. |
| PackageDescriptions.descriptions -> items[] PackageDescription | map keyed by identifier as given; row has title, keywords, description, published; identifier is a private field | items[] with identifier; no digest | Decided map-to-items change (describe). No cluster row for the row key. Rust: ocx_cli/src/api/data/package_description.rs. |
| Paths.paths (pull/path report) | {identifier:string} map of package roots | items[] with identifier + path | Same map-keyed-by-identifier family; confirm it is in the decided set (find/warm/describe/install/pull). No cluster row seen. Rust: ocx_cli/src/api/data/paths.rs Paths. |
| BindingChange | from, to PackageRef (pull identifiers, digest-pinned); from_version, to_version, tag | keep from/to as paired objects or from_*/to_* with the shared type: identifier, pinned_identifier, digest per side | p01/p02 proposed from_pinned_identifier/to_pinned_identifier. A flat `from_identifier` plus `from_pinned_identifier` plus `from_digest` triples keys. Recommend nested {identifier,pinned_identifier,digest} objects named f |
| BindingState | identifier PackageRef, always pin_untagged form; tag, version | identifier, pinned_identifier, digest | Cluster p04 (-> pinned_identifier). R7: identifier stays, pinned form and digest are added. Rust: update.rs:73. |
| DryRunEntry (PullDryRun) | package PinnedPackageRef | identifier, pinned_identifier, digest | Cluster p07 (-> pinned_identifier). R7: the row key is `identifier`. Rust: ocx_cli/src/api/data/pull_dry_run.rs:42. |
| PruneOutcome (+Root) | package OciIdentifier (as named, no tag/digest); repository OciIdentifier; PruneTag.digest per tag | identifier (repository identity, no digest); drop duplicate `repository` when equal | c01 a053 proposed package_identifier, a056 repository_identifier; R7 says the package row key is `identifier`. A prune row names a repository, no tag/digest, so no pinned_identifier. R2 collision for `digest` here: Prune |
| RemovedEntry | package String (as requested); path; status | identifier | Cluster a054 (-> identifier) already agrees. Digest not known in the row. Rust: ocx_cli/src/api/data/removed.rs:42. Fix a053 so PruneOutcome does not conflict. |
| TagsEntry | package String (as given); tags, platforms, variants | identifier | Cluster a054 (-> identifier). No digest. A `tag` key does not exist and must not be added: tags is a list. Rust: ocx_cli/src/api/data/tag.rs:28. |
| PatchPublishReport | reference String (canonical ref :__ocx.patch); manifest_digest Digest; rules | identifier, pinned_identifier, digest (manifest_digest renamed) | c01 a055 renames reference -> identifier; there is no digest row. The published patch artifact is a package-like OCI artifact whose digest is known, so R7 applies; manifest_digest -> digest resolves the 4-way manifest_di |
| LockEntry (lock report) | binding, group, digest (host leaf), platform_digests; NO identifier | add identifier, pinned_identifier; digest stays | Only row in the family with a package digest and no identity key. Not in c01/c03 for identity (c03 has none). Rust: ocx_cli/src/api/data/lock.rs:13. Check first that LockEntry has no identity field via the schema only; i |

#### Dry-run encodings and R5 enum leftovers (7 change candidates)

23 rows. Renames: DescriptionOutcome.skipped_dry_run -> would_copy (released, R6 b), SelfSetupStatus.skipped -> skipped_dirty (released, R6 b), ConfigUpdateStatus.checked -> would_update (released, R6 b; owner may treat --check as a probe), and four unreleased: ConfigUpgradeStatus.offered -> would_move, ConfigUpgradeStatus.none and SuccessorStatus.none -> no_successor, RuleOut/UnsupportedRuleOut.mark -> detail. Everything else is keep or already covered. Two items need an owner decision: the up_to_date choice (settled in c05 a171) contradicts the literal R5 word unchanged, and Note.reason (a slug string c04 missed) stays reason but should be typed as an enum. c04 a129 already moves the prose reason fields to message; WriteOutcome.reason, PruneTag.reason and SkippedBinding.reason are enums and stay. Not checked: I did not re-verify the settled rows, and I did not open the CLI flag layer (--check and --dry-run flag names are R9, outside this task).

| Where | Now | Proposed | Why |
|---|---|---|---|
| DescriptionOutcome.skipped_dry_run (package_copy.rs:54; released, v0.6.8 baseline) | skipped_dry_run | would_copy | R4: a dry run is a would_<verb> status. Same report already gets CopyStatus.planned -> would_copy, so skipped_dry_run is a second spelling of one concept. R6 cause (b) R2. Honest value: the description is not even read u |
| SelfSetupStatus.skipped (self_setup.rs:23; released, exits 81) | skipped | skipped_dirty | Value means exactly 'a profile carried user edits and was left untouched'. ProfileOutcomeKind already spells that outcome skipped_dirty (released) and c05 a185 moves ManagedConfigStatusKind.dirty to skipped_dirty. R6 cau |
| ConfigUpgradeStatus.none (config_upgrade.rs:22; unreleased) | none | no_successor | Status value 'no successor is named' is a finding, and a193 already takes unchanged for not_moved in this same enum, so the nothing-to-do word cannot be reused. no_successor says what it is (R1). Owner decision only if y |
| SuccessorStatus.none (config_update.rs:100; unreleased) | none | no_successor | R2: same concept as ConfigUpgradeStatus.none; one spelling in both enums. SuccessorOut is the object that sits under a successor key, so a 'none' value reads as a missing object. |
| ConfigUpdateStatus.checked (config_update.rs:26; released) | checked | would_update | R4: --check that detected drift and attempted no swap is a dry-run-like state; the value names the mode, not the finding (check_unavailable is also a check). would_update says 'a real run would update'. R6 cause (b) R2:  |
| ConfigUpgradeStatus.offered (config_upgrade.rs:16; unreleased) | offered | would_move | Description 'check: a successor is offered' is the dry-run of moved. Unreleased, so R4 applies freely. SuccessorStatus.offered stays: there it is availability, not a --check outcome. |
| RuleOut.mark, UnsupportedRuleOut.mark (patch_why.rs:95, patch_sync.rs:48; unreleased) | mark | detail | Settles the open c04 a127: mark is a stable machine slug in an open set, which R5 names detail; reason is taken by enum/prose and a129 sends RuleOut.reason to message. RuleSetOut.detail already is the same kind of slug.  |

#### Scan of execution record, vendor manifest and error context against rules R1 to R12 (3 change candidates)

Released status. Every key of the execution record is released: `git diff v0.6.8 HEAD` on `execution-record.json` shows two description edits and no key change, and the 0.6.8 website page documents `requestedPlatform`. The vendor manifest is new: no `Vendor*` or `Link*` def exists in the v0.6.8 baseline. However, its `PackageInspect`, `CandidateOut`, `Resolution`, `EnvEntry` and `Platform` defs are released, so their names follow R6. `errors.json` ErrorContext and ErrorBody are released.

Already covered, not repeated as rows: ErrorContext (a252 identifier kept, a270 source -> source_identifier, a273 target -> target_identifier); a253 launcher_path, a264 record_path, a274 target -> target_path, a259 hardlink paths; p03, p05, p13 and p14 (R7 pinned identifiers); a071 ClosureDepOut.name.

Cross-check issues in settled rows, for the owner to confirm: (1) a253, a264 and a034 propose `_file`, but R3 says use the widest true word, `path`, unless the value can only be that kind. `launcher_path`, `record_path` and `manifest_path` are all regular files today. I recommend keeping them. (2) a257 renames the launch record's `package_root` to `package_dir`, which is an absolute path. `VendorPackage.package_dir` is a vendor-relative `p/<HEX16>`. That gives one name two values; keep `package_root` or rename the vendor key. (3) a227 proposes `AppliedReport.source -> origin` for an enum. Using `origin` for the `EnvEntry.source` object would clash again, hence `provenance` in the row above.

C

| Where | Now | Proposed | Why |
|---|---|---|---|
| vendor-manifest.json vendor.link_mode (VendorTree.link_mode, type LinkModes) | link_mode | link_modes | R4 and R2: the value is an object holding two modes ({symlink, hardlink}), so the key must be plural. Singular `link_mode` reads like one mode, the same word as the `--link-mode` flag that sets both. Unreleased, so R1 to |
| vendor-manifest.json vendor.packages[].identifier (VendorPackage.identifier) | identifier: string 'registry/repository[:tag]@sha256:<hex>' | pinned_identifier, plus digest (shared R7 package-identity type) | R7 and R2. In this same document, PackageInspect.identifier is a PackageRef (the unpinned expanded request) and ClosureDepOut.identifier is moving to pinned_identifier. Here `identifier` is an untyped String holding a pi |
| vendor-manifest.json env[].source and inspect/env reports EnvEntry.source (also PatchTestEntry.source), type EntrySource | source: object {type: package\|patch, rule, companion} | provenance | R6(b) and R2: the released `source` key holds an object here, but a string or reference in ConfigUpdateData, CopyReport and RuleSetOut, a Version in SlotRow and AliasState, and an enum in AppliedReport. Audits a110 and a |

#### Lint of c01..c11 rename rows against the agreed rule (R1-R12) (7 change candidates)

Not safe to treat as final. The check script was not kept. Findings, by what each part of the task asked for:
(1) Authored keys, Decided-to-stay names and the R11 published keys are hit by a271 (a config.v2 document key renamed), a058 and a111 (report fields echoing config.v2 keys), a238 and a239 (Decided to stay) and structure-notes #4/#52 (certificate_oidc_issuer). The index catalog `expires` change (a247) is new, not in the v0.6.8 wire, and decided, so it is allowed.
(2) R3 type-word problems: a028/a034/a042/a253/a264, a097/a104/a106/a109 and a240. No `_pattern` suffix appears. R6 released renames with no cause a-d: a233, a234, a236, a237, a241, a277, a280, plus a113/a114/a149/a161 left to the owner. R4/R5 breaks: a131 (and structure-notes type to kind) and a171.
(3) R2 conflicts: a069 against a232 (one concept, two finals), the `package` field (a053/p16/p17/a052/a072), SlotRow.source (a110/a112), LegacyRefreshStatus::ok (a194/a195), four ListingSummary alternative pairs, the s01/s04/s25/s26 slug loop, and the stale s06 target.
(4) There is no single consolidated list. The c01..c11 files in final-input/ are the newest and the only ones that follow the rule, but they still include 73 dropped rows plus duplicates. rename-list-current.raw.md and renames_final.json (and result/audit_rows/evidence/rescan.json) are superseded. renames_final.json still carries every forbidden row.
Verdi

| Where | Now | Proposed | Why |
|---|---|---|---|
| a171 (ConfigUpdateStatus::already_current) | already_current | unchanged | R5: nothing to do is `unchanged`. The row proposes `up_to_date`, a third spelling, and its own note says the intended word is unchanged. Cause is R2/R5 (b). The released value is rewritten, so the baseline gate needs a l |
| a069 vs a232 vs a225 (AppliedReport.key, PatchWhyEntry.variable, DroppedPolicyOut.scope) | key / variable / scope | key / key / key | R2: one concept (an env variable name) gets two finals: a069 sends AppliedReport.key to `variable_name` while a232 sends PatchWhyEntry.variable to `key`. EnvEntry, PatchTestEntry and IgnoredKey keep `key`. Drop a069 (rel |
| a053, p16, p17, p11, a054, a072, a052 (the `package` field and ClaimReport.name) | package / name | package (declaring-package provenance rows); identifier / pinned_identifier / digest elsewhere | R2 and R7. EnvEntry.package and NamespaceAttribution.package are renamed three ways (package_identifier, package_pinned_identifier, pinned_identifier). R7 lets a field that names the declaring package as provenance stay  |
| a110 vs a112 (SlotRow.source); a194 vs a195 (LegacyRefreshStatus::ok) | source / ok | one final each: source_version (a110) / succeeded (a195) | R2. The same field has two finals in the list: SlotRow.source is source_version and expected_version; LegacyRefreshStatus::ok is refreshed and succeeded. For a status enum that has a `failed` sibling, R5 gives `succeeded |
| a012/a013, a019/a020, a021/a022, a025/a026 (ListingSummary.refused, total, unverified, verified) | refused / total / unverified / verified | refused_count / total_count / unverified_count / verified_count | R2 and R4. Each ListingSummary field appears as two rows with two alternative finals (the second adds candidate_ or attestation_). Alternatives are not a settled list. Take the plain `_count` form, which is the R4 minimu |
| s01, s04, s25, s26 (missing-digest slugs) | digest_missing, missing_digest, pinned_identifier_missing_digest | digest_missing | R2. Four rows name the same failure and give three different targets: s01 pinned_identifier_missing_digest, s04 missing_digest, s25/s26 digest_missing. They form a loop if applied together. Keep only s25 and s26 and drop |
| s06 (toolchain_home_not_absolute) | toolchain_home_not_absolute | project_dir_not_absolute | R1 and R2. The proposed `project_root_not_absolute` uses the spelling that the decided rename project_root to project_dir removes, and the row's note calls the value a toolchain tree path. The source says the check fires |

### Consumer impact


#### ocx-mirror

Seven hits, all in ocx-mirror's subprocess readers or catalog readers. Silent break (a parse that yields defaults, no error) for a206 cascade_tags_written, a008 layers, a009/a023/a024 mounted/uploaded/verified, and a247 expires. Hard parse error for a145 paths map to items and p03 pinned to pinned_identifier. a177 is inert (falls to serde(other)). The mirror reads no other report: for index sign, attest and create it uses only the exit code and the error document's kind, detail and message. It matches no error.detail slug, sets no renamed flag, and sets no renamed OCX_* variable. The mirror's own ocx handover doc is for the 0.6 command renames and does not cover these.

Reads: ocx --format json package push (PushReport / EnvPushReport; both parse stdout); ocx --format json package pull (paths map, bare or wrapped in {schema_version, paths}); ocx --format json package inspect (packages[].candidates[].pinned and .platform); ocx --format json package sign --tags-file (envelope data.tags[].tag/status; best-effort narration only); ocx --format json package announce (AnnounceReport: status, pull_request_url, written_paths, branch_state, carried, removed, durable_missing and others); ocx --format json index sign, package attest, package create (exit code and error document only); error document error.kind / error.detail / error.message (echoed in failure_detail, never matched); index catalog index.json 'expires' key (stage.rs raw serde_json; index_check.rs via ocx_index::CatalogDocument); exit codes via ocx_exit (75 TempFail retry in push; sign_backfill maps codes)

| Old | New | Files | Note |
|---|---|---|---|
| `cascade_tags_written` | `rolling_tags_written` | 3 | PushReport and EnvPushReport deserialize this field with serde(default). A rename silently yields an empty list, so the cascade/announce tag union loses every tag with no error. The mirror's own run-s |
| `layers (PushReport.layers)` | `layer_counts` | 2 | Field `layers: LayerReuse` with serde(default). It feeds the run-summary shared-wheel reuse counts. A rename gives all zeros silently. |
| `mounted (LayerCounts.mounted)` | `mounted_count` | 2 | LayerReuse is deserialized directly from the push report's layers object, so its field names must match ocx's. Renaming either side breaks the parse to zeros. LayerReuse is also Serialize and goes int |
| `uploaded (LayerCounts.uploaded)` | `uploaded_count` | 1 | Same LayerReuse struct as a009. |
| `verified (LayerCounts.verified)` | `verified_count` | 1 | Same LayerReuse struct as a009. |
| `paths (Paths.paths, map identifier to path)` | `items (array of rows)` | 1 | PullReport is an untagged enum, Wrapped{paths: HashMap<String,PathBuf>} or Bare(HashMap). It looks up the requested interpreter identifier in the map. Map to array is a hard break: with `items` the Ba |
| `pinned (CandidateOut.pinned)` | `pinned_identifier` | 1 | `ocx package inspect` candidates[].pinned is required (no serde default). The mirror parses it as the digest-pinned leaf identifier and enforces same repo and digest present. A rename fails the whole  |
| `expires (index CatalogDocument.expires, ocx_sign detached.rs reader)` | `expires_at` | 4 | The mirror reads the key by hand in stage.rs (renewal_due). If unrenamed there, expires becomes None and the renewal check says renewal is due on every run. The library path (CatalogDocument, judge_ca |
| `completed (SweptStatus::completed)` | `succeeded` | 1 | The sweep envelope data.tags[].status is parsed into SweptOutcome. `completed` is a known variant that is never narrated. After the rename it falls into the serde(other) Unknown arm, so there is no be |

#### rules_ocx

rules_ocx reads only four JSON reports: env, package env, package install, package which, plus inspect --closure. Real exposure is the report-shape change: Installs.packages and LocatedPaths.paths go from maps to `items` arrays (a144, x01), which breaks package_report() in repo_utils.bzl and the tests, and InstallEntry.identifier splits into identifier, pinned_identifier and digest (p10), so the 'resolved to <digest>' hint must read pinned_identifier. All other renames (EnvEntry.source, ClosureOut.deps, PackageInspect.name and pinned_digest, error slugs, flags, OCX_ vars) are unread or unchanged. No hits in the CLI flag or OCX_* variable renames.

Reads: ocx --format json package install (InstallEntry map under `packages`); ocx --format json package which (`paths` map of {path, kind}); ocx --format json package env / ocx --format json env --pinned (EnvEntry rows: key, value, kind, items/entries root); ocx --format json [package] inspect --closure (packages[].identifier, closure.surface.interface.{binaries,entrypoints,binaries_complete}, binary.name); exit codes only for failures (64,65,69,74,75,78,79,80,81,83,84); no error.detail slug is read; non-JSON: ocx lock --check, ocx pull, ocx exec --pinned; flags --pinned --lazy-mode --project --platform -p -g --index --frozen; OCX_* env table in repo_utils.bzl

| Old | New | Files | Note |
|---|---|---|---|
| `packages (map keyed by identifier as given)` | `items (array of rows)` | 3 | package_report(stdout, 'ocx package install', 'packages', 'identifier') reads the `packages` map and takes .values()[0]; it requires a dict, so an array under `items` fails with 'report shape drifted' |
| `identifier` | `identifier + pinned_identifier + digest` | 2 | The consumer reads InstallEntry.identifier as the resolved, digest-pinned id ('resolved to ...@sha256, copy the digest into pins') and checks it is a string. After the split it must read pinned_identi |
| `paths (map identifier to {path, kind})` | `items (array of rows)` | 3 | Id is LocatedPaths.paths for `ocx package which` (id x01 is reused in the list for other items). The consumer reads the `paths` map via package_report and .values()[0], then row `path` and `kind`. `pa |

#### ocx-sh/ocx-sdk-python (typed Python SDK, tested against ocx 0.6.2). ocx-sh/setup-ocx (GitHub Action) has zero hits.

Cloned ocx-sh/ocx-sdk-python and ocx-sh/setup-ocx, both fine. setup-ocx has no hits: it only runs `pull`, `env --ci=github` and `config setup`, and parses no JSON, error slug or detail. ocx-sdk-python is heavily affected, with about 45 certain hits. Every parser in src/ocx_sdk/_results.py reads report keys with _need(), which raises when a key is missing, so each rename breaks parsing outright. The SDK's wire-contract test pins each parser against the vendored tests/fixtures/contract/reports.v1.json and fails on any rename until that file is regenerated. The heaviest areas are copy and sbom counts, the identifier-keyed maps that become items arrays, ClaimReport and AnnounceReport, and `login --no-verify`. The SDK also reads PackageInspect.name with _need, so making it absent under `package inspect` breaks that parser. Renamed enum values are carried as raw strings and only compared in docs and tests, so they are marked uncertain.

Reads: ocx-sdk-python, all via `ocx --format json --color never` and parsed only in src/ocx_sdk/_results.py: version, about, status, lock, inspect, package inspect, env, package env, pull (project tier), package pull, package which, package install, package uninstall/deselect, package deps, package description pull, package test --script, package push, package sign, package verify, package attest, package sbom, package copy, package announce, package claim, package cascade check/repair, clean, login, logout, config update, config setup, package receipt; ocx-sdk-python also parses the error document (ErrorEnvelope: kind, detail, message, exit_code, remediation). `detail` is passed through verbatim and never matched, so no error.detail slug is read by code; ocx-sdk-python vendors the report schema at tests/fixtures/contract/reports.v1.json; tests/unit/test_wire_contract.py pins every parser to it

| Old | New | Files | Note |
|---|---|---|---|
| `name` | `key removed` | 1 | ClaimReport.from_json does _need(data,'name') and raises when it is absent |
| `package` | `identifier` | 2 | AnnounceReport.package and ClaimReport.package are both read with _need |
| `package` | `identifier` | 1 | RemovalResult (package uninstall and deselect rows, mapped to RemovedEntry) reads package |
| `package` | `identifier + pinned_identifier + digest` | 2 | DryRunEntry.package, read from `pull --dry-run` |
| `identifier` | `identifier + pinned_identifier + digest` | 1 | DepNode.identifier in package deps (Dependency/DependencyNode) |
| `identifier` | `identifier + pinned_identifier + digest` | 1 | InstalledPackage.identifier in package install (InstallEntry) |
| `pinned` | `pinned_identifier` | 2 | Candidate.pinned is read with _need and raises when it is absent (CandidateOut) |
| `pinned_digest` | `digest` | 1 | InspectedPackage reads pinned_digest. Its pinned_identifier read (line 834) is already the new name |
| `name` | `name (absent under ocx package inspect)` | 1 | InspectedPackage does _need(data,'name'). It breaks if `package inspect` stops emitting name, so the key must become optional |
| `binding` | `name` | 1 | ToolRow (`ocx lock` rows, LockEntry) reads binding |
| `pinned` | `pinned_version` | 1 | ConfigUpdateReport.pinned (ConfigUpdateData.pinned) |
| `policy` | `refresh` | 1 | ConfigUpdateReport.policy (ConfigUpdateData.policy) |
| `source` | `source_version` | 1 | SlotRow.source is read with _need (cascade check rows) |
| `live` | `observed_digest` | 1 | IndexFinding.live. The stale variant is the one renamed; committed is not |
| `aliases` | `rolling_tags` | 1 | CascadeReport.aliases is read with _need |
| `layers` | `layer_counts` | 1 | PushResult.layers is read with _need |
| `cascade_tags_written` | `rolling_tags_written` | 2 | Read from both PushResult and CopyReport. keep_tags_written is not renamed |
| `bundle_digest` | `payload_digest` | 1 | AttestationReport.bundle_digest |
| `format` | `signature_format` | 1 | SignatureLegReport.format is read with _need |
| `error` | `message` | 2 | LockStatus.error (status.lock) and SignatureLegReport.error |
| `rekor_log_index` | `transparency_log_index` | 1 | SignatureEntry (package verify). SignatureReport and AttestationReport already read transparency_log_index |
| `detail` | `message` | 1 | CapabilityCheck.detail (CapabilityCheckEntry), read with _need in announce and claim. ErrorEnvelope.detail at :374 is the error.detail slug and is not this field |
| `disposition` | `status` | 1 | CopiedPlatformRow.disposition is read with _need |
| `reason` | `message` | 1 | RefusedEntry.reason in the sbom listing |
| `reason_kind` | `detail` | 1 | RefusedEntry.reason_kind is read with _need |
| `kind` | `kind + detail + message` | 2 | SweptTagReport.kind and SignedPlatformReport.kind are read with .get. AttestationOutcome.kind (:2010, push attestation) is a sibling that is not in the rename list but has the same shape |
| `description` | `description_status` | 1 | CopyReport.description is read with _need. PackageDescription.description (:1339) is the string and stays |
| `blobs` | `blob_counts` | 1 | CopyReport.blobs |
| `mounted` | `mounted_count` | 1 | BlobSummary.mounted |
| `present` | `present_count` | 1 | BlobSummary.present. LockStatus.present (:658) is a boolean and is not renamed |
| `uploaded` | `uploaded_count` | 1 | BlobSummary.uploaded |
| `referrers_copied` | `referrers_copied_count` | 1 | CopyReport.referrers_copied |
| `sidecars_copied` | `sidecars_copied_count` | 1 | CopyReport.sidecars_copied |
| `refused` | `refused_count` | 1 | ListingSummary.refused. SbomListingReport.refused (:2205) is a list and is a different field |
| `total` | `total_count` | 1 | ListingSummary.total |
| `unverified` | `unverified_count` | 1 | ListingSummary.unverified |
| `verified` | `verified_count` | 1 | ListingSummary.verified. SbomEntry.verified (:2106) is a boolean and is not renamed |
| `summary` | `candidate_counts; status and verification move to the report root` | 2 | SbomListingReport reads summary as a ListingSummary, and that class reads status, verification and exit_code from the summary. Both the key and the field home move |
| `home` | `ocx_home` | 2 | AboutInfo.from_json does _need(data,'home') |
| `registry` | `default_registry` | 1 | AboutInfo.from_json does _need(data,'registry'). LoginResult.registry (:2885) is a different report and stays |
| `project` | `toolchain_file` | 1 | StatusReport.from_json does _need(data,'project') |
| `packages (map keyed by identifier)` | `items (array of rows)` | 1 | InstallReport iterates the top-level map as {identifier: InstalledPackage} |
| `paths map / top-level identifier map` | `items (array of rows)` | 2 | PullReport (project pull, WarmedPaths) and parse_package_pull (package pull) both read an identifier-keyed map |
| `paths (map identifier to {path, kind})` | `items (array of rows)` | 1 | parse_which reads the identifier map. WhichResult then reads path and kind |
| `descriptions (map identifier to PackageDescription)` | `items (array of rows)` | 1 | parse_description_pull iterates the top-level map |
| `namespace` | `integration_key` | 1 | Integration.namespace in the env report (IntegrationAttribution), read with _need |
| `--no-verify` | `--no-probe` | 1 | Ocx.login emits --no-verify when verify=False. The other --verify/--no-verify toggles (_client.py:1528, 2022, 2940) are on other commands and are not login |
| `deps` | `dependencies` | 1 | The test reads package.closure['deps'] from the opaque PackageInspect.closure table. Production code only forwards the mapping, so users of InspectedPackage.closure see the rename |

#### ocx repo non-Rust surface: test/ (pytest acceptance, doc_scripts, e2e, manual), website/src/content/docs, scripts/, .github, taskfiles. Dominant consumer is test/tests. .github, taskfiles, install scripts read no report field or slug (their JSON uses are Cargo/Bazel/GitHub-API JSON, not ocx reports); scripts/launcher_blob_check.sh hand-writes launch records.

Whole non-Rust surface depends on a small set of renamed names, and almost all of it is test/tests (pytest) plus test/doc_scripts. Biggest breaks: Installs.packages map and Paths.paths map restructure (a144, a145: ~20 and ~27 test files, helper-style inline reads), the identifier restructure (p05-p14, ~12 test files and ~12 doc pages with JSON samples), a128 outcome (~14 files incl. doc_scripts), report summary counts (a019-a026, ~5-7 files), status value renames (completed/no_op/success/cached/would_fetch/already_*, 1-5 files each), plus hand-written launch records and render stamps (scripts/launcher_blob_check.sh, test_trampoline_exec, test_lazy_loading), and the self-authored catalog 'expires' and vendor manifest fields where tests write the old name. .github and taskfiles read no ocx report field; website docs carry the error.detail slug table (reference/exit-codes.md) and sample JSON. Tests for a163 (exists -> present, test_shell_state_report.py) is a confirmed extra hit. Ids repeat in the task (x01, m01, ...), so entries are keyed by the id plus old/new text.

Reads: ocx --format json for nearly every verb: package install/which/describe/inspect/export/import/copy/push/prune/vendor/sign/attest/sbom/verify, patch why/test/freeze/sync, config update/upgrade/why/push/setup/test, self setup/update/info(version), project status/pull/inspect, shell state, clean, index sign/regenerate; error document error.detail slugs (test/tests/*, test/e2e); launch/execution records and render stamp (state/**/render_stamp.v2.json), vendor manifest.json, patch snapshot, catalog expires (hand-written by test/src/index_signing.py and static_index.py); docs: JSON samples in website/src/content/docs and doc_scripts grep -q on report text

| Old | New | Files | Note |
|---|---|---|---|
| `packages (Installs.packages map)` | `items (array)` | 5 | ~20 test files index ocx.json('package','install',...)['packages'][identifier]. Map-to-array also breaks every lookup keyed by identifier. |
| `paths (map identifier -> path; Paths, WarmedPaths, LocatedPaths)` | `items (array)` | 5 | ~27 files read ocx.json('package','which',...)['paths'][short]['path']; a shared helper pattern repeated inline. Largest single break surface after identifier. |
| `descriptions (PackageDescriptions map)` | `items (array)` | 2 | 2 files read ['descriptions'][fq]; test_package_info.py:89 also asserts exact key list ['schema_version','descriptions']. |
| `identifier (InstallEntry, ClosureDepOut, DependencyNode, FlatDependenc` | `identifier + pinned_identifier + digest` | 5 | About 12 files read report row ['identifier'] (test_dependencies 16 reads, package_inspect_closure 8, inspect, offline, package_vendor, vendor, vendor_launcher, src/vendor_fixtures, patches, cross_rep |
| `VendorPackage.identifier (vendor manifest.json) and pinned_digest` | `identifier + pinned_identifier + digest` | 5 | Reads manifest packages[].identifier and pinned_digest (pinned_digest read in test_package_vendor, test_vendor_parity, fixture JSON). Docs reference/vendor-manifest.md documents it. |
| `pinned (CandidateOut.pinned, Resolution.pinned)` | `pinned_identifier` | 2 | test_inspect.py:140 candidate['pinned']; test_package_inspect.py:55,112 candidate/resolution ['pinned']. |
| `pinned (ConfigUpdateData.pinned, string)` | `pinned_version` | 1 | test_managed_config.py:1405,1411 payload.get('pinned') == 'user-1.0.0'. test_toolchain_cli.py:437 reads the boolean ShellStateReport.pinned (not renamed). |
| `from / to (BindingChange)` | `from_pinned_identifier / to_pinned_identifier` | 1 | test_update_report.py:204-205. test_self_update.py from/to belong to SelfUpdateData (not renamed), not counted. |
| `with_names` | `with_packages` | 4 | Selection report built/asserted in 4 files; hand-written payloads in hardening_input and shell_session also carry it. |
| `unannotated` | `unannotated_bases` | 3 | 1 test (lines 746-749,1357) + 2 doc prose mentions (`unannotated[]`). |
| `variable (PatchWhyEntry)` | `key` | 2 | patch why items[]['variable']; 2 files. |
| `mark (RuleOut, UnsupportedRuleOut)` | `reason / detail` | 2 | entry['mark'] in 2 files. Note the task lists two targets (a127 reason, m5 detail). |
| `outcome (ProfileEntry, RuleOut, SessionPathEntry)` | `status` | 5 | ~14 files incl. doc_scripts that grep -q '"outcome": "matched"' (corp-env__rules*.sh, patch-rules__maintain-*.sh) and test_user_file_publish.py. Docs prose also names `outcome` (maintain-patches.mdx,  |
| `reason_kind (RefusedEntry)` | `detail` | 4 | 4 files read refusal['reason_kind']. |
| `deciding (RuleOut)` | `deciding_condition` | 1 | lines 710,712. |
| `deduplicated (ConfigWhyReport)` | `deduplicated_repositories` | 1 | lines 338,508. |
| `ignored (PatchWhyReport) and IgnoredOut.from` | `ignored_keys; from -> tier` | 1 | line 767 reads both both['ignored'] and i['from']. |
| `from (DroppedPolicyOut, ShadowedOut, KeyOut, FactOut)` | `set_by` | 2 | test_config_v2.py:279,307,821,855 (fact/key 'from' and shadowed[].from); test_config_v2_signing.py:669 dropped[0]['from']. Also a210. |
| `shadowed (KeyOut, FactOut)` | `shadowed_values` | 1 | lines 821,855. test_sbom 'shadowed' is a different report (SBOM entry) and not counted. |
| `blocked (UpdateLayerOut)` | `message` | 1 | layer['blocked'] lines 978,1115,1135. test_config_upgrade 'blocked' is a status VALUE of another enum, not counted. |
| `drift (UpdateLayerOut.drift)` | `status` | 1 | layer['drift'] at 592,609,610,701,780. Docs guides/roll-out-config-changes.mdx also names drift (prose). |
| `chain_unusable (ConfigUpdateData)` | `message` | 1 | lines 1244,1295. |
| `verified_by` | `verified_signers (a159) / signer_identities (m2)` | 4 | 4 files read layer/row/report['verified_by']. The task lists two different new names (verified_signers vs signer_identities); resolve first. |
| `requires_changed (PushReport)` | `requires_change` | 1 | line 691 _payload(drift)['requires_changed'] == {'from','to'}. |
| `cascade_tags_written (CopyReport, PushReport), aliases_written` | `rolling_tags_written, default_tags_written` | 2 | cascade_tags_written read in 2 files (config_push 4 lines). aliases_written has no consumer. |
| `aliases (CascadeReport) and AliasState values` | `rolling_tags / RollingTagState` | 1 | report['aliases'].values() with state['type'] == 'absent'/'present' (lines 198-207). The variant values not_an_index / would_empty_index have no test hits (m2). |
| `blobs (CopyReport)` | `blob_counts` | 1 | ['blobs']['uploaded'] lines 302,307; a023 uploaded -> uploaded_count. |
| `layers (PushReport), mounted, uploaded` | `layer_counts, mounted_count, uploaded_count` | 1 | report['layers']['mounted'\|'uploaded'] lines 77-88. Bare 'layers' appears in ~44 files but is OCI manifest layers (not counted). |
| `referrers_copied / sidecars_copied (CopyReport)` | `copied_referrer_count / copied_sidecar_count (m3: *_copied_count)` | 1 | lines 480, 715. Task gives two differing new names (a011/a017 vs m3). |
| `companions_installed (PatchSyncReport)` | `installed_companion_count` | 2 | 3 reads. |
| `keep_builds (PruneSelection)` | `keep_build_count` | 1 | line 224. |
| `root_sha256 (PruneIndexReport)` | `root_digest` | 1 | line 202. |
| `roots (RegenerateEntry)` | `root_document_count` | 1 | line 996 outcome['items'][0]['roots']. |
| `ListingSummary total / verified / unverified / refused (SbomListingRep` | `*_count and candidate_counts` | 5 | ~5-7 files read listing['summary'][...] or flat total/verified/unverified/refused keys; restructure x01 also moves status and verification to root. |
| `success (ListingStatus)` | `succeeded` | 5 | grep -q '"status": *"success"' in 2 doc_scripts; status 'success' dict in test_sbom:214,912. |
| `completed (SweptStatus)` | `succeeded` | 4 | rows[tag]['status'] == 'completed' in 4 files (test_push row at :197 may be SignedPlatformReport). |
| `completed / no_op (ProfileOutcomeKind, SelfSetupStatus)` | `written / unchanged` | 2 | test_self_setup status/outcome asserts at 171,333,433,459,799,891,944; docs self.md:116 names the values. Also skipped_dirty (test_self_setup:837, self.md) and skipped_unwritable (test_self_setup, tes |
| `already_adopted` | `unchanged` | 3 | status asserted at test_config_setup:199. |
| `already_current` | `unchanged` | 5 | 4 tests/scripts + 1 doc. |
| `checked (ConfigUpdateStatus)` | `update_available` | 2 | test_managed_config.py:1014; config.md:128. |
| `not_moved (ConfigUpgradeStatus)` | `unchanged` | 2 | asserts at 323,449,456. |
| `cached / would_fetch (PullStatus)` | `unchanged / would_pull` | 3 | _dry_run_status asserted == 'cached'/'would_fetch'. |
| `conflict (ImportedTag status)` | `skipped_conflict` | 3 | test_package_import:432,598. |
| `present (ExportPlatformWord/ImportPlatformWord)` | `unchanged` | 1 | line 364 manifests[].status == 'present'. |
| `planned (CopyStatus)` | `would_copy` | 2 | test_package_copy:370 report['status'] == 'planned'. test_package_cascade 'planned' is the PlannedWrite list key, not this. |
| `absent (RemovedStatus, PruneAction)` | `unchanged` | 1 | lines 338,358. Other 'absent' hits (env_state status in test_hardening_input/test_shell_state_report) are a different enum, not listed. |
| `launchers (CleanKind)` | `launcher` | 2 | item['kind'] == 'launchers' at test_clean:213; docs deferred-packages.mdx:124. Other 'launchers' hits are vendor manifest keys (not renamed). |
| `BuildInfo.timestamp / target` | `built_at / target_triple` | 1 | line 215-218 asserts set(payload['build']) == {'timestamp','profile','target','rustc'} and build.timestamp. |
| `output_dir (ExportReport, VendorReport)` | `output_path` | 4 | 4 files. |
| `shims (SelfSetupData)` | `env_files` | 1 | lines 334,795. |
| `toolchain_home (ShellStateReport, VerboseShellState)` | `toolchain_tree` | 5 | 7 test files + 1 doc_script (python -c reading json) + test/bench/shell_latency.py. src/toolchain_fixtures.py is a shared helper, so test_* callers inherit it. |
| `namespace (IntegrationAttribution, NamespaceAttribution)` | `integration_key` | 5 | row['namespace'] over env['integrations'] rows in 4 tests + env-composition.md; test/manual/INTEGRATIONS.md has samples. 'package' on the same rows stays (a053). |
| `package (AnnounceReport, ClaimReport)` | `identifier` | 5 | test_announce.py:1929 json.loads(stdout)['package']; three fixture JSONs and test_announce_e2e_evidence classify_report({'package':...}). |
| `rekor_log_index (SignatureEntry)` | `transparency_log_index` | 5 | 6 files; doc_script greps '"rekor_log_index"'. The fixture JSON may be a cosign/rekor payload rather than an ocx report. |
| `tlog_index (IndexSignReport)` | `transparency_log_index` | 1 | lines 74,100. |
| `format_version (PatchFreezeReport)` | `snapshot_version` | 1 | report['format_version'] at 304,374. The other ~10 format_version files are the static index config.json/index.json format (test/src/static_index.py, test_index_servable_snapshot.py), not renamed. |
| `expires (catalog document)` | `expires_at` | 4 | test helpers WRITE document['expires'] into hand-built catalogs (index_signing.py:189, static_index.py:190) and read it back (test_index_sign:78,113): both sides must move together. |
| `expires_high_water (state/index_catalog)` | `highest_expires_at` | 2 | docs only, no test reads it. |
| `render_stamp.v2.json, previous_shell_dir, shell_dir` | `render_marker.json, previous_render_dir_name, render_dir_name` | 5 | stamp['shell_dir'] / ['previous_shell_dir'] in 4 test files; filename render_stamp.v2.json in 2 test files + 2 docs files. Also test/src toolchain helpers (read_render_stamp). |
| `project_root (launch record ToolchainRecord)` | `project_dir` | 5 | scripts/launcher_blob_check.sh:231 hand-writes the record and scripts/tests/test_launcher_blob_check.py:44 reads it; test_trampoline_exec:1209 WRITES record['project_root'] to forge a record. Docs sam |
| `unset (DirectRecord)` | `unset_keys` | 2 | test_vendor_launcher:237 document['unset']; launcher_blob_check.sh:79 writes a direct record. |
| `identifier (launch record DeferredRecord, PackageRow)` | `pinned_identifier` | 5 | launcher_blob_check.sh:220 writes {"kind":"deferred",...,"identifier":...}; test_lazy_loading:678,1706 read/forge it. record['packages'] rows read in test_execution_records.py (~8 sites) and test_exec |
| `paths (vendor-manifest HardlinkGroup)` | `files` | 2 | vendor_fixtures.py:163 group['paths']. |
| `target (vendor-manifest SymlinkEntry)` | `link_target` | 3 | entry['target'] over package['symlinks'] at test_vendor:1109,1195,1211. |
| `--verify / --no-verify (ocx login)` | `--probe / --no-probe` | 5 | login --no-verify argv in test_login.py:69,190 and test_user_file_publish.py:236; docs name both flags. Other --verify/--no-verify hits are git or other verbs. |
| `index_root_digest_mismatch, index_root_not_found` | `root_document_digest_mismatch, root_document_not_found` | 3 | slug asserted on error.detail. |
| `no_host_leaf` | `no_host_platform_manifest` | 2 | slug matched in the cosign fixture. |
| `target_not_an_index` | `target_not_an_image_index` | 5 | asserted as envelope['error']['detail'] (test_attest:1156). |
| `integration_namespace_invalid, digest_missing/missing_digest, tlog_bin` | `(per s00-s28, x00)` | 1 | All of these appear only in the hand-written slug table in exit-codes.md (1 file); no test asserts them. |

### Cross-cluster conflicts found and fixed

- **one_name_two_types** (c01_identity_names:x03, c01_identity_names:x08, c01_identity_names:p05): After the p05 restructure, `identifier` is PackageRef in every report row, but ClosureEdgeOut.identifier (c01 x03, keep) still holds a PinnedPackageRef. In ClosureOut the edge key then names a node by `pinned_identifier` on ClosureDepOut but `identifier` on ClosureEdgeOut. In the launch record, PackageRow and DeferredRecord become `pinned_identifier` (x08, m01) while DependencyRow.identifier (pinn Fix: ClosureEdgeOut.identifier -> pinned_identifier (R6(b), same R2 cause as p04). DependencyRow.identifier -> pinned_identifier. Only the published metadata key `Dependency.identifier` keeps its spelling (R11); a report or state row is not that key.
- **one_name_two_types** (c01_identity_names:m05): m05 keeps `packages` while listing '[object] / [string]', which breaks R2. `packages` is [string] in CatalogPreviewEntry, EntrypointConflictOut and RuleOut, but an array of rows in InspectReport (released), ExportReport and VendorReport. The same concept, rows per package, is `items` in 18+ reports including ImportReport (the export pair) and in every map the owner decided to turn into `items`. Ve Fix: Rename the four row arrays to `items`: InspectReport.packages (flows into the vendor manifest top level), ExportReport.packages, VendorReport.packages, VendorTree.packages. `packages` then stays [string] only. One released rename (InspectReport) with R6(b) cause.
- **one_name_two_types** (a139): PatchWhyReport.ignored -> `ignored_keys` (row a139) collides in type with ConfigTestData.ignored_keys, which is [@IgnoredKey {key, message}]; the new field would be [@IgnoredOut {key, tier}]. The c07b concept table already says `ignored_statements`, so row and table disagree. Fix: PatchWhyReport.ignored -> ignored_statements (matches the schema text 'Statements of the other world this host ignores').
- **contradicts_decided** (new:CleanEntry.dry_run, new:PackageCascadeRepair.dry_run, new:PruneOutcome.dry_run): The owner decided 'dry_run booleans become status values (R4)', but no settled row touches the three that remain: CleanEntry.dry_run, PackageCascadeRepair.dry_run and PruneOutcome.dry_run (all released booleans). Fix: CleanEntry: drop dry_run, add status = deleted | would_delete. PruneOutcome: drop dry_run; PruneTag.status already carries would_delete. PackageCascadeRepair: drop dry_run, add RepairEntry.status = repaired | would_repair | unchanged. R8: no old key beside the new one.
- **one_concept_two_names** (a127, c07b_lists_bools:m5): RuleOut.mark and UnsupportedRuleOut.mark: c04 a127 says `reason`, c07b m5 says `detail`. In c04, RuleOut.reason (prose) also becomes `message`, so `reason` would hold a slug next to the prose field. Fix: detail for both defs. R5: a stable machine slug is `detail`; `reason` is an enum of reasons and `mark` is an open set. RuleSetOut.detail already has this shape.
- **one_concept_two_names** (a159, c09_state_files:m2, a279): verified_by on ConfigLayerOut, ConfigUpgradeReport, RuleSetOut and RuleSetWhyOut is `verified_signers` in c07b a159 but `signer_identities` in c09 m2, and the same list in the config-chain state file is `signer_identities` (a279). c09's concept table says it 'follows the c07b outcome', which is wrong. Fix: signer_identities everywhere (reports and state file). Glossary term 'signer identity'.
- **one_concept_two_names** (a059, c02_from_to_source:m01): SupersededBase.successor is `successor_source` in c01 a059 and `successor_reference` in c02 m01. R3 forbids a type word on a reference that accepts several forms, and `reference` is on the type-word list. Fix: successor_source (pairs with SuccessorOut.source, RuleSetOut.source).
- **one_concept_two_names** (a190, c07a_paths:x03, a039): The absolute path of an ocx.toml has three names: Note.manifest -> `path` (c04 a190), -> `toolchain_file` (c07a x03), and the c07a concept table says `project_file`. StatusReport.project -> toolchain_file (a039) is the same concept (global-tier file is $OCX_HOME/ocx.toml, so it is not always a project file). Fix: toolchain_file for StatusReport.project and Note.manifest (toolchain_manifest_unparsed variant). Drop `project_file` from the concept table.
- **contradicts_decided** (a173, a176, c07a_paths:m01, c07a_paths:m02): c04 keeps Note.symlinked_candidate_skipped.ancestor and Note.paths_near_miss.canonical (a173, a176), while c07a renames both to `project_dir` (m01, m02). Both fields are project directories. Fix: Rename both to project_dir (R2: project_dir is already ShellStateReport, SelectionReport and ScopeReport). `candidate` and `entry` stay.
- **one_concept_two_names** (a011, a017, c08_terms:m3): CopyReport.referrers_copied / sidecars_copied: c06 gives copied_referrer_count / copied_sidecar_count and explicitly rejects the `referrers_copied_count` style; c08 m3 gives referrers_copied_count / sidecars_copied_count. Fix: copied_referrer_count and copied_sidecar_count (c06). The count noun is singular, as in blob_count and referrer_count.
- **one_concept_two_names** (a000): PatchSyncReport.bases_checked: row says checked_base_package_count, c06 concept table says checked_base_count. The counted bases include the global root, which is not a package, so the `package` word is false for some of them. Fix: checked_base_count (siblings installed_companion_count, updated_descriptor_count; noun `base` as in unannotated_bases).
- **one_concept_two_names** (a098, a220): Two rows disagree with their own cluster's concept table: PatchFreezeReport.format_version is `snapshot_version` in the row but `snapshot_schema_version` in the c02 table; ConfigUpdateData.policy is `refresh` in the row but `refresh_policy` in the c08 table. Fix: Rows stand: snapshot_version (pairs with LockStatus.lock_version) and refresh (echoes the authored key managed.refresh, R10; also frees `policy`, which is the PolicyReport object in EnvStateReport). Tables are stale; no override needed.
- **one_concept_two_names** (c10_error_slugs:s02, c10_error_slugs:s03, c10_error_slugs:m02): s02 renames tlog_binding_mismatch -> transparency_log_binding_mismatch, but m02 says the same slug and transparency_body_mismatch stay unchanged. Left alone, transparency_body_mismatch is the only released slug that spells the concept `transparency` without `log` next to four transparency_log_* slugs and the two renamed ones. Fix: s02 and s03 apply. Also transparency_body_mismatch -> transparency_log_body_mismatch (R6(b), same R2 cause as s02).
- **one_name_two_types** (a208): ClosureOut.deps -> `dependencies` makes the name hold [ClosureDepOut] one level above ClosureDepOut.dependencies = [ClosureEdgeOut] in the same report, next to DependencyNode.dependencies = [DependencyNode] and the published Bundle.dependencies. Also, `deps` is not false and is the established OCX word (`ocx package deps`, `${deps.NAME}`), so the released rename has no R6 cause. Fix: Keep ClosureOut.deps. Nothing else renames.
- **rule_violation** (a113, a114): BuildInfo.timestamp -> built_at and CommitInfo.timestamp -> committed_at rename two released names only for the R4 `_at` ending. R6 allows R4 as a cause only for counts (d); `timestamp` is not false and both fields hold the same instant type, so there is no R6 cause. Fix: Keep `timestamp` in both. If the owner wants `_at` on released instants, that needs an explicit owner exception to R6.
- **one_concept_two_names** (c09_state_files:a263, c09_state_files:x2, a040, c02_from_to_source:x02): Project-or-global toolchain scope has three spellings: ScopeReport {type, project_dir} (reports), RenderStampV2.scope as a tagged union (c09 x2), and ToolchainRecord.tier project|global plus a flat project_dir (launch record, untouched by c09). The glossary lists 'toolchain tier' and 'global tier' as avoid forms, and `tier` already means config tier in HookStatus, Reason and IgnoredOut (a211). Fix: ToolchainRecord.tier -> scope = {"type":"project","project_dir":"<abs>"} | {"type":"global"}, the shape of ScopeReport and RenderStampV2.scope; a263 (project_root -> project_dir) moves inside it. Enum ToolchainTier -> ToolchainScope; RecordError::TierMismatch disappears by construction. Record is un

### Open questions raised by the clusters

- [c01_identity_names] Identity triple on released rows: ClosureDepOut, DependencyNode, FlatDependency and InstallEntry keep the key `identifier` but its value loses the digest (or becomes the as-given form). A consumer reading `identifier` as pinned silently gets an unpinned string. Lighter option: rename the old key to pinned_identifier only, add `digest`, add no new `identifier`. Which one?
- [c01_identity_names] Node and edge join: ClosureEdgeOut.identifier stays pinned (R11 mirror of authored metadata) while the ClosureDepOut node's `identifier` becomes digest-stripped, so a consumer that looked nodes up by edge identifier must now use pinned_identifier. Acceptable, or keep edges and nodes on one spelling?
- [c01_identity_names] CascadeReport.identifier is the physical location and `logical` the asked-for name, while PruneOutcome (after a053) has identifier as named plus repository as physical. The role of `identifier` differs between the two reports. Kept as is; fix means flipping CascadeReport to identifier (as named) plus repository (physical).
- [c01_identity_names] ClaimReport.name is dropped because it equals the claimed identifier by construction (root_name). If the owner wants the index-root echo kept as a separate key, keep `name` and still rename package to identifier.
- [c01_identity_names] R2 is read at JSON kind (string, integer, array, object). Under that reading `packages` ([string] vs [object]) and `repository` (registry-less vs registry-qualified) are not breaks. A stricter element-level reading would force renames of CatalogPreviewEntry.packages, EntrypointConflictOut.packages and CatalogEntry.repository.
- [c01_identity_names] BuildInfo.target (target triple) must take target_triple in the term cluster, otherwise CopyReport.target and ErrorContext.target clash with it. Likewise the object-valued `source` fields (EnvEntry, PatchTestEntry, AppliedReport, AliasState, SlotRow) belong to the source/from/to cluster.
- [c01_identity_names] with_names to with_packages also changes the env-state wire (ocx_config Pinned). Display-only with serde default, so older state decodes with an empty list; the 0.7.0 note should say so (R12).
- [c01_identity_names] PackageInspect.name (x02) is low confidence: dropping the raw typed text under ocx package inspect loses an echo some script may read.
- [c02_from_to_source] from/to: I keep them as the one before/after concept across SelfUpdateData, ConfigUpgradeReport, RequiresChanged and BindingChange. A strict reading of R2 (one name, one value type) would force a word on each. Confirm the transition-pair reading.
- [c02_from_to_source] The `source` family costs five released breaking renames: SlotRow, AliasState, AppliedReport, EnvEntry and PatchTestEntry. The alternative is to leave them and accept R2 gaps. Confirm, especially x03 `provenance` (low confidence) and the type rename SourceReport to OriginReport.
- [c02_from_to_source] `key` now means an environment variable name and a config key; both are names of entries in a key/value table, so I treated it as one concept. Say if you want `env_key` / `config_key` instead.
- [c02_from_to_source] x02 ScopeReport.root to project_dir is a released rename. If you refuse it, ConfigWhyReport.root needs a word (for example root_reference) to satisfy R3.
- [c02_from_to_source] ConfigUpgradeReport.to (successor root) and SuccessorOut.source (successor root reference) are the same value under two names. I left them, because `to` pairs with `from` and `source` mirrors the [managed] key; unify only if you want.
- [c02_from_to_source] CommitInfo.timestamp: I derived committer time from the vergen-gix code. The description says author date, which is stale. Not confirmed with a real build.
- [c02_from_to_source] carrier_bytes is kept under R4 (unit allowed), which departs from IC-08 text that sizes end `size`. Confirm R4 wins over IC-08 here.
- [c03_digests] AliasState, IndexFinding and WriteOutcome ship the gather-time alias digest under three released names (digest, live, expected). The plan folds them into observed_digest and keeps `live` only for the write-time re-read. If the owner wants a smaller release delta, the fallback is to keep the released names and accept the R2 split (I recommend against it).
- [c03_digests] WriteOutcome.dropped is a participle for a list (R4 says lists are plural nouns); kept because R6 does not list it as a cause for a released name. If the owner wants R4 applied to lists too, dropped_digests is the name.
- [c03_digests] Other `digest` spellings of a manifest digest sit outside this cluster: ConfigUpdateData.digest and RuleSetOut.digest next to PushReport.manifest_digest, PatchPublishReport.manifest_digest and ConfigLayerOut.manifest_digest. Their cluster owner should check that against R2.
- [c03_digests] CommitInfo.sha description still says 40-character SHA-1; a doc fix, not a name change.
- [c04_status_message] ConfigUpdateData.chain_unusable and Config/PatchWhyReport.fallback become a bare `message`; presence used to signal the state. Alternative: keep the names. Chosen because R5 binds unreleased names and DependenciesTrace.message is the precedent.
- [c04_status_message] lock_refusal and exec_policy_warning stay (released, thing-first) while the unreleased equivalents become `message`. Owner may prefer message for both, a released break on two reports.
- [c04_status_message] x401 splits `kind` into category plus detail on the three swept-tag rows. That changes what released `kind` holds, so it needs a ledger entry. A rename to `detail` alone would put a category word in a slug field when no slug exists.
- [c04_status_message] RuleOut.mark -> reason makes the field a string slug set. It should become a named open enum like PruneReason, so the schema documents the values (api_too_new, script_budget, unknown_kind, ...).
- [c04_status_message] WriteOutcome.reason and skipped_reason hold unions where PruneTag.reason holds a string; kept as one concept, strictly a R2 stretch.
- [c04_status_message] The Note variant tag `toolchain_manifest_unparsed` still uses `manifest` in the ocx.toml sense; that is an enum value for c05, not touched here.
- [c04_status_message] Enum type names (ProfileOutcomeKind, SessionPathOutcomeKind, LayerDrift, PruneAction, Disposition) are not wire names and were left alone.
- [c05_enum_values] a179: `skipped_conflict` chosen over `refused` for the import pin conflict (keeps the reason, exits 0); owner may prefer `refused`.
- [c05_enum_values] a171: `up_to_date` chosen over `unchanged` for ConfigUpdateStatus so it matches SelfUpdateStatus.up_to_date, because --check would otherwise return `unchanged` next to `checked`.
- [c05_enum_values] a169: RemovedStatus.absent and PruneAction.absent become `unchanged`, which drops the word `absent`; the distinction from `kept` and `removed` survives.
- [c05_enum_values] a199/a200: AttestationStatus keeps `succeeded` and ListingStatus.success becomes `succeeded` next to `partial_failure`; the participle forms (`published`, `listed`) were rejected as untrue under partial failure.
- [c05_enum_values] Follow-through on every rename: internal ocx_setup enums, --help prose (self_group.rs, config.rs, package.rs, package_copy.rs, pull.rs), unit tests, goldens and website reference pages.
- [c06_counts] x01: does the owner accept lifting status and verification out of ListingSummary to the SbomListingReport root, so candidate_counts holds only counts? The alternative keeps a mixed `summary` object and renames SbomEntry.summary instead. Both fix the R2 clash; the lift is the only one that satisfies R4 literally.
- [c06_counts] a024: LayerCounts.verified becomes verified_count, not present_count. The two are different outcomes, but if the owner wants one name for 'already in the registry', change a024 to present_count and drop the verified wording from the plain push table.
- [c06_counts] a007: the report field keep_build_count will differ from the unchanged flag --keep-builds (R9). Confirm that divergence is acceptable.
- [c06_counts] The word order modifier-noun-count (copied_referrer_count) differs from the released spelling referrers_copied. It follows the precedent of launch_identity_count, and the 0.7.0 freeze already breaks these names.
- [c07a_paths] Home unification direction (a033): chose `ocx_home` everywhere, which renames About and EnvStateReport. The alternative is bare `home` everywhere, which renames ShellStateReport and VerboseShellState. Either satisfies R2; the owner may prefer the smaller blast radius.
- [c07a_paths] Output destination (a035, x02): `output_path` in both reports follows IC-12 and R2. Keeping VendorReport.output_dir is allowed by R3's 'only ever that kind' clause if the owner wants vendor to stay a directory word.
- [c07a_paths] `toolchain_tree` carries no `_dir` although IC-08 says paths end `_path` or `_dir`. R3 and the released `toolchain_bin` argue for the bare glossary term; `toolchain_tree_dir` is the fallback if the owner wants IC-08 literal.
- [c07a_paths] Graph-path fields share the word `paths` with filesystem paths (DeduplicatedOut.paths, DependenciesTrace.paths, ConfigLayerOut.first_path, and the Paths/LocatedPaths/WarmedPaths wrapper maps). They are not filesystem locations and belong to another cluster, but the bare word holds a list of lists here and a map there (R2).
- [c07a_paths] execution-record.json uses camelCase `projectRoot` (a published shape, R11) for the project directory. Left untouched; confirm it falls outside the `project_root` to `project_dir` launch-record decision.
- [c07b_lists_bools] Installs rows: is `identifier` the identifier as requested (the old map key) with the old entry.identifier becoming pinned_identifier plus digest, or does the package-identity cluster assign those three keys differently?
- [c07b_lists_bools] ListingSummary total/verified/unverified and BlobSummary mounted/uploaded and LayerCounts keys are counts; x04, x05 and x08 only record the rows needed to settle R2 here, so the counts cluster must not rename them again.
- [c07b_lists_bools] x07: confirm UpdateLayerOut.blocked is human prose (message) and not a stable slug (detail).
- [c07b_lists_bools] x09 and x10: groups (list vs map) and mirrors (list vs env-echo string) remain R2 clashes between released names; owner decides whether authored-name maps and the PolicyReport env echo are exempt.
- [c07b_lists_bools] relaxing_policy values do not always match PolicyReport keys (config_path vs config_paths, blob_dir vs blob_dirs, plus home); that is a value fix, not a rename, and is left to the owner.
- [c08_terms] a206: if the owner prefers fewer changes to a field ocx-mirror parses, keep cascade_tags_written and name CascadeReport.aliases cascade_tags instead; this run chose the glossary term rolling_tags for both.
- [c08_terms] a218: renaming CapabilityCheckEntry.name to capability is also defensible if the owner wants no enum-typed bare name; it was kept as not required under R6.
- [c08_terms] a220: R10 could argue for the authored key refresh; refresh_policy was chosen to stay clear of legacy_refresh.
- [c08_terms] Out of cluster: WriteOutcome.reason (refused variant) holds an @Unrepairable object, which conflicts with R5 'reason is an enum'; and CopyReport.sidecars_copied and referrers_copied are integers without _count (R4/R6d). Both belong to the status and count clusters.
- [c08_terms] Def name ClosureDepOut stays (schema only); rename it to ClosureDependencyOut only if the owner wants def names to follow dependencies.
- [c09_state_files] Renamed state keys on a dev host: chain pointer, render marker, index high-water and host capabilities are derived, so old files read as torn or absent and are rebuilt once. Only the consent stamp (kept as `v`) and the pause file (kept as `paused_until`) would cost users real state if renamed. Should the owner want `v` to become `schema_version` anyway, every stamped project must consent again.
- [c09_state_files] signer_identities and first_path/other_paths must match the outcome of the c07b (lists) and c07a (paths) clusters for the report fields ConfigLayerOut.verified_by, ConfigUpgradeReport.verified_by, RuleSetOut.verified_by and ConfigLayerOut.first_path. The state keys follow the report names, not the other way round.
- [c09_state_files] Launch-record renames (`project_dir`, `unset_keys`) change the bytes the launcher decodes: the six committed shim blobs and crates/ocx_store/src/shim_inputs.sha256 must be rebuilt in the same change. The launcher generation hashes the blob, so old launchers/<G>/ and deferred/<G>/ directories are left for `ocx clean`; none exist in a release.
- [c09_state_files] `[[config_layer]]` stays singular in TOML (a246) although JSON reports use `config_layers`; the owner may rule that R2 outranks the TOML idiom.
- [c09_state_files] RenderStampV2.scope is externally tagged, not `type`-tagged (x2). Fixing it needs a V2-only scope type because the released v1 stamp shares the current one.
- [c10_error_slugs] Merges (s01/s04/s25 digest trio, s22 trust policy, s24/x00 binding, s27 serialization) each need the merged Rust rows to carry one identical code and summary; the exit-code/error contract ledger entries are also needed for every renamed released slug (errors.json is a gated document).
- [c10_error_slugs] s23 list_separator_unsettled is the weakest cause (falsehood plus confusable mirror, not a second spelling of one failure); the owner may prefer keep.
- [c10_error_slugs] s29/s30: 'claim' overlaps the glossary sense (index registration, see unclaimed_package) but is no R6 cause; kept. Owner may want shim_name_not_declared if the homonym matters.
- [c10_error_slugs] s17/s18 chose '..._platform_manifest' over the strict '..._platform'; if the owner wants shorter, 'no_host_platform' reads as 'host has no platform'.
- [c10_error_slugs] Website mentions are all one file (website/src/content/docs/reference/exit-codes.md); if it is generated from detail_rows.txt no hand edit is needed.
- [c11_cli_env] a236: OCX_AUTH_{REGISTRY}_USER kept (R9, no false name). If the owner wants one spelling for username across env, renaming to _USERNAME is a released env break needing a hidden fallback; confirm keep.
- [c11_cli_env] a239: summary text of OCX_TOOLCHAIN_DIR in crates/ocx_env/src/vars.rs:296 says 'toolchain homes' (glossary avoid); reword to 'toolchain trees' in the same change.
- [c11_cli_env] d001/a242/a243: Rust-internal names (options::Verify, pkg_root fields and helpers, self_view fields) are not interfaces; rename in place with the ids.
- [c11_cli_env] a234: package test --output has no value_name, so help prints <OUTPUT> while export, package export and package sbom print <PATH>; optional cosmetic alignment, not a name change.
