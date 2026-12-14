// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The stderr notice for a key of a `[trust]` table in `ocx.toml` that OCX ignores.
//!
//! The reader stays tolerant, so a misspelled `builder` would drop a pin without a word; the notice names it.
//! A line carries the file, the table and the key, never a value.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

/// Lines printed per file before one summary line stands for the rest.
const MAX_NOTICES: usize = 10;

/// Lines printed so far by this process; the key is the whole line.
static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The notice lines for the unknown keys of the `[trust]` tables in `text`, at most [`MAX_NOTICES`] and a summary.
#[must_use]
fn trust_key_notices(path: &Path, text: &str) -> Vec<String> {
    let found = ocx_trust::unknown_keys::unknown_keys_in_ocx_toml(text);
    let shown = path.display().to_string();
    let file = ocx_config::terminal::escape_for_terminal(if shown.is_empty() { "ocx.toml" } else { &shown });
    let mut lines: Vec<String> = found
        .iter()
        .take(MAX_NOTICES)
        .map(|unknown| {
            let table = ocx_config::terminal::escape_for_terminal(&unknown.table);
            let key = ocx_config::terminal::escape_for_terminal(&unknown.key);
            format!("{file}: unknown key `{key}` in `{table}` is ignored")
        })
        .collect();
    if found.len() > MAX_NOTICES {
        lines.push(format!(
            "{file}: {} more unknown keys in `[trust]` are ignored",
            found.len() - MAX_NOTICES
        ));
    }
    lines
}

/// Print each notice of `trust_key_notices` once per process, through the diagnostics channel.
pub fn warn_unknown_trust_keys(path: &Path, text: &str) {
    warn_once(trust_key_notices(path, text), &SEEN, |line| {
        ocx_util::diagnostic_warn!("{line}");
    });
}

/// Hands `emit` each line `seen` does not hold yet, which gains it; `seen` is a lock so one set serves every thread.
fn warn_once(lines: Vec<String>, seen: &Mutex<BTreeSet<String>>, mut emit: impl FnMut(&str)) {
    let mut seen = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for line in lines.into_iter().filter(|line| seen.insert(line.clone())) {
        emit(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPO: &str = "[[trust.policy]]\nscope = \"a\"\nbuider = \"secret-value\"\nsigners = []\n";

    fn notices(text: &str) -> Vec<String> {
        trust_key_notices(Path::new("proj/ocx.toml"), text)
    }

    #[test]
    fn a_misspelled_builder_names_file_table_and_key() {
        assert_eq!(
            notices(TYPO),
            ["proj/ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored"]
        );
    }

    #[test]
    fn the_notice_never_holds_a_value() {
        assert!(notices(TYPO).iter().all(|line| !line.contains("secret-value")));
        assert!(!notices(TYPO).is_empty());
    }

    #[test]
    fn an_escape_sequence_in_a_key_is_escaped() {
        let text = "[[trust.policy]]\n\"a\\u001b[2Jb\" = 1\n";
        let found = notices(text);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("\\u{1b}"), "{}", found[0]);
        assert!(!found[0].contains('\u{1b}'));
    }

    #[test]
    fn an_empty_path_reads_ocx_toml() {
        let found = trust_key_notices(Path::new(""), TYPO);
        assert_eq!(
            found,
            ["ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored"]
        );
    }

    #[test]
    fn more_than_ten_keys_end_in_one_summary_line() {
        let keys: String = (0..13).map(|i| format!("k{i} = 1\n")).collect();
        let found = notices(&format!("[[trust.policy]]\n{keys}"));
        assert_eq!(found.len(), MAX_NOTICES + 1);
        assert!(found[..MAX_NOTICES].iter().all(|l| l.contains("unknown key `k")));
        assert_eq!(
            found[MAX_NOTICES],
            "proj/ocx.toml: 3 more unknown keys in `[trust]` are ignored"
        );
    }

    #[test]
    fn a_notice_already_seen_is_not_repeated() {
        let seen = Mutex::new(BTreeSet::new());
        let mut emitted = Vec::new();
        for _ in 0..2 {
            warn_once(notices(TYPO), &seen, |line| emitted.push(line.to_owned()));
        }
        assert_eq!(emitted, notices(TYPO));
    }

    #[test]
    fn the_public_warning_records_its_notice_in_the_process_wide_set() {
        let path = Path::new("pass-through-unique/ocx.toml");
        warn_unknown_trust_keys(path, TYPO);
        warn_unknown_trust_keys(path, TYPO);
        let line = "pass-through-unique/ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored";
        assert!(SEEN.lock().unwrap().contains(line));
    }

    #[test]
    fn a_clean_trust_table_yields_no_notice() {
        assert!(notices("[[trust.policy]]\nscope = \"a\"\nbuilder = \"x\"\nsigners = []\n").is_empty());
        assert!(notices("[tools]\n").is_empty());
    }
}
