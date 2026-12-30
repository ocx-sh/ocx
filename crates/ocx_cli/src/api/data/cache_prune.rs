// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Report data for `ocx cache prune`.

use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use ocx_console::{Cell, DataInterface};
use ocx_oci::blob_lookup::prune::{PruneOutcome, RemovalKind, RemovalResult};
use ocx_util::size::ByteSize;
use ocx_util::time::Timestamp;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// What a removal was of.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum CachePruneKind {
    /// A cache entry.
    Blob,
    /// An abandoned temporary file.
    Temp,
}

/// What happened to one selected entry.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum CachePruneStatus {
    /// The entry was removed.
    Deleted,
    /// A dry run: the entry would be removed.
    WouldDelete,
    /// The entry could not be removed or listed.
    Failed,
}

/// One entry a prune selected.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CachePruneEntry {
    /// What the entry is.
    pub kind: CachePruneKind,
    /// What happened to it.
    pub status: CachePruneStatus,
    /// Where the entry is, or was.
    pub path: PathBuf,
    /// Size of the entry.
    pub size_bytes: ByteSize,
    /// When the entry was last used.
    pub last_used_at: Timestamp,
}

/// What a prune removed, or would remove in a dry run, and what the cache holds afterwards.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CachePrune {
    /// The selected entries, in removal order.
    pub items: Vec<CachePruneEntry>,
    /// Cache entries left: those that could not be removed count, those that could not be listed do not.
    pub remaining_count: u64,
    /// Size of the entries left.
    pub remaining_bytes: ByteSize,
}

impl CachePrune {
    pub fn new(outcome: &PruneOutcome) -> Self {
        let items = outcome
            .removals
            .iter()
            .map(|removal| CachePruneEntry {
                kind: match removal.kind {
                    RemovalKind::Blob => CachePruneKind::Blob,
                    RemovalKind::Temp => CachePruneKind::Temp,
                },
                status: match removal.result {
                    RemovalResult::Deleted => CachePruneStatus::Deleted,
                    RemovalResult::WouldDelete => CachePruneStatus::WouldDelete,
                    RemovalResult::Failed(_) => CachePruneStatus::Failed,
                },
                path: removal.path.clone(),
                size_bytes: ByteSize::from(removal.size),
                last_used_at: instant(removal.last_used),
            })
            .collect();
        Self {
            items,
            remaining_count: outcome.remaining_count,
            remaining_bytes: ByteSize::from(outcome.remaining_bytes),
        }
    }

    /// The plain output's line on stderr, e.g. `1.90 GB in 310 entries remain`.
    pub fn remaining_line(&self, dry_run: bool) -> String {
        let (noun, verb) = match self.remaining_count {
            1 => ("entry", "remains"),
            _ => ("entries", "remain"),
        };
        let verb = if dry_run { "would remain" } else { verb };
        let size = DataInterface::decimal_bytes(self.remaining_bytes.get());
        format!("{size} in {} {noun} {verb}", self.remaining_count)
    }
}

/// A time outside the calendar's range is its last instant.
fn instant(at: SystemTime) -> Timestamp {
    let seconds = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX));
    Timestamp::from(DateTime::from_timestamp(seconds, 0).unwrap_or(DateTime::<Utc>::MAX_UTC))
}

impl Printable for CachePrune {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "CachePrune";

    /// Table `Type Status Size Last Used Path`.
    fn print_plain(&self, data: &DataInterface) {
        let mut columns: [Vec<Cell>; 5] = Default::default();
        for entry in &self.items {
            columns[0].push(Cell::from(match entry.kind {
                CachePruneKind::Blob => "blob",
                CachePruneKind::Temp => "temp",
            }));
            columns[1].push(Cell::from(match entry.status {
                CachePruneStatus::Deleted => "deleted",
                CachePruneStatus::WouldDelete => "would_delete",
                CachePruneStatus::Failed => "failed",
            }));
            columns[2].push(Cell::from(DataInterface::decimal_bytes(entry.size_bytes.get())));
            columns[3].push(Cell::from(entry.last_used_at.to_string()));
            // A name from the cache directory, so neutralized before it reaches a terminal.
            columns[4].push(Cell::from(sanitize_for_terminal(&entry.path.display().to_string())));
        }
        let headers: [ocx_console::Column; 5] = [
            "Type".into(),
            "Status".into(),
            "Size".into(),
            "Last Used".into(),
            "Path".into(),
        ];
        data.print_table(&headers, &columns);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_remaining_line_counts_in_units_of_1000() {
        let report = |count, bytes| CachePrune {
            items: Vec::new(),
            remaining_count: count,
            remaining_bytes: ByteSize::from(bytes),
        };
        assert_eq!(
            report(310, 1_900_000_000).remaining_line(false),
            "1.90 GB in 310 entries remain"
        );
        assert_eq!(report(1, 5).remaining_line(false), "5 B in 1 entry remains");
        assert_eq!(report(0, 0).remaining_line(true), "0 B in 0 entries would remain");
    }

    #[test]
    fn times_end_in_z_and_carry_no_fraction() {
        let at = SystemTime::UNIX_EPOCH + Duration::new(1_756_000_000, 5);
        assert_eq!(instant(at).to_string(), "2025-08-24T01:46:40Z");
    }
}
