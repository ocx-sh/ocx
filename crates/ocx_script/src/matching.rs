// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Matcher subject, kinds and the cannot-evaluate marks (ADR § 7.4).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use ocx_oci::Digest;
use ocx_util::glob::glob_match_chars;

use ocx_package::version::Version;
use ocx_package::version_spec::{DECLARATIVE_REASON_MAX_BYTES, VersionSpec, render_reason};

/// Values per matcher (§ 13.2).
pub const MAX_VALUES_PER_MATCHER: usize = 256;
/// Bytes per matcher value (§ 13.2).
pub const MAX_VALUE_BYTES: usize = 512;
/// Bytes of an annotation value a matcher may read; a longer one is `subject_incomplete` (§ 7.4.1).
pub const MAX_ANNOTATION_VALUE_BYTES: usize = 4096;
/// Bytes of an annotation key (§ 7.3.1).
pub const MAX_ANNOTATION_KEY_BYTES: usize = 256;

/// One manifest annotation as the binary read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationValue {
    /// the value, within the 4 KiB cap
    Value(String),
    /// the value exceeded 4 KiB; a matcher reading it is `subject_incomplete`
    Oversize,
}

/// The annotations of the platform manifest (§ 7.4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationView {
    /// the manifest could not be read; every annotation read is `subject_incomplete`
    Unavailable,
    /// a readable manifest and its keys
    Readable(BTreeMap<String, AnnotationValue>),
}

/// What one package looks like to a matcher (§ 7.4.1).
#[derive(Debug, Clone)]
pub struct MatchSubject {
    /// `registry/repository`
    pub identifier: String,
    /// platform manifest digest
    pub digest: Digest,
    /// annotations of the platform manifest
    pub annotations: AnnotationView,
    /// folded `[facts]`
    pub facts: Arc<BTreeMap<String, String>>,
}

/// The field a matcher reads (§ 7.4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    /// `package:identifier`
    PackageIdentifier,
    /// `package:digest`
    PackageDigest,
    /// `annotation:<key>`
    Annotation(String),
    /// `fact:<name>`
    Fact(String),
}

/// The declarative matcher kinds (§ 7.4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// byte equality with any entry
    Literal,
    /// glob match against any entry
    Glob,
    /// version spec admits the value
    Version,
    /// key exists
    Present,
}

/// Why a matcher could not decide (§ 7.4.3). The set grows only with `api`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unevaluable {
    /// kind this binary does not know
    UnknownKind,
    /// field this binary does not know
    UnknownField,
    /// parameter this binary does not know
    UnknownParameter,
    /// document generation above this binary
    UnsupportedApi,
    /// malformed input inside a known shape
    InvalidValue,
    /// manifest unavailable, oversize value or over-cap key set
    SubjectIncomplete,
    /// script failed
    ScriptError,
    /// script ran out of budget
    ScriptBudget,
    /// script returned a non-outcome
    ScriptReturn,
}

impl Unevaluable {
    /// Stable snake_case token; it appears in reports and error documents.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownKind => "unknown_kind",
            Self::UnknownField => "unknown_field",
            Self::UnknownParameter => "unknown_parameter",
            Self::UnsupportedApi => "unsupported_api",
            Self::InvalidValue => "invalid_value",
            Self::SubjectIncomplete => "subject_incomplete",
            Self::ScriptError => "script_error",
            Self::ScriptBudget => "script_budget",
            Self::ScriptReturn => "script_return",
        }
    }
}

/// One matcher's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// yes or no; always `false` when `unevaluable` is set
    pub matched: bool,
    /// the escaped, truncated explanation
    pub reason: String,
    /// set when the matcher could not decide
    pub unevaluable: Option<Unevaluable>,
}

/// Parses `package:identifier`, `package:digest`, `annotation:<key>` or `fact:<name>`.
pub fn parse_field(text: &str) -> Result<Field, Unevaluable> {
    let (head, rest) = text.split_once(':').ok_or(Unevaluable::UnknownField)?;
    match head {
        "package" => match rest {
            "identifier" => Ok(Field::PackageIdentifier),
            "digest" => Ok(Field::PackageDigest),
            _ => Err(Unevaluable::UnknownField),
        },
        "annotation" if (1..=MAX_ANNOTATION_KEY_BYTES).contains(&rest.len()) => Ok(Field::Annotation(rest.to_owned())),
        "fact" if is_fact_name(rest) => Ok(Field::Fact(rest.to_owned())),
        "annotation" | "fact" => Err(Unevaluable::InvalidValue),
        _ => Err(Unevaluable::UnknownField),
    }
}

/// `[a-z][a-z0-9_]{0,63}` (§ 7.2.2).
fn is_fact_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// What the subject holds for a field.
enum Read<'a> {
    Value(Cow<'a, str>),
    /// the key exists but its value is over the cap
    Oversize,
    Absent,
    /// the manifest could not be read
    Unavailable,
}

fn read<'a>(field: &Field, subject: &'a MatchSubject) -> Read<'a> {
    match field {
        Field::PackageIdentifier => Read::Value(Cow::Borrowed(&subject.identifier)),
        Field::PackageDigest => Read::Value(Cow::Owned(subject.digest.to_string())),
        Field::Fact(name) => subject
            .facts
            .get(name)
            .map_or(Read::Absent, |v| Read::Value(Cow::Borrowed(v))),
        Field::Annotation(key) => match &subject.annotations {
            AnnotationView::Unavailable => Read::Unavailable,
            AnnotationView::Readable(map) => match map.get(key) {
                None => Read::Absent,
                Some(AnnotationValue::Oversize) => Read::Oversize,
                Some(AnnotationValue::Value(v)) if v.len() > MAX_ANNOTATION_VALUE_BYTES => Read::Oversize,
                Some(AnnotationValue::Value(v)) => Read::Value(Cow::Borrowed(v)),
            },
        },
    }
}

fn label(field: &Field) -> String {
    match field {
        Field::PackageIdentifier => "identifier".to_owned(),
        Field::PackageDigest => "digest".to_owned(),
        Field::Annotation(key) => format!("annotation {key}"),
        Field::Fact(name) => format!("fact {name}"),
    }
}

fn quoted_list(values: &[String]) -> String {
    let items: Vec<_> = values.iter().map(|v| format!("\"{v}\"")).collect();
    format!("[{}]", items.join(","))
}

fn verdict(matched: bool, reason: &str) -> Verdict {
    Verdict {
        matched,
        reason: render_reason(reason, DECLARATIVE_REASON_MAX_BYTES),
        unevaluable: None,
    }
}

fn cannot(mark: Unevaluable, reason: &str) -> Verdict {
    Verdict {
        matched: false,
        reason: render_reason(reason, DECLARATIVE_REASON_MAX_BYTES),
        unevaluable: Some(mark),
    }
}

/// What a declarative matcher's own values settle, worked out once instead of for every subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledMatcher {
    plan: MatcherPlan,
}

/// What a matcher's values settle, in a form a caller may keep and hand back to [`CompiledMatcher::from_plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatcherPlan {
    /// Cannot-evaluate whatever the subject is; holds the escaped reason.
    Refused(String),
    /// The key exists.
    Present,
    /// Byte equality with any value.
    Literal,
    /// One scalar-value split per pattern, in `values` order.
    Glob(Vec<Vec<char>>),
    /// The parsed version entries.
    Version(VersionSpec),
}

impl CompiledMatcher {
    /// What the values settled.
    pub fn plan(&self) -> &MatcherPlan {
        &self.plan
    }

    /// A matcher whose plan was kept from an earlier [`Self::new`] over the same field, kind and values.
    pub fn from_plan(plan: MatcherPlan) -> Self {
        Self { plan }
    }

    /// Checks the matcher's shape and parses what it will compare against.
    pub fn new(field: &Field, kind: Kind, values: &[String]) -> Self {
        let refuse = |why: &str| Self {
            plan: MatcherPlan::Refused(render_reason(why, DECLARATIVE_REASON_MAX_BYTES)),
        };
        let on_package = matches!(field, Field::PackageIdentifier | Field::PackageDigest);
        if on_package && matches!(kind, Kind::Present | Kind::Version) {
            return refuse(&format!("{} cannot read {}", kind_name(kind), label(field)));
        }
        if matches!((kind, field), (Kind::Glob, Field::PackageDigest)) {
            return refuse("glob cannot read digest");
        }
        if kind == Kind::Present {
            if !values.is_empty() {
                return refuse("present takes no values");
            }
        } else if values.is_empty() {
            return refuse("values are empty");
        } else if values.len() > MAX_VALUES_PER_MATCHER {
            return refuse("too many values");
        } else if values.iter().any(|v| v.len() > MAX_VALUE_BYTES) {
            return refuse("a value is too long");
        }
        let plan = match kind {
            Kind::Present => MatcherPlan::Present,
            Kind::Literal => MatcherPlan::Literal,
            Kind::Glob => MatcherPlan::Glob(values.iter().map(|pattern| pattern.chars().collect()).collect()),
            Kind::Version => match VersionSpec::parse(values.iter().map(String::as_str)) {
                Ok(spec) => MatcherPlan::Version(spec),
                Err(e) => return refuse(&e.to_string()),
            },
        };
        Self { plan }
    }

    /// [`Self::evaluate`] without the explanation of a yes or a no, which costs more than the comparison. A
    /// cannot-evaluate verdict keeps its reason: strict failures and warnings print it.
    pub fn decide(&self, field: &Field, kind: Kind, values: &[String], subject: &MatchSubject) -> Verdict {
        let answer = |matched| Verdict {
            matched,
            reason: String::new(),
            unevaluable: None,
        };
        let value = match (&self.plan, read(field, subject)) {
            (MatcherPlan::Refused(_), _) => return self.evaluate(field, kind, values, subject),
            (_, Read::Value(value)) => value,
            (_, Read::Absent) => return answer(false),
            (MatcherPlan::Present, Read::Oversize) => return answer(true),
            (_, Read::Oversize | Read::Unavailable) => return self.evaluate(field, kind, values, subject),
        };
        let value = value.as_ref();
        answer(match &self.plan {
            MatcherPlan::Refused(_) => unreachable!("returned above"),
            MatcherPlan::Present => true,
            MatcherPlan::Literal => values.iter().any(|v| v == value),
            MatcherPlan::Glob(patterns) => patterns.iter().any(|pattern| glob_match_chars(pattern, value)),
            MatcherPlan::Version(spec) => Version::parse(value).is_some_and(|candidate| spec.admits_any(&candidate)),
        })
    }

    /// Evaluates the matcher against a subject. `field`, `kind` and `values` are the ones [`Self::new`] saw.
    pub fn evaluate(&self, field: &Field, kind: Kind, values: &[String], subject: &MatchSubject) -> Verdict {
        let plan = match &self.plan {
            MatcherPlan::Refused(reason) => {
                return Verdict {
                    matched: false,
                    reason: reason.clone(),
                    unevaluable: Some(Unevaluable::InvalidValue),
                };
            }
            plan => plan,
        };
        let label = label(field);
        let value = match read(field, subject) {
            Read::Value(v) => v,
            Read::Absent => return verdict(false, &format!("{label} absent")),
            Read::Oversize if kind == Kind::Present => return verdict(true, &format!("{label} present")),
            Read::Oversize => {
                return cannot(
                    Unevaluable::SubjectIncomplete,
                    &format!("{label} exceeds {MAX_ANNOTATION_VALUE_BYTES} bytes"),
                );
            }
            Read::Unavailable => {
                return cannot(
                    Unevaluable::SubjectIncomplete,
                    &format!("{label} unreadable: manifest unavailable"),
                );
            }
        };
        let value = value.as_ref();
        match plan {
            MatcherPlan::Refused(_) => unreachable!("returned above"),
            MatcherPlan::Present => verdict(true, &format!("{label} present")),
            MatcherPlan::Literal => {
                if values.iter().any(|v| v == value) {
                    verdict(true, &format!("{label} is \"{value}\""))
                } else {
                    verdict(
                        false,
                        &format!("{label} is \"{value}\", not one of {}", quoted_list(values)),
                    )
                }
            }
            MatcherPlan::Glob(patterns) => match patterns.iter().position(|pattern| glob_match_chars(pattern, value)) {
                Some(found) => verdict(true, &format!("{label} \"{value}\" matches \"{}\"", values[found])),
                None if values.len() == 1 => {
                    verdict(false, &format!("{label} \"{value}\" does not match \"{}\"", values[0]))
                }
                None => verdict(
                    false,
                    &format!("{label} \"{value}\" does not match any of {}", quoted_list(values)),
                ),
            },
            MatcherPlan::Version(spec) => match Version::parse(value) {
                None => verdict(false, &format!("\"{value}\" is not an OCX version")),
                Some(candidate) => {
                    let outcome = spec.admits(&candidate);
                    verdict(outcome.admitted, &outcome.reason)
                }
            },
        }
    }
}

/// Evaluates one declarative matcher against a subject.
pub fn evaluate_matcher(field: &Field, kind: Kind, values: &[String], subject: &MatchSubject) -> Verdict {
    CompiledMatcher::new(field, kind, values).evaluate(field, kind, values, subject)
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Literal => "literal",
        Kind::Glob => "glob",
        Kind::Version => "version",
        Kind::Present => "present",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unevaluable_marks_have_stable_snake_case_names() {
        let all = [
            (Unevaluable::UnknownKind, "unknown_kind"),
            (Unevaluable::UnknownField, "unknown_field"),
            (Unevaluable::UnknownParameter, "unknown_parameter"),
            (Unevaluable::UnsupportedApi, "unsupported_api"),
            (Unevaluable::InvalidValue, "invalid_value"),
            (Unevaluable::SubjectIncomplete, "subject_incomplete"),
            (Unevaluable::ScriptError, "script_error"),
            (Unevaluable::ScriptBudget, "script_budget"),
            (Unevaluable::ScriptReturn, "script_return"),
        ];
        for (mark, name) in all {
            assert_eq!(mark.as_str(), name);
        }
    }

    // ---- helpers -----------------------------------------------------------------------------

    const ID: &str = "ghcr.io/acme/tool";
    const VER_KEY: &str = "org.opencontainers.image.version";

    fn digest() -> Digest {
        Digest::Sha256("a".repeat(64))
    }

    fn subject(annotations: &[(&str, &str)], facts: &[(&str, &str)]) -> MatchSubject {
        MatchSubject {
            identifier: ID.to_owned(),
            digest: digest(),
            annotations: AnnotationView::Readable(
                annotations
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), AnnotationValue::Value((*v).to_owned())))
                    .collect(),
            ),
            facts: Arc::new(facts.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()),
        }
    }

    fn vals(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_owned()).collect()
    }

    fn ann(key: &str) -> Field {
        Field::Annotation(key.to_owned())
    }

    fn fact(name: &str) -> Field {
        Field::Fact(name.to_owned())
    }

    fn mark(verdict: &Verdict) -> Option<Unevaluable> {
        assert!(
            !verdict.matched || verdict.unevaluable.is_none(),
            "a mark means no match: {verdict:?}"
        );
        verdict.unevaluable
    }

    // ---- parse_field -------------------------------------------------------------------------

    #[test]
    fn parse_field_accepts_the_four_shapes() {
        assert_eq!(parse_field("package:identifier"), Ok(Field::PackageIdentifier));
        assert_eq!(parse_field("package:digest"), Ok(Field::PackageDigest));
        assert_eq!(
            parse_field("annotation:org.opencontainers.image.version"),
            Ok(ann(VER_KEY))
        );
        assert_eq!(
            parse_field("annotation:a:b"),
            Ok(ann("a:b")),
            "the key is everything after the first colon"
        );
        assert_eq!(parse_field("fact:site"), Ok(fact("site")));
        assert_eq!(
            parse_field(&format!("fact:{}", "a".repeat(64))),
            Ok(fact(&"a".repeat(64)))
        );
        assert_eq!(
            parse_field(&format!("annotation:{}", "k".repeat(256))),
            Ok(ann(&"k".repeat(256)))
        );
    }

    #[test]
    fn parse_field_refuses_unknown_and_malformed() {
        for unknown in [
            "package:name",
            "package",
            "pkg:identifier",
            "",
            "annotation",
            "fact",
            "Package:identifier",
        ] {
            assert_eq!(parse_field(unknown), Err(Unevaluable::UnknownField), "{unknown:?}");
        }
        for malformed in [
            "annotation:".to_owned(),
            format!("annotation:{}", "k".repeat(257)),
            "fact:".to_owned(),
            "fact:Site".to_owned(),
            "fact:1site".to_owned(),
            "fact:si-te".to_owned(),
            format!("fact:{}", "a".repeat(65)),
        ] {
            assert_eq!(parse_field(&malformed), Err(Unevaluable::InvalidValue), "{malformed:?}");
        }
    }

    // ---- the exhaustive kind x field x subject-state matrix ----------------------------------

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum State {
        Present,
        Absent,
        Unparseable,
        Oversize,
        Unavailable,
    }

    #[derive(Debug, PartialEq)]
    enum Exp {
        Yes,
        No,
        Mark(Unevaluable),
    }

    const STATES: [State; 5] = [
        State::Present,
        State::Absent,
        State::Unparseable,
        State::Oversize,
        State::Unavailable,
    ];
    const KINDS: [Kind; 4] = [Kind::Literal, Kind::Glob, Kind::Version, Kind::Present];

    /// The subject for one field in one state. `Oversize` and `Unavailable` break the manifest; a package field
    /// and a fact do not read it, so those cells pin that a broken manifest leaves them alone.
    fn build(field: &Field, state: State) -> MatchSubject {
        let value = if state == State::Unparseable {
            "8u412-b08"
        } else {
            "17.0.9"
        };
        let mut s = subject(&[], &[]);
        match field {
            Field::Annotation(key) => match state {
                State::Present | State::Unparseable => {
                    s.annotations =
                        AnnotationView::Readable([(key.clone(), AnnotationValue::Value(value.to_owned()))].into())
                }
                State::Absent => {}
                State::Oversize => {
                    s.annotations = AnnotationView::Readable([(key.clone(), AnnotationValue::Oversize)].into())
                }
                State::Unavailable => s.annotations = AnnotationView::Unavailable,
            },
            Field::Fact(name) => {
                if state != State::Absent {
                    Arc::make_mut(&mut s.facts).insert(name.clone(), value.to_owned());
                }
                if state == State::Unavailable {
                    s.annotations = AnnotationView::Unavailable;
                }
            }
            Field::PackageIdentifier | Field::PackageDigest => {
                if state == State::Unavailable {
                    s.annotations = AnnotationView::Unavailable;
                }
            }
        }
        s
    }

    /// Entries that should say yes (`want_yes`) or no for the value `build` gives the field.
    fn entries(kind: Kind, field: &Field, want_yes: bool) -> Vec<String> {
        match (kind, want_yes) {
            (Kind::Literal, true) => vals(&[match field {
                Field::PackageIdentifier => ID,
                Field::PackageDigest => "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                _ => "17.0.9",
            }]),
            (Kind::Literal, false) => vals(&["nope"]),
            (Kind::Glob, true) => vals(&["*"]),
            (Kind::Glob, false) => vals(&["zzz?"]),
            (Kind::Version, true) => vals(&["17"]),
            (Kind::Version, false) => vals(&[">=18"]),
            (Kind::Present, _) => vec![],
        }
    }

    /// The independent expectation, written from § 7.4.1 to § 7.4.3 and not from the implementation.
    fn expected(kind: Kind, field: &Field, state: State, want_yes: bool) -> Exp {
        let package = matches!(field, Field::PackageIdentifier | Field::PackageDigest);
        if package && matches!(kind, Kind::Present | Kind::Version) {
            return Exp::Mark(Unevaluable::InvalidValue);
        }
        if matches!(field, Field::PackageDigest) && kind == Kind::Glob {
            return Exp::Mark(Unevaluable::InvalidValue);
        }
        let read = match field {
            Field::Annotation(_) => match state {
                State::Present | State::Unparseable => Some(state),
                State::Absent => None,
                State::Oversize | State::Unavailable => {
                    // `present` reads no value: the key exists even when its value is too big to read.
                    return if kind == Kind::Present && state == State::Oversize {
                        Exp::Yes
                    } else {
                        Exp::Mark(Unevaluable::SubjectIncomplete)
                    };
                }
            },
            Field::Fact(_) => match state {
                State::Absent => None,
                State::Unparseable => Some(State::Unparseable),
                _ => Some(State::Present),
            },
            _ => Some(State::Present),
        };
        let Some(read) = read else { return Exp::No };
        let yes = match kind {
            Kind::Present => true,
            Kind::Glob => want_yes,
            // the "yes" entry is the well-formed value, so the unparseable state never equals it
            Kind::Literal | Kind::Version => want_yes && read == State::Present,
        };
        if yes { Exp::Yes } else { Exp::No }
    }

    #[test]
    fn matcher_kind_field_matrix() {
        let fields = [
            Field::PackageIdentifier,
            Field::PackageDigest,
            ann(VER_KEY),
            fact("site"),
        ];
        let mut cells = 0;
        let mut failures = Vec::new();
        for field in &fields {
            for kind in KINDS {
                for state in STATES {
                    for want_yes in [true, false] {
                        let s = build(field, state);
                        let v = evaluate_matcher(field, kind, &entries(kind, field, want_yes), &s);
                        let got = match (v.matched, v.unevaluable) {
                            (true, None) => Exp::Yes,
                            (false, None) => Exp::No,
                            (false, Some(m)) => Exp::Mark(m),
                            (true, Some(_)) => panic!("matched and marked: {v:?}"),
                        };
                        let want = expected(kind, field, state, want_yes);
                        if got != want {
                            failures.push(format!(
                                "{field:?} {kind:?} {state:?} yes={want_yes}: want {want:?}, got {got:?}"
                            ));
                        }
                        assert!(
                            !v.reason.is_empty(),
                            "every verdict explains itself: {field:?} {kind:?} {state:?}"
                        );
                        assert!(v.reason.len() <= DECLARATIVE_REASON_MAX_BYTES);
                        cells += 1;
                    }
                }
            }
        }
        assert_eq!(cells, 4 * 4 * 5 * 2);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    // ---- named cases -------------------------------------------------------------------------

    #[test]
    fn values_string_or_list_equivalent() {
        let s = subject(&[("k", "a")], &[]);
        let one = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["a"]), &s);
        let dup = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["a", "a"]), &s);
        assert!(one.matched && dup.matched);
        let order_a = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["x", "a"]), &s);
        let order_b = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["a", "x"]), &s);
        assert!(order_a.matched && order_b.matched, "a list is OR in any order");
    }

    #[test]
    fn empty_values_invalid() {
        let s = subject(&[("k", "a")], &[("site", "muc")]);
        for kind in [Kind::Literal, Kind::Glob, Kind::Version] {
            for field in [ann("k"), fact("site")] {
                let v = evaluate_matcher(&field, kind, &[], &s);
                assert_eq!(mark(&v), Some(Unevaluable::InvalidValue), "{kind:?} {field:?}");
            }
        }
        // `present` takes no values at all
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Present, &vals(&["a"]), &s)),
            Some(Unevaluable::InvalidValue)
        );
        assert!(evaluate_matcher(&ann("k"), Kind::Present, &[], &s).matched);
    }

    #[test]
    fn digest_only_literal() {
        let s = subject(&[], &[]);
        let d = format!("sha256:{}", "a".repeat(64));
        assert!(evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&[&d]), &s).matched);
        assert!(!evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&["sha256:beef"]), &s).matched);
        for kind in [Kind::Glob, Kind::Version, Kind::Present] {
            let v = evaluate_matcher(&Field::PackageDigest, kind, &vals(&["*"]), &s);
            assert_eq!(mark(&v), Some(Unevaluable::InvalidValue), "{kind:?}");
        }
    }

    #[test]
    fn digest_non_sha256_algorithm_compared_bytewise() {
        let mut s = subject(&[], &[]);
        s.digest = Digest::Sha512("b".repeat(128));
        let full = format!("sha512:{}", "b".repeat(128));
        assert!(evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&[&full]), &s).matched);
        let as_sha256 = format!("sha256:{}", "b".repeat(128));
        assert!(!evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&[&as_sha256]), &s).matched);
        assert!(!evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&[&full.to_uppercase()]), &s).matched);
        s.digest = Digest::Sha384("c".repeat(96));
        let d384 = format!("sha384:{}", "c".repeat(96));
        assert!(evaluate_matcher(&Field::PackageDigest, Kind::Literal, &vals(&[&d384]), &s).matched);
    }

    #[test]
    fn values_over_cap_invalid() {
        let s = subject(&[("k", "a")], &[]);
        let at_cap: Vec<String> = (0..MAX_VALUES_PER_MATCHER).map(|i| format!("v{i}")).collect();
        assert_eq!(mark(&evaluate_matcher(&ann("k"), Kind::Literal, &at_cap, &s)), None);
        let over: Vec<String> = (0..=MAX_VALUES_PER_MATCHER).map(|i| format!("v{i}")).collect();
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Literal, &over, &s)),
            Some(Unevaluable::InvalidValue)
        );
        let long = "x".repeat(MAX_VALUE_BYTES);
        assert_eq!(mark(&evaluate_matcher(&ann("k"), Kind::Literal, &[long], &s)), None);
        let too_long = "x".repeat(MAX_VALUE_BYTES + 1);
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Glob, &[too_long], &s)),
            Some(Unevaluable::InvalidValue)
        );
        // the cap is checked before the subject is read
        let mut broken = subject(&[], &[]);
        broken.annotations = AnnotationView::Unavailable;
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Literal, &over, &broken)),
            Some(Unevaluable::InvalidValue)
        );
    }

    #[test]
    fn invalid_version_entry_is_invalid_value_whatever_the_subject() {
        let mut broken = subject(&[], &[]);
        broken.annotations = AnnotationView::Unavailable;
        for bad in [">>17", "!=17.0.1", " 17", ">=debug-17 <18"] {
            let v = evaluate_matcher(&ann(VER_KEY), Kind::Version, &vals(&[bad]), &broken);
            assert_eq!(mark(&v), Some(Unevaluable::InvalidValue), "{bad:?}");
        }
    }

    #[test]
    fn unicode_and_case_in_annotation_values_compared_bytewise() {
        let s = subject(&[("k", "Ünï")], &[]);
        assert!(evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["Ünï"]), &s).matched);
        assert!(!evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["ünï"]), &s).matched);
        assert!(
            !evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["U\u{308}ni\u{308}"]), &s).matched,
            "NFD is not NFC"
        );
        assert!(!evaluate_matcher(&ann("k"), Kind::Glob, &vals(&["ünï"]), &s).matched);
        assert!(evaluate_matcher(&ann("k"), Kind::Glob, &vals(&["Ü?ï"]), &s).matched);
    }

    #[test]
    fn glob_on_identifier_with_registry_port() {
        let mut s = subject(&[], &[]);
        s.identifier = "localhost:5000/java/temurin".to_owned();
        for yes in ["*/temurin", "localhost:*", "*:5000/*", "localhost:5000/java/*", "**"] {
            assert!(
                evaluate_matcher(&Field::PackageIdentifier, Kind::Glob, &vals(&[yes]), &s).matched,
                "{yes}"
            );
        }
        for no in ["localhost/*", "*/java", "LOCALHOST:*"] {
            assert!(
                !evaluate_matcher(&Field::PackageIdentifier, Kind::Glob, &vals(&[no]), &s).matched,
                "{no}"
            );
        }
    }

    #[test]
    fn present_and_version_on_package_fields_invalid() {
        let s = subject(&[], &[]);
        for field in [Field::PackageIdentifier, Field::PackageDigest] {
            for kind in [Kind::Present, Kind::Version] {
                let v = evaluate_matcher(&field, kind, &vals(&["17"]), &s);
                assert_eq!(mark(&v), Some(Unevaluable::InvalidValue), "{field:?} {kind:?}");
            }
        }
    }

    #[test]
    fn same_matcher_gives_the_same_verdict_every_time() {
        // `same_matcher_in_when_and_unless_excludes` is the rule layer's; it relies on this purity.
        let s = subject(&[("k", "a")], &[]);
        let first = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["a"]), &s);
        assert_eq!(first, evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["a"]), &s));
    }

    #[test]
    fn annotation_value_over_cap_is_subject_incomplete() {
        let mut s = subject(&[], &[]);
        s.annotations = AnnotationView::Readable([("k".to_owned(), AnnotationValue::Oversize)].into());
        for kind in [Kind::Literal, Kind::Glob, Kind::Version] {
            let v = evaluate_matcher(&ann("k"), kind, &vals(&["17"]), &s);
            assert_eq!(mark(&v), Some(Unevaluable::SubjectIncomplete), "{kind:?}");
        }
        // a value that slipped past the reader at one byte over the cap is incomplete as well
        let big = "x".repeat(MAX_ANNOTATION_VALUE_BYTES + 1);
        let s = subject(&[("k", big.as_str())], &[]);
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["x"]), &s)),
            Some(Unevaluable::SubjectIncomplete)
        );
        let at = "x".repeat(MAX_ANNOTATION_VALUE_BYTES);
        let s = subject(&[("k", at.as_str())], &[]);
        assert_eq!(
            mark(&evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["x"]), &s)),
            None
        );
        // a different, readable key is untouched by an oversize neighbour
        let mut s = subject(&[("ok", "17")], &[]);
        if let AnnotationView::Readable(map) = &mut s.annotations {
            map.insert("big".to_owned(), AnnotationValue::Oversize);
        }
        assert!(evaluate_matcher(&ann("ok"), Kind::Literal, &vals(&["17"]), &s).matched);
    }

    #[test]
    fn manifest_unavailable_is_subject_incomplete() {
        let mut s = subject(&[], &[("site", "muc")]);
        s.annotations = AnnotationView::Unavailable;
        for kind in KINDS {
            let v = evaluate_matcher(
                &ann("k"),
                kind,
                &if kind == Kind::Present { vec![] } else { vals(&["17"]) },
                &s,
            );
            assert_eq!(
                mark(&v),
                Some(Unevaluable::SubjectIncomplete),
                "{kind:?}: never an absent value"
            );
        }
        // package fields and facts do not need the manifest
        assert!(evaluate_matcher(&fact("site"), Kind::Literal, &vals(&["muc"]), &s).matched);
        assert!(evaluate_matcher(&Field::PackageIdentifier, Kind::Literal, &vals(&[ID]), &s).matched);
    }

    #[test]
    fn padding_keys_cannot_push_out_referenced_key() {
        let mut map = BTreeMap::new();
        for i in 0..10_000 {
            map.insert(format!("pad.{i:05}"), AnnotationValue::Value("x".to_owned()));
        }
        map.insert("zz.referenced".to_owned(), AnnotationValue::Value("17.0.9".to_owned()));
        map.insert("aa.referenced".to_owned(), AnnotationValue::Value("17.0.9".to_owned()));
        let mut s = subject(&[], &[]);
        s.annotations = AnnotationView::Readable(map);
        for key in ["zz.referenced", "aa.referenced"] {
            assert!(
                evaluate_matcher(&ann(key), Kind::Version, &vals(&["17"]), &s).matched,
                "{key}"
            );
        }
    }

    // ---- reasons -----------------------------------------------------------------------------

    #[test]
    fn reasons_follow_the_adr_examples() {
        let s = subject(&[("com.corp.flavor", "x")], &[("site", "muc")]);
        let r = |f: Field, k: Kind, v: &[&str], s: &MatchSubject| evaluate_matcher(&f, k, &vals(v), s).reason;
        assert_eq!(
            r(fact("site"), Kind::Literal, &["lab", "sandbox"], &s),
            r#"fact site is "muc", not one of ["lab","sandbox"]"#
        );
        let mut java = subject(&[], &[]);
        java.identifier = "ocx.sh/java".to_owned();
        assert_eq!(
            r(Field::PackageIdentifier, Kind::Glob, &["*/temurin"], &java),
            r#"identifier "ocx.sh/java" does not match "*/temurin""#
        );
        assert_eq!(
            r(ann(VER_KEY), Kind::Version, &["17"], &s),
            format!("annotation {VER_KEY} absent")
        );
        let odd = subject(&[(VER_KEY, "8u412-b08")], &[]);
        assert_eq!(
            r(ann(VER_KEY), Kind::Version, &["17"], &odd),
            r#""8u412-b08" is not an OCX version"#
        );
        assert_eq!(
            r(ann("com.corp.flavor"), Kind::Present, &[], &s),
            "annotation com.corp.flavor present"
        );
        assert_eq!(
            r(ann("com.corp.other"), Kind::Present, &[], &s),
            "annotation com.corp.other absent"
        );
    }

    #[test]
    fn observed_text_in_reasons_is_escaped() {
        let s = subject(&[("k", "a\u{1b}[2Jb\u{202e}")], &[]);
        let v = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["z"]), &s);
        assert!(
            !v.reason.contains('\u{1b}') && !v.reason.contains('\u{202e}'),
            "{:?}",
            v.reason
        );
        assert!(
            v.reason.contains("\\u{1b}") && v.reason.contains("\\u{202e}"),
            "{}",
            v.reason
        );
        let absent = evaluate_matcher(&ann("bad\u{7}key"), Kind::Present, &[], &s);
        assert!(
            absent.reason.contains("\\u{7}") && !absent.reason.contains('\u{7}'),
            "{}",
            absent.reason
        );
    }

    #[test]
    fn declarative_reason_is_capped() {
        let huge = "é".repeat(400);
        let s = subject(&[("k", huge.as_str())], &[]);
        let v = evaluate_matcher(&ann("k"), Kind::Literal, &vals(&["z"]), &s);
        assert!(v.reason.len() <= DECLARATIVE_REASON_MAX_BYTES);
        assert!(!v.matched);
    }
}
