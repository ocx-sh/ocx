// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Subcommand;

use super::boxed;

/// Manage the blob cache.
#[derive(Subcommand)]
pub enum Cache {
    /// (experimental) Remove what the cache limits do not keep.
    #[command(long_about = "\
        (experimental) Remove what the cache limits do not keep.\n\n\
        Removes blobs not used for longer than the age limit, then the longest unused ones until the \
        rest fits the size limit, and temporary files a download or an earlier prune abandoned. \
        The limits are `[cache] max_age` and `max_size`; `--max-age` and `--max-size` replace them for \
        this run. Without any limit only the abandoned temporary files go.\n\n\
        A directory with `blobs/` that overlaps the OCX home or a `[blobs] dirs` entry, or that holds no \
        `ocx-cache.json` (an export, for one), is refused, also with `--dry-run`. Under `[cache] read_only` \
        only `--dry-run` works.\n\n\
        With `--format json` the report lists each removal in `items`, with `remaining_count` and \
        `remaining_bytes`.\n\n\
        Exits 75 when another prune holds the cache for 60 s, 77 or 74 when the cache cannot be locked or \
        listed, or when an entry cannot be removed (then after the report), 78 when no cache directory is \
        set, a limit is invalid or the directory is refused, and 81 under `[cache] read_only`. An entry that \
        cannot be listed counts as failed; a dry run reports it and exits 0.\n\n\
        Details: <https://ocx.sh/docs/reference/command-line/cache/#cache-prune>")]
    Prune(super::cache_prune::CachePrune),
}

impl Cache {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        match self {
            Cache::Prune(prune) => boxed(move || prune.execute(context)).await,
        }
    }
}
