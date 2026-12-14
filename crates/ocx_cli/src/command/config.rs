// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx config` — corporate managed-configuration commands (`adr_managed_config_tier.md`).
//!
//! `test` and `push` share `validate_managed_config_payload`, so the pre-publish check is what
//! publishing enforces.

use std::process::ExitCode;

use clap::Subcommand;

use super::boxed;

/// Manage the corporate managed-configuration tier (`[managed]`).
///
/// Decoupled from `ocx self update`: this tier tracks an operator-published
/// `config.toml` artifact, not the ocx binary itself.
///
/// The payload is synced from an OCI registry and merged above the user config
/// on every invocation. It travels as an ordinary OCX package whose content is
/// one `config.toml`, so publishing, versioning, cascade tags and rollbacks
/// behave exactly like packages.
#[derive(Subcommand)]
pub enum ConfigGroup {
    /// Adopt (or clear) the corporate managed-config tier.
    #[command(long_about = "\
        Adopt (or clear) the corporate managed-config tier.\n\n\
        The configuration-only counterpart to `ocx self setup --managed-config`: resolves the \
        source (flag, then `OCX_MANAGED_CONFIG`, then the existing seed), synchronously fetches \
        and persists a snapshot, then writes the `[managed]` seed fence. Installs no binary and \
        touches no shell profile - built for automation and CI environments.\n\n\
        The source resolves with the same precedence as `ocx self setup --managed-config`, and \
        the adoption sequence is identical. The snapshot is fetched and persisted first, and the \
        seed fence is written only on success. A fetch failure during first adoption, or while \
        self-healing a wiped or mismatched snapshot, leaves no partial state and fails.\n\n\
        A bare re-run against an adopted seed reconciles it every time: a newer digest replaces \
        the snapshot (`refreshed`), unchanged content confirms it (`unchanged`). That \
        re-sync is best-effort: a fetch failure warns on stderr, keeps the snapshot and exits 0 \
        (`refresh_unavailable`).\n\n\
        A bare run with nothing configured at any level is a usage error (exit 64), unlike `ocx \
        self setup`, where an unresolved source is a no-op.\n\n\
        The `managed_config` status is `adopted`, `unchanged`, `refreshed`, \
        `refresh_unavailable`, `cleared`, `skipped_dirty`, `would_adopt` or `would_refresh`.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/config/#config-setup>")]
    Setup(super::config_setup::ConfigSetupArgs),

    /// Refresh the managed-config snapshot from the registry.
    #[command(long_about = "\
        Refresh the managed-config snapshot from the registry.\n\n\
        Syncs the configured source (or an explicit VERSION - tag, digest, or `tag@digest` - for \
        pins and rollbacks), always bypassing the background-refresh throttle. `--pause \
        <duration>` holds the background tick for up to 7 days; `--resume` clears the pause and \
        syncs; `--check` reports status (drift, pause, pin) and writes nothing. \
        Without a VERSION, `--pause` freezes the on-disk state with no fetch; with one it syncs \
        first and records the pause only once the sync persists. An update without `--pause` \
        clears an active pause.\n\n\
        The snapshot identity is the repository, not the tag, so a pinned snapshot still \
        satisfies the `required` gate of a seed tracking a rolling tag. A pause affects only the \
        background tick, never the `required` gate or an explicit update.\n\n\
        `--check` never modifies the pause file or any other state. It probes the manifest digest \
        of each stored layer and, for a layer that moved, reads the header of that layer and of its \
        bases, enough for the verdict and the `requires` gate. It does not repeat the body parse, \
        signature verification, the mirror gate or the size bounds. It exits 0 when there is nothing to do and 88 when an update would do \
        work (`would_update`). It exits 82, with the report printed, when a moved document needs a newer OCX. \
        A check that cannot be made fails like the update: exit 81 with `--offline`, 79 for a document the \
        registry no longer serves, 65 for a document the registry serves malformed or with a digest that does not \
        match, and 69, 75 or 80 for a registry failure. While a successor the root names cannot be read or \
        verified, the update and `--check` fail with the exit code of its cause (79, 65, 75, 69, 80 or 81).\n\n\
        The `status` is `not_configured` (no source resolved), `unchanged` (the registry matches the local \
        state, or `--pause` without a VERSION fetched nothing), `updated` (a new snapshot or chain was \
        persisted) or, with `--check`, `would_update`. A status report also lists `kill_switches`, the active \
        `OCX_NO_CONFIG_REFRESH` or `OCX_NO_CONFIG` names.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/config/#config-update>")]
    Update(super::config_update::ConfigUpdateArgs),

    /// Move this host to the successor its configuration names.
    #[command(long_about = "\
        Move this host to the successor its configuration names.\n\n\
        When the root configuration document names a `[[successor]]` this OCX can satisfy, the \
        command refreshes the whole chain of that successor and records the move in host state. \
        The seed and `OCX_MANAGED_CONFIG` are never rewritten. Accepting a successor hands it the \
        seed's authority over the keys it sets.\n\n\
        `--check` reports the offer and who signed the candidate root, and writes nothing. \
        `--revert` forgets the recorded move: on a host seeded with a package it removes the \
        recorded chain, with no network access; on a host seeded directly with a `config.v2` \
        document it refreshes the seed's own chain. Rule-set pins stay.\n\n\
        The `status` is `moved`, `would_move` (`--check`), `no_successor`, `blocked`, \
        `reverted` or `unchanged`. `blocked` means every candidate needs a newer OCX: the move fails with exit \
        82, and `--check` prints the report and exits 82. A named successor that cannot be reached, read or \
        verified fails the move and `--check` alike with the exit code of its cause (79, 65, 75, 69, 80 or 81) and an \
        error document, and no report. `--check` exits 88 for `would_move`, 82 for `blocked` and 0 for the other statuses.\n\n\
        When the root configuration, the seed itself, cannot be fetched or read, the move and `--check` both fail \
        like `ocx config update`: exit 81 with `--offline`, 79 for a document the registry no longer serves, 65 for \
        a document or payload that is malformed or fails its digest check, and 69, 75 or 80 for a registry \
        failure.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/config/#config-upgrade>")]
    Upgrade(super::config_upgrade::ConfigUpgradeArgs),

    /// Explain where the configuration comes from and which layer decided each key.
    #[command(long_about = "\
        Explain where the configuration comes from and which layer decided each key.\n\n\
        Reports the managed seed and the resolved chain of configuration documents, the effective \
        value of every key with the layer that set it and the values it shadowed, the facts and \
        patch rule sources the chain declares, and the layer keys a host-local setting overrode.\n\n\
        With a dotted KEY, only that key is reported. A key's value is its TOML inline text, so a \
        string value keeps its quotes.\n\n\
        Reads host state only; nothing is fetched or written. With no managed tier it reports \
        `source_kind` `none`.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/config/#config-why>")]
    Why(super::config_why::ConfigWhyArgs),

    /// Check a config file and preview the configuration it would produce.
    #[command(long_about = "\
        Check a config file and preview the configuration it would produce.\n\n\
        Runs the same checks `ocx config push` runs before publishing (parses as an OCX \
        config, carries no `[managed]` section, at most 64 KiB). It reports the configuration \
        this machine would resolve once the payload is adopted: default registry, registries, \
        mirrors and the `[patches]` tier. It also reports the machine's own `[managed]` posture. \
        Keys this OCX does not recognize are listed as warnings and do not fail the run. They \
        are equally typos and settings a newer OCX understands.\n\n\
        Keys inside a `[mirrors]` entry are not checked.\n\n\
        Validates locally; nothing is published, adopted, or written. Exits 78 when the file \
        is not a publishable payload.\n\n\
        The preview reproduces the adoption fold order: this machine's discovered tiers first, \
        then the payload under test, then any explicit `--config` / `OCX_CONFIG` overlay. The \
        machine's current managed snapshot is never used, because the payload stands in for it. An overlay wins \
        over the payload only for the keys it sets.\n\n\
        The merged result also passes the gates every invocation applies. An invalid \
        `[mirrors.\"<host>\"]` entry fails the command. That means an unparseable URL, or plain \
        HTTP for a host the payload does not declare insecure. An empty `[patches] registry` \
        fails the command too.\n\n\
        `--format json` always carries `candidate`, `valid`, `registries`, `mirrors`, `plain_http` \
        and `unknown_keys`, each `[]` when empty. `default_registry`, `patches` and `managed` \
        appear only when their tier is configured.")]
    Test(super::config_test::ConfigTestArgs),

    /// Publish a config file as a `config.v2` document.
    #[command(long_about = "\
        Publish a config file as a `config.v2` document.\n\n\
        Validates the payload (must parse as an OCX config, must not contain a `[managed]` \
        section, at most 64 KiB), resolves the chain of documents it extends and refuses a \
        version conflict. The document is pushed as an OCI artifact with no layers. Fleets adopt it \
        via `ocx self setup --managed-config` and `ocx config update`.\n\n\
        The payload can never redirect the tier that fetches it, hence no `[managed]` section.\n\n\
        With `--cascade`, pushing `user-1.4.2` also advances `user-1.4`, `user-1` and `user`, so \
        fleets track a rolling tag while hosts can still pin any version.\n\n\
        `--legacy-package` publishes the older package form, which hosts still on the previous \
        configuration system read; it refuses `extends`, `requires`, `[facts]` and \
        `patches.sources`. `--platform` is valid only with it. A pipeline that pushes to a tag \
        the legacy form owns fails with exit 81 and names this flag.\n\n\
        `--deny-notices` fails the push when it would print a notice about the chain, such as a \
        base that names a successor. `--sign` signs the document; the modifiers need it.")]
    Push(super::config_push::ConfigPushArgs),
}

impl ConfigGroup {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        match self {
            ConfigGroup::Setup(args) => boxed(move || args.execute(context)).await,
            ConfigGroup::Update(args) => boxed(move || args.execute(context)).await,
            ConfigGroup::Upgrade(args) => boxed(move || args.execute(context)).await,
            ConfigGroup::Why(args) => boxed(move || args.execute(context)).await,
            ConfigGroup::Test(args) => boxed(move || args.execute(context)).await,
            ConfigGroup::Push(args) => boxed(move || args.execute(context)).await,
        }
    }
}
