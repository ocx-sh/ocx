// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Versioned, content-hashed RC-block state machine.
//!
//! The fenced block written to user shell profiles:
//!
//! ```text
//! # >>> ocx v1 a1b2c3d4 >>>
//! if [ -f "${OCX_HOME:-$HOME/.ocx}/env.sh" ]; then
//!     . "${OCX_HOME:-$HOME/.ocx}/env.sh"
//! fi
//! # <<< ocx <<<
//! ```
//!
//! The opener carries a format version and an 8-hex hash of the body; comparing it
//! with the on-disk and canonical body gives a [`BlockState`]
//! (`.claude/artifacts/adr_self_setup.md`).

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::error::Error;

/// The version this binary writes into the opener (`# >>> ocx v1 … >>>`).
const CURRENT_VERSION: u32 = 1;

/// Fence label of the shell-activation block.
pub const OCX_LABEL: &str = "ocx";

/// Fence label of the `--managed-config` `[managed]` seed block.
pub const MANAGED_LABEL: &str = "ocx managed";

/// A managed block as it appears on disk, with the spans needed to splice it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBlock {
    /// Format version parsed from the opener (`v\d+`).
    pub version: u32,
    /// Content hash parsed from the opener, if the opener carried one.
    pub marker: Option<String>,
    /// Block body between the fences, normalized to `\n` line endings.
    pub body: String,
    /// Index (in normalized lines) of the opener line.
    opener_line: usize,
    /// Index (in normalized lines) of the closer line.
    closer_line: usize,
}

/// State of a profile relative to the block this binary would write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockState {
    /// No ocx-versioned fence present.
    Fresh,
    /// Block present, same version, body matches canonical and its own marker.
    Current,
    /// Block is ocx-authored (body matches its marker) but version or hash differs.
    FormatUpgraded,
    /// Block body hash differs from its marker — the user edited it.
    Dirty,
}

/// The payload a profile carries between the fences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RcBlock {
    /// Body between the fences, e.g. `. "$OCX_HOME/env.sh"`.
    pub body: String,
}

impl RcBlock {
    /// Build the full LF-terminated fenced block for `label`.
    fn render(&self, label: &str) -> String {
        format!(
            "# >>> {label} v{CURRENT_VERSION} {hash} >>>\n{body}\n{closer}\n",
            hash = canonical_hash(&self.body),
            body = self.body,
            closer = closer_text(label),
        )
    }
}

/// Closer line for a v1-versioned fence with the given `label`.
fn closer_text(label: &str) -> String {
    format!("# <<< {label} <<<")
}

/// Version-agnostic opener for `label`, so a future v2 fence or a hashless opener is
/// still recognized and collapsed.
// ponytail: rebuilt per call; cache-by-label if this becomes a hot path.
fn opener_regex(label: &str) -> Regex {
    let escaped_label = regex::escape(label);
    // `label` is escaped, so the pattern is valid for any label.
    Regex::new(&format!(
        r"^\s*# >>> {escaped_label} v(\d+)(?: ([0-9a-f]{{8}}))? >>>\s*$"
    ))
    .expect("opener regex is a valid pattern for any label")
}

/// Normalize a body for hashing/matching: CRLF/CR → LF, strip a single trailing
/// newline so a body compares equal regardless of how it was spliced.
fn normalize(body: &str) -> String {
    let unix = body.replace("\r\n", "\n").replace('\r', "\n");
    unix.strip_suffix('\n').map(str::to_string).unwrap_or(unix)
}

/// Canonical content hash of a block body: the low 4 bytes of its `SHA-256`,
/// hex-encoded (8 hex chars). Line-ending agnostic via [`normalize`].
pub fn canonical_hash(body: &str) -> String {
    let digest = Sha256::digest(normalize(body).as_bytes());
    hex::encode(&digest[..4])
}

/// Detect whether `content` predominantly uses CRLF line endings.
fn dominant_is_crlf(content: &str) -> bool {
    let crlf = content.matches("\r\n").count();
    if crlf == 0 {
        return false;
    }
    // Strict `>`: an equal-count mixed file defaults to LF.
    let total_lf = content.matches('\n').count();
    let bare_lf = total_lf.saturating_sub(crlf);
    crlf > bare_lf
}

/// Find the first versioned fence carrying `label`; the returned `body` is LF-normalized.
pub fn find_block(content: &str, label: &str) -> Option<ParsedBlock> {
    find_all_blocks(content, label).into_iter().next()
}

/// Find every versioned fence carrying `label`.
fn find_all_blocks(content: &str, label: &str) -> Vec<ParsedBlock> {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let regex = opener_regex(label);
    let closer = closer_text(label);

    let mut blocks = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let Some(captures) = regex.captures(lines[index]) else {
            index += 1;
            continue;
        };
        let opener_line = index;
        let version: u32 = captures
            .get(1)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(CURRENT_VERSION);
        let marker = captures.get(2).map(|m| m.as_str().to_string());

        // An opener without a closer is not a block.
        let mut closer_line = None;
        let mut scan = opener_line + 1;
        while scan < lines.len() {
            if lines[scan].trim() == closer {
                closer_line = Some(scan);
                break;
            }
            scan += 1;
        }
        let Some(closer_line) = closer_line else {
            index = opener_line + 1;
            continue;
        };

        let body = lines[opener_line + 1..closer_line].join("\n");
        blocks.push(ParsedBlock {
            version,
            marker,
            body,
            opener_line,
            closer_line,
        });
        index = closer_line + 1;
    }
    blocks
}

/// Classify `content` against the block body this binary would write for `label`.
pub fn classify(content: &str, body: &str, label: &str) -> BlockState {
    let Some(block) = find_block(content, label) else {
        return BlockState::Fresh;
    };
    let actual = canonical_hash(&block.body);
    let canonical = canonical_hash(body);

    match &block.marker {
        Some(marker) if *marker != actual => BlockState::Dirty,
        Some(_) | None if block.version == CURRENT_VERSION && actual == canonical => BlockState::Current,
        // A hashless opener has no marker, so a user edit under it is overwritten silently.
        _ => BlockState::FormatUpgraded,
    }
}

/// Apply the state machine: the new content, or `None` when no change is needed
/// (`Current`, or `Dirty` without `force`). Keeps the dominant line ending.
///
/// # Errors
///
/// Currently infallible.
pub fn apply(content: &str, body: &str, force: bool, label: &str) -> Result<Option<String>, Error> {
    let state = classify(content, body, label);
    let blocks = find_all_blocks(content, label);

    match state {
        BlockState::Current => Ok(None),
        BlockState::Dirty if !force => Ok(None),
        BlockState::Fresh => Ok(Some(append_block(content, body, label))),
        _ => Ok(Some(rewrite_blocks(content, body, &blocks, label))),
    }
}

/// Append a fresh fenced block to a file that has no fence carrying `label`.
fn append_block(content: &str, body: &str, label: &str) -> String {
    let crlf = dominant_is_crlf(content);
    let block = RcBlock { body: body.to_string() }.render(label);

    let mut normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.is_empty() {
        normalized = block;
    } else {
        if !normalized.ends_with('\n') {
            normalized.push('\n');
        }
        normalized.push('\n');
        normalized.push_str(&block);
    }
    apply_line_ending(&normalized, crlf)
}

/// Collapse all fences carrying `label` to a single canonical v1 block written
/// in place of the first fence; later fences are removed entirely.
fn rewrite_blocks(content: &str, body: &str, blocks: &[ParsedBlock], label: &str) -> String {
    let crlf = dominant_is_crlf(content);
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let trailing_newline = normalized.ends_with('\n');

    let block_text = RcBlock { body: body.to_string() }.render(label);
    let block_lines: Vec<&str> = block_text.trim_end_matches('\n').lines().collect();

    let first_opener = blocks.first().map(|block| block.opener_line);
    let mut output: Vec<String> = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if let Some(block) = blocks.iter().find(|block| block.opener_line == index) {
            if Some(index) == first_opener {
                output.extend(block_lines.iter().map(|line| (*line).to_string()));
            }
            index = block.closer_line + 1;
            continue;
        }
        output.push(lines[index].to_string());
        index += 1;
    }

    let mut joined = output.join("\n");
    if trailing_newline {
        joined.push('\n');
    }
    apply_line_ending(&joined, crlf)
}

/// Convert an LF-normalized string to the requested dominant line ending.
fn apply_line_ending(normalized: &str, crlf: bool) -> String {
    if crlf {
        normalized.replace('\n', "\r\n")
    } else {
        normalized.to_string()
    }
}

/// Removes every fence carrying `label`; `content` stays byte-identical when none exists.
pub fn remove_block(content: &str, label: &str) -> String {
    let blocks = find_all_blocks(content, label);
    if blocks.is_empty() {
        return content.to_string();
    }

    let crlf = dominant_is_crlf(content);
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let trailing_newline = normalized.ends_with('\n');
    let lines: Vec<&str> = normalized.lines().collect();

    let mut output: Vec<&str> = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if let Some(block) = blocks.iter().find(|block| block.opener_line == index) {
            index = block.closer_line + 1;
            continue;
        }
        output.push(lines[index]);
        index += 1;
    }

    let mut joined = output.join("\n");
    if trailing_newline && !joined.is_empty() {
        joined.push('\n');
    }
    apply_line_ending(&joined, crlf)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLOSER: &str = "# <<< ocx <<<";

    const POSIX_BODY: &str = r#"if [ -f "${OCX_HOME:-$HOME/.ocx}/env.sh" ]; then
    . "${OCX_HOME:-$HOME/.ocx}/env.sh"
fi"#;
    const ELVISH_BODY: &str = r#"var _ocx_home = (if (has-env OCX_HOME) { put $E:OCX_HOME } else { put $E:HOME/.ocx })
if ?(test -f $_ocx_home/env.elv) {
    eval (slurp < $_ocx_home/env.elv)
}"#;
    const POWERSHELL_BODY: &str = r#"$_ocxHome = if ($env:OCX_HOME) { $env:OCX_HOME } elseif ($env:USERPROFILE) { Join-Path $env:USERPROFILE '.ocx' } else { Join-Path $HOME '.ocx' }
$_ocxEnv = Join-Path $_ocxHome 'env.ps1'
if ([System.IO.File]::Exists($_ocxEnv)) { . $_ocxEnv }"#;

    // ── canonical_hash ──────────────────────────────────────────────

    #[test]
    fn canonical_hash_is_eight_hex_chars() {
        let hash = canonical_hash(POSIX_BODY);
        assert_eq!(hash.len(), 8);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn canonical_hash_is_line_ending_agnostic() {
        let lf = "line one\nline two";
        let crlf = "line one\r\nline two";
        assert_eq!(canonical_hash(lf), canonical_hash(crlf));
    }

    #[test]
    fn canonical_hash_ignores_trailing_newline() {
        assert_eq!(canonical_hash(POSIX_BODY), canonical_hash(&format!("{POSIX_BODY}\n")));
    }

    #[test]
    fn canonical_hash_round_trips_through_apply() {
        // canonical_hash(body) == the marker emitted by apply on an empty file.
        let content = apply("", POSIX_BODY, false, OCX_LABEL).unwrap().expect("fresh append");
        let parsed = find_block(&content, OCX_LABEL).expect("block present after append");
        assert_eq!(parsed.marker.as_deref(), Some(canonical_hash(POSIX_BODY).as_str()));
        assert_eq!(parsed.body, POSIX_BODY);
        assert_eq!(parsed.version, CURRENT_VERSION);
    }

    // ── state machine truth table ───────────────────────────────────

    #[test]
    fn fresh_when_no_fence() {
        assert_eq!(classify("export PATH=/bin\n", POSIX_BODY, OCX_LABEL), BlockState::Fresh);
        let result = apply("export PATH=/bin\n", POSIX_BODY, false, OCX_LABEL).unwrap();
        let content = result.expect("fresh append");
        assert!(content.contains("# >>> ocx v1"));
        assert!(content.contains(POSIX_BODY));
        assert!(content.contains(CLOSER));
        assert!(content.starts_with("export PATH=/bin\n"));
    }

    #[test]
    fn current_when_body_matches_canonical() {
        let content = apply("", POSIX_BODY, false, OCX_LABEL).unwrap().unwrap();
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::Current);
        assert_eq!(apply(&content, POSIX_BODY, false, OCX_LABEL).unwrap(), None);
    }

    #[test]
    fn format_upgraded_when_marker_matches_body_but_version_differs() {
        // A v2 fence authored by a newer binary; body hash matches its marker.
        let hash = canonical_hash(POSIX_BODY);
        let content = format!("# >>> ocx v2 {hash} >>>\n{POSIX_BODY}\n{CLOSER}\n");
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::FormatUpgraded);
        let rewritten = apply(&content, POSIX_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("downgrade rewrite");
        let parsed = find_block(&rewritten, OCX_LABEL).expect("rewritten block");
        assert_eq!(parsed.version, CURRENT_VERSION);
        assert_eq!(parsed.marker.as_deref(), Some(hash.as_str()));
    }

    #[test]
    fn format_upgraded_when_old_canonical_hash_differs() {
        // v1 fence, marker matches the on-disk body, but the body differs from
        // what this binary now writes (a prior-version payload).
        let old_body = ". \"$OCX_HOME/old-env.sh\"";
        let hash = canonical_hash(old_body);
        let content = format!("# >>> ocx v1 {hash} >>>\n{old_body}\n{CLOSER}\n");
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::FormatUpgraded);
        let rewritten = apply(&content, POSIX_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("upgrade rewrite");
        let parsed = find_block(&rewritten, OCX_LABEL).unwrap();
        assert_eq!(parsed.body, POSIX_BODY);
        assert_eq!(parsed.marker.as_deref(), Some(canonical_hash(POSIX_BODY).as_str()));
    }

    #[test]
    fn dirty_when_body_hash_disagrees_with_marker() {
        // Marker claims one hash; the body was edited so its actual hash differs.
        let marker = canonical_hash(POSIX_BODY);
        let edited_body = ". \"$OCX_HOME/env.sh\"\nexport HACKED=1";
        let content = format!("# >>> ocx v1 {marker} >>>\n{edited_body}\n{CLOSER}\n");
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::Dirty);
        // Without force: no change.
        assert_eq!(apply(&content, POSIX_BODY, false, OCX_LABEL).unwrap(), None);
        // With force: rewrite to canonical.
        let forced = apply(&content, POSIX_BODY, true, OCX_LABEL)
            .unwrap()
            .expect("force rewrite");
        let parsed = find_block(&forced, OCX_LABEL).unwrap();
        assert_eq!(parsed.body, POSIX_BODY);
        assert_eq!(parsed.marker.as_deref(), Some(canonical_hash(POSIX_BODY).as_str()));
    }

    #[test]
    fn no_marker_opener_with_canonical_body_is_current() {
        // A hashless opener (regex captures the hash as optional, so None marker)
        // whose body already matches what this binary writes → Current (no-op).
        // Corresponds to truth-table row: canonical=  marker=absent  actual= → Current.
        let content = format!("# >>> ocx v1 >>>\n{POSIX_BODY}\n{CLOSER}\n");
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::Current);
        // No write needed.
        assert_eq!(apply(&content, POSIX_BODY, false, OCX_LABEL).unwrap(), None);
    }

    #[test]
    fn no_marker_opener_with_different_body_is_format_upgraded() {
        // A hashless opener whose body does NOT match the canonical payload →
        // FormatUpgraded: body was not user-edited (no marker to compare against),
        // so silent rewrite is the safe action.
        // Corresponds to truth-table row: canonical≠  marker=absent  actual≠canonical → FormatUpgraded.
        let old_body = r#". "$OCX_HOME/old-env.sh""#;
        let content = format!("# >>> ocx v1 >>>\n{old_body}\n{CLOSER}\n");
        assert_eq!(classify(&content, POSIX_BODY, OCX_LABEL), BlockState::FormatUpgraded);
        let rewritten = apply(&content, POSIX_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("upgrade rewrite");
        let parsed = find_block(&rewritten, OCX_LABEL).unwrap();
        assert_eq!(parsed.body, POSIX_BODY);
        // After rewrite the opener carries the canonical hash.
        assert_eq!(parsed.marker.as_deref(), Some(canonical_hash(POSIX_BODY).as_str()));
    }

    // ── CRLF preservation (item 9b) ─────────────────────────────────

    #[test]
    fn crlf_file_stays_crlf_after_append() {
        let content = "Set-Item env:FOO bar\r\nWrite-Host hi\r\n";
        let result = apply(content, POWERSHELL_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("append");
        assert!(result.contains("\r\n"), "CRLF must be preserved");
        assert!(!result.contains("\n\n\n"), "no triple newline collapse artifacts");
        // No bare LF should remain (every newline is part of a CRLF).
        assert_eq!(result.matches('\n').count(), result.matches("\r\n").count());
        assert!(result.contains("# >>> ocx v1"));
    }

    #[test]
    fn lf_file_stays_lf_after_append() {
        let content = "export PATH=/bin\n";
        let result = apply(content, POSIX_BODY, false, OCX_LABEL).unwrap().expect("append");
        assert!(!result.contains('\r'), "LF file must not gain CR");
    }

    #[test]
    fn dominant_is_crlf_strict_tiebreak_on_equal_counts() {
        // Equal counts of `\r\n` and bare `\n` must NOT be classified CRLF: the
        // spec is "more `\r\n` than bare `\n`" (strict `>`), so an equal-count
        // mixed file defaults to LF on write-back.
        let content = "a\r\nb\nc\r\nd\n";
        assert_eq!(content.matches("\r\n").count(), 2);
        assert_eq!(content.matches('\n').count() - content.matches("\r\n").count(), 2);
        assert!(
            !dominant_is_crlf(content),
            "equal CRLF/LF counts must not be CRLF-dominant"
        );
    }

    #[test]
    fn dominant_is_crlf_true_when_crlf_outnumbers_bare_lf() {
        let content = "a\r\nb\r\nc\n";
        assert!(
            dominant_is_crlf(content),
            "more CRLF than bare LF must be CRLF-dominant"
        );
    }

    #[test]
    fn crlf_preserved_on_rewrite() {
        let hash = canonical_hash("old");
        let content = format!("a\r\n# >>> ocx v1 {hash} >>>\r\nold\r\n{CLOSER}\r\nb\r\n");
        let rewritten = apply(&content, POSIX_BODY, false, OCX_LABEL).unwrap().expect("rewrite");
        assert!(rewritten.contains("\r\n"));
        assert_eq!(rewritten.matches('\n').count(), rewritten.matches("\r\n").count());
        // The multi-line body is re-emitted with the file's dominant CRLF endings,
        // so its internal `\n` separators become `\r\n` — assert the CRLF form.
        assert!(rewritten.contains(&POSIX_BODY.replace('\n', "\r\n")));
    }

    // ── duplicate / forward-version collapse (item 9a) ──────────────

    #[test]
    fn duplicate_fences_collapse_to_one() {
        let hash = canonical_hash(POSIX_BODY);
        let content = format!(
            "header\n# >>> ocx v1 {hash} >>>\n{POSIX_BODY}\n{CLOSER}\nmiddle\n# >>> ocx v1 {hash} >>>\n{POSIX_BODY}\n{CLOSER}\nfooter\n"
        );
        // A different body forces a rewrite path so the collapse is exercised.
        let new_body = ". \"$OCX_HOME/env.sh\" # changed";
        let rewritten = apply(&content, new_body, false, OCX_LABEL)
            .unwrap()
            .expect("collapse rewrite");
        assert_eq!(
            find_all_blocks(&rewritten, OCX_LABEL).len(),
            1,
            "must collapse to a single block"
        );
        assert!(rewritten.contains("header"));
        assert!(rewritten.contains("middle"));
        assert!(rewritten.contains("footer"));
    }

    #[test]
    fn forward_version_and_v1_collapse_to_single_v1() {
        let v1_hash = canonical_hash("a");
        let v2_hash = canonical_hash("b");
        let content = format!("# >>> ocx v1 {v1_hash} >>>\na\n{CLOSER}\n# >>> ocx v2 {v2_hash} >>>\nb\n{CLOSER}\n");
        let rewritten = apply(&content, POSIX_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("collapse");
        let blocks = find_all_blocks(&rewritten, OCX_LABEL);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].version, CURRENT_VERSION);
        assert_eq!(blocks[0].body, POSIX_BODY);
    }

    // ── reflowed-opener degradation ─────────────────────────────────

    #[test]
    fn reflowed_opener_treated_as_no_block() {
        // A user-mangled opener that the regex cannot parse → no block found →
        // classify Fresh → apply appends a fresh block (documented degradation).
        let content = "# >>> ocx (v1) a1b2c3d4 >>>\n. \"$OCX_HOME/env.sh\"\n# <<< ocx <<<\n";
        assert_eq!(classify(content, POSIX_BODY, OCX_LABEL), BlockState::Fresh);
        let result = apply(content, POSIX_BODY, false, OCX_LABEL)
            .unwrap()
            .expect("fresh append");
        // The original (unparsed) lines survive; a new fence is appended.
        assert!(result.contains("# >>> ocx (v1) a1b2c3d4 >>>"));
        assert!(result.contains("# >>> ocx v1 "));
    }

    // ── elvish + PowerShell body shape ──────────────────────────────

    #[test]
    fn elvish_body_round_trips() {
        let content = apply("", ELVISH_BODY, false, OCX_LABEL).unwrap().unwrap();
        let parsed = find_block(&content, OCX_LABEL).unwrap();
        assert_eq!(parsed.body, ELVISH_BODY);
        assert!(content.contains("eval (slurp < $_ocx_home/env.elv)"));
        assert!(content.contains("has-env OCX_HOME"));
        assert_eq!(classify(&content, ELVISH_BODY, OCX_LABEL), BlockState::Current);
    }

    #[test]
    fn powershell_body_multiline_round_trips() {
        let content = apply("", POWERSHELL_BODY, false, OCX_LABEL).unwrap().unwrap();
        let parsed = find_block(&content, OCX_LABEL).unwrap();
        assert_eq!(parsed.body, POWERSHELL_BODY);
        // Honors $env:OCX_HOME with a USERPROFILE fallback (no hardcoded path).
        assert!(parsed.body.contains("$env:OCX_HOME"));
        assert!(parsed.body.contains("$env:USERPROFILE"));
        assert_eq!(classify(&content, POWERSHELL_BODY, OCX_LABEL), BlockState::Current);
    }

    #[test]
    fn powershell_body_dirty_detection_survives_multiline() {
        let content = apply("", POWERSHELL_BODY, false, OCX_LABEL).unwrap().unwrap();
        // Append a user edit inside the fence.
        let parsed = find_block(&content, OCX_LABEL).unwrap();
        let tampered = content.replace(&parsed.body, &format!("{POWERSHELL_BODY}\nWrite-Host injected"));
        assert_eq!(classify(&tampered, POWERSHELL_BODY, OCX_LABEL), BlockState::Dirty);
    }

    // ── Managed-config second caller (generalized fence label) ──────────────
    //
    // The Implement phase wires `ocx self setup --managed-config` onto this
    // same fence machine with its own label (e.g. "ocx managed"). These tests
    // exercise the ALREADY-implemented, label-parameterized primitives
    // (`apply`/`classify`/`find_block`) plus `ManagedConfig`'s already-derived
    // `Serialize` with a rendered body, proving the mechanism the Implement
    // phase's `apply_managed_config` will rely on. They pass today — they are
    // regression guards for the wiring, not stub probes.

    /// Criterion 24 (Block-tier CWE-74 fix): a hostile `[managed].source`
    /// value must never escape its quoted TOML string context when the fence
    /// body is produced by REAL TOML serialization of the typed
    /// `ManagedConfig` struct — never `format!` interpolation of the raw ref
    /// (ADR Decision C).
    #[test]
    fn managed_config_fence_body_is_toml_injection_safe() {
        use ocx_config::managed::ManagedConfig;

        let hostile = "evil\"\n[patches]\nregistry = \"hijacked.example.com\"\n# ";
        let managed = ManagedConfig {
            source: Some(hostile.to_string()),
            required: Some(true),
            refresh: Some(ocx_config::refresh::RefreshPolicy::Notify),
            interval: Some("1d".to_string()),
            system_locked: false,
        };
        // Real TOML serialization, never `format!` interpolation of the ref.
        let body = format!(
            "[managed]\n{}",
            toml::to_string(&managed).expect("ManagedConfig must serialize to TOML")
        );

        let content = apply("", &body, false, MANAGED_LABEL)
            .expect("apply must not error")
            .expect("fresh append produces content");

        let parsed = find_block(&content, MANAGED_LABEL).expect("fenced block must be found");
        // Re-parse the fenced body as a Config: the hostile string must
        // round-trip EXACTLY as the `source` value, never break out into a
        // sibling `[patches]` section or a stray repeated `[managed]` table.
        let reparsed: ocx_config::Config =
            toml::from_str(&parsed.body).expect("the fence body must remain valid, well-formed TOML");
        let reparsed_managed = reparsed.managed.expect("[managed] section must survive re-parse");
        assert_eq!(
            reparsed_managed.source.as_deref(),
            Some(hostile),
            "the hostile ref must round-trip byte-for-byte as an inert string value"
        );
        assert!(
            reparsed.patches.is_none(),
            "the embedded '[patches]' text must stay inert inside the quoted source string, \
             never parse as a live sibling section"
        );
    }

    /// Criterion 3 shape: re-running `self setup --managed-config <same-ref>`
    /// renders the identical body — the fence classifies Current and is not
    /// rewritten (no re-fetch, no-op).
    #[test]
    fn managed_config_fence_reapply_same_source_is_current_noop() {
        use ocx_config::managed::ManagedConfig;

        let managed = ManagedConfig {
            source: Some("corp.example.com/ocx-config:user".to_string()),
            required: Some(true),
            refresh: Some(ocx_config::refresh::RefreshPolicy::Notify),
            interval: Some("1d".to_string()),
            system_locked: false,
        };
        let body = format!("[managed]\n{}", toml::to_string(&managed).unwrap());

        let first = apply("", &body, false, MANAGED_LABEL).unwrap().unwrap();
        assert_eq!(
            classify(&first, &body, MANAGED_LABEL),
            BlockState::Current,
            "re-applying the identical rendered body must classify Current"
        );
        assert_eq!(
            apply(&first, &body, false, MANAGED_LABEL).unwrap(),
            None,
            "a Current fence must not be rewritten"
        );
    }

    /// Criterion 4 shape: a different `--managed-config` ref re-adopts —
    /// the fence is rewritten to the new rendered body.
    #[test]
    fn managed_config_fence_reapply_different_source_is_re_adopted() {
        use ocx_config::managed::ManagedConfig;

        let old = ManagedConfig {
            source: Some("old.example.com/ocx-config:user".to_string()),
            required: Some(true),
            refresh: Some(ocx_config::refresh::RefreshPolicy::Notify),
            interval: Some("1d".to_string()),
            system_locked: false,
        };
        let new = ManagedConfig {
            source: Some("new.example.com/ocx-config:user".to_string()),
            required: Some(true),
            refresh: Some(ocx_config::refresh::RefreshPolicy::Notify),
            interval: Some("1d".to_string()),
            system_locked: false,
        };
        let old_body = format!("[managed]\n{}", toml::to_string(&old).unwrap());
        let new_body = format!("[managed]\n{}", toml::to_string(&new).unwrap());

        let first = apply("", &old_body, false, MANAGED_LABEL).unwrap().unwrap();
        let rewritten = apply(&first, &new_body, false, MANAGED_LABEL)
            .unwrap()
            .expect("a different source must rewrite the fence (re-adopt)");
        let parsed = find_block(&rewritten, MANAGED_LABEL).unwrap();
        assert!(parsed.body.contains("new.example.com"));
        assert!(!parsed.body.contains("old.example.com"));
    }

    /// Criterion 5 shape: a dirty fence (user-edited body) is left untouched
    /// without `--force`; `--force` overwrites to the canonical body. The CLI
    /// layer maps `SkippedDirty` to exit 81 — this test proves the underlying
    /// mechanism only.
    #[test]
    fn managed_config_fence_dirty_edit_is_skipped_unless_forced() {
        use ocx_config::managed::ManagedConfig;

        let managed = ManagedConfig {
            source: Some("corp.example.com/ocx-config:user".to_string()),
            ..ManagedConfig::default()
        };
        let body = format!("[managed]\n{}", toml::to_string(&managed).unwrap());
        let marker = canonical_hash(&body);
        let dirty =
            format!("# >>> {MANAGED_LABEL} v1 {marker} >>>\nsource = \"tampered\"\n# <<< {MANAGED_LABEL} <<<\n");

        assert_eq!(classify(&dirty, &body, MANAGED_LABEL), BlockState::Dirty);
        assert_eq!(apply(&dirty, &body, false, MANAGED_LABEL).unwrap(), None);
        let forced = apply(&dirty, &body, true, MANAGED_LABEL)
            .unwrap()
            .expect("--force rewrites a dirty fence");
        assert!(forced.contains("corp.example.com"));
        assert!(!forced.contains("tampered"));
    }

    /// `remove_block` (the `--managed-config ""` clear path) deletes the
    /// fence carrying `label` and leaves the rest of the file untouched.
    #[test]
    fn remove_block_deletes_labeled_fence_leaves_rest_untouched() {
        use ocx_config::managed::ManagedConfig;

        let managed = ManagedConfig {
            source: Some("corp.example.com/ocx-config:user".to_string()),
            ..ManagedConfig::default()
        };
        let body = format!("[managed]\n{}", toml::to_string(&managed).unwrap());
        let with_block = apply("[registry]\ndefault = \"x\"\n", &body, false, MANAGED_LABEL)
            .unwrap()
            .unwrap();

        let removed = remove_block(&with_block, MANAGED_LABEL);
        assert!(!removed.contains("[managed]"), "the managed fence must be gone");
        assert!(!removed.contains(MANAGED_LABEL), "no trace of the label must remain");
        assert!(
            removed.contains("[registry]\ndefault = \"x\""),
            "unrelated content must survive untouched"
        );
    }

    /// `remove_block` on content with no fence for `label` is a byte-identical no-op.
    #[test]
    fn remove_block_absent_fence_is_noop() {
        let content = "[registry]\ndefault = \"x\"\n";
        assert_eq!(remove_block(content, MANAGED_LABEL), content);
    }
}
