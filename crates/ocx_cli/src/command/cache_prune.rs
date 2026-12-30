// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::io::ErrorKind;
use std::process::ExitCode;

use clap::Parser;
use ocx_oci::blob_lookup::prune::{self, Mode, PruneError, Removal, RemovalResult};

use crate::app::cache_limits;
use crate::{api, options};

#[derive(Parser)]
pub struct CachePrune {
    #[command(flatten)]
    limits: options::RetentionArgs,

    /// Report what would be removed; delete nothing and take no lock.
    #[arg(long)]
    dry_run: bool,
}

impl CachePrune {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let mode = if self.dry_run { Mode::DryRun } else { Mode::Remove };
        let (location, policy) =
            cache_limits::admit(context.cache_location(), mode, &self.limits, context.retention())?;
        let outcome = prune::prune(location, &policy, mode).await?;

        let report = api::data::cache_prune::CachePrune::new(&outcome);
        context.api().report(&report)?;
        if policy.max_age.is_none() && policy.max_size.is_none() {
            context.ui().warn(no_limit_warning(self.dry_run));
        }
        if self.dry_run && outcome.local_clock {
            context.ui().warn("the times are judged by the clock of this machine");
        }
        if let Some(line) = remaining_note(&report, self.dry_run, context.api().is_json(), context.api().is_quiet()) {
            eprintln!("{line}");
        }
        match failure(outcome.removals, self.dry_run) {
            Some(error) => Err(error),
            None => Ok(ExitCode::SUCCESS),
        }
    }
}

fn no_limit_warning(dry_run: bool) -> &'static str {
    if dry_run {
        "no limit is set, only abandoned temporary files would be removed"
    } else {
        "no limit is set, only abandoned temporary files are removed"
    }
}

/// The line on stderr about what is left; `None` under `--format json` and `--quiet`.
fn remaining_note(
    report: &api::data::cache_prune::CachePrune,
    dry_run: bool,
    json: bool,
    quiet: bool,
) -> Option<String> {
    (!json && !quiet).then(|| report.remaining_line(dry_run))
}

/// The error of a run that could not remove every entry: the first one, and how many failed.
/// A dry run only reports, so it never fails.
fn failure(removals: Vec<Removal>, dry_run: bool) -> Option<anyhow::Error> {
    if dry_run {
        return None;
    }
    let mut failed = removals.into_iter().filter_map(|removal| match removal.result {
        RemovalResult::Failed(source) => Some((removal.path, source)),
        _ => None,
    });
    let (path, source) = failed.next()?;
    let count = 1 + failed.count();
    let error = if source.kind() == ErrorKind::PermissionDenied {
        PruneError::EntryDenied { path, source }
    } else {
        PruneError::EntryIo { path, source }
    };
    let summary = match count {
        1 => "1 entry was not removed".to_owned(),
        _ => format!("{count} entries were not removed, the first"),
    };
    Some(anyhow::Error::from(error).context(summary))
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use ocx_exit::ExitCode;
    use ocx_oci::blob_lookup::prune::RemovalKind;

    use super::*;

    fn removal(name: &str, result: RemovalResult) -> Removal {
        Removal {
            kind: RemovalKind::Blob,
            result,
            path: name.into(),
            size: 1,
            last_used: SystemTime::UNIX_EPOCH,
        }
    }

    fn failed(kind: ErrorKind) -> RemovalResult {
        RemovalResult::Failed(kind.into())
    }

    #[test]
    fn the_first_failed_entry_decides_the_exit_code_and_all_are_counted() {
        assert!(failure(vec![removal("a", RemovalResult::Deleted)], false).is_none());
        assert!(failure(vec![removal("a", failed(ErrorKind::PermissionDenied))], true).is_none());
        for (kind, code) in [
            (ErrorKind::PermissionDenied, ExitCode::PermissionDenied),
            (ErrorKind::Other, ExitCode::IoError),
        ] {
            let removals = vec![
                removal("kept", RemovalResult::Deleted),
                removal("first", failed(kind)),
                removal("second", failed(ErrorKind::NotFound)),
            ];
            let error = failure(removals, false).expect("a failed entry is an error");
            assert_eq!(crate::exit::classify_error(error.as_ref()), code);
            let text = format!("{error:#}");
            assert!(text.starts_with("2 entries were not removed"), "{text}");
            assert!(text.contains("'first'"), "{text}");
        }
    }

    #[test]
    fn a_dry_run_says_would_be_removed() {
        assert!(no_limit_warning(true).ends_with("would be removed"));
        assert!(no_limit_warning(false).ends_with("are removed"));
    }

    #[test]
    fn json_and_quiet_print_no_remaining_line() {
        let report = api::data::cache_prune::CachePrune::new(&Default::default());
        assert!(remaining_note(&report, false, false, false).is_some());
        for (json, quiet) in [(true, false), (false, true), (true, true)] {
            assert_eq!(remaining_note(&report, false, json, quiet), None);
        }
    }
}
