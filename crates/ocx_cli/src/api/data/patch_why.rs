// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// A single env var an infrastructure-patch companion contributes to a base.
///
/// `variable` is the env var name, `rule` is the descriptor rule `match` glob
/// that admitted the companion for the base, and `companion` is the identifier
/// of the companion that produced the var.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchWhyEntry {
    /// The env var name.
    #[serde(rename = "key")]
    pub variable: String,
    /// The descriptor rule `match` glob that admitted the companion.
    pub rule: String,
    /// The companion that produced the var.
    pub companion: String,
}

impl PatchWhyEntry {
    pub fn new(variable: String, rule: String, companion: String) -> Self {
        Self {
            variable,
            rule,
            companion,
        }
    }
}

/// Which patch world answered: the version 1 descriptors or the version 2 rule sets.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PatchWorld {
    /// The version 1 patch descriptors answered.
    V1,
    /// The version 2 rule sets answered.
    V2,
}

/// How a rule ended up deciding a base.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleOutcome {
    /// The rule matched the base.
    Matched,
    /// The rule did not match the base.
    NotMatched,
    /// The rule matched but an exclusion removed the base.
    Excluded,
    /// A condition could not be evaluated for the base.
    CannotEvaluate,
}

/// Which condition list decided a rule.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConditionList {
    /// The `when` conditions decided the rule.
    When,
    /// The `unless` conditions decided the rule.
    Unless,
}

/// The condition that decided a rule.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecidingOut {
    /// The condition list that decided.
    pub list: ConditionList,
    /// Zero-based position of the deciding condition in its list.
    #[serde(rename = "position")]
    pub index: usize,
}

/// One rule and how it applied to a base.
///
/// `status` and `detail` are the stable machine contract; `message` is free text for people and
/// carries no promise.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct RuleOut {
    /// The rule name.
    pub name: String,
    /// The rule's declared `mode` (an open set).
    pub mode: String,
    /// How the rule applied to the base.
    #[serde(rename = "status")]
    pub outcome: RuleOutcome,
    /// The condition that decided the rule; absent when none did.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "deciding_condition")]
    pub deciding: Option<DecidingOut>,
    /// The stable reason a rule could not be evaluated (an open set).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "detail")]
    pub mark: Option<String>,
    /// Free text for people; carries no promise.
    #[serde(rename = "message")]
    pub reason: String,
    /// Companion packages the rule adds.
    pub packages: Vec<String>,
}

impl RuleOut {
    /// Maps one evaluated rule; `reason` is already escaped and truncated by the evaluator.
    pub fn from_evaluation(
        name: &str,
        mode: ocx_package_manager::patch::rule_set::Mode,
        packages: &[ocx_oci::PackageRef],
        outcome: &ocx_package_manager::patch::evaluate::RuleOutcome,
    ) -> Self {
        use ocx_package_manager::patch::evaluate::{MatcherRef, RuleOutcome as Evaluated, Side};
        use ocx_package_manager::patch::rule_set::Mode;

        let deciding = |matcher: &MatcherRef| DecidingOut {
            list: match matcher.side {
                Side::When => ConditionList::When,
                Side::Unless => ConditionList::Unless,
            },
            index: matcher.index,
        };
        let (outcome, deciding, mark, reason) = match outcome {
            Evaluated::Matched { reason } => (
                RuleOutcome::Matched,
                None,
                None,
                reason.clone().unwrap_or_else(|| "every condition held".to_owned()),
            ),
            Evaluated::NotMatched { deciding: d, reason } => {
                (RuleOutcome::NotMatched, Some(deciding(d)), None, reason.clone())
            }
            Evaluated::Excluded { deciding: d, reason } => {
                (RuleOutcome::Excluded, Some(deciding(d)), None, reason.clone())
            }
            Evaluated::CannotEvaluate { matcher, mark, reason } => (
                RuleOutcome::CannotEvaluate,
                Some(deciding(matcher)),
                Some(mark.as_str().to_owned()),
                reason.clone(),
            ),
        };
        Self {
            name: name.to_owned(),
            mode: match mode {
                Mode::Optional => "optional",
                Mode::Required => "required",
                Mode::Strict => "strict",
            }
            .to_owned(),
            outcome,
            deciding,
            mark,
            reason,
            packages: packages.iter().map(ToString::to_string).collect(),
        }
    }
}

/// A statement of the other patch world that this host ignores.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct IgnoredOut {
    /// The ignored patch key.
    pub key: String,
    /// The tier that set the ignored key.
    #[serde(rename = "tier")]
    pub from: String,
}

/// One rule set and the rules it contributed.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct RuleSetWhyOut {
    /// The rule source reference.
    pub source: String,
    /// Digest of the rule set's manifest.
    pub digest: ocx_oci::Digest,
    /// The version annotation, when the rule set carries one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Signers that verified the rule set; absent when unverified.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "signer_identities")]
    pub verified_by: Vec<String>,
    /// The rules the set contributed.
    pub rules: Vec<RuleOut>,
}

/// `ocx patch why <base>`: each env var a companion contributes to `base`, with the matching rule
/// and companion. Empty is never an error: either no companion applies, or those that apply add
/// nothing to this surface.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchWhyReport {
    #[serde(skip)]
    base: String,
    /// Every companion composed for `base`, including one that adds no var to this surface.
    #[serde(skip)]
    companions: Vec<String>,
    /// One entry per contributed variable; empty when no companion applies or none adds a var here.
    items: Vec<PatchWhyEntry>,
    /// The patch world that answered; JSON only.
    #[serde(skip_serializing_if = "Option::is_none")]
    world: Option<PatchWorld>,
    /// The tier name, or `snapshot`, that decided; JSON only.
    #[serde(skip_serializing_if = "Option::is_none")]
    decided_by: Option<String>,
    /// Statements of the other world this host ignores; JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "ignored_statements")]
    ignored: Vec<IgnoredOut>,
    /// Why the configuration fell back to an earlier tier; JSON only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "message")]
    fallback: Option<String>,
    /// Every rule set consulted, with its rules; JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rule_sets: Vec<RuleSetWhyOut>,
    /// Base identities that carry no version annotation; JSON only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "unannotated_bases")]
    unannotated: Vec<String>,
}

impl PatchWhyReport {
    pub fn new(base: String, companions: Vec<String>, items: Vec<PatchWhyEntry>) -> Self {
        Self {
            base,
            companions,
            items,
            world: None,
            decided_by: None,
            ignored: Vec::new(),
            fallback: None,
            rule_sets: Vec::new(),
            unannotated: Vec::new(),
        }
    }
}

impl PatchWhyReport {
    /// Adds what the rule-set world decided; JSON only. Works for the descriptor world too, where it reports
    /// the world, its tier and the ignored statements and no rule sets.
    #[must_use]
    pub fn with_world_view(mut self, why: &ocx_package_manager::tasks::patch_discovery::PatchWhyV2) -> Self {
        use ocx_config::patch::PatchWorld as Library;

        self.world = Some(match why.world {
            Library::V1 => PatchWorld::V1,
            Library::V2 => PatchWorld::V2,
        });
        self.decided_by = Some(why.decided_by.clone());
        self.ignored = why
            .ignored
            .iter()
            .map(|statement| IgnoredOut {
                key: match statement.world {
                    Library::V1 => "patches.registry",
                    Library::V2 => "patches.sources",
                }
                .to_owned(),
                from: statement.tier.clone(),
            })
            .collect();
        self.fallback = why.fallback.clone();
        self.rule_sets = why
            .rule_sets
            .iter()
            .map(|set| RuleSetWhyOut {
                source: set.source.clone(),
                digest: set.digest.clone(),
                version: set.version.clone(),
                verified_by: set.verified_by.clone(),
                rules: set
                    .rules
                    .iter()
                    .map(|rule| RuleOut::from_evaluation(&rule.name, rule.mode, &rule.packages, &rule.outcome))
                    .collect(),
            })
            .collect();
        self.unannotated = why.unannotated.iter().map(ToString::to_string).collect();
        self
    }
}

impl Printable for PatchWhyReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "PatchWhyReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        if !self.items.is_empty() {
            printer.print_table(
                &["Variable".into(), "Rule".into(), "Companion".into()],
                &self
                    .plain_table_rows()
                    .map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
            );
        }
        for hint in self.plain_hints() {
            printer.print_hint(&hint);
        }
    }
}

impl PatchWhyReport {
    /// Names the packages no version-matching rule can reach; `None` when every package is annotated.
    fn unannotated_hint(&self) -> Option<String> {
        if self.unannotated.is_empty() {
            return None;
        }
        Some(format!(
            "no version annotation, so a rule that matches on version cannot apply: {}",
            self.unannotated.join(", ")
        ))
    }

    /// Said once when a rule set carries a verified signer: the signature covers the rule set, not its companions.
    fn signature_scope_note(&self) -> Option<String> {
        let signed: Vec<&str> = self
            .rule_sets
            .iter()
            .filter(|set| !set.verified_by.is_empty())
            .map(|set| set.source.as_str())
            .collect();
        if signed.is_empty() {
            return None;
        }
        Some(format!(
            "rule set signature ({}) does not vouch for its companions; each companion keeps package signature semantics",
            signed.join(", ")
        ))
    }

    /// One line per rule no condition verdict could be reached for, with its stable mark and reason.
    fn cannot_evaluate_lines(&self) -> Vec<String> {
        self.rule_sets
            .iter()
            .flat_map(|set| &set.rules)
            .filter(|rule| rule.outcome == RuleOutcome::CannotEvaluate)
            .map(|rule| {
                format!(
                    "rule '{}' ({}) cannot be evaluated [{}]: {}",
                    rule.name,
                    rule.mode,
                    rule.mark.as_deref().unwrap_or("unknown"),
                    rule.reason
                )
            })
            .collect()
    }

    /// The table's columns, every cell neutralized for the terminal: rule names and companions are remote text.
    fn plain_table_rows(&self) -> [Vec<String>; 3] {
        let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(sanitize_for_terminal(&entry.variable));
            rows[1].push(sanitize_for_terminal(&entry.rule));
            rows[2].push(sanitize_for_terminal(&entry.companion));
        }
        rows
    }

    /// The hint lines under (or in place of) the table, every one neutralized for the terminal.
    fn plain_hints(&self) -> Vec<String> {
        let mut hints = Vec::new();
        if self.items.is_empty() {
            hints.push(if self.companions.is_empty() {
                format!("no patches apply to '{}'", self.base)
            } else {
                format!(
                    "companions apply to '{}' but add no variable on this surface: {}",
                    self.base,
                    self.companions.join(", ")
                )
            });
        }
        // After the table or the no-patches line: a version-matching rule cannot see these packages at all.
        hints.extend(self.unannotated_hint());
        // "no patches apply" is wrong for a rule that could not be decided, so the rule is named beside it.
        hints.extend(self.cannot_evaluate_lines());
        hints.extend(self.signature_scope_note());
        hints.iter().map(|hint| sanitize_for_terminal(hint)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shape_is_an_items_list() {
        let report = PatchWhyReport::new(
            "ocx.sh/java:21".to_owned(),
            vec!["corp/jdk-trust:1.0".to_owned()],
            vec![PatchWhyEntry::new(
                "JAVA_TRUST".to_owned(),
                "ocx.sh/java:*".to_owned(),
                "corp/jdk-trust:1.0".to_owned(),
            )],
        );
        let json = serde_json::to_string(&report).expect("serializes");
        assert!(
            json.starts_with(r#"{"items":["#),
            "JSON must be an items list, got {json}"
        );
        assert!(
            json.contains(r#""key":"JAVA_TRUST""#) && !json.contains("variable"),
            "names the variable under `key`: {json}"
        );
        assert!(
            json.contains(r#""rule":"ocx.sh/java:*""#),
            "names the rule glob: {json}"
        );
        assert!(
            json.contains(r#""companion":"corp/jdk-trust:1.0""#),
            "names the companion: {json}"
        );
    }

    #[test]
    fn unannotated_packages_are_named_in_the_plain_hint() {
        let mut report = PatchWhyReport::new("ocx.sh/java:v17".to_owned(), Vec::new(), Vec::new());
        assert_eq!(report.unannotated_hint(), None);
        report.unannotated = vec!["ocx.sh/java:v17".to_owned()];
        let hint = report.unannotated_hint().expect("names the package");
        assert!(hint.contains("ocx.sh/java:v17"), "{hint}");
    }

    #[test]
    fn a_signed_rule_set_says_its_signature_does_not_cover_companions() {
        let mut report = PatchWhyReport::new("ocx.sh/java:17".to_owned(), Vec::new(), Vec::new());
        let set = |verified_by: Vec<String>| RuleSetWhyOut {
            source: "ocx.sh/rules:1".to_owned(),
            digest: ocx_oci::Digest::Sha256("0".repeat(64)),
            version: None,
            verified_by,
            rules: Vec::new(),
        };
        report.rule_sets = vec![set(Vec::new())];
        assert_eq!(report.signature_scope_note(), None);
        report.rule_sets = vec![set(vec!["ci@corp".to_owned()])];
        let note = report.signature_scope_note().expect("a signed set is noted");
        assert!(note.contains("ocx.sh/rules:1") && note.contains("companions"), "{note}");
    }

    #[test]
    fn plain_output_escapes_a_rule_name_with_terminal_control_bytes() {
        let hostile = "n\u{1b}]8;;http://x\u{7}ame\u{202e}";
        let mut report = PatchWhyReport::new(
            "ocx.sh/java:17".to_owned(),
            vec!["corp/ca:1".to_owned()],
            vec![PatchWhyEntry::new(
                "CA_BUNDLE".to_owned(),
                hostile.to_owned(),
                "corp/ca:1".to_owned(),
            )],
        );
        report.rule_sets = vec![RuleSetWhyOut {
            source: "ocx.sh/rules:1".to_owned(),
            digest: ocx_oci::Digest::Sha256("0".repeat(64)),
            version: None,
            verified_by: Vec::new(),
            rules: vec![RuleOut {
                name: hostile.to_owned(),
                mode: "required".to_owned(),
                outcome: RuleOutcome::CannotEvaluate,
                deciding: None,
                mark: Some("script_budget".to_owned()),
                reason: "tick budget exceeded".to_owned(),
                packages: Vec::new(),
            }],
        }];
        let printed: Vec<String> = report
            .plain_table_rows()
            .into_iter()
            .flatten()
            .chain(report.plain_hints())
            .collect();
        for line in &printed {
            assert!(
                !line.contains(['\u{1b}', '\u{7}', '\u{202e}']),
                "a raw control byte reached plain output: {line:?}"
            );
        }
        assert!(
            printed.iter().any(|line| line.contains("ame")),
            "the text stays visible: {printed:?}"
        );
    }

    #[test]
    fn a_cannot_evaluate_rule_is_named_in_plain_output() {
        let mut report = PatchWhyReport::new("ocx.sh/java:17".to_owned(), Vec::new(), Vec::new());
        assert!(report.cannot_evaluate_lines().is_empty());
        report.rule_sets = vec![RuleSetWhyOut {
            source: "ocx.sh/rules:1".to_owned(),
            digest: ocx_oci::Digest::Sha256("0".repeat(64)),
            version: None,
            verified_by: Vec::new(),
            rules: vec![RuleOut {
                name: "slow".to_owned(),
                mode: "required".to_owned(),
                outcome: RuleOutcome::CannotEvaluate,
                deciding: None,
                mark: Some("script_budget".to_owned()),
                reason: "tick budget exceeded".to_owned(),
                packages: Vec::new(),
            }],
        }];
        let lines = report.cannot_evaluate_lines();
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].contains("slow") && lines[0].contains("script_budget"),
            "{lines:?}"
        );
    }

    #[test]
    fn empty_report_serializes_to_empty_array() {
        let report = PatchWhyReport::new("ocx.sh/cmake:3".to_owned(), Vec::new(), Vec::new());
        let json = serde_json::to_string(&report).expect("serializes");
        assert_eq!(
            json, r#"{"items":[]}"#,
            "empty provenance must serialize to an empty items list"
        );
    }

    fn evaluated(outcome: ocx_package_manager::patch::evaluate::RuleOutcome) -> RuleOut {
        RuleOut::from_evaluation("r", ocx_package_manager::patch::rule_set::Mode::Required, &[], &outcome)
    }

    /// `status` and `detail` are the machine contract, so their spelling is pinned here.
    #[test]
    fn why_report_rule_out_status_and_detail_stable() {
        use ocx_package_manager::patch::evaluate::{MatcherRef, RuleOutcome as Evaluated, Side};
        use ocx_script::matching::Unevaluable;

        let matched = serde_json::to_value(evaluated(Evaluated::Matched { reason: None })).unwrap();
        assert_eq!(matched["status"], "matched");
        assert!(matched.get("outcome").is_none());
        assert!(matched.get("detail").is_none() && matched.get("deciding_condition").is_none());

        let excluded = serde_json::to_value(evaluated(Evaluated::Excluded {
            deciding: MatcherRef {
                side: Side::Unless,
                index: 2,
            },
            reason: "fact site is lab".to_owned(),
        }))
        .unwrap();
        assert_eq!(excluded["status"], "excluded");
        assert_eq!(
            excluded["deciding_condition"],
            serde_json::json!({"list": "unless", "position": 2})
        );

        let cannot = serde_json::to_value(evaluated(Evaluated::CannotEvaluate {
            matcher: MatcherRef {
                side: Side::When,
                index: 0,
            },
            mark: Unevaluable::UnknownKind,
            reason: "kind fuzzy".to_owned(),
        }))
        .unwrap();
        assert_eq!(cannot["status"], "cannot_evaluate");
        assert_eq!(cannot["detail"], "unknown_kind");
        assert_eq!(cannot["mode"], "required");
        assert_eq!(cannot["message"], "kind fuzzy");
    }

    /// The descriptor world keeps its items and gains only the world view; no `rule_sets` key appears.
    #[test]
    fn world_view_in_the_descriptor_world_omits_rule_sets() {
        use ocx_package_manager::tasks::patch_discovery::PatchWhyV2;
        let why = PatchWhyV2 {
            world: ocx_config::patch::PatchWorld::V1,
            decided_by: "user".to_owned(),
            ignored: vec![ocx_config::patch::IgnoredPatchStatement {
                world: ocx_config::patch::PatchWorld::V2,
                tier: "system".to_owned(),
            }],
            fallback: None,
            rule_sets: Vec::new(),
            unannotated: Vec::new(),
        };
        let report = PatchWhyReport::new("ocx.sh/cmake:3".to_owned(), Vec::new(), Vec::new()).with_world_view(&why);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["world"], "v1");
        assert_eq!(json["decided_by"], "user");
        assert_eq!(
            json["ignored_statements"][0],
            serde_json::json!({"key": "patches.sources", "tier": "system"})
        );
        assert!(json.get("rule_sets").is_none());
    }
}
