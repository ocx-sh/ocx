// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Version matcher shared by the `version` matcher kind and the `requires` gate (ADR § 7.5).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::version::Version;

/// Bytes of a declarative reason after escaping (§ 7.4.2).
pub const DECLARATIVE_REASON_MAX_BYTES: usize = 128;

/// Escapes per § 12.6, then truncates on a char boundary.
pub fn render_reason(raw: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        let escaped = if ocx_util::string_ext::is_terminal_hazard(c) {
            c.escape_unicode().to_string()
        } else {
            c.to_string()
        };
        if out.len() + escaped.len() > max_bytes {
            break;
        }
        out.push_str(&escaped);
    }
    out
}

/// A parsed list of version-matcher entries; an entry admits a candidate, the list admits when any entry does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSpec {
    entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    text: String,
    variant: Option<String>,
    kind: EntryKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum EntryKind {
    Line(Version),
    Range(Vec<(Op, Version)>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Op {
    Ge,
    Gt,
    Le,
    Lt,
}

/// Why a spec did not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpecError {
    /// no entries were given
    #[error("version spec has no entries")]
    Empty,
    /// one entry is outside the § 7.5.1 grammar
    #[error("invalid version entry `{entry}`: {reason}")]
    InvalidEntry {
        /// the entry as written
        entry: String,
        /// what is wrong with it
        reason: String,
    },
}

/// Outcome of [`VersionSpec::admits`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecVerdict {
    /// whether any entry admits the candidate
    pub admitted: bool,
    /// the escaped, truncated explanation
    pub reason: String,
}

impl VersionSpec {
    /// Parses the entries under the § 7.5.1 grammar.
    pub fn parse<'a>(entries: impl IntoIterator<Item = &'a str>) -> Result<Self, SpecError> {
        let entries = entries.into_iter().map(parse_entry).collect::<Result<Vec<_>, _>>()?;
        if entries.is_empty() {
            return Err(SpecError::Empty);
        }
        Ok(Self { entries })
    }

    /// Whether any entry admits `candidate`, without building the reason [`Self::admits`] gives.
    pub fn admits_any(&self, candidate: &Version) -> bool {
        self.entries.iter().any(|entry| entry.matches(candidate))
    }

    /// § 7.5.2. The one comparison: version matchers and the `requires` gate both call it.
    pub fn admits(&self, candidate: &Version) -> SpecVerdict {
        let mut reasons = Vec::new();
        for entry in &self.entries {
            match entry.check(candidate) {
                Ok(()) => {
                    return SpecVerdict {
                        admitted: true,
                        reason: render_reason(
                            &format!("\"{candidate}\" is admitted by \"{}\"", entry.text),
                            DECLARATIVE_REASON_MAX_BYTES,
                        ),
                    };
                }
                Err(reason) => reasons.push(reason),
            }
        }
        let reason = match reasons.as_slice() {
            [only] => only.clone(),
            _ => {
                let texts: Vec<_> = self.entries.iter().map(|e| format!("\"{}\"", e.text)).collect();
                format!("\"{candidate}\" is admitted by none of [{}]", texts.join(","))
            }
        };
        SpecVerdict {
            admitted: false,
            reason: render_reason(&reason, DECLARATIVE_REASON_MAX_BYTES),
        }
    }
}

impl Entry {
    fn matches(&self, candidate: &Version) -> bool {
        candidate.variant() == self.variant.as_deref()
            && match &self.kind {
                EntryKind::Line(line) => compare_stated(candidate, line) == Ordering::Equal,
                EntryKind::Range(comparators) => comparators.iter().all(|(op, bound)| {
                    let ord = compare_stated(candidate, bound);
                    match op {
                        Op::Ge => ord != Ordering::Less,
                        Op::Gt => ord == Ordering::Greater,
                        Op::Le => ord != Ordering::Greater,
                        Op::Lt => ord == Ordering::Less,
                    }
                }),
            }
    }

    /// `Ok` when this entry admits `candidate`, else the reason it does not.
    fn check(&self, candidate: &Version) -> Result<(), String> {
        if self.matches(candidate) {
            return Ok(());
        }
        Err(match (candidate.variant(), self.variant.as_deref()) {
            (Some(v), _) if candidate.variant() != self.variant.as_deref() => format!("variant \"{v}\" differs"),
            (None, Some(entry)) => format!(
                "entry \"{}\" has variant \"{entry}\", the value has no variant",
                self.text
            ),
            _ => format!("\"{candidate}\" is outside \"{}\"", self.text),
        })
    }
}

fn parse_entry(text: &str) -> Result<Entry, SpecError> {
    let invalid = |reason: &str| SpecError::InvalidEntry {
        entry: text.to_owned(),
        reason: reason.to_owned(),
    };
    // Entries are not trimmed and only a plain space separates comparators.
    if text.starts_with(' ') || text.ends_with(' ') || text.chars().any(|c| c.is_whitespace() && c != ' ') {
        return Err(invalid("surrounding or non-space whitespace"));
    }
    if !text.starts_with(['<', '>']) {
        let line = parse_candidate(text).ok_or_else(|| invalid("not an OCX version"))?;
        return Ok(Entry {
            text: text.to_owned(),
            variant: line.variant().map(str::to_owned),
            kind: EntryKind::Line(line),
        });
    }
    let mut comparators = Vec::new();
    for part in text.split(' ').filter(|p| !p.is_empty()) {
        let (op, rest) = if let Some(rest) = part.strip_prefix(">=") {
            (Op::Ge, rest)
        } else if let Some(rest) = part.strip_prefix("<=") {
            (Op::Le, rest)
        } else if let Some(rest) = part.strip_prefix('>') {
            (Op::Gt, rest)
        } else if let Some(rest) = part.strip_prefix('<') {
            (Op::Lt, rest)
        } else {
            return Err(invalid("a range comparator needs an operator"));
        };
        let bound = parse_candidate(rest).ok_or_else(|| invalid("comparator is not `op` plus an OCX version"))?;
        comparators.push((op, bound));
    }
    let variant = comparators[0].1.variant().map(str::to_owned);
    if comparators.iter().any(|(_, v)| v.variant() != variant.as_deref()) {
        return Err(invalid("comparators of one range state different variants"));
    }
    Ok(Entry {
        text: text.to_owned(),
        variant,
        kind: EntryKind::Range(comparators),
    })
}

/// The matcher-owned order on stated components (§ 7.5.2 step 4); never `Version::cmp`.
pub fn compare_stated(candidate: &Version, bound: &Version) -> Ordering {
    let mut ord = candidate.major().cmp(&bound.major());
    if ord == Ordering::Equal
        && let Some(minor) = bound.minor()
    {
        ord = candidate.minor().unwrap_or(0).cmp(&minor);
    }
    if ord == Ordering::Equal
        && let Some(patch) = bound.patch()
    {
        ord = candidate.patch().unwrap_or(0).cmp(&patch);
        let build = bound.build();
        let pre = bound.prerelease();
        // A written build also states the prerelease (absent = release); a written prerelease states itself.
        if ord == Ordering::Equal && (pre.is_some() || build.is_some()) {
            ord = match (candidate.prerelease(), pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(c), Some(b)) => natural_cmp(&c, &b),
            };
        }
        if ord == Ordering::Equal
            && let Some(build) = build
        {
            ord = match candidate.build() {
                None => Ordering::Less,
                Some(c) => natural_cmp(&c, &build),
            };
        }
    }
    ord
}

/// Natural order: digit runs numerically at any length, other runs by ASCII bytes, digit run before text run.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (runs(a), runs(b));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (
                    x.starts_with(|c: char| c.is_ascii_digit()),
                    y.starts_with(|c: char| c.is_ascii_digit()),
                ) {
                    (true, true) => {
                        let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                        x.len().cmp(&y.len()).then_with(|| x.cmp(y))
                    }
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Splits into maximal digit and non-digit runs.
fn runs(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let digit = first.is_ascii_digit();
        let end = rest.find(|c: char| c.is_ascii_digit() != digit).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        rest = tail;
        Some(run)
    })
}

/// § 7.5.2 step 1: `Version::parse` plus the refusal of a major, minor or patch beyond `u32`.
pub fn parse_candidate(text: &str) -> Option<Version> {
    let version = Version::parse(text)?;
    // `Version::parse` drops an overflowing minor or patch and returns the shorter version, so count the
    // numeric segments the text states against the ones the parse kept.
    let numeric = if text.starts_with(|c: char| c.is_ascii_lowercase()) {
        text.split_once('-')?.1
    } else {
        text
    };
    let numeric = numeric.split(['-', '_', '+']).next().unwrap_or(numeric);
    let kept = 1 + usize::from(version.has_minor()) + usize::from(version.has_patch());
    (numeric.split('.').count() == kept).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    enum Out {
        Yes,
        No,
        Invalid,
    }
    use Out::*;

    fn decide(entries: &[&str], candidate: &str) -> Out {
        let Ok(spec) = VersionSpec::parse(entries.iter().copied()) else {
            return Invalid;
        };
        match parse_candidate(candidate) {
            None => No,
            Some(c) if spec.admits(&c).admitted => Yes,
            Some(_) => No,
        }
    }

    // Every row of ADR § 7.5.3, in order. Rows about an absent annotation live in `matching`.
    #[rustfmt::skip]
    const VECTORS: &[(&str, &[&str], &str, Out)] = &[
        ("line_covers_prerelease",               &["17"], "17.0.9-rc1", Yes),
        ("line_equals_itself",                   &["17"], "17", Yes),
        ("minor_line_excludes_next_minor",       &["17.0"], "17.1.0", No),
        ("minor_line_pads_candidate",            &["17.0"], "17", Yes),
        ("patch_line_covers_build",              &["17.0.9"], "17.0.9_9", Yes),
        ("build_line_is_a_point",                &["17.0.9_9"], "17.0.9_10", No),
        ("prerelease_line_covers_its_build",     &["17.0.9-rc1"], "17.0.9-rc1_5", Yes),
        ("ge_line_covers_prerelease",            &[">=17"], "17.0.0-rc1", Yes),
        ("ge_excludes_lower_major",              &[">=17"], "16.0.2", No),
        ("lt_boundary_excludes_prerelease",      &["<17"], "17.0.0-rc1", No),
        ("lt_admits_lower_with_build",           &["<17"], "16.99.99_5", Yes),
        ("gt_excludes_own_line",                 &[">17"], "17.9.9", No),
        ("gt_admits_next_line_prerelease",       &[">17"], "18.0.0-rc1", Yes),
        ("le_admits_own_line_build",             &["<=17"], "17.9.9_9", Yes),
        ("ge_patch_compares_triple_only",        &[">=17.0.9"], "17.0.9-rc1", Yes),
        ("ge_prerelease_natural_order_up",       &[">=17.0.9-rc2"], "17.0.9-rc10", Yes),
        ("ge_prerelease_natural_order_down",     &[">=17.0.9-rc2"], "17.0.9-rc1", No),
        ("lt_build_bound_bare_release_before",   &["<17.0.9_9"], "17.0.9", Yes),
        ("lt_build_bound_numeric_build",         &["<17.0.9_9"], "17.0.9_10", No),
        ("range_is_and",                         &[">=21 <25"], "24.0.1", Yes),
        ("range_upper_excludes_prerelease",      &[">=21 <25"], "25.0.0-rc1", No),
        ("list_is_or",                           &["17", ">=21 <25"], "21.0.1", Yes),
        ("variant_differs",                      &["17"], "debug-17.0.1", No),
        ("variant_equal",                        &["debug-17"], "debug-17.0.1", Yes),
        ("unparseable_candidate_is_no",          &["17"], "8u412-b08", No),
        ("double_gt_invalid",                    &[">>17"], "17", Invalid),
        ("not_equal_invalid",                    &["!=17.0.1"], "17", Invalid),
        ("ge_patch_pads_candidate",              &[">=17.0.1"], "17", No),
        ("lt_patch_pads_candidate",              &["<17.0.1"], "17", Yes),
        ("prerelease_line_excludes_release",     &["17.0.9-rc1"], "17.0.9", No),
        ("build_line_states_no_prerelease",      &["17.0.9_9"], "17.0.9-rc1_9", No),
        ("le_prerelease_bound_covers_its_build", &["<=17.0.9-rc2"], "17.0.9-rc2_5", Yes),
        ("le_prerelease_bound_excludes_higher",  &["<=17.0.9-rc2"], "17.0.9-rc3", No),
        ("gt_prerelease_bound_equal_on_stated",  &[">17.0.9-rc2"], "17.0.9-rc2_5", No),
        ("variant_line_with_build",              &["debug-17"], "debug-17.0.1_3", Yes),
        ("variant_bound",                        &[">=debug-17"], "debug-17.0.1", Yes),
        ("variant_differs_on_bound",             &["<18"], "debug-17.0.1", No),
        ("mixed_variants_in_range_invalid",      &[">=debug-17 <18"], "debug-17.0.1", Invalid),
        ("whitespace_is_not_trimmed",            &[" 17"], "17", Invalid),
        ("dot_prerelease_is_not_a_version",      &["17"], "17.0.0-alpha.1", No),
        ("plus_reads_as_build_separator",        &["17.0.9_9"], "17.0.9+9", Yes),
        ("component_beyond_u32_is_not_a_version",&["17"], "17.99999999999", No),
        ("build_digit_run_compared_numerically", &[">=0.6.6_20261112175442"], "0.6.6_20261112175443", Yes),
        ("timestamp_build_is_valid_version",     &["0.6.6_20261112175442"], "0.6.6_20261112175442", Yes),
        ("requires_prerelease_of_line_passes",   &[">=0.7.0"], "0.7.0-rc1", Yes),
        ("requires_dev_build_passes",            &[">=0.7.0"], "0.7.0-dev+20261204120000", Yes),
        ("requires_older_fails",                 &[">=0.7.0"], "0.6.9", No),
        ("requires_stated_prerelease_compared",  &[">=0.7.0-rc2"], "0.7.0-rc1", No),
        ("requires_minor_bound",                 &[">=0.7"], "0.7.1", Yes),
        ("requires_line_admits_only_itself",     &["0.7"], "0.8.0", No),
    ];

    #[test]
    fn version_spec_vectors() {
        let mut failures = Vec::new();
        for (name, entries, candidate, want) in VECTORS {
            let got = decide(entries, candidate);
            if got != *want {
                failures.push(format!(
                    "{name}: {entries:?} vs {candidate:?}: want {want:?}, got {got:?}"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert_eq!(
            VECTORS.len(),
            50,
            "every § 7.5.3 row that does not need an annotation is listed"
        );
    }

    #[test]
    fn natural_order_prerelease_and_build() {
        let v = |s: &str| parse_candidate(s).unwrap();
        let lt = |a: &str, b: &str| compare_stated(&v(a), &v(b)) == Ordering::Less;
        assert!(lt("1.0.0-rc2", "1.0.0-rc10"));
        assert!(lt("1.0.0-alpha", "1.0.0-beta"));
        assert!(lt("1.0.0-beta", "1.0.0-rc1"));
        assert!(lt("1.0.0-rc1", "1.0.0-rc1_5"));
        assert!(lt("1.0.0-rc1_5", "1.0.0_1")); // a bound without prerelease or build is a line: it states neither
        assert!(lt("1.0.0", "1.0.0_1"));
        assert!(lt("1.0.0_9", "1.0.0_10"));
        // a digit run sorts before a text run; a leading zero does not matter; width is unbounded
        assert!(lt("1.0.0-1a", "1.0.0-aa"));
        assert_eq!(compare_stated(&v("1.0.0-rc01"), &v("1.0.0-rc1")), Ordering::Equal);
        assert!(lt("1.0.0_99999999999999999999", "1.0.0_100000000000000000000"));
        // a shorter sequence with an equal prefix sorts first
        assert!(lt("1.0.0-rc", "1.0.0-rc1"));
    }

    #[test]
    fn variant_must_match() {
        assert_eq!(decide(&["17"], "debug-17.0.1"), No);
        assert_eq!(decide(&["debug-17"], "17.0.1"), No);
        assert_eq!(decide(&["debug-17"], "release-17.0.1"), No);
        assert_eq!(decide(&["pgo.lto-17"], "pgo.lto-17.0.1"), Yes);
        let spec = VersionSpec::parse(["17"]).unwrap();
        let verdict = spec.admits(&parse_candidate("debug-17.0.1").unwrap());
        assert!(!verdict.admitted);
        assert!(verdict.reason.contains("variant"), "{}", verdict.reason);
    }

    #[test]
    fn variant_reason_names_the_entry_variant_when_the_value_has_none() {
        let spec = VersionSpec::parse([">=full-1"]).unwrap();
        let verdict = spec.admits(&parse_candidate("1.0.0").unwrap());
        assert!(!verdict.admitted);
        assert!(
            verdict.reason.contains("variant \"full\"") && verdict.reason.contains("no variant"),
            "{}",
            verdict.reason
        );
    }

    #[test]
    fn mixed_variant_range_invalid() {
        assert_eq!(decide(&[">=debug-17 <18"], "debug-17.5"), Invalid);
        assert_eq!(decide(&[">=17 <debug-18"], "17.5"), Invalid);
        assert_eq!(decide(&[">=debug-17 <debug-18"], "debug-17.5"), Yes);
        assert_eq!(decide(&[">=debug-17 <other-18"], "debug-17.5"), Invalid);
    }

    #[test]
    fn candidate_padding() {
        assert_eq!(decide(&["3.28.0"], "3.28"), Yes);
        assert_eq!(decide(&["3.0.0"], "3"), Yes);
        assert_eq!(decide(&[">=3.28.1"], "3.28"), No);
        assert_eq!(decide(&["<3.28.1"], "3.28"), Yes);
        assert_eq!(decide(&[">=3.28.0"], "3.28"), Yes);
    }

    #[test]
    fn grammar_rejects_unlisted_operators() {
        for bad in [
            "~17",
            "^17",
            "!=17",
            "==17",
            "=17",
            "*",
            "17.*",
            "17 || 18",
            "17,18",
            ">>17",
            "<<17",
            ">=",
            ">= 17",
            "> 17",
            "",
            " ",
            "17 ",
            " 17",
            ">=17 ",
            ">=17 18",
            "17 18",
            ">=17\t<18",
            "17.0.0-alpha.1",
            ">=17.0.0-alpha.1",
            "latest",
        ] {
            assert_eq!(
                VersionSpec::parse([bad]),
                Err(invalid(bad)),
                "entry {bad:?} must be refused"
            );
        }
        assert_eq!(VersionSpec::parse(std::iter::empty::<&str>()), Err(SpecError::Empty));
        // several spaces between comparators are allowed (`1*SP`)
        assert!(VersionSpec::parse([">=21  <25"]).is_ok());
        // one bad entry spoils the list
        assert!(VersionSpec::parse(["17", "~18"]).is_err());
    }

    fn invalid(entry: &str) -> SpecError {
        // only the entry is asserted; the reason text is free
        match VersionSpec::parse([entry]) {
            Err(SpecError::InvalidEntry { entry, reason }) => SpecError::InvalidEntry { entry, reason },
            other => panic!("expected InvalidEntry for {entry:?}, got {other:?}"),
        }
    }

    #[test]
    fn parse_candidate_refuses_components_beyond_u32() {
        assert!(parse_candidate("4294967295.4294967295.4294967295").is_some());
        assert!(parse_candidate("4294967296").is_none());
        assert!(parse_candidate("1.4294967296").is_none());
        assert!(parse_candidate("1.2.4294967296").is_none());
        assert!(parse_candidate("1.2.4294967296-rc1").is_none());
        assert!(parse_candidate("debug-1.99999999999").is_none());
        // prerelease and build text is never read as an integer
        assert!(parse_candidate("1.2.3-99999999999999999999").is_some());
        assert!(parse_candidate("1.2.3_20261112175442").is_some());
        assert!(parse_candidate("not a version").is_none());
    }

    // ---- grids -------------------------------------------------------------------------------

    /// Every version over a small component grid, as text.
    fn grid() -> Vec<String> {
        let mut out = Vec::new();
        for major in [16, 17, 18] {
            out.push(format!("{major}"));
            for minor in [0, 1] {
                out.push(format!("{major}.{minor}"));
                for patch in [0, 9] {
                    for pre in [None, Some("rc1"), Some("rc2"), Some("rc10")] {
                        for build in [None, Some("5"), Some("10")] {
                            let mut s = format!("{major}.{minor}.{patch}");
                            if let Some(p) = pre {
                                s.push_str(&format!("-{p}"));
                            }
                            if let Some(b) = build {
                                s.push_str(&format!("_{b}"));
                            }
                            out.push(s);
                        }
                    }
                }
            }
        }
        out
    }

    /// Fully stated versions (patch and build present): the domain on which the order is a total preorder.
    fn full_grid() -> Vec<String> {
        grid()
            .into_iter()
            .filter(|s| s.matches('.').count() == 2 && s.contains('_'))
            .collect()
    }

    /// Independent oracle: the key of a padded candidate, cut to `len` components.
    fn key(text: &str) -> Vec<i64> {
        let (num, rest) = match text.find(['-', '_']) {
            Some(i) => (&text[..i], &text[i..]),
            None => (text, ""),
        };
        let mut nums = num.split('.').map(|n| n.parse::<i64>().unwrap()).collect::<Vec<_>>();
        nums.resize(3, 0);
        let (pre, build) = match rest.strip_prefix('-') {
            Some(r) => match r.split_once('_') {
                Some((p, b)) => (Some(p), Some(b)),
                None => (Some(r), None),
            },
            None => (None, rest.strip_prefix('_')),
        };
        let pre_rank = match pre {
            None => 1000,
            Some("rc1") => 1,
            Some("rc2") => 2,
            Some("rc10") => 10,
            Some(other) => panic!("{other}"),
        };
        nums.push(pre_rank);
        nums.push(build.map_or(0, |b| b.parse().unwrap()));
        nums
    }

    /// How many components `bound` states: 1 + minor + patch, then prerelease and build when written.
    fn stated_len(bound: &str) -> usize {
        let dots = bound.split(['-', '_']).next().unwrap().matches('.').count();
        let mut len = 1 + dots;
        if len == 3 && bound.contains('_') {
            len = 5;
        } else if len == 3 && bound.contains('-') {
            len = 4;
        }
        len
    }

    #[test]
    fn compare_stated_matches_the_oracle_on_version_grid() {
        for b in grid() {
            for c in grid() {
                let n = stated_len(&b);
                let want = key(&c)[..n].cmp(&key(&b)[..n]);
                let got = compare_stated(&parse_candidate(&c).unwrap(), &parse_candidate(&b).unwrap());
                assert_eq!(got, want, "compare_stated({c}, {b})");
            }
        }
    }

    #[test]
    fn compare_stated_is_a_total_preorder_on_version_grid() {
        let g: Vec<_> = full_grid().iter().map(|s| parse_candidate(s).unwrap()).collect();
        for a in &g {
            assert_eq!(compare_stated(a, a), Ordering::Equal, "reflexive: {a}");
            for b in &g {
                assert_eq!(
                    compare_stated(a, b),
                    compare_stated(b, a).reverse(),
                    "antisymmetric: {a} {b}"
                );
                for c in &g {
                    if compare_stated(a, b) != Ordering::Greater && compare_stated(b, c) != Ordering::Greater {
                        assert_ne!(compare_stated(a, c), Ordering::Greater, "transitive: {a} {b} {c}");
                    }
                }
            }
        }
    }

    #[test]
    fn version_line_admits_its_prereleases_grid() {
        // A line states no prerelease unless it is written: every prerelease and build of the line passes.
        for line in ["16", "17", "17.0", "17.1", "17.0.0", "17.0.9", "17.1.9"] {
            let spec = VersionSpec::parse([line]).unwrap();
            let stated: Vec<_> = line.split('.').collect();
            for c in grid() {
                let cand = parse_candidate(&c).unwrap();
                let nums: Vec<_> = c.split(['-', '_']).next().unwrap().split('.').collect();
                let mut padded = nums.clone();
                padded.resize(3, "0");
                let in_line = stated.iter().zip(&padded).all(|(s, p)| s == p);
                assert_eq!(spec.admits(&cand).admitted, in_line, "line {line} vs {c}");
            }
        }
    }

    #[test]
    fn admits_is_monotone_in_lower_bound_grid() {
        let bounds = full_grid();
        let candidates: Vec<_> = grid()
            .iter()
            .map(|c| (c.clone(), parse_candidate(c).unwrap()))
            .collect();
        let specs: Vec<_> = bounds
            .iter()
            .map(|b| VersionSpec::parse([format!(">={b}").as_str()]).unwrap())
            .collect();
        for (lo, spec_lo) in bounds.iter().zip(&specs) {
            for (hi, spec_hi) in bounds.iter().zip(&specs) {
                if key(lo) > key(hi) {
                    continue;
                }
                for (c, cand) in &candidates {
                    if spec_hi.admits(cand).admitted {
                        assert!(spec_lo.admits(cand).admitted, "{c} passes >={hi} but not >={lo}");
                    }
                }
            }
        }
    }

    #[test]
    fn reason_names_the_candidate_and_is_escaped_and_capped() {
        let spec = VersionSpec::parse(["17"]).unwrap();
        let no = spec.admits(&parse_candidate("18.0.1").unwrap());
        assert!(!no.admitted);
        assert!(no.reason.contains("18.0.1"), "{}", no.reason);
        let yes = spec.admits(&parse_candidate("17.0.1").unwrap());
        assert!(yes.admitted && yes.reason.contains("17.0.1"), "{}", yes.reason);
        let many: Vec<String> = (0..200).map(|i| format!("{}", 1000 + i)).collect();
        let long = VersionSpec::parse(many.iter().map(String::as_str)).unwrap();
        let verdict = long.admits(&parse_candidate("5").unwrap());
        assert!(verdict.reason.len() <= DECLARATIVE_REASON_MAX_BYTES);
    }

    #[test]
    fn reason_escape_set() {
        let cases: &[(char, &str)] = &[
            ('\u{0}', "\\u{0}"),
            ('\u{1b}', "\\u{1b}"),
            ('\n', "\\u{a}"),
            ('\u{7f}', "\\u{7f}"),
            ('\u{80}', "\\u{80}"),
            ('\u{9b}', "\\u{9b}"),
            ('\u{9f}', "\\u{9f}"),
            ('\u{200b}', "\\u{200b}"),
            ('\u{200f}', "\\u{200f}"),
            ('\u{202a}', "\\u{202a}"),
            ('\u{202e}', "\\u{202e}"),
            ('\u{2060}', "\\u{2060}"),
            ('\u{2066}', "\\u{2066}"),
            ('\u{2069}', "\\u{2069}"),
            ('\u{feff}', "\\u{feff}"),
        ];
        for (c, want) in cases {
            assert_eq!(
                render_reason(&format!("a{c}b"), 1000),
                format!("a{want}b"),
                "U+{:04X}",
                *c as u32
            );
        }
        for plain in ["plain", "é日本 😀", "a\u{a0}b", "tab-free text: [\"x\"]"] {
            assert_eq!(render_reason(plain, 1000), plain);
        }
    }

    #[test]
    fn reason_truncated_on_char_boundary_after_escaping() {
        assert_eq!(render_reason("abc", 0), "");
        assert_eq!(render_reason("abcdef", 3), "abc");
        // 2-byte and 3-byte characters are never split
        assert_eq!(render_reason(&"é".repeat(100), 5), "éé");
        assert_eq!(render_reason(&"日".repeat(50), 128), "日".repeat(42));
        assert_eq!(render_reason(&"😀".repeat(10), 7), "😀");
        // the cap counts the escaped form, and an escape is never cut in half
        assert_eq!(render_reason("ab\u{1b}", 4), "ab");
        assert_eq!(render_reason("a\u{1b}b", 7), "a\\u{1b}");
        assert_eq!(render_reason("a\u{1b}b", 8), "a\\u{1b}b");
    }
}
