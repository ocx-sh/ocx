// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx config history` - dispatcher for the commands over the recorded configuration moves.

use std::process::ExitCode;

use clap::Subcommand;

use super::boxed;

/// Go back to an earlier configuration of this host.
#[derive(Subcommand)]
pub enum ConfigHistoryGroup {
    /// Forget the move `ocx config upgrade` recorded.
    #[command(long_about = "\
        Forget the move `ocx config upgrade` recorded.\n\n\
        The host returns to the configuration its seed names. On a host seeded with a package the \
        command removes the recorded chain, with no network access. On a host seeded directly with a \
        `config.v2` document it refreshes the seed's own chain, and fails like `ocx config update` \
        when that chain cannot be fetched or read. Rule-set pins stay.\n\n\
        After several moves the host returns to its seed, not to the previous successor. There is no \
        redo; run `ocx config upgrade` to move again.\n\n\
        The `status` is `undone`, or `unchanged` when no move is recorded. Both exit 0.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/config/#config-history-undo>")]
    Undo(super::config_history_undo::ConfigHistoryUndoArgs),
}

impl ConfigHistoryGroup {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        match self {
            ConfigHistoryGroup::Undo(args) => boxed(move || args.execute(context)).await,
        }
    }
}
