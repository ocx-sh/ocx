// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Rule evaluation and the companion demands a set of rule sets places on a set of subjects
//! (ADR `adr_patch_config_v2.md` § 7.4.4–7.4.6, § 9.6).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;

use ocx_oci::{Digest, PackageRef};
use ocx_package::version_spec::render_reason;
use ocx_script::matcher::{MatcherCompileError, MatcherLimits, MatcherScript};
use ocx_script::matching::{Field, MatcherPlan, Verdict};

use super::rule_set::{MatchSubject, Matcher, Mode, Rule, RuleSet, Unevaluable};

/// Which list of a rule a matcher sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Every `when` must hold.
    When,
    /// Any `unless` removes the package.
    Unless,
}

/// Names the matcher that decided an outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatcherRef {
    /// The list the matcher sits in.
    pub side: Side,
    /// Its index in that list.
    pub index: usize,
}

/// Per-evaluation state: the compiled-script cache, keyed by script source, and whether a yes or a no carries
/// its explanation. Only reports (`patch why`, `patch test`) read those; composing needs the verdict.
pub struct ScriptCache {
    compiled: HashMap<String, Result<MatcherScript, MatcherCompileError>>,
    reasons: bool,
}

impl Default for ScriptCache {
    fn default() -> Self {
        Self {
            compiled: HashMap::new(),
            reasons: true,
        }
    }
}

impl fmt::Debug for ScriptCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptCache")
            .field("compiled", &self.compiled.len())
            .finish()
    }
}

impl ScriptCache {
    /// How many distinct scripts this cache holds compiled.
    #[cfg(test)]
    pub(crate) fn compiled_len(&self) -> usize {
        self.compiled.len()
    }

    /// A cache for an evaluation whose caller reads verdicts and cannot-evaluate reasons only: a matched or
    /// not-matched outcome carries an empty reason, and no report is kept for it.
    pub fn verdicts_only() -> Self {
        Self {
            reasons: false,
            ..Self::default()
        }
    }

    fn get(&mut self, display_name: &str, source: &str) -> &Result<MatcherScript, MatcherCompileError> {
        self.compiled
            .entry(source.to_owned())
            .or_insert_with(|| MatcherScript::compile(display_name, source))
    }
}

/// The outcome of evaluating one rule against one subject (§ 7.4.4); independent of matcher order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleOutcome {
    /// Every `when` held and no `unless` did.
    Matched {
        /// The first `when` script's own `yes("…")` reason, when a script decided; declarative matchers carry none.
        reason: Option<String>,
    },
    /// A `when` did not hold.
    NotMatched {
        /// The matcher that decided.
        deciding: MatcherRef,
        /// Escaped, truncated reason.
        reason: String,
    },
    /// An `unless` held.
    Excluded {
        /// The matcher that decided.
        deciding: MatcherRef,
        /// Escaped, truncated reason.
        reason: String,
    },
    /// A matcher could not be evaluated and no other matcher decided.
    CannotEvaluate {
        /// The matcher that could not be evaluated.
        matcher: MatcherRef,
        /// Why.
        mark: Unevaluable,
        /// Escaped, truncated reason.
        reason: String,
    },
}

/// What a script matcher does during evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptPolicy {
    /// Compose runs scripts.
    Run,
    /// The companion fetch of `patch sync` counts a script as yes.
    CountAsYes,
}

/// How much of an evaluation the caller reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Companion demands and the rules that could not be evaluated: what composing acts on.
    Verdicts,
    /// Every rule's outcome with its reason: `patch why` and `patch test`.
    Reports,
}

/// A rule set admitted for one composition, with the source it was written as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRuleSet {
    /// The source as written in the configuration; names it in reports.
    pub source: String,
    /// The manifest digest the rule set was admitted at.
    pub digest: Digest,
    /// The parsed document.
    pub rule_set: Arc<RuleSet>,
}

/// One rule's outcome over the subjects, for `patch why` and `patch sync` reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleReport {
    /// Index into the loaded rule sets.
    pub set: usize,
    /// The rule's name.
    pub rule: String,
    /// What evaluation decided.
    pub outcome: RuleOutcome,
}

/// A companion some matched rule demands, with the strictest mode and the last matching position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionDemand {
    /// The demanded companion.
    pub companion: PackageRef,
    /// The strictest mode of any rule that demanded it (§ 7.4.6).
    pub mode: Mode,
    /// `(set, rule, package)` indices of the last matching rule.
    pub position: (usize, usize, usize),
}

enum Answer {
    Yes(String),
    No(String),
    Cannot(Unevaluable, String),
}

fn from_verdict(verdict: Verdict) -> Answer {
    match verdict.unevaluable {
        Some(mark) => Answer::Cannot(mark, verdict.reason),
        None if verdict.matched => Answer::Yes(verdict.reason),
        None => Answer::No(verdict.reason),
    }
}

fn answer(
    matcher: &Matcher,
    side: Side,
    subject: &MatchSubject,
    scripts: &mut ScriptCache,
    policy: ScriptPolicy,
) -> Answer {
    match matcher {
        Matcher::Declared {
            field,
            kind,
            values,
            compiled,
        } if scripts.reasons => from_verdict(compiled.evaluate(field, *kind, values, subject)),
        Matcher::Declared {
            field,
            kind,
            values,
            compiled,
        } => from_verdict(compiled.decide(field, *kind, values, subject)),
        Matcher::Always => Answer::Yes("always".to_owned()),
        Matcher::Invalid { mark, detail } => Answer::Cannot(*mark, render_reason(detail, 128)),
        // A script in `unless` counts as no: the sync fetches more, never less, and "yes" there would exclude.
        Matcher::Script { .. } if policy == ScriptPolicy::CountAsYes => match side {
            Side::When => Answer::Yes("script counted as yes".to_owned()),
            Side::Unless => Answer::No("script counted as no".to_owned()),
        },
        Matcher::Script { display_name, source } => match scripts.get(display_name, source) {
            Ok(script) => from_verdict(script.evaluate(subject, &MatcherLimits::default())),
            Err(error) => Answer::Cannot(Unevaluable::ScriptError, render_reason(&error.to_string(), 256)),
        },
    }
}

/// Evaluates one rule against one subject (§ 7.4.4).
///
/// Declarative matchers run before scripts, so a script runs only when no declarative `when` already
/// decided `not_matched`. The outcome equals the precedence table whatever the matcher order.
pub fn evaluate_rule(
    rule: &Rule,
    subject: &MatchSubject,
    scripts: &mut ScriptCache,
    policy: ScriptPolicy,
) -> RuleOutcome {
    let mut cannot: Option<(MatcherRef, Unevaluable, String)> = None;
    let mut script_reason: Option<String> = None;
    for (side, scripted) in [
        (Side::When, false),
        (Side::When, true),
        (Side::Unless, false),
        (Side::Unless, true),
    ] {
        let list = match side {
            Side::When => &rule.when,
            Side::Unless => &rule.unless,
        };
        for (index, matcher) in list
            .iter()
            .enumerate()
            .filter(|(_, m)| matches!(m, Matcher::Script { .. }) == scripted)
        {
            let at = MatcherRef { side, index };
            match (answer(matcher, side, subject, scripts, policy), side) {
                (Answer::No(reason), Side::When) => return RuleOutcome::NotMatched { deciding: at, reason },
                (Answer::Yes(reason), Side::Unless) => return RuleOutcome::Excluded { deciding: at, reason },
                (Answer::Cannot(mark, reason), _) => {
                    cannot.get_or_insert((at, mark, reason));
                }
                (Answer::Yes(reason), Side::When) if scripted => {
                    script_reason.get_or_insert(reason);
                }
                _ => {}
            }
        }
    }
    match cannot {
        Some((matcher, mark, reason)) => RuleOutcome::CannotEvaluate { matcher, mark, reason },
        None => RuleOutcome::Matched { reason: script_reason },
    }
}

/// How informative an outcome is when several subjects report on one rule: a strict failure must surface.
fn rank(outcome: &RuleOutcome) -> u8 {
    match outcome {
        RuleOutcome::CannotEvaluate { .. } => 3,
        RuleOutcome::Matched { .. } => 2,
        RuleOutcome::Excluded { .. } => 1,
        RuleOutcome::NotMatched { .. } => 0,
    }
}

/// Which rules of one rule set can match a subject, found from the subject's identifier alone.
///
/// A rule is indexed under the literal values or glob prefixes of its first `when` matcher on
/// `package:identifier`. Without that matcher, or with a glob that has no literal prefix, it is always a
/// candidate. A rule left out for a subject has a `when` that answers no for it, so it is not matched and,
/// having no cannot-evaluate matcher that could outrank that no, reports nothing in a verdicts-only run.
#[derive(Default)]
struct RuleIndex {
    always: Vec<usize>,
    literal: HashMap<String, Vec<usize>>,
    prefix: HashMap<String, Vec<usize>>,
    /// The distinct byte lengths of the keys of `prefix`, so a lookup probes only those.
    prefix_lengths: BTreeSet<usize>,
}

impl RuleIndex {
    fn build(rules: &[Rule]) -> Self {
        let mut index = Self::default();
        for (position, rule) in rules.iter().enumerate() {
            let keys = rule.when.iter().find_map(identifier_keys);
            match keys {
                None => index.always.push(position),
                Some(IdentifierKeys::Literal(values)) => {
                    for value in values {
                        push_unique(index.literal.entry(value.clone()).or_default(), position);
                    }
                }
                Some(IdentifierKeys::Prefix(prefixes)) => {
                    if prefixes.iter().any(|prefix| prefix.is_empty()) {
                        index.always.push(position);
                        continue;
                    }
                    for prefix in prefixes {
                        index.prefix_lengths.insert(prefix.len());
                        push_unique(index.prefix.entry(prefix).or_default(), position);
                    }
                }
            }
        }
        index
    }

    /// The positions of the rules that can match `identifier`, ascending.
    fn candidates(&self, identifier: &str) -> Vec<usize> {
        let mut found = self.always.clone();
        if let Some(positions) = self.literal.get(identifier) {
            found.extend_from_slice(positions);
        }
        for length in &self.prefix_lengths {
            if let Some(positions) = identifier.get(..*length).and_then(|head| self.prefix.get(head)) {
                found.extend_from_slice(positions);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

fn push_unique(positions: &mut Vec<usize>, position: usize) {
    if positions.last() != Some(&position) {
        positions.push(position);
    }
}

enum IdentifierKeys {
    Literal(Vec<String>),
    /// The literal text before the first wildcard of each pattern.
    Prefix(Vec<String>),
}

/// What a `when` matcher on the identifier needs the identifier to look like; `None` when it is no such matcher.
fn identifier_keys(matcher: &Matcher) -> Option<IdentifierKeys> {
    let Matcher::Declared {
        field: Field::PackageIdentifier,
        values,
        compiled,
        ..
    } = matcher
    else {
        return None;
    };
    match compiled.plan() {
        MatcherPlan::Literal => Some(IdentifierKeys::Literal(values.clone())),
        MatcherPlan::Glob(_) => Some(IdentifierKeys::Prefix(
            values
                .iter()
                .map(|pattern| pattern.split(['*', '?', '[']).next().unwrap_or_default().to_owned())
                .collect(),
        )),
        _ => None,
    }
}

/// The union of demands over every subject: last-match position, strictest mode (§ 7.4.6), in ascending
/// position. One report per rule that met a subject, holding its most informative outcome; a
/// [`ScriptCache::verdicts_only`] evaluation reports only the rules it could not evaluate, and only that
/// evaluation skips the rules whose identifier matcher already rules a subject out.
pub fn collect_demands(
    sets: &[LoadedRuleSet],
    subjects: &[MatchSubject],
    scripts: &mut ScriptCache,
    policy: ScriptPolicy,
) -> (Vec<CompanionDemand>, Vec<RuleReport>) {
    collect_demands_with(sets, subjects, scripts, policy, !scripts.reasons)
}

fn collect_demands_with(
    sets: &[LoadedRuleSet],
    subjects: &[MatchSubject],
    scripts: &mut ScriptCache,
    policy: ScriptPolicy,
    indexed: bool,
) -> (Vec<CompanionDemand>, Vec<RuleReport>) {
    let mut demands: BTreeMap<PackageRef, CompanionDemand> = BTreeMap::new();
    let mut reports: BTreeMap<(usize, usize), RuleReport> = BTreeMap::new();
    let indexes: Vec<Option<RuleIndex>> = sets
        .iter()
        .map(|set| indexed.then(|| RuleIndex::build(&set.rule_set.rules)))
        .collect();
    for subject in subjects {
        for (set_index, set) in sets.iter().enumerate() {
            let rules = &set.rule_set.rules;
            let order: Vec<usize> = match &indexes[set_index] {
                Some(index) => index.candidates(&subject.identifier),
                None => (0..rules.len()).collect(),
            };
            for rule_index in order {
                let rule = &rules[rule_index];
                let outcome = evaluate_rule(rule, subject, scripts, policy);
                if matches!(outcome, RuleOutcome::Matched { .. }) {
                    for (package_index, companion) in rule.packages.iter().enumerate() {
                        let position = (set_index, rule_index, package_index);
                        demands
                            .entry(companion.clone())
                            .and_modify(|demand| {
                                demand.mode = demand.mode.max(rule.mode);
                                demand.position = demand.position.max(position);
                            })
                            .or_insert_with(|| CompanionDemand {
                                companion: companion.clone(),
                                mode: rule.mode,
                                position,
                            });
                    }
                }
                if scripts.reasons || matches!(outcome, RuleOutcome::CannotEvaluate { .. }) {
                    match reports.entry((set_index, rule_index)) {
                        Entry::Vacant(slot) => {
                            slot.insert(RuleReport {
                                set: set_index,
                                rule: rule.name.clone(),
                                outcome,
                            });
                        }
                        Entry::Occupied(mut held) => {
                            if rank(&outcome) > rank(&held.get().outcome) {
                                held.get_mut().outcome = outcome;
                            }
                        }
                    }
                }
            }
        }
    }
    let mut demands: Vec<_> = demands.into_values().collect();
    demands.sort_by_key(|demand| demand.position);
    (demands, reports.into_values().collect())
}

/// The error slug a cannot-evaluate mark maps to under `strict` (§ 7.4.3).
pub fn mark_slug(mark: Unevaluable) -> &'static str {
    match mark {
        Unevaluable::UnknownKind
        | Unevaluable::UnknownField
        | Unevaluable::UnknownParameter
        | Unevaluable::UnsupportedApi => "patch_rule_unsupported",
        Unevaluable::InvalidValue => "rule_set_invalid",
        Unevaluable::SubjectIncomplete => "patch_subject_incomplete",
        Unevaluable::ScriptError | Unevaluable::ScriptBudget | Unevaluable::ScriptReturn => "patch_rule_script_failed",
    }
}

/// What a rule's outcome does to the command, by `mode` (§ 7.4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// Nothing to do: the rule did not match, or it matched and its companions apply.
    Nothing,
    /// The rule is skipped; `warn` is one warning per invocation per rule set, otherwise a debug log.
    Skip {
        /// Whether the skip warns.
        warn: bool,
    },
    /// The command fails with this slug.
    Fail {
        /// The `error.detail` slug of the mark.
        slug: &'static str,
    },
}

/// The `mode` matrix for the rule outcome rows of § 7.4.5.
pub fn disposition(mode: Mode, outcome: &RuleOutcome) -> Disposition {
    match (outcome, mode) {
        (RuleOutcome::CannotEvaluate { mark, .. }, Mode::Strict) => Disposition::Fail { slug: mark_slug(*mark) },
        (RuleOutcome::CannotEvaluate { .. }, Mode::Required) => Disposition::Skip { warn: true },
        (RuleOutcome::CannotEvaluate { .. }, Mode::Optional) => Disposition::Skip { warn: false },
        _ => Disposition::Nothing,
    }
}

/// What a command does with an outcome the `mode` matrix would skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchPosture {
    /// The matrix as written: a skip stays a skip.
    Exec,
    /// A patch is baked into an artifact: every outcome that would skip fails the run, in every `mode`.
    Vendor,
}

impl PatchPosture {
    /// Whether a skip is an error under this posture.
    pub fn fails_closed(self) -> bool {
        self == Self::Vendor
    }
}

/// [`disposition`] under `posture`.
pub fn disposition_under(posture: PatchPosture, mode: Mode, outcome: &RuleOutcome) -> Disposition {
    match (posture, outcome) {
        (PatchPosture::Vendor, RuleOutcome::CannotEvaluate { mark, .. }) => {
            Disposition::Fail { slug: mark_slug(*mark) }
        }
        _ => disposition(mode, outcome),
    }
}

/// What a matched rule does when a companion cannot be applied (§ 7.4.5, third row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompanionUnavailable {
    /// The command fails.
    Fail,
    /// A warning, and the companion is skipped.
    SkipWithWarning,
}

/// The matched-rule row of the `mode` matrix.
pub fn companion_unavailable(mode: Mode) -> CompanionUnavailable {
    match mode {
        Mode::Strict | Mode::Required => CompanionUnavailable::Fail,
        Mode::Optional => CompanionUnavailable::SkipWithWarning,
    }
}

/// One `strict` rule that cannot be evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrictFailure {
    /// Index into the loaded rule sets.
    pub set: usize,
    /// The rule's name.
    pub rule: String,
    /// The mark that made it unevaluable.
    pub mark: Unevaluable,
    /// The `error.detail` slug of the mark.
    pub slug: &'static str,
}

/// Every `strict` failure in compose order (source, then rule). The first decides the exit code (§ 7.4.5).
pub fn strict_failures(sets: &[LoadedRuleSet], reports: &[RuleReport]) -> Vec<StrictFailure> {
    failures_under(PatchPosture::Exec, sets, reports)
}

/// Every rule that fails the command under `posture`, in compose order; under [`PatchPosture::Vendor`] that is every
/// rule that cannot be evaluated.
pub fn failures_under(posture: PatchPosture, sets: &[LoadedRuleSet], reports: &[RuleReport]) -> Vec<StrictFailure> {
    let mut failures: Vec<(usize, usize, StrictFailure)> = Vec::new();
    for report in reports {
        let RuleOutcome::CannotEvaluate { mark, .. } = &report.outcome else {
            continue;
        };
        let Some(rules) = sets.get(report.set).map(|set| &set.rule_set.rules) else {
            continue;
        };
        let Some((rule_index, rule)) = rules.iter().enumerate().find(|(_, r)| r.name == report.rule) else {
            continue;
        };
        if matches!(
            disposition_under(posture, rule.mode, &report.outcome),
            Disposition::Fail { .. }
        ) {
            failures.push((
                report.set,
                rule_index,
                StrictFailure {
                    set: report.set,
                    rule: rule.name.clone(),
                    mark: *mark,
                    slug: mark_slug(*mark),
                },
            ));
        }
    }
    failures.sort_by_key(|(set, rule, _)| (*set, *rule));
    failures.into_iter().map(|(_, _, failure)| failure).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const MARKS: [Unevaluable; 9] = [
        Unevaluable::UnknownKind,
        Unevaluable::UnknownField,
        Unevaluable::UnknownParameter,
        Unevaluable::UnsupportedApi,
        Unevaluable::InvalidValue,
        Unevaluable::SubjectIncomplete,
        Unevaluable::ScriptError,
        Unevaluable::ScriptBudget,
        Unevaluable::ScriptReturn,
    ];

    fn subject(identifier: &str) -> MatchSubject {
        use ocx_script::matching::AnnotationView;
        MatchSubject {
            identifier: identifier.to_owned(),
            digest: Digest::Sha256("a".repeat(64)),
            annotations: AnnotationView::Readable(BTreeMap::new()),
            facts: BTreeMap::from([("a".to_owned(), "x".to_owned())]).into(),
        }
    }

    fn glob(pattern: &str) -> Matcher {
        Matcher::declared(
            ocx_script::matching::Field::PackageIdentifier,
            ocx_script::matching::Kind::Glob,
            vec![pattern.to_owned()],
        )
    }

    /// Definite yes / definite no / cannot-evaluate, all against the `a = x` fact.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum State {
        Yes,
        No,
        Cannot,
    }

    const STATES: [State; 3] = [State::Yes, State::No, State::Cannot];

    fn matcher(state: State) -> Matcher {
        use ocx_script::matching::{Field, Kind};
        match state {
            State::Yes => Matcher::declared(Field::Fact("a".to_owned()), Kind::Literal, vec!["x".to_owned()]),
            State::No => Matcher::declared(Field::Fact("a".to_owned()), Kind::Literal, vec!["y".to_owned()]),
            State::Cannot => Matcher::Invalid {
                mark: Unevaluable::InvalidValue,
                detail: "unreadable".to_owned(),
            },
        }
    }

    fn rule(name: &str, mode: Mode, packages: &[&str], when: Vec<Matcher>, unless: Vec<Matcher>) -> Rule {
        Rule {
            name: name.to_owned(),
            mode,
            packages: packages.iter().map(|p| PackageRef::parse(p).unwrap()).collect(),
            when,
            unless,
        }
    }

    fn loaded(rules: Vec<Rule>) -> LoadedRuleSet {
        LoadedRuleSet {
            source: "registry.corp/rules:1".to_owned(),
            digest: Digest::Sha256("b".repeat(64)),
            rule_set: Arc::new(RuleSet { api: 1, rules }),
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Class {
        NotMatched,
        Excluded,
        Cannot,
        Matched,
    }

    fn class(outcome: &RuleOutcome) -> Class {
        match outcome {
            RuleOutcome::NotMatched { .. } => Class::NotMatched,
            RuleOutcome::Excluded { .. } => Class::Excluded,
            RuleOutcome::CannotEvaluate { .. } => Class::Cannot,
            RuleOutcome::Matched { .. } => Class::Matched,
        }
    }

    /// § 7.4.4 read as prose: a definite no in `when` first, then a definite yes in `unless`, then any
    /// cannot-evaluate, otherwise matched. Written without looking at `evaluate_rule`.
    fn oracle(when: &[State], unless: &[State]) -> Class {
        if when.contains(&State::No) {
            Class::NotMatched
        } else if unless.contains(&State::Yes) {
            Class::Excluded
        } else if when.contains(&State::Cannot) || unless.contains(&State::Cannot) {
            Class::Cannot
        } else {
            Class::Matched
        }
    }

    /// Every sequence over [`STATES`] of length 0 to `max`.
    fn sequences(max: usize) -> Vec<Vec<State>> {
        let mut all = vec![Vec::new()];
        let mut layer = vec![Vec::new()];
        for _ in 0..max {
            layer = layer
                .iter()
                .flat_map(|prefix: &Vec<State>| {
                    STATES.iter().map(move |s| {
                        let mut next = prefix.clone();
                        next.push(*s);
                        next
                    })
                })
                .collect();
            all.extend(layer.iter().cloned());
        }
        all
    }

    fn permutations(items: &[State]) -> Vec<Vec<State>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut out = Vec::new();
        for i in 0..items.len() {
            let mut rest = items.to_vec();
            let head = rest.remove(i);
            for mut tail in permutations(&rest) {
                tail.insert(0, head);
                out.push(tail);
            }
        }
        out
    }

    fn evaluate(when: &[State], unless: &[State]) -> RuleOutcome {
        let rule = rule(
            "r",
            Mode::Required,
            &["registry.corp/c/a:1"],
            when.iter().map(|s| matcher(*s)).collect(),
            unless.iter().map(|s| matcher(*s)).collect(),
        );
        evaluate_rule(
            &rule,
            &subject("registry.corp/temurin"),
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        )
    }

    fn evaluate_matchers(when: Vec<Matcher>, unless: Vec<Matcher>) -> RuleOutcome {
        let rule = rule("r", Mode::Required, &["registry.corp/c/a:1"], when, unless);
        evaluate_rule(
            &rule,
            &subject("registry.corp/temurin"),
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        )
    }

    #[test]
    fn always_matches_alone_and_yields_to_other_conditions() {
        assert!(matches!(
            evaluate_matchers(vec![Matcher::Always], vec![]),
            RuleOutcome::Matched { .. }
        ));
        assert!(matches!(
            evaluate_matchers(vec![Matcher::Always, matcher(State::No)], vec![]),
            RuleOutcome::NotMatched { .. }
        ));
        assert!(matches!(
            evaluate_matchers(vec![Matcher::Always, matcher(State::Cannot)], vec![]),
            RuleOutcome::CannotEvaluate { .. }
        ));
    }

    #[test]
    fn always_in_unless_excludes_with_its_reason() {
        let outcome = evaluate_matchers(vec![matcher(State::Yes)], vec![Matcher::Always]);
        let RuleOutcome::Excluded { reason, .. } = outcome else {
            panic!("expected excluded, got {outcome:?}");
        };
        assert_eq!(reason, "always");
    }

    #[test]
    fn rule_outcome_precedence() {
        let all = sequences(3);
        assert_eq!(all.len(), 40);
        for when in &all {
            for unless in &all {
                assert_eq!(
                    class(&evaluate(when, unless)),
                    oracle(when, unless),
                    "when {when:?} unless {unless:?}"
                );
            }
        }
    }

    #[test]
    fn rule_outcome_independent_of_matcher_order() {
        for when in sequences(3) {
            for unless in sequences(3) {
                let expected = oracle(&when, &unless);
                for when in permutations(&when) {
                    for unless in permutations(&unless) {
                        assert_eq!(
                            class(&evaluate(&when, &unless)),
                            expected,
                            "when {when:?} unless {unless:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn deciding_matcher_is_the_first_in_document_order() {
        let outcome = evaluate(&[State::Yes, State::No, State::No], &[]);
        assert!(matches!(
            outcome,
            RuleOutcome::NotMatched {
                deciding: MatcherRef {
                    side: Side::When,
                    index: 1
                },
                ..
            }
        ));
        let outcome = evaluate(&[State::Yes], &[State::No, State::Yes, State::Yes]);
        assert!(matches!(
            outcome,
            RuleOutcome::Excluded {
                deciding: MatcherRef {
                    side: Side::Unless,
                    index: 1
                },
                ..
            }
        ));
    }

    #[test]
    fn same_matcher_in_when_and_unless_excludes() {
        let same = glob("*/temurin");
        let rule = rule(
            "r",
            Mode::Required,
            &["registry.corp/c/a:1"],
            vec![same.clone()],
            vec![same],
        );
        let outcome = evaluate_rule(
            &rule,
            &subject("registry.corp/temurin"),
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        assert_eq!(class(&outcome), Class::Excluded);
    }

    fn script(source: &str) -> Matcher {
        Matcher::Script {
            display_name: "s.star".to_owned(),
            source: source.to_owned(),
        }
    }

    #[test]
    fn matched_script_rule_carries_the_scripts_yes_reason() {
        let rule = rule(
            "r",
            Mode::Required,
            &["registry.corp/c/a:1"],
            vec![script("def match(ctx):\n    return yes(\"jdk 17 line\")\n")],
            vec![],
        );
        let outcome = evaluate_rule(
            &rule,
            &subject("registry.corp/temurin"),
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        assert_eq!(
            outcome,
            RuleOutcome::Matched {
                reason: Some("jdk 17 line".to_owned())
            }
        );
    }

    #[test]
    fn script_matcher_runs_under_the_run_policy() {
        let run = |when: Vec<Matcher>, unless: Vec<Matcher>| {
            let rule = rule("r", Mode::Required, &["registry.corp/c/a:1"], when, unless);
            evaluate_rule(
                &rule,
                &subject("registry.corp/temurin"),
                &mut ScriptCache::default(),
                ScriptPolicy::Run,
            )
        };
        let yes = "def match(ctx):\n    return yes(\"ok\")\n";
        let no = "def match(ctx):\n    return no(\"nope\")\n";
        assert_eq!(class(&run(vec![script(yes)], vec![])), Class::Matched);
        assert_eq!(class(&run(vec![script(no)], vec![])), Class::NotMatched);
        assert_eq!(class(&run(vec![script(yes)], vec![script(yes)])), Class::Excluded);
        let broken = run(vec![script("not starlark (")], vec![]);
        assert!(matches!(
            broken,
            RuleOutcome::CannotEvaluate {
                mark: Unevaluable::ScriptError,
                ..
            }
        ));
        // A declarative `no` decides before any script runs, so a broken script cannot fail the rule.
        assert_eq!(
            class(&run(vec![script("not starlark ("), matcher(State::No)], vec![])),
            Class::NotMatched
        );
    }

    #[test]
    fn sync_companion_fetch_counts_script_as_yes_and_runs_no_script() {
        let broken = "not starlark (";
        let sets = [loaded(vec![
            rule(
                "in-when",
                Mode::Required,
                &["registry.corp/c/a:1"],
                vec![script(broken)],
                vec![],
            ),
            rule(
                "in-unless",
                Mode::Required,
                &["registry.corp/c/b:1"],
                vec![matcher(State::Yes)],
                vec![script(broken)],
            ),
        ])];
        let mut cache = ScriptCache::default();
        let (demands, _) = collect_demands(
            &sets,
            &[subject("registry.corp/temurin")],
            &mut cache,
            ScriptPolicy::CountAsYes,
        );
        let names: Vec<_> = demands.iter().map(|d| d.companion.to_string()).collect();
        assert_eq!(names.len(), 2, "{names:?}: yes in when, no in unless: both are fetched");
        assert!(cache.compiled.is_empty(), "no script was compiled or run");
    }

    #[test]
    fn rule_matches_under_any_identity() {
        let sets = [loaded(vec![rule(
            "r",
            Mode::Required,
            &["registry.corp/c/a:1"],
            vec![glob("*/temurin")],
            vec![],
        )])];
        let subjects = [subject("registry.corp/alias"), subject("registry.corp/temurin")];
        let (demands, reports) = collect_demands(&sets, &subjects, &mut ScriptCache::default(), ScriptPolicy::Run);
        assert_eq!(demands.len(), 1);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            reports[0].outcome,
            RuleOutcome::Matched { reason: None },
            "the matching identity wins the report"
        );
    }

    #[test]
    fn strictest_mode_wins_across_rules() {
        for order in [
            [Mode::Optional, Mode::Strict, Mode::Required],
            [Mode::Strict, Mode::Required, Mode::Optional],
        ] {
            let rules = order
                .iter()
                .enumerate()
                .map(|(i, mode)| {
                    rule(
                        &format!("r{i}"),
                        *mode,
                        &["registry.corp/c/a:1"],
                        vec![matcher(State::Yes)],
                        vec![],
                    )
                })
                .collect();
            let (demands, _) = collect_demands(
                &[loaded(rules)],
                &[subject("registry.corp/temurin")],
                &mut ScriptCache::default(),
                ScriptPolicy::Run,
            );
            assert_eq!(demands.len(), 1);
            assert_eq!(demands[0].mode, Mode::Strict, "{order:?}");
        }
    }

    #[test]
    fn companion_applied_once_at_last_match_position() {
        let yes = || vec![matcher(State::Yes)];
        let sets = [
            loaded(vec![rule(
                "r",
                Mode::Required,
                &["registry.corp/c/a:1", "registry.corp/c/b:1"],
                yes(),
                vec![],
            )]),
            loaded(vec![rule("r", Mode::Required, &["registry.corp/c/a:1"], yes(), vec![])]),
        ];
        let subjects = [subject("registry.corp/one"), subject("registry.corp/two")];
        let (demands, _) = collect_demands(&sets, &subjects, &mut ScriptCache::default(), ScriptPolicy::Run);
        let seen: Vec<_> = demands.iter().map(|d| (d.companion.to_string(), d.position)).collect();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen[0].0.contains("/b") && seen[0].1 == (0, 0, 1), "{seen:?}");
        assert!(
            seen[1].0.contains("/a") && seen[1].1 == (1, 0, 0),
            "a re-match by the nearer source moves it last: {seen:?}"
        );
    }

    #[test]
    fn companion_order_by_source_rule_entry() {
        let yes = || vec![matcher(State::Yes)];
        let sets = [
            loaded(vec![
                rule(
                    "one",
                    Mode::Required,
                    &["registry.corp/c/p:1", "registry.corp/c/q:1"],
                    yes(),
                    vec![],
                ),
                rule("two", Mode::Required, &["registry.corp/c/r:1"], yes(), vec![]),
            ]),
            loaded(vec![rule(
                "one",
                Mode::Required,
                &["registry.corp/c/s:1"],
                yes(),
                vec![],
            )]),
        ];
        let (demands, _) = collect_demands(
            &sets,
            &[subject("registry.corp/temurin")],
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        let positions: Vec<_> = demands.iter().map(|d| d.position).collect();
        assert_eq!(positions, [(0, 0, 0), (0, 0, 1), (0, 1, 0), (1, 0, 0)]);
    }

    #[test]
    fn mode_matrix() {
        let cannot = |mark| RuleOutcome::CannotEvaluate {
            matcher: MatcherRef {
                side: Side::When,
                index: 0,
            },
            mark,
            reason: String::new(),
        };
        let at = MatcherRef {
            side: Side::When,
            index: 0,
        };
        let not_matched = RuleOutcome::NotMatched {
            deciding: at,
            reason: String::new(),
        };
        let excluded = RuleOutcome::Excluded {
            deciding: at,
            reason: String::new(),
        };
        for mark in MARKS {
            assert_eq!(
                disposition(Mode::Strict, &cannot(mark)),
                Disposition::Fail { slug: mark_slug(mark) }
            );
            assert_eq!(
                disposition(Mode::Required, &cannot(mark)),
                Disposition::Skip { warn: true }
            );
            assert_eq!(
                disposition(Mode::Optional, &cannot(mark)),
                Disposition::Skip { warn: false }
            );
        }
        for mode in [Mode::Strict, Mode::Required, Mode::Optional] {
            for outcome in [&not_matched, &excluded, &RuleOutcome::Matched { reason: None }] {
                assert_eq!(disposition(mode, outcome), Disposition::Nothing, "{mode:?} {outcome:?}");
            }
        }
        assert_eq!(companion_unavailable(Mode::Strict), CompanionUnavailable::Fail);
        assert_eq!(companion_unavailable(Mode::Required), CompanionUnavailable::Fail);
        assert_eq!(
            companion_unavailable(Mode::Optional),
            CompanionUnavailable::SkipWithWarning
        );
    }

    /// The vendor posture fails every rule that cannot be evaluated, in every `mode`; the exec posture is the matrix.
    #[test]
    fn vendor_posture_fails_what_the_matrix_skips() {
        let at = MatcherRef {
            side: Side::When,
            index: 0,
        };
        let cannot = |mark| RuleOutcome::CannotEvaluate {
            matcher: at,
            mark,
            reason: String::new(),
        };
        let quiet = [
            RuleOutcome::NotMatched {
                deciding: at,
                reason: String::new(),
            },
            RuleOutcome::Excluded {
                deciding: at,
                reason: String::new(),
            },
            RuleOutcome::Matched { reason: None },
        ];
        for mode in [Mode::Strict, Mode::Required, Mode::Optional] {
            for mark in MARKS {
                assert_eq!(
                    disposition_under(PatchPosture::Vendor, mode, &cannot(mark)),
                    Disposition::Fail { slug: mark_slug(mark) },
                    "{mode:?} {mark:?}"
                );
                assert_eq!(
                    disposition_under(PatchPosture::Exec, mode, &cannot(mark)),
                    disposition(mode, &cannot(mark)),
                    "{mode:?} {mark:?}"
                );
            }
            for outcome in &quiet {
                assert_eq!(
                    disposition_under(PatchPosture::Vendor, mode, outcome),
                    Disposition::Nothing,
                    "{mode:?} {outcome:?}"
                );
            }
        }
    }

    /// Of one rule set holding a broken rule per mode, `ocx exec` fails on the strict one and a vendor run on all
    /// three, the first in compose order deciding.
    #[test]
    fn vendor_posture_lists_every_broken_rule() {
        let broken = |mark| Matcher::Invalid {
            mark,
            detail: "x".to_owned(),
        };
        let sets = [loaded(vec![
            rule(
                "optional",
                Mode::Optional,
                &["registry.corp/c/a:1"],
                vec![broken(Unevaluable::UnknownKind)],
                vec![],
            ),
            rule(
                "strict",
                Mode::Strict,
                &["registry.corp/c/a:1"],
                vec![broken(Unevaluable::InvalidValue)],
                vec![],
            ),
            rule(
                "required",
                Mode::Required,
                &["registry.corp/c/a:1"],
                vec![broken(Unevaluable::UnknownKind)],
                vec![],
            ),
            rule(
                "fine",
                Mode::Optional,
                &["registry.corp/c/a:1"],
                vec![matcher(State::Yes)],
                vec![],
            ),
        ])];
        let (_, reports) = collect_demands(
            &sets,
            &[subject("registry.corp/temurin")],
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        let names = |posture| -> Vec<String> {
            failures_under(posture, &sets, &reports)
                .into_iter()
                .map(|failure| failure.rule)
                .collect()
        };
        assert_eq!(names(PatchPosture::Exec), ["strict"]);
        assert_eq!(names(PatchPosture::Vendor), ["optional", "strict", "required"]);
    }

    #[test]
    fn mark_to_slug() {
        let expected = [
            (Unevaluable::UnknownKind, "patch_rule_unsupported"),
            (Unevaluable::UnknownField, "patch_rule_unsupported"),
            (Unevaluable::UnknownParameter, "patch_rule_unsupported"),
            (Unevaluable::UnsupportedApi, "patch_rule_unsupported"),
            (Unevaluable::InvalidValue, "rule_set_invalid"),
            (Unevaluable::SubjectIncomplete, "patch_subject_incomplete"),
            (Unevaluable::ScriptError, "patch_rule_script_failed"),
            (Unevaluable::ScriptBudget, "patch_rule_script_failed"),
            (Unevaluable::ScriptReturn, "patch_rule_script_failed"),
        ];
        assert_eq!(expected.len(), MARKS.len());
        for (mark, slug) in expected {
            assert_eq!(mark_slug(mark), slug, "{}", mark.as_str());
        }
    }

    #[test]
    fn several_strict_failures_listed_first_decides_exit() {
        let broken = |mark| Matcher::Invalid {
            mark,
            detail: "x".to_owned(),
        };
        let sets = [
            loaded(vec![
                rule(
                    "fine",
                    Mode::Strict,
                    &["registry.corp/c/a:1"],
                    vec![matcher(State::Yes)],
                    vec![],
                ),
                rule(
                    "lenient",
                    Mode::Required,
                    &["registry.corp/c/a:1"],
                    vec![broken(Unevaluable::UnknownKind)],
                    vec![],
                ),
                rule(
                    "first",
                    Mode::Strict,
                    &["registry.corp/c/a:1"],
                    vec![broken(Unevaluable::InvalidValue)],
                    vec![],
                ),
            ]),
            loaded(vec![rule(
                "second",
                Mode::Strict,
                &["registry.corp/c/a:1"],
                vec![broken(Unevaluable::UnknownKind)],
                vec![],
            )]),
        ];
        let (_, reports) = collect_demands(
            &sets,
            &[subject("registry.corp/temurin")],
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        let failures = strict_failures(&sets, &reports);
        let listed: Vec<_> = failures.iter().map(|f| (f.rule.as_str(), f.slug)).collect();
        assert_eq!(
            listed,
            [("first", "rule_set_invalid"), ("second", "patch_rule_unsupported")]
        );
    }

    /// Seeded xorshift, so a failing case reproduces from its seed.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: usize) -> usize {
            (self.next() % bound as u64) as usize
        }

        fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
            items[self.below(items.len())]
        }
    }

    const IDENTIFIERS: [&str; 8] = [
        "reg.a/tool",
        "reg.a/tool2",
        "reg.a/team/lib",
        "reg.b/tool",
        "reg.b/team/lib",
        "localhost:5000/x",
        "reg.c/\u{e9}t\u{e9}/p",
        "reg.a",
    ];
    const PATTERNS: [&str; 10] = [
        "reg.a/*",
        "reg.a/tool",
        "reg.a/t?ol",
        "reg.?/tool",
        "*",
        "[rl]*",
        "reg.b/team/*",
        "*/lib",
        "reg.c/*/p",
        "",
    ];
    const COMPANIONS: [&str; 5] = [
        "registry.corp/c/a:1",
        "registry.corp/c/b:1",
        "registry.corp/c/b:2",
        "registry.corp/c/c",
        "registry.corp/d/e:1@sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ];

    fn random_matcher(rng: &mut Rng) -> Matcher {
        use ocx_script::matching::{Field, Kind};
        let identifier = |kind, values: Vec<String>| Matcher::declared(Field::PackageIdentifier, kind, values);
        match rng.below(11) {
            0 | 1 => {
                let count = 1 + rng.below(3);
                identifier(
                    Kind::Literal,
                    (0..count).map(|_| rng.pick(&IDENTIFIERS).to_owned()).collect(),
                )
            }
            2 | 3 => {
                let count = 1 + rng.below(3);
                identifier(Kind::Glob, (0..count).map(|_| rng.pick(&PATTERNS).to_owned()).collect())
            }
            4 => identifier(Kind::Literal, Vec::new()),
            5 => Matcher::declared(Field::Annotation("v".to_owned()), Kind::Present, Vec::new()),
            6 => Matcher::declared(
                Field::Annotation("v".to_owned()),
                Kind::Version,
                vec![rng.pick(&["1", ">=1 <3", "x"]).to_owned()],
            ),
            7 => matcher([State::Yes, State::No, State::Cannot][rng.below(3)]),
            8 => Matcher::Script {
                display_name: "m.star".to_owned(),
                source: "def match(ctx):\n    return yes('ok')\n".to_owned(),
            },
            9 => Matcher::Always,
            _ => Matcher::declared(
                Field::PackageDigest,
                Kind::Literal,
                vec![format!("sha256:{}", "a".repeat(64))],
            ),
        }
    }

    fn random_set(rng: &mut Rng, label: &str) -> LoadedRuleSet {
        let rules = (0..rng.below(40))
            .map(|n| {
                let when = (0..1 + rng.below(3)).map(|_| random_matcher(rng)).collect();
                let unless = (0..rng.below(2)).map(|_| random_matcher(rng)).collect();
                let packages: Vec<&str> = (0..1 + rng.below(3)).map(|_| rng.pick(&COMPANIONS)).collect();
                let mode = [Mode::Optional, Mode::Required, Mode::Strict][rng.below(3)];
                rule(&format!("{label}{n}"), mode, &packages, when, unless)
            })
            .collect();
        loaded(rules)
    }

    fn random_subject(rng: &mut Rng) -> MatchSubject {
        use ocx_script::matching::{AnnotationValue, AnnotationView};
        let mut subject = subject(rng.pick(&IDENTIFIERS));
        if rng.below(4) == 0 {
            subject.identifier = format!("{}-{}", subject.identifier, rng.below(3));
        }
        subject.annotations = match rng.below(4) {
            0 => AnnotationView::Unavailable,
            1 => AnnotationView::Readable(BTreeMap::from([("v".to_owned(), AnnotationValue::Oversize)])),
            2 => AnnotationView::Readable(BTreeMap::from([(
                "v".to_owned(),
                AnnotationValue::Value("2.1".to_owned()),
            )])),
            _ => AnnotationView::Readable(BTreeMap::new()),
        };
        subject
    }

    /// The indexed evaluation answers exactly what evaluating every rule in order does: same demands, same
    /// strictest mode, same last-match position, same cannot-evaluate reports.
    #[test]
    fn indexed_evaluation_equals_evaluating_every_rule() {
        let mut compared = 0usize;
        let mut skipped_rules = 0usize;
        for seed in 1..=400u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let sets: Vec<_> = (0..1 + rng.below(3))
                .map(|n| random_set(&mut rng, &format!("s{n}r")))
                .collect();
            let subjects: Vec<_> = (0..1 + rng.below(6)).map(|_| random_subject(&mut rng)).collect();
            for policy in [ScriptPolicy::CountAsYes, ScriptPolicy::Run] {
                let oracle = collect_demands_with(&sets, &subjects, &mut ScriptCache::verdicts_only(), policy, false);
                let indexed = collect_demands_with(&sets, &subjects, &mut ScriptCache::verdicts_only(), policy, true);
                assert_eq!(indexed, oracle, "seed {seed}, policy {policy:?}");
                let public = collect_demands(&sets, &subjects, &mut ScriptCache::verdicts_only(), policy);
                assert_eq!(public, oracle, "seed {seed}, public entry, policy {policy:?}");
                compared += 1;
            }
            for set in &sets {
                let index = RuleIndex::build(&set.rule_set.rules);
                for subject in &subjects {
                    skipped_rules += set.rule_set.rules.len() - index.candidates(&subject.identifier).len();
                }
            }
        }
        assert_eq!(compared, 800);
        assert!(
            skipped_rules > 1000,
            "the index must skip rules, or the comparison proves nothing"
        );
    }

    #[test]
    fn a_report_run_evaluates_every_rule() {
        let sets = [loaded(vec![
            rule(
                "a",
                Mode::Optional,
                &["registry.corp/c/a:1"],
                vec![glob("reg.a/*")],
                vec![],
            ),
            rule(
                "b",
                Mode::Optional,
                &["registry.corp/c/b:1"],
                vec![glob("reg.b/*")],
                vec![],
            ),
        ])];
        let (_, reports) = collect_demands(
            &sets,
            &[subject("reg.a/tool")],
            &mut ScriptCache::default(),
            ScriptPolicy::Run,
        );
        assert_eq!(reports.len(), 2);
    }

    /// 50 packages against 50 rules, as the compose seam sees them: `cargo test --release -- --ignored
    /// --nocapture matching_time`.
    #[test]
    #[ignore = "timing probe; prints, asserts nothing"]
    fn matching_time_for_fifty_packages_and_fifty_rules() {
        use ocx_script::matching::{Field, Kind};
        let rules: Vec<Rule> = (0..50)
            .map(|n| {
                let identifier = if n % 2 == 0 {
                    Matcher::declared(Field::PackageIdentifier, Kind::Literal, vec![format!("reg.a/pkg{n}")])
                } else {
                    Matcher::declared(Field::PackageIdentifier, Kind::Glob, vec![format!("reg.b/pkg{n}*")])
                };
                let version = Matcher::declared(
                    Field::Annotation("v".to_owned()),
                    Kind::Version,
                    vec![">=1 <3".to_owned()],
                );
                rule(
                    &format!("r{n}"),
                    Mode::Optional,
                    &["registry.corp/c/a:1"],
                    vec![identifier, version],
                    vec![],
                )
            })
            .collect();
        let sets = [loaded(rules)];
        let subjects: Vec<_> = (0..50)
            .map(|n| subject(&format!("reg.{}/pkg{n}", if n % 2 == 0 { "a" } else { "b" })))
            .collect();
        for (label, indexed) in [("every rule", false), ("indexed", true)] {
            let start = std::time::Instant::now();
            for _ in 0..200 {
                std::hint::black_box(collect_demands_with(
                    &sets,
                    &subjects,
                    &mut ScriptCache::verdicts_only(),
                    ScriptPolicy::Run,
                    indexed,
                ));
            }
            println!(
                "matching 50 packages x 50 rules, {label}: {:?} per run",
                start.elapsed() / 200
            );
        }
    }
}
