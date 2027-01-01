// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `match_literal`, `match_glob`, `match_version` and `parse_version`: thin calls into
//! [`crate::matching`] and [`ocx_package::version_spec`], so a script and a declarative matcher agree by
//! construction (ADR § 7.6).

use std::collections::BTreeMap;
use std::fmt;

use allocative::{Allocative, Visitor};
use ocx_oci::Digest;
use ocx_package::version::Version;
use starlark::any::ProvidesStaticType;
use starlark::environment::GlobalsBuilder;
use starlark::starlark_module;
use starlark::values::list_or_tuple::UnpackListOrTuple;
use starlark::values::none::NoneOr;
use starlark::values::{
    AllocFrozenValue, AllocValue, FrozenHeap, FrozenValue, Heap, NoSerialize, StarlarkValue, UnpackValue, Value,
    starlark_value,
};

use super::MatchOutcome;
use crate::matching::{AnnotationView, Field, Kind, MatchSubject, evaluate_matcher};
use crate::sl_error::fail;
use ocx_package::version_spec::parse_candidate;

/// The fact name the builtins read their `value` argument through.
const VALUE_FACT: &str = "value";

/// `value` and `values` go through the declarative evaluator unchanged; an input the declarative matcher
/// marks cannot-evaluate (empty or oversize `values`, a bad version entry) is a script error, never a no.
fn decide(name: &str, kind: Kind, value: Value<'_>, values: Value<'_>) -> starlark::Result<MatchOutcome> {
    let value = if value.is_none() {
        None
    } else {
        Some(
            value
                .unpack_str()
                .ok_or_else(|| fail(format!("{name}: value must be a string or None")))?,
        )
    };
    let values: Vec<String> = match values.unpack_str() {
        Some(one) => vec![one.to_owned()],
        None => {
            UnpackListOrTuple::<String>::unpack_value(values)?
                .ok_or_else(|| fail(format!("{name}: values must be a string or a list of strings")))?
                .items
        }
    };

    let mut facts = BTreeMap::new();
    if let Some(v) = value {
        facts.insert(VALUE_FACT.to_owned(), v.to_owned());
    }
    let subject = MatchSubject {
        identifier: String::new(),
        digest: Digest::Sha256("0".repeat(64)),
        annotations: AnnotationView::Readable(BTreeMap::new()),
        facts: facts.into(),
    };
    let verdict = evaluate_matcher(&Field::Fact(VALUE_FACT.to_owned()), kind, &values, &subject);
    if let Some(mark) = verdict.unevaluable {
        return Err(fail(format!("{name}: cannot evaluate ({})", mark.as_str())));
    }
    // The declarative reason names a field; a script has none, so an absent value says so plainly.
    let reason = if value.is_none() {
        "value absent".to_owned()
    } else {
        verdict.reason
    };
    Ok(MatchOutcome {
        matched: verdict.matched,
        reason,
    })
}

/// A parsed OCX version as a script sees it.
#[derive(Clone, Debug, ProvidesStaticType, NoSerialize)]
pub(super) struct VersionValue(Version);

impl Allocative for VersionValue {
    fn visit<'a, 'b: 'a>(&self, visitor: &'a mut Visitor<'b>) {
        visitor.enter_self_sized::<Self>().exit();
    }
}

impl fmt::Display for VersionValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

const VERSION_ATTRS: [&str; 6] = ["variant", "major", "minor", "patch", "prerelease", "build"];

#[starlark_value(type = "Version")]
impl<'v> StarlarkValue<'v> for VersionValue {
    fn get_attr(&self, attr: &str, heap: Heap<'v>) -> Option<Value<'v>> {
        let text = |s: Option<String>| s.map_or_else(Value::new_none, |s| heap.alloc_str(&s).to_value());
        let number = |n: Option<u32>| n.map_or_else(Value::new_none, |n| heap.alloc(n));
        Some(match attr {
            "variant" => text(self.0.variant().map(str::to_owned)),
            "major" => heap.alloc(self.0.major()),
            "minor" => number(self.0.minor()),
            "patch" => number(self.0.patch()),
            "prerelease" => text(self.0.prerelease()),
            "build" => text(self.0.build()),
            _ => return None,
        })
    }

    fn dir_attr(&self) -> Vec<String> {
        VERSION_ATTRS.iter().map(|a| (*a).to_owned()).collect()
    }
}

impl AllocFrozenValue for VersionValue {
    fn alloc_frozen_value(self, heap: &FrozenHeap) -> FrozenValue {
        heap.alloc_simple(self)
    }
}

impl<'v> AllocValue<'v> for VersionValue {
    fn alloc_value(self, heap: Heap<'v>) -> Value<'v> {
        heap.alloc_simple(self)
    }
}

#[starlark_module]
pub(super) fn match_builtins(builder: &mut GlobalsBuilder) {
    /// Matches `value` (a string or `None`) against `values` by byte equality.
    fn match_literal<'v>(value: Value<'v>, values: Value<'v>) -> starlark::Result<MatchOutcome> {
        decide("match_literal", Kind::Literal, value, values)
    }

    /// Matches `value` (a string or `None`) against glob patterns.
    fn match_glob<'v>(value: Value<'v>, values: Value<'v>) -> starlark::Result<MatchOutcome> {
        decide("match_glob", Kind::Glob, value, values)
    }

    /// Checks `value` (a string or `None`) against version-spec entries.
    fn match_version<'v>(value: Value<'v>, values: Value<'v>) -> starlark::Result<MatchOutcome> {
        decide("match_version", Kind::Version, value, values)
    }

    /// Parses an OCX version; `None` when `text` is not one.
    fn parse_version(text: &str) -> starlark::Result<NoneOr<VersionValue>> {
        Ok(parse_candidate(text).map_or(NoneOr::None, |v| NoneOr::Other(VersionValue(v))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::{MatcherLimits, MatcherScript};
    use crate::matching::Unevaluable;
    use crate::matching::Verdict;

    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Out {
        Yes,
        No,
        Invalid,
    }
    use Out::*;

    fn subject(value: Option<&str>) -> MatchSubject {
        MatchSubject {
            identifier: "ghcr.io/acme/tool".to_owned(),
            digest: Digest::Sha256("0".repeat(64)),
            annotations: AnnotationView::Readable(BTreeMap::new()),
            facts: std::sync::Arc::new(
                value
                    .map(|v| (VALUE_FACT.to_owned(), v.to_owned()))
                    .into_iter()
                    .collect(),
            ),
        }
    }

    /// The builtin called from a script; the value travels through `ctx.facts`, the entries as a literal.
    /// Test data is plain ASCII, so a Rust debug string is a valid Starlark string.
    fn through_builtin(builtin: &str, value: Option<&str>, values: &[&str]) -> Verdict {
        let source = format!("def match(ctx):\n    return {builtin}(ctx.facts.get('{VALUE_FACT}'), {values:?})\n");
        MatcherScript::compile("t.star", &source)
            .expect("compiles")
            .evaluate(&subject(value), &MatcherLimits::default())
    }

    fn declared(kind: Kind, value: Option<&str>, values: &[&str]) -> Verdict {
        let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
        evaluate_matcher(&Field::Fact(VALUE_FACT.to_owned()), kind, &values, &subject(value))
    }

    /// One agreement check: same verdict as the declarative matcher, or, where that one marks
    /// cannot-evaluate, a script error (a script has no way to carry the declarative mark).
    fn assert_parity(builtin: &str, kind: Kind, value: Option<&str>, values: &[&str]) -> Verdict {
        let script = through_builtin(builtin, value, values);
        let declared = declared(kind, value, values);
        let ctx = format!("{builtin} {value:?} {values:?}");
        match declared.unevaluable {
            Some(_) => {
                assert!(!script.matched, "{ctx}");
                assert_eq!(script.unevaluable, Some(Unevaluable::ScriptError), "{ctx}");
            }
            None if value.is_none() => {
                assert_eq!((script.matched, script.unevaluable), (false, None), "{ctx}");
                assert_eq!(script.reason, "value absent", "{ctx}");
            }
            None => assert_eq!(script, declared, "{ctx}"),
        }
        script
    }

    // Every row of ADR § 7.5.3 that needs no annotation (copied from the `version_spec` table).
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
        ("ge_prerelease_digits_in_text_up",       &[">=17.0.9-rc2"], "17.0.9-rc10", Yes),
        ("ge_prerelease_digits_in_text_down",     &[">=17.0.9-rc2"], "17.0.9-rc1", No),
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
        ("dotted_prerelease_is_a_version",       &["17"], "17.0.0-alpha.1", Yes),
        ("dotted_prerelease_numeric_part",       &[">=17.0.9-rc.2"], "17.0.9-rc.10", Yes),
        ("dotted_build_longer_is_newer",         &[">=17.0.9_9"], "17.0.9_9.1", Yes),
        ("numeric_build_below_text_build",       &[">=17.0.9_1a"], "17.0.9_9", No),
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
    fn parity_declarative_vectors_through_builtins() {
        assert_eq!(VECTORS.len(), 53);
        let mut failures = Vec::new();
        for (name, entries, candidate, want) in VECTORS {
            let v = assert_parity("match_version", Kind::Version, Some(candidate), entries);
            let got = match (v.matched, v.unevaluable) {
                (true, None) => Yes,
                (false, None) => No,
                (false, Some(Unevaluable::ScriptError)) => Invalid,
                other => panic!("{name}: {other:?}"),
            };
            if got != *want {
                failures.push(format!("{name}: want {want:?}, got {got:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn parity_kind_state_matrix_through_builtins() {
        let cases: &[(&str, Kind)] = &[
            ("match_literal", Kind::Literal),
            ("match_glob", Kind::Glob),
            ("match_version", Kind::Version),
        ];
        // value x entries: matching, non-matching, several entries, unparseable, absent, invalid entries
        let values: &[Option<&str>] = &[Some("17.0.9"), Some("8u412-b08"), Some(""), None];
        let entries: &[&[&str]] = &[
            &["17.0.9"],
            &["17"],
            &[">=18"],
            &["*"],
            &["zzz?"],
            &["nope", "17.0.9"],
            &["17.*"],
            &[],
            &[">>17"],
        ];
        let mut cells = 0;
        for (builtin, kind) in cases {
            for value in values {
                for entry in entries {
                    assert_parity(builtin, *kind, *value, entry);
                    cells += 1;
                }
            }
        }
        assert_eq!(cells, 3 * 4 * 9);
    }

    #[test]
    fn parity_covers_every_reason_shape() {
        // literal yes / no, glob one pattern / several, version reason text
        for (builtin, kind, value, values) in [
            ("match_literal", Kind::Literal, "a", vec!["a"]),
            ("match_literal", Kind::Literal, "a", vec!["b", "c"]),
            ("match_glob", Kind::Glob, "abc", vec!["a*"]),
            ("match_glob", Kind::Glob, "abc", vec!["x*"]),
            ("match_glob", Kind::Glob, "abc", vec!["x*", "y*"]),
            ("match_version", Kind::Version, "17.0.1", vec!["17"]),
            ("match_version", Kind::Version, "debug-17.0.1", vec!["17"]),
        ] {
            let v = assert_parity(builtin, kind, Some(value), &values);
            assert!(!v.reason.is_empty(), "{builtin}");
        }
    }

    #[test]
    fn values_may_be_a_string_or_a_tuple() {
        let run = |body: &str| {
            let source = format!("def match(ctx):\n    return {body}\n");
            MatcherScript::compile("t.star", &source)
                .unwrap()
                .evaluate(&subject(Some("a")), &MatcherLimits::default())
        };
        assert!(run("match_literal('a', 'a')").matched);
        assert!(run("match_literal('a', ('b', 'a'))").matched);
        assert_eq!(run("match_literal('a', 5)").unevaluable, Some(Unevaluable::ScriptError));
        assert_eq!(run("match_literal(5, 'a')").unevaluable, Some(Unevaluable::ScriptError));
    }

    #[test]
    fn script_and_declared_rule_same_outcome_same_inputs() {
        let script = "def match(ctx):\n    return match_glob(ctx.package.annotations.get('org.example.k'), ['v*'])\n";
        let compiled = MatcherScript::compile("t.star", script).unwrap();
        for value in [Some("v1"), Some("w1"), None] {
            let mut s = subject(None);
            if let (Some(v), AnnotationView::Readable(map)) = (value, &mut s.annotations) {
                map.insert(
                    "org.example.k".to_owned(),
                    crate::matching::AnnotationValue::Value(v.to_owned()),
                );
            }
            let scripted = compiled.evaluate(&s, &MatcherLimits::default());
            let rule = evaluate_matcher(
                &Field::Annotation("org.example.k".to_owned()),
                Kind::Glob,
                &["v*".to_owned()],
                &s,
            );
            assert_eq!(
                (scripted.matched, scripted.unevaluable),
                (rule.matched, rule.unevaluable),
                "{value:?}"
            );
        }
    }

    #[test]
    fn builtins_never_reach_io() {
        // The globals carry no host module, filesystem, clock or environment: each name is refused at compile.
        for body in [
            "ocx.run('x')",
            "open('f')",
            "time()",
            "getenv('HOME')",
            "read_file('f')",
        ] {
            let source = format!("def match(ctx):\n    {body}\n    return yes()\n");
            assert!(MatcherScript::compile("t.star", &source).is_err(), "{body}");
        }
    }

    #[test]
    fn parse_version_attributes() {
        let run = |body: &str| {
            let source = format!("def match(ctx):\n    v = parse_version('debug-1.2.3-rc1_9')\n    return {body}\n");
            MatcherScript::compile("t.star", &source)
                .unwrap()
                .evaluate(&subject(None), &MatcherLimits::default())
        };
        let ok = "yes() if v.variant == 'debug' and v.major == 1 and v.minor == 2 and v.patch == 3 and v.prerelease == 'rc1' and v.build == '9' else no()";
        assert!(run(ok).matched);
        let bare = MatcherScript::compile(
            "t.star",
            "def match(ctx):\n    v = parse_version('17')\n    return yes() if v.major == 17 and v.minor == None and v.patch == None and v.prerelease == None and v.build == None and v.variant == None else no()\n",
        )
        .unwrap();
        assert!(bare.evaluate(&subject(None), &MatcherLimits::default()).matched);
        assert!(run("yes() if parse_version('8u412-b08') == None else no()").matched);
        assert_eq!(
            run("yes() if v.nope else no()").unevaluable,
            Some(Unevaluable::ScriptError)
        );
    }
}
