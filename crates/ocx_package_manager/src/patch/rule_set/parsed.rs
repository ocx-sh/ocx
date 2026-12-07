// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The pre-parsed form of a rule set (ADR `adr_patch_config_v2.md` § 13.1).
//!
//! Reading TOML dominates the cost of a rule set, and a rule set never changes once admitted, so the typed
//! result is kept in a binary form beside the pins. The form holds the compiled matchers (parsed version specs,
//! split globs) and the companion references as their parts, so a read rebuilds nothing from text. It is derived state: [`encode`] refuses a form that does not read
//! back equal, [`decode`] refuses one written for another document or reader, and a refusal means the caller
//! parses the TOML again.

use ocx_oci::{Digest, PackageRef};
use ocx_package::version_spec::VersionSpec;
use ocx_script::matching::{CompiledMatcher, Field, Kind, MatcherPlan, Unevaluable};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::{Matcher, Mode, Rule, RuleSet, SUPPORTED_API};

/// Names the reader that wrote a form. Bump the trailing number with any change to how [`super::read_published`]
/// turns a document into a [`RuleSet`], or an old form keeps answering for the new reader.
const GENERATION: &str = concat!(env!("CARGO_PKG_VERSION"), "/4");

#[derive(Serialize, Deserialize)]
struct Stored {
    generation: String,
    api_supported: u32,
    /// The digest of the TOML this was read from, so a form never answers for another document.
    document: String,
    api: u32,
    rules: Vec<StoredRule>,
}

#[derive(Serialize, Deserialize)]
struct StoredRule {
    name: String,
    mode: Mode,
    packages: Vec<StoredPackage>,
    when: Vec<StoredMatcher>,
    unless: Vec<StoredMatcher>,
}

#[derive(Serialize, Deserialize)]
enum StoredMatcher {
    Declared {
        field: StoredField,
        kind: StoredKind,
        values: Vec<String>,
        plan: StoredPlan,
    },
    Script {
        display_name: String,
        source: String,
    },
    Invalid {
        mark: StoredMark,
        detail: String,
    },
    Always,
}

#[derive(Serialize, Deserialize)]
enum StoredField {
    PackageIdentifier,
    PackageDigest,
    Annotation(String),
    Fact(String),
}

#[derive(Serialize, Deserialize)]
struct StoredPackage {
    registry: String,
    repository: String,
    tag: Option<String>,
    digest: Option<StoredDigest>,
}

#[derive(Serialize, Deserialize)]
enum StoredDigest {
    Sha256(String),
    Sha384(String),
    Sha512(String),
}

#[derive(Serialize, Deserialize)]
enum StoredPlan {
    Refused(String),
    Present,
    Literal,
    Glob(Vec<Vec<char>>),
    Version(VersionSpec),
}

#[derive(Serialize, Deserialize)]
enum StoredKind {
    Literal,
    Glob,
    Version,
    Present,
}

#[derive(Serialize, Deserialize)]
enum StoredMark {
    UnknownKind,
    UnknownField,
    UnknownParameter,
    UnsupportedApi,
    InvalidValue,
    SubjectIncomplete,
    ScriptError,
    ScriptBudget,
    ScriptReturn,
}

/// A form is its payload behind a SHA-256 of that payload, so an edited or damaged file is a rebuild, not an
/// answer. It guards against damage and casual edits; whoever can rewrite state can also rewrite the checksum.
const CHECKSUM_LEN: usize = 32;

fn seal(payload: &[u8]) -> Vec<u8> {
    let mut sealed = Sha256::digest(payload).to_vec();
    sealed.extend_from_slice(payload);
    sealed
}

/// The form of `rule_set`, read from the document `document`; `None` when it would not read back equal.
pub(crate) fn encode(document: &Digest, rule_set: &RuleSet) -> Option<Vec<u8>> {
    let stored = Stored {
        generation: GENERATION.to_owned(),
        api_supported: SUPPORTED_API,
        document: document.to_string(),
        api: rule_set.api,
        rules: rule_set.rules.iter().map(StoredRule::from).collect(),
    };
    let bytes = seal(&postcard::to_stdvec(&stored).ok()?);
    (decode(&bytes, document).as_ref() == Some(rule_set)).then_some(bytes)
}

/// The rule set a form holds, when it was written by this reader for `document`.
pub(crate) fn decode(bytes: &[u8], document: &Digest) -> Option<RuleSet> {
    let (checksum, payload) = bytes.split_at_checked(CHECKSUM_LEN)?;
    if checksum != Sha256::digest(payload).as_slice() {
        return None;
    }
    let stored: Stored = postcard::from_bytes(payload).ok()?;
    if stored.generation != GENERATION
        || stored.api_supported != SUPPORTED_API
        || stored.document != document.to_string()
    {
        return None;
    }
    let rules = stored.rules.into_iter().map(Rule::from).collect();
    Some(RuleSet { api: stored.api, rules })
}

impl From<&Rule> for StoredRule {
    fn from(rule: &Rule) -> Self {
        Self {
            name: rule.name.clone(),
            mode: rule.mode,
            packages: rule.packages.iter().map(StoredPackage::from).collect(),
            when: rule.when.iter().map(StoredMatcher::from).collect(),
            unless: rule.unless.iter().map(StoredMatcher::from).collect(),
        }
    }
}

impl From<StoredRule> for Rule {
    fn from(stored: StoredRule) -> Self {
        Self {
            name: stored.name,
            mode: stored.mode,
            packages: stored.packages.into_iter().map(PackageRef::from).collect(),
            when: stored.when.into_iter().map(Matcher::from).collect(),
            unless: stored.unless.into_iter().map(Matcher::from).collect(),
        }
    }
}

impl From<&PackageRef> for StoredPackage {
    fn from(package: &PackageRef) -> Self {
        Self {
            registry: package.registry().to_owned(),
            repository: package.repository().to_owned(),
            tag: package.tag().map(str::to_owned),
            digest: package.digest().map(|digest| match digest {
                Digest::Sha256(hex) => StoredDigest::Sha256(hex),
                Digest::Sha384(hex) => StoredDigest::Sha384(hex),
                Digest::Sha512(hex) => StoredDigest::Sha512(hex),
            }),
        }
    }
}

impl From<StoredPackage> for PackageRef {
    fn from(stored: StoredPackage) -> Self {
        let package = PackageRef::new_registry(stored.repository, stored.registry);
        let package = match stored.tag {
            Some(tag) => package.clone_with_tag(tag),
            None => package,
        };
        match stored.digest {
            Some(StoredDigest::Sha256(hex)) => package.clone_with_digest(Digest::Sha256(hex)),
            Some(StoredDigest::Sha384(hex)) => package.clone_with_digest(Digest::Sha384(hex)),
            Some(StoredDigest::Sha512(hex)) => package.clone_with_digest(Digest::Sha512(hex)),
            None => package,
        }
    }
}

impl From<&MatcherPlan> for StoredPlan {
    fn from(plan: &MatcherPlan) -> Self {
        match plan {
            MatcherPlan::Refused(reason) => Self::Refused(reason.clone()),
            MatcherPlan::Present => Self::Present,
            MatcherPlan::Literal => Self::Literal,
            MatcherPlan::Glob(patterns) => Self::Glob(patterns.clone()),
            MatcherPlan::Version(spec) => Self::Version(spec.clone()),
        }
    }
}

impl From<StoredPlan> for MatcherPlan {
    fn from(stored: StoredPlan) -> Self {
        match stored {
            StoredPlan::Refused(reason) => Self::Refused(reason),
            StoredPlan::Present => Self::Present,
            StoredPlan::Literal => Self::Literal,
            StoredPlan::Glob(patterns) => Self::Glob(patterns),
            StoredPlan::Version(spec) => Self::Version(spec),
        }
    }
}

impl From<&Matcher> for StoredMatcher {
    fn from(matcher: &Matcher) -> Self {
        match matcher {
            Matcher::Declared {
                field,
                kind,
                values,
                compiled,
            } => Self::Declared {
                field: match field {
                    Field::PackageIdentifier => StoredField::PackageIdentifier,
                    Field::PackageDigest => StoredField::PackageDigest,
                    Field::Annotation(key) => StoredField::Annotation(key.clone()),
                    Field::Fact(name) => StoredField::Fact(name.clone()),
                },
                kind: match kind {
                    Kind::Literal => StoredKind::Literal,
                    Kind::Glob => StoredKind::Glob,
                    Kind::Version => StoredKind::Version,
                    Kind::Present => StoredKind::Present,
                },
                values: values.clone(),
                plan: compiled.plan().into(),
            },
            Matcher::Script { display_name, source } => Self::Script {
                display_name: display_name.clone(),
                source: source.clone(),
            },
            Matcher::Always => Self::Always,
            Matcher::Invalid { mark, detail } => Self::Invalid {
                mark: match mark {
                    Unevaluable::UnknownKind => StoredMark::UnknownKind,
                    Unevaluable::UnknownField => StoredMark::UnknownField,
                    Unevaluable::UnknownParameter => StoredMark::UnknownParameter,
                    Unevaluable::UnsupportedApi => StoredMark::UnsupportedApi,
                    Unevaluable::InvalidValue => StoredMark::InvalidValue,
                    Unevaluable::SubjectIncomplete => StoredMark::SubjectIncomplete,
                    Unevaluable::ScriptError => StoredMark::ScriptError,
                    Unevaluable::ScriptBudget => StoredMark::ScriptBudget,
                    Unevaluable::ScriptReturn => StoredMark::ScriptReturn,
                },
                detail: detail.clone(),
            },
        }
    }
}

impl From<StoredMatcher> for Matcher {
    fn from(stored: StoredMatcher) -> Self {
        match stored {
            StoredMatcher::Declared {
                field,
                kind,
                values,
                plan,
            } => Matcher::Declared {
                field: match field {
                    StoredField::PackageIdentifier => Field::PackageIdentifier,
                    StoredField::PackageDigest => Field::PackageDigest,
                    StoredField::Annotation(key) => Field::Annotation(key),
                    StoredField::Fact(name) => Field::Fact(name),
                },
                kind: match kind {
                    StoredKind::Literal => Kind::Literal,
                    StoredKind::Glob => Kind::Glob,
                    StoredKind::Version => Kind::Version,
                    StoredKind::Present => Kind::Present,
                },
                values,
                compiled: CompiledMatcher::from_plan(plan.into()),
            },
            StoredMatcher::Script { display_name, source } => Matcher::Script { display_name, source },
            StoredMatcher::Always => Matcher::Always,
            StoredMatcher::Invalid { mark, detail } => Matcher::Invalid {
                mark: match mark {
                    StoredMark::UnknownKind => Unevaluable::UnknownKind,
                    StoredMark::UnknownField => Unevaluable::UnknownField,
                    StoredMark::UnknownParameter => Unevaluable::UnknownParameter,
                    StoredMark::UnsupportedApi => Unevaluable::UnsupportedApi,
                    StoredMark::InvalidValue => Unevaluable::InvalidValue,
                    StoredMark::SubjectIncomplete => Unevaluable::SubjectIncomplete,
                    StoredMark::ScriptError => Unevaluable::ScriptError,
                    StoredMark::ScriptBudget => Unevaluable::ScriptBudget,
                    StoredMark::ScriptReturn => Unevaluable::ScriptReturn,
                },
                detail,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::rule_set::read_published;

    fn document() -> Digest {
        Digest::Sha256("d".repeat(64))
    }

    // Every shape the lenient reader can produce: declared kinds, a script, a poisoned rule of each mark.
    const CORPUS: &str = r#"
api = 1

[[rule]]
name = "declared"
mode = "strict"
packages = ["ocx.sh/jdk:21", "localhost:5000/a/b:1@sha256:0000000000000000000000000000000000000000000000000000000000000000"]
[[rule.when]]
on = "annotation:org.opencontainers.image.version"
match = "version"
values = [">=1 <2", "3"]
[[rule.when]]
on = "package:identifier"
match = "glob"
values = "ocx.sh/*"
[[rule.when]]
on = "fact:team"
match = "literal"
values = ["a", "b"]
[[rule.when]]
on = "annotation:x"
match = "present"
[[rule.unless]]
on = "package:digest"
match = "literal"
values = "sha256:0000000000000000000000000000000000000000000000000000000000000000"

[[rule]]
name = "scripted"
packages = ["ocx.sh/jdk:21"]
[[rule.when]]
match = "script"
script = "m.star"
script_source = "def match(ctx):\n    return yes('ok')\n"

[[rule]]
name = "everywhere"
packages = ["ocx.sh/jdk:21"]
[[rule.when]]
match = "always"
[[rule.unless]]
match = "always"

[[rule]]
name = "unknown-kind"
packages = ["ocx.sh/jdk:21"]
[[rule.when]]
on = "package:identifier"
match = "regex"
values = "x"

[[rule]]
name = "bad-glob-digest"
packages = ["ocx.sh/jdk:21"]
[[rule.when]]
on = "package:digest"
match = "glob"
values = "sha*"

[[rule]]
name = "bad-package"
packages = ["not a reference"]
[[rule.when]]
on = "package:identifier"
match = "literal"
values = "x"

[[rule]]
name = "no-when"
packages = ["ocx.sh/jdk:21"]
"#;

    #[test]
    fn a_form_reads_back_the_rule_set_it_was_written_from() {
        let rule_set = read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap();
        assert!(
            rule_set.rules.iter().any(|rule| rule.when == [Matcher::Always]),
            "the corpus must carry an always matcher"
        );
        let bytes = encode(&document(), &rule_set).expect("the corpus must round-trip");
        assert_eq!(decode(&bytes, &document()), Some(rule_set));
    }

    #[test]
    fn a_document_of_a_newer_api_round_trips_with_its_mark() {
        let rule_set = read_published(b"api = 2\n[[rule]]\nname = \"a\"\n", SUPPORTED_API).unwrap();
        let bytes = encode(&document(), &rule_set).expect("round-trips");
        assert_eq!(decode(&bytes, &document()), Some(rule_set));
    }

    #[test]
    fn a_form_answers_only_for_the_document_it_was_read_from() {
        let rule_set = read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap();
        let bytes = encode(&document(), &rule_set).unwrap();
        assert_eq!(decode(&bytes, &Digest::Sha256("e".repeat(64))), None);
    }

    #[test]
    fn a_form_of_another_reader_generation_is_refused() {
        let rule_set = read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap();
        let bytes = encode(&document(), &rule_set).unwrap();
        // Same length, so the length prefix stays valid and only the generation check can refuse it.
        let older = "9".repeat(GENERATION.len());
        let at = bytes
            .windows(GENERATION.len())
            .position(|window| window == GENERATION.as_bytes())
            .expect("the generation is stored as text");
        let mut stale = bytes;
        stale[at..at + older.len()].copy_from_slice(older.as_bytes());
        assert_ne!(
            stale,
            encode(&document(), &read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap()).unwrap()
        );
        assert_eq!(decode(&stale, &document()), None);
    }

    #[test]
    fn a_form_with_edited_rules_is_refused_even_when_it_still_decodes() {
        let rule_set = read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap();
        let emptied = RuleSet {
            api: rule_set.api,
            rules: Vec::new(),
        };
        let genuine = encode(&document(), &rule_set).unwrap();
        let other = encode(&document(), &emptied).unwrap();
        // The attacker's payload under the genuine checksum.
        let mut forged = genuine[..CHECKSUM_LEN].to_vec();
        forged.extend_from_slice(&other[CHECKSUM_LEN..]);
        assert_eq!(decode(&forged, &document()), None);
        assert_eq!(decode(&other, &document()), Some(emptied));
    }

    #[test]
    fn unreadable_bytes_are_refused() {
        assert_eq!(decode(b"not a form", &document()), None);
        assert_eq!(decode(b"{}", &document()), None);
        assert_eq!(decode(b"", &document()), None);
    }

    #[test]
    fn a_truncated_or_flipped_form_is_refused_not_an_error() {
        let rule_set = read_published(CORPUS.as_bytes(), SUPPORTED_API).unwrap();
        let bytes = encode(&document(), &rule_set).unwrap();
        assert_eq!(decode(&bytes[..bytes.len() / 2], &document()), None);
        let mut flipped = bytes.clone();
        let middle = flipped.len() / 2;
        flipped[middle] ^= 0xff;
        assert_eq!(decode(&flipped, &document()), None);
    }

    /// One rule document of `count` rules of mixed shapes: version, glob, literal and fact matchers.
    fn fixture(count: usize, salt: usize) -> String {
        let mut text = String::from("api = 1\n");
        for n in 0..count {
            text.push_str(&format!(
                "\n[[rule]]\nname = \"r{salt}-{n}\"\nmode = \"optional\"\npackages = [\"ocx.sh/companion/c{n}:1\", \"ocx.sh/companion/d{n}:2@sha256:{}\"]\n",
                "0".repeat(64)
            ));
            text.push_str(&format!(
                "[[rule.when]]\non = \"package:identifier\"\nmatch = \"glob\"\nvalues = [\"ocx.sh/pkg{n}*\", \"ghcr.io/x/pkg{n}\"]\n"
            ));
            text.push_str(
                "[[rule.when]]\non = \"annotation:org.opencontainers.image.version\"\nmatch = \"version\"\nvalues = [\">=1.2 <3\", \"4\", \"5.1.2\"]\n",
            );
            text.push_str("[[rule.unless]]\non = \"fact:team\"\nmatch = \"literal\"\nvalues = [\"a\", \"b\"]\n");
        }
        text
    }

    #[test]
    fn the_benchmark_fixture_round_trips() {
        let rule_set = read_published(fixture(8, 0).as_bytes(), SUPPORTED_API).unwrap();
        let bytes = encode(&document(), &rule_set).expect("round-trips");
        assert_eq!(decode(&bytes, &document()), Some(rule_set));
    }

    /// Time of reading the stored form of N rule sets of M rules each, against reading their TOML:
    /// `cargo test --release -- --ignored --nocapture rule_set_read_time`.
    #[test]
    #[ignore = "timing probe; prints, asserts nothing"]
    fn rule_set_read_time() {
        for (sets, rules) in [(1usize, 256usize), (2, 256), (4, 128), (4, 256)] {
            let documents: Vec<String> = (0..sets).map(|n| fixture(rules, n)).collect();
            let forms: Vec<Vec<u8>> = documents
                .iter()
                .map(|text| {
                    let rule_set = read_published(text.as_bytes(), SUPPORTED_API).unwrap();
                    encode(&document(), &rule_set).unwrap()
                })
                .collect();
            let runs = 50u32;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                for form in &forms {
                    std::hint::black_box(decode(form, &document()).unwrap());
                }
            }
            let stored = start.elapsed() / runs;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                for text in &documents {
                    std::hint::black_box(read_published(text.as_bytes(), SUPPORTED_API).unwrap());
                }
            }
            let toml = start.elapsed() / runs;
            println!("{sets} x {rules} rules: stored form {stored:?}, toml {toml:?}");
        }
    }
}
