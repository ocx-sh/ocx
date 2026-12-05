// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Starlark matcher kind (ADR § 7.6): a compiled `match(ctx)` evaluated under a per-call budget.

mod builtins;

use std::collections::BTreeMap;
use std::fmt;

use allocative::{Allocative, Visitor};
use starlark::any::ProvidesStaticType;
use starlark::docs::{DocItem, DocMember};
use starlark::environment::{FrozenModule, Globals, GlobalsBuilder, LibraryExtension, Module};
use starlark::eval::Evaluator;
use starlark::syntax::AstModule;
use starlark::values::dict::AllocDict;
use starlark::values::structs::AllocStruct;
use starlark::values::{
    AllocFrozenValue, AllocValue, FrozenHeap, FrozenValue, Heap, NoSerialize, StarlarkValue, Value, ValueLike,
    starlark_value,
};
use starlark::{ErrorKind, starlark_module};

use crate::matching::{AnnotationValue, AnnotationView, MatchSubject, Unevaluable, Verdict};
use ocx_package::version_spec::render_reason;

/// Script source cap (ADR § 13.2).
pub const MAX_SCRIPT_SOURCE_BYTES: usize = 16 * 1024;
/// Script matchers one rule document may carry (ADR § 13.2).
pub const MAX_SCRIPT_MATCHERS_PER_DOCUMENT: usize = 32;
/// More annotation keys than this make the subject incomplete for a script (ADR § 7.4.1).
const MAX_SCRIPT_ANNOTATION_KEYS: usize = 256;
/// Reason cap after escaping, script matchers (ADR § 13.2).
const MAX_SCRIPT_REASON_BYTES: usize = 256;

/// Per-call resource limits; every call starts with the full budget (ADR § 13.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatcherLimits {
    /// Starlark ticks
    pub max_ticks: u64,
    /// call-stack depth
    pub max_callstack: usize,
    /// heap bytes
    pub max_heap_bytes: usize,
}

impl Default for MatcherLimits {
    fn default() -> Self {
        Self {
            max_ticks: 100_000,
            max_callstack: 16,
            max_heap_bytes: 8 * 1024 * 1024,
        }
    }
}

/// A compiled, frozen matcher script.
pub struct MatcherScript {
    module: FrozenModule,
}

/// Why a script did not compile. Never carries source bytes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MatcherCompileError {
    /// source over the 16 KiB cap
    #[error("matcher script exceeds the size cap")]
    TooLarge,
    /// syntax error or refused construct (e.g. `load`)
    #[error("matcher script does not parse: {0}")]
    Parse(String),
    /// no top-level `match`
    #[error("matcher script defines no match function")]
    MissingMatch,
    /// `match` does not take exactly one parameter
    #[error("match must take exactly one parameter")]
    WrongArity,
}

/// What `match` returns: built by `yes` and `no` (and later the `match_*` builtins).
#[derive(Debug, Clone, ProvidesStaticType, NoSerialize)]
pub(crate) struct MatchOutcome {
    pub(crate) matched: bool,
    pub(crate) reason: String,
}

impl Allocative for MatchOutcome {
    fn visit<'a, 'b: 'a>(&self, visitor: &'a mut Visitor<'b>) {
        visitor.enter_self_sized::<Self>().exit();
    }
}

impl fmt::Display for MatchOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MatchOutcome(matched={}, reason={:?})", self.matched, self.reason)
    }
}

#[starlark_value(type = "MatchOutcome")]
impl<'v> StarlarkValue<'v> for MatchOutcome {
    fn get_attr(&self, attr: &str, heap: Heap<'v>) -> Option<Value<'v>> {
        match attr {
            "matched" => Some(Value::new_bool(self.matched)),
            "reason" => Some(heap.alloc_str(&self.reason).to_value()),
            _ => None,
        }
    }

    fn dir_attr(&self) -> Vec<String> {
        vec!["matched".to_owned(), "reason".to_owned()]
    }
}

impl AllocFrozenValue for MatchOutcome {
    fn alloc_frozen_value(self, heap: &FrozenHeap) -> FrozenValue {
        heap.alloc_simple(self)
    }
}

impl<'v> AllocValue<'v> for MatchOutcome {
    fn alloc_value(self, heap: Heap<'v>) -> Value<'v> {
        heap.alloc_simple(self)
    }
}

#[starlark_module]
fn outcome_builtins(builder: &mut GlobalsBuilder) {
    /// A match, with an optional reason.
    fn yes(#[starlark(default = "")] reason: &str) -> starlark::Result<MatchOutcome> {
        Ok(MatchOutcome {
            matched: true,
            reason: reason.to_owned(),
        })
    }

    /// No match, with an optional reason.
    fn no(#[starlark(default = "")] reason: &str) -> starlark::Result<MatchOutcome> {
        Ok(MatchOutcome {
            matched: false,
            reason: reason.to_owned(),
        })
    }
}

/// The matcher's own globals: `standard()` (no `print`, `json` or `ocx` host module) plus three extensions.
fn globals() -> Globals {
    GlobalsBuilder::extended_by(&[
        LibraryExtension::Map,
        LibraryExtension::Filter,
        LibraryExtension::StructType,
    ])
    .with(outcome_builtins)
    .with(builtins::match_builtins)
    .build()
}

/// Checks a document's script matcher count against the cap (ADR § 13.2).
pub fn check_script_matcher_count(count: usize) -> Result<(), MatcherCompileError> {
    if count > MAX_SCRIPT_MATCHERS_PER_DOCUMENT {
        return Err(MatcherCompileError::TooLarge);
    }
    Ok(())
}

/// Compile-time failures carry a position only: starlark's own text quotes the source line.
fn parse_error(display_name: &str, e: &starlark::Error) -> MatcherCompileError {
    let position = e.span().map(|s| s.resolve_span().begin);
    MatcherCompileError::Parse(match position {
        Some(p) => format!(
            "{display_name}: syntax error at line {}, column {}",
            p.line + 1,
            p.column + 1
        ),
        None => format!("{display_name}: syntax error"),
    })
}

impl MatcherScript {
    /// Compiles `source`; `display_name` labels diagnostics.
    pub fn compile(display_name: &str, source: &str) -> Result<Self, MatcherCompileError> {
        if source.len() > MAX_SCRIPT_SOURCE_BYTES {
            return Err(MatcherCompileError::TooLarge);
        }
        let ast = AstModule::parse(display_name, source.to_owned(), &crate::engine::dialect())
            .map_err(|e| parse_error(display_name, &e))?;

        // Top-level code runs once under the default budget; a loop there must not hang a compose.
        let limits = MatcherLimits::default();
        let globals = globals();
        let module = Module::with_temp_heap(|module| {
            let mut eval = Evaluator::new(&module);
            apply_limits(&mut eval, &limits);
            eval.eval_module(ast, &globals).map_err(|e| {
                MatcherCompileError::Parse(format!("{display_name}: module body failed: {}", cause(&e)))
            })?;
            drop(eval);
            module
                .freeze()
                .map_err(|_| MatcherCompileError::Parse(format!("{display_name}: module could not be frozen")))
        })?;

        let function = module.get("match").map_err(|_| MatcherCompileError::MissingMatch)?;
        let DocItem::Member(DocMember::Function(doc)) = function.value().documentation() else {
            return Err(MatcherCompileError::MissingMatch);
        };
        let p = &doc.params;
        let positional = p.pos_only.len() + p.pos_or_named.len();
        let exact = positional == 1
            && p.args.is_none()
            && p.kwargs.is_none()
            && p.named_only.is_empty()
            && p.pos_only
                .iter()
                .chain(&p.pos_or_named)
                .all(|d| d.default_value.is_none());
        if !exact {
            return Err(MatcherCompileError::WrongArity);
        }
        Ok(Self { module })
    }

    /// A fresh evaluator and the full limits for every call (§ 7.6); every failure the engine reports is a
    /// [`Verdict`] with an `Unevaluable` mark.
    pub fn evaluate(&self, subject: &MatchSubject, limits: &MatcherLimits) -> Verdict {
        self.run(subject, limits).0
    }

    /// Like [`Self::evaluate`], also returning the ticks the call used (for the budget golden).
    fn run(&self, subject: &MatchSubject, limits: &MatcherLimits) -> (Verdict, u64) {
        if let Some(mark) = incomplete(subject) {
            return (
                cannot("the package manifest annotations could not be read whole", mark),
                0,
            );
        }
        let function = self.module.get("match").expect("checked at compile");
        // An engine panic is this call's failure, not the process's.
        let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.run_guarded(function, subject, limits)
        }));
        guarded.unwrap_or_else(|_| (cannot("the script engine failed", Unevaluable::ScriptError), 0))
    }

    fn run_guarded(
        &self,
        function: starlark::values::OwnedFrozenValue,
        subject: &MatchSubject,
        limits: &MatcherLimits,
    ) -> (Verdict, u64) {
        #[cfg(test)]
        if tests::ENGINE_PANICS.with(std::cell::Cell::get) {
            panic!("injected engine panic");
        }
        Module::with_temp_heap(|module| {
            let function = module.heap().access_owned_frozen_value(&function);
            let mut eval = Evaluator::new(&module);
            apply_limits(&mut eval, limits);
            let ctx = build_ctx(module.heap(), subject);
            let result = eval.eval_function(function, &[ctx], &[]);
            let ticks = eval.get_total_tick_count();
            let verdict = match result {
                Ok(value) => verdict_of(value),
                Err(e) => classify(&e),
            };
            (verdict, ticks)
        })
    }
}

fn apply_limits(eval: &mut Evaluator<'_, '_, '_>, limits: &MatcherLimits) {
    // Each setter errs only on zero or a repeat; the evaluator is fresh, a zero limit is a caller bug.
    eval.set_max_tick_count(limits.max_ticks.max(1))
        .expect("fresh evaluator");
    eval.set_max_callstack_size(limits.max_callstack.max(1))
        .expect("fresh evaluator");
    eval.set_max_heap_size(limits.max_heap_bytes.max(1))
        .expect("fresh evaluator");
}

fn cannot(reason: &str, mark: Unevaluable) -> Verdict {
    Verdict {
        matched: false,
        reason: reason.to_owned(),
        unevaluable: Some(mark),
    }
}

/// A script cannot tell "no annotation" from "unreadable", so an unreadable manifest fails the whole call.
fn incomplete(subject: &MatchSubject) -> Option<Unevaluable> {
    match &subject.annotations {
        AnnotationView::Unavailable => Some(Unevaluable::SubjectIncomplete),
        AnnotationView::Readable(map) => (map.len() > MAX_SCRIPT_ANNOTATION_KEYS
            || map.values().any(|v| matches!(v, AnnotationValue::Oversize)))
        .then_some(Unevaluable::SubjectIncomplete),
    }
}

/// `ctx` as a struct, so an unknown attribute is an error; dicts are built from sorted `BTreeMap`s.
fn build_ctx<'v>(heap: Heap<'v>, subject: &MatchSubject) -> Value<'v> {
    let annotations: BTreeMap<&str, &str> = match &subject.annotations {
        AnnotationView::Readable(map) => map
            .iter()
            .filter_map(|(k, v)| match v {
                AnnotationValue::Value(v) => Some((k.as_str(), v.as_str())),
                AnnotationValue::Oversize => None,
            })
            .collect(),
        AnnotationView::Unavailable => BTreeMap::new(),
    };
    let package = heap.alloc(AllocStruct([
        ("identifier", heap.alloc_str(&subject.identifier).to_value()),
        ("digest", heap.alloc_str(&subject.digest.to_string()).to_value()),
        ("annotations", heap.alloc(AllocDict(annotations))),
    ]));
    let facts: BTreeMap<&str, &str> = subject.facts.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    heap.alloc(AllocStruct([
        ("package", package),
        ("facts", heap.alloc(AllocDict(facts))),
    ]))
}

fn verdict_of(value: Value<'_>) -> Verdict {
    let Some(outcome) = value.downcast_ref::<MatchOutcome>() else {
        return cannot("the script did not return a match outcome", Unevaluable::ScriptReturn);
    };
    Verdict {
        matched: outcome.matched,
        reason: if outcome.reason.is_empty() {
            String::new()
        } else {
            render_reason(&outcome.reason, MAX_SCRIPT_REASON_BYTES)
        },
        unevaluable: None,
    }
}

/// The engine's message (first line, escaped and capped like a reason) and the script line it names.
fn cause(error: &starlark::Error) -> String {
    let text = error.without_diagnostic().to_string();
    let first = text.lines().next().unwrap_or_default();
    let message = render_reason(first, MAX_SCRIPT_REASON_BYTES);
    match error.span().map(|s| s.resolve_span().begin) {
        Some(p) => format!("{message} (line {})", p.line + 1),
        None => message,
    }
}

/// Budget failures keep fixed text; every other failure names its cause, so the author can find it.
fn classify(error: &starlark::Error) -> Verdict {
    let budget = match error.kind() {
        ErrorKind::StackOverflow(_) => true,
        ErrorKind::Other(_) => {
            let text = error.without_diagnostic().to_string();
            text.contains("ticks has been exceeded") || text.contains("Heap memory limit")
        }
        _ => false,
    };
    if budget {
        cannot("the script ran out of budget", Unevaluable::ScriptBudget)
    } else {
        cannot(
            &format!("the script failed: {}", cause(error)),
            Unevaluable::ScriptError,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ocx_oci::Digest;

    fn subject_with(annotations: AnnotationView) -> MatchSubject {
        MatchSubject {
            identifier: "ghcr.io/acme/tool".to_owned(),
            digest: Digest::Sha256("0".repeat(64)),
            annotations,
            facts: BTreeMap::new().into(),
        }
    }

    fn subject() -> MatchSubject {
        subject_with(AnnotationView::Readable(BTreeMap::new()))
    }

    fn annotated(pairs: &[(&str, &str)]) -> MatchSubject {
        subject_with(AnnotationView::Readable(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), AnnotationValue::Value(v.to_string())))
                .collect(),
        ))
    }

    fn compile(source: &str) -> MatcherScript {
        MatcherScript::compile("t.star", source).expect("compiles")
    }

    fn eval(source: &str) -> Verdict {
        compile(source).evaluate(&subject(), &MatcherLimits::default())
    }

    thread_local! {
        /// Makes the next engine run panic: a real engine panic cannot be provoked from a script.
        pub(super) static ENGINE_PANICS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    #[test]
    fn an_engine_panic_is_a_script_error_verdict_not_a_crash() {
        let script = compile("def match(ctx):\n    return yes()\n");
        ENGINE_PANICS.with(|panics| panics.set(true));
        let verdict = script.evaluate(&subject(), &MatcherLimits::default());
        ENGINE_PANICS.with(|panics| panics.set(false));
        assert!(!verdict.matched);
        assert_eq!(verdict.unevaluable, Some(Unevaluable::ScriptError));
        assert_eq!(verdict.reason, "the script engine failed");
        // The script is still usable once the engine recovers.
        assert!(script.evaluate(&subject(), &MatcherLimits::default()).matched);
    }

    #[test]
    fn matcher_limits_default_values() {
        let l = MatcherLimits::default();
        assert_eq!(l.max_ticks, 100_000);
        assert_eq!(l.max_callstack, 16);
        assert_eq!(l.max_heap_bytes, 8 * 1024 * 1024);
    }

    #[test]
    fn a_script_with_crlf_line_endings_evaluates() {
        // A script file saved on Windows is inlined as it is, CRLF included.
        let v = eval("def match(ctx):\r\n    if True:\r\n        return yes()\r\n    return no()\r\n");
        assert!(v.matched);
        assert_eq!(v.unevaluable, None);
    }

    #[test]
    fn infinite_loop_exhausts_tick_budget() {
        let v = eval("def match(ctx):\n    for _ in range(1000000000):\n        pass\n    return yes()\n");
        assert!(!v.matched);
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptBudget));
    }

    #[test]
    fn budget_is_per_call() {
        let script =
            compile("def match(ctx):\n    n = 0\n    for _ in range(100):\n        n += 1\n    return yes()\n");
        let limits = MatcherLimits::default();
        let alone = script.evaluate(&subject(), &limits);
        for _ in 0..1000 {
            script.evaluate(&subject(), &limits);
        }
        assert_eq!(script.evaluate(&subject(), &limits), alone);
        assert!(alone.matched, "100 ticks fit one call");
    }

    #[test]
    fn deep_recursion_exhausts_callstack() {
        let v = eval("def f(n):\n    return f(n + 1)\ndef match(ctx):\n    return f(0)\n");
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptBudget));
    }

    #[test]
    fn large_list_exceeds_heap() {
        let v = eval("def match(ctx):\n    x = [0] * 4000000\n    return yes()\n");
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptBudget));
    }

    #[test]
    fn fail_is_cannot_evaluate() {
        let v = eval("def match(ctx):\n    fail('boom')\n");
        assert!(!v.matched);
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptError));
    }

    #[test]
    fn script_failure_names_message_and_line() {
        let v = eval("def match(ctx):\n    fail('boom')\n");
        assert!(v.reason.contains("boom") && v.reason.contains("line 2"), "{}", v.reason);
        let v = eval("def match(ctx):\n    return yes(ctx.package.nope)\n");
        assert!(v.reason.contains("nope") && v.reason.contains("line 2"), "{}", v.reason);
        let v = eval("def match(ctx):\n    return yes(1)\n");
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptError));
        assert!(
            v.reason.starts_with("the script failed: ") && v.reason.len() > 20,
            "{}",
            v.reason
        );
        let v = eval("def match(ctx):\n    x = 1 // 0\n    return yes()\n");
        assert!(v.reason.contains("zero") && v.reason.contains("line 2"), "{}", v.reason);
    }

    #[test]
    fn failure_message_is_escaped_and_capped() {
        let v = eval("def match(ctx):\n    fail('a\\x1b[2J' + 'x' * 1000)\n");
        assert!(!v.reason.contains('\u{1b}'));
        assert!(v.reason.len() < MAX_SCRIPT_REASON_BYTES + 64, "{}", v.reason.len());
    }

    #[test]
    fn module_level_error_names_the_cause() {
        for body in ["print('x')", "json.encode({})"] {
            let err = MatcherScript::compile("t.star", &format!("{body}\ndef match(ctx):\n    return yes()\n"))
                .err()
                .expect("refused")
                .to_string();
            assert!(err.contains("not found") || err.contains("undefined"), "{err}");
            assert!(
                err.contains(body.split('(').next().unwrap().split('.').next().unwrap()),
                "{err}"
            );
        }
    }

    #[test]
    fn yes_and_no_are_outcomes() {
        assert!(eval("def match(ctx):\n    return yes()\n").matched);
        let v = eval("def match(ctx):\n    return no()\n");
        assert!(!v.matched);
        assert_eq!(v.unevaluable, None);
    }

    #[test]
    fn bool_return_is_script_return() {
        for body in ["True", "None", "'yes'"] {
            let v = eval(&format!("def match(ctx):\n    return {body}\n"));
            assert!(!v.matched);
            assert_eq!(v.unevaluable, Some(Unevaluable::ScriptReturn), "{body}");
        }
    }

    #[test]
    fn unknown_ctx_attribute_is_error() {
        let v = eval("def match(ctx):\n    return yes() if ctx.package.nope else no()\n");
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptError));
        let v = eval("def match(ctx):\n    return yes() if ctx.host else no()\n");
        assert_eq!(v.unevaluable, Some(Unevaluable::ScriptError));
    }

    #[test]
    fn ctx_exposes_identifier_digest_facts() {
        let mut s = subject();
        std::sync::Arc::make_mut(&mut s.facts).insert("tier".to_owned(), "gold".to_owned());
        let script = compile(
            "def match(ctx):\n    ok = ctx.package.identifier == 'ghcr.io/acme/tool' and ctx.package.digest.startswith('sha256:') and ctx.facts['tier'] == 'gold'\n    return yes() if ok else no()\n",
        );
        assert!(script.evaluate(&s, &MatcherLimits::default()).matched);
    }

    #[test]
    fn load_statement_refused_at_compile() {
        let e = MatcherScript::compile("t.star", "load('x.star', 'y')\ndef match(ctx):\n    return yes()\n");
        assert!(matches!(e, Err(MatcherCompileError::Parse(_))));
    }

    #[test]
    fn print_and_json_absent() {
        // An unknown global is refused when the module compiles, before any call.
        for body in ["print('x')", "json.encode({})", "pprint(1)", "debug(1)"] {
            let e = MatcherScript::compile("t.star", &format!("def match(ctx):\n    {body}\n    return yes()\n"));
            assert!(matches!(e, Err(MatcherCompileError::Parse(_))), "{body}");
        }
    }

    #[test]
    fn match_missing_or_wrong_arity_refused() {
        let err = |s: &str| MatcherScript::compile("t.star", s).err();
        assert_eq!(err("x = 1\n"), Some(MatcherCompileError::MissingMatch));
        assert_eq!(err("match = 1\n"), Some(MatcherCompileError::MissingMatch));
        assert_eq!(
            err("def match():\n    return yes()\n"),
            Some(MatcherCompileError::WrongArity)
        );
        assert_eq!(
            err("def match(a, b):\n    return yes()\n"),
            Some(MatcherCompileError::WrongArity)
        );
        assert_eq!(
            err("def match(a, b=1):\n    return yes()\n"),
            Some(MatcherCompileError::WrongArity)
        );
        assert_eq!(
            err("def match(*a):\n    return yes()\n"),
            Some(MatcherCompileError::WrongArity)
        );
        assert_eq!(err("def match(ctx):\n    return yes()\n"), None);
    }

    #[test]
    fn source_over_cap_refused() {
        let pad = "#".repeat(MAX_SCRIPT_SOURCE_BYTES);
        let source = format!("def match(ctx):\n    return yes()\n{pad}\n");
        assert_eq!(
            MatcherScript::compile("t.star", &source).err(),
            Some(MatcherCompileError::TooLarge)
        );
    }

    #[test]
    fn script_matchers_over_cap_refused() {
        assert!(check_script_matcher_count(MAX_SCRIPT_MATCHERS_PER_DOCUMENT).is_ok());
        assert_eq!(
            check_script_matcher_count(MAX_SCRIPT_MATCHERS_PER_DOCUMENT + 1),
            Err(MatcherCompileError::TooLarge)
        );
    }

    // Needs `matching::render_reason`, still `unimplemented!()` until P-MATCH merges.
    #[test]
    fn reason_truncated_and_escaped() {
        let long = "x".repeat(1000);
        let v = eval(&format!("def match(ctx):\n    return yes('{long}')\n"));
        assert!(v.reason.len() <= MAX_SCRIPT_REASON_BYTES);
        let v = eval("def match(ctx):\n    return no('a\\x1b[2Jb')\n");
        assert!(!v.reason.contains('\u{1b}'));
    }

    #[test]
    fn script_with_more_than_256_annotation_keys_is_subject_incomplete() {
        let many: Vec<(String, String)> = (0..257).map(|i| (format!("k{i}"), "v".to_owned())).collect();
        let pairs: Vec<(&str, &str)> = many.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let script = compile("def match(ctx):\n    return yes()\n");
        let v = script.evaluate(&annotated(&pairs), &MatcherLimits::default());
        assert_eq!(v.unevaluable, Some(Unevaluable::SubjectIncomplete));
        assert!(!v.matched);
        let ok = script.evaluate(&annotated(&pairs[..256]), &MatcherLimits::default());
        assert!(ok.matched);
    }

    #[test]
    fn unreadable_manifest_is_subject_incomplete() {
        let script = compile("def match(ctx):\n    return yes()\n");
        let v = script.evaluate(&subject_with(AnnotationView::Unavailable), &MatcherLimits::default());
        assert_eq!(v.unevaluable, Some(Unevaluable::SubjectIncomplete));
    }

    const KEYS_ORDERED: &str =
        "def match(ctx):\n    return yes() if ','.join(ctx.package.annotations.keys()) == 'a,b,c,d,e' else no()\n";

    #[test]
    fn ctx_dicts_sorted() {
        let v = compile(KEYS_ORDERED).evaluate(
            &annotated(&[("e", "1"), ("c", "1"), ("a", "1"), ("d", "1"), ("b", "1")]),
            &MatcherLimits::default(),
        );
        assert!(v.matched, "keys iterate in sorted order");
    }

    #[test]
    fn determinism_under_shuffled_ctx_insertion_order() {
        fn permutations(items: &mut Vec<&'static str>, k: usize, out: &mut Vec<Vec<&'static str>>) {
            if k == items.len() {
                out.push(items.clone());
                return;
            }
            for i in k..items.len() {
                items.swap(k, i);
                permutations(items, k + 1, out);
                items.swap(k, i);
            }
        }
        let mut all = Vec::new();
        permutations(&mut vec!["a", "b", "c", "d", "e"], 0, &mut all);
        assert_eq!(all.len(), 120);
        let script = compile(KEYS_ORDERED);
        let verdicts: Vec<Verdict> = all
            .iter()
            .map(|order| {
                let mut map = BTreeMap::new();
                for k in order {
                    map.insert(k.to_string(), AnnotationValue::Value("1".to_owned()));
                }
                script.evaluate(&subject_with(AnnotationView::Readable(map)), &MatcherLimits::default())
            })
            .collect();
        assert!(verdicts.iter().all(|v| v == &verdicts[0]));
        assert!(verdicts[0].matched);
    }

    #[test]
    fn compile_error_never_echoes_source_bytes() {
        let secret = "S3CR3T-TOKEN";
        let cases = [
            format!("x = = '{secret}'\n"),
            format!("load('{secret}.star', 'y')\ndef match(ctx):\n    return yes()\n"),
            format!("def match(ctx):\n    return '{secret}' +\n"),
        ];
        for source in cases {
            let e = MatcherScript::compile("t.star", &source).err().expect("refused");
            assert!(!format!("{e} {e:?}").contains(secret), "{e}");
        }
    }

    #[test]
    fn runtime_failure_quotes_the_engine_message_only() {
        // A script author's own `fail` text is the cause the author needs; the script source is never quoted.
        let v = eval("def match(ctx):\n    x = 'S3CR3T-TOKEN'\n    return yes(x.nope)\n");
        assert!(!v.reason.contains("S3CR3T"), "{}", v.reason);
        let v = eval("def match(ctx):\n    fail('why-it-failed')\n");
        assert!(v.reason.contains("why-it-failed"), "{}", v.reason);
    }

    #[test]
    fn each_call_gets_a_fresh_evaluator() {
        // A tick-heavy call must not leave a count behind that the next call inherits.
        let script = compile("def match(ctx):\n    for _ in range(90000):\n        pass\n    return yes()\n");
        let limits = MatcherLimits::default();
        for _ in 0..5 {
            assert!(script.evaluate(&subject(), &limits).matched);
        }
    }

    fn reference_subject() -> MatchSubject {
        let mut s = annotated(&[
            ("org.example.a", "1"),
            ("org.example.b", "2"),
            ("org.example.c", "3"),
            ("org.opencontainers.image.title", "tool"),
        ]);
        std::sync::Arc::make_mut(&mut s.facts).insert("tier".to_owned(), "gold".to_owned());
        s
    }

    /// Tick counts of the reference scripts. A starlark bump that changes tick accounting fails here, and
    /// the per-call budget keeps 10x headroom over the largest (ADR § 7.6).
    #[test]
    fn reference_script_tick_counts_golden() {
        const GOLDEN: &[(&str, u64)] = &[
            ("annotation_scan.star", 5),
            ("bounded_recursion.star", 12),
            ("facts_helpers.star", 2),
            ("identifier_prefix.star", 1),
            ("nested_loops.star", 1642),
        ];
        let dir = ocx_test_support::data::data_dir().join("patch_config_v2/scripts");
        let on_disk = std::fs::read_dir(&dir).expect("scripts dir").count();
        assert_eq!(on_disk, GOLDEN.len(), "every reference script has a golden row");
        let limits = MatcherLimits::default();
        let mut largest = 0;
        for (name, expected) in GOLDEN {
            let source = std::fs::read_to_string(dir.join(name)).expect("reference script");
            let (verdict, ticks) = compile(&source).run(&reference_subject(), &limits);
            assert!(verdict.matched && verdict.unevaluable.is_none(), "{name}: {verdict:?}");
            assert_eq!(ticks, *expected, "{name}");
            largest = largest.max(ticks);
        }
        assert!(
            largest * 10 <= limits.max_ticks,
            "largest reference script ({largest} ticks) needs 10x headroom under {}",
            limits.max_ticks
        );
    }
}
