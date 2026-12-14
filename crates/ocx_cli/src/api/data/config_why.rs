// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// Where the active configuration comes from.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSourceKind {
    /// A legacy managed-config package snapshot.
    Legacy,
    /// A `config.v2` document chain.
    Chain,
    /// No managed tier.
    None,
    /// A chain is recorded but cannot apply (a stored document is missing or torn); `fallback` says why.
    Unusable,
}

/// One document of the resolved chain.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct ConfigLayerOut {
    /// The document's repository reference.
    pub reference: String,
    /// Digest of the document's manifest.
    pub manifest_digest: ocx_oci::Digest,
    /// The version annotation, when the document carries one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Signers that verified the document; absent when it is unverified.
    #[serde(rename = "signer_identities", skip_serializing_if = "Vec::is_empty")]
    pub verified_by: Vec<String>,
    /// The document or rule that pins this layer's version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_by: Option<String>,
    /// The first path from the seed through `extends` that reaches this layer.
    pub first_path: Vec<String>,
    /// Keys this layer sets that no signature covers.
    pub unverified_keys: Vec<String>,
}

impl ConfigLayerOut {
    /// A stored layer as the pointer recorded it; the keys no signature covers need the layer's own table, so they stay empty.
    pub fn from_state(layer: &ocx_config::chain_state::ChainLayerState) -> Self {
        Self {
            reference: layer.reference.clone(),
            manifest_digest: layer.manifest_digest.clone(),
            version: layer.version.clone(),
            verified_by: layer.verified_by.clone().unwrap_or_default(),
            pinned_by: layer.pinned_by.clone(),
            first_path: layer.first_path.clone(),
            unverified_keys: Vec::new(),
        }
    }
}

/// A repository reached by several paths that resolved to one digest.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct DeduplicatedOut {
    /// `registry/repository` reached by several paths.
    pub repository: String,
    /// The one digest every path resolved to.
    pub digest: ocx_oci::Digest,
    /// Every path from the seed to the repository.
    pub paths: Vec<Vec<String>>,
}

/// A version pin that replaced another document's digest.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct PinOut {
    /// `registry/repository` of the pinned layer.
    pub repository: String,
    /// The document or rule that set the pin.
    pub pinned_by: String,
    /// Absent when the replaced entry's tag could not be resolved at the last refresh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_digest: Option<ocx_oci::Digest>,
    /// The document whose entry the pin replaced.
    pub replaced_in: String,
}

/// A value a higher layer overrode.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct ShadowedOut {
    /// TOML inline rendering of the shadowed value.
    pub value: String,
    /// The layer reference or tier name that set the shadowed value.
    #[serde(rename = "set_by")]
    pub from: String,
}

/// One effective configuration key and the layer that decided it.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct KeyOut {
    /// The configuration key, dotted.
    pub key: String,
    /// TOML inline rendering of the value, so the schema stays inside the `ocx_sdkgen` subset: a string value keeps
    /// its quotes (`"notify"`), a boolean or number does not. A `facts[].value` is the raw text.
    pub value: String,
    /// A config-layer reference or a tier name.
    #[serde(rename = "set_by")]
    pub from: String,
    /// Values from lower-ranked layers this key overrode.
    #[serde(rename = "shadowed_values")]
    pub shadowed: Vec<ShadowedOut>,
}

/// One effective fact and its origin.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct FactOut {
    /// The fact name.
    pub name: String,
    /// The fact value.
    pub value: String,
    /// The layer reference that decided the fact.
    #[serde(rename = "set_by")]
    pub from: String,
    /// Lower-ranked sources that also set the fact.
    #[serde(rename = "shadowed_values")]
    pub shadowed: Vec<ShadowedOut>,
}

/// A rule source the configuration names.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct PatchSourceOut {
    /// The rule source reference.
    #[serde(rename = "source")]
    pub reference: String,
    /// The layer reference that names the source.
    #[serde(rename = "set_by")]
    pub from: String,
}

/// A key a chain document set that a host-local setting overrode.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct DroppedPolicyOut {
    /// The overridden config key, e.g. `registries.<name>.signatures`.
    #[serde(rename = "key")]
    pub scope: String,
    /// The layer reference that set the key.
    #[serde(rename = "set_by")]
    pub from: String,
}

/// `ocx config why [KEY]`: where the configuration comes from and which layer decided each key.
///
/// Plain format: the layers, then one `Key | Value | From` row per key. JSON format carries every
/// list, `[]` when empty; `seed`, `root` and `message` are omitted when unset.
#[derive(Serialize, schemars::JsonSchema, Debug, Clone, PartialEq, Eq)]
pub struct ConfigWhyReport {
    /// Which managed tier shape supplies the configuration.
    pub source_kind: ConfigSourceKind,
    /// The managed seed reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<String>,
    /// The chain's root document reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Whether the host moved to a successor; `false` when no chain applies.
    pub moved: bool,
    /// Why the configuration fell back to an earlier tier.
    #[serde(rename = "message", skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// The resolved chain, root first.
    pub config_layers: Vec<ConfigLayerOut>,
    /// Repositories reached by several paths that resolved to one digest.
    #[serde(rename = "deduplicated_repositories")]
    pub deduplicated: Vec<DeduplicatedOut>,
    /// Version pins that replaced another document's digest.
    pub pins: Vec<PinOut>,
    /// Every effective key and the layer that decided it.
    pub keys: Vec<KeyOut>,
    /// Every effective fact and its origin.
    pub facts: Vec<FactOut>,
    /// The rule sources the configuration names.
    pub patch_sources: Vec<PatchSourceOut>,
    /// Keys a chain document set that a host-local setting overrode.
    pub dropped_policies: Vec<DroppedPolicyOut>,
}

impl ConfigWhyReport {
    /// Maps the library's explanation into the report shape; `chain` supplies what only the stored pointer knows.
    pub fn from_explanation(explanation: ocx_config::why::ConfigExplanation, context: WhyContext<'_>) -> Self {
        let layers = |layer: &ocx_config::why::LayerOrigin| ConfigLayerOut {
            reference: layer.reference.clone(),
            manifest_digest: layer.manifest_digest.clone(),
            version: layer.version.clone(),
            verified_by: layer.verified_by.clone(),
            pinned_by: layer.pinned_by.clone(),
            first_path: layer.first_path.clone(),
            unverified_keys: explanation
                .unverified
                .iter()
                .filter(|unverified| unverified.layer == layer.reference)
                .flat_map(|unverified| unverified.keys.iter().cloned())
                .collect(),
        };
        let (deduplicated, pins) = context.chain.map_or_else(Default::default, |state| {
            let repository = |reference: &str| {
                let name = reference.split_once('@').map_or(reference, |(name, _)| name);
                name.rsplit_once(':')
                    .filter(|(_, tag)| !tag.contains('/'))
                    .map_or(name, |(repository, _)| repository)
                    .to_owned()
            };
            let deduplicated = state
                .config_layers
                .iter()
                .filter(|layer| !layer.also_via.is_empty())
                .map(|layer| DeduplicatedOut {
                    repository: repository(&layer.reference),
                    digest: layer.manifest_digest.clone(),
                    paths: std::iter::once(layer.first_path.clone())
                        .chain(layer.also_via.iter().cloned())
                        .collect(),
                })
                .collect();
            let pins = state
                .config_layers
                .iter()
                .filter_map(|layer| {
                    Some(PinOut {
                        repository: repository(&layer.reference),
                        pinned_by: layer.pinned_by.clone()?,
                        replaced_digest: layer.replaced_digest.clone(),
                        replaced_in: layer.replaced_in.clone().unwrap_or_default(),
                    })
                })
                .collect();
            (deduplicated, pins)
        });
        Self {
            source_kind: context.source_kind,
            seed: context.seed,
            root: context.chain.map(|state| state.root.clone()),
            moved: context.chain.is_some_and(|state| state.moved),
            fallback: context.fallback,
            config_layers: explanation.layers.iter().map(layers).collect(),
            deduplicated,
            pins,
            keys: explanation
                .keys
                .into_iter()
                .map(|key| KeyOut {
                    key: key.key,
                    value: key.value,
                    from: key.from,
                    shadowed: key
                        .shadowed
                        .into_iter()
                        .map(|shadowed| ShadowedOut {
                            value: shadowed.value,
                            from: shadowed.from,
                        })
                        .collect(),
                })
                .collect(),
            facts: explanation
                .facts
                .into_iter()
                .map(|fact| FactOut {
                    name: fact.name,
                    value: fact.value,
                    from: fact.from,
                    shadowed: fact
                        .shadowed
                        .into_iter()
                        .map(|shadowed| ShadowedOut {
                            value: shadowed.value,
                            from: shadowed.from,
                        })
                        .collect(),
                })
                .collect(),
            patch_sources: explanation
                .patch_sources
                .into_iter()
                .map(|source| PatchSourceOut {
                    reference: source.reference,
                    from: source.from,
                })
                .collect(),
            dropped_policies: explanation
                .dropped_policies
                .into_iter()
                .map(|dropped| DroppedPolicyOut {
                    scope: dropped.scope,
                    from: dropped.from,
                })
                .collect(),
        }
    }
}

/// What the report needs beyond the explanation: where the configuration came from.
pub struct WhyContext<'a> {
    pub source_kind: ConfigSourceKind,
    pub seed: Option<String>,
    /// The stored chain pointer, when a chain applied.
    pub chain: Option<&'a ocx_config::chain_state::ChainState>,
    pub fallback: Option<String>,
}

impl Printable for ConfigWhyReport {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "ConfigWhyReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        if let Some(reason) = &self.fallback {
            printer.print_hint(&sanitize_for_terminal(&format!("configuration fell back: {reason}")));
        }
        if self.config_layers.is_empty() && self.keys.is_empty() {
            printer.print_hint(
                if matches!(self.source_kind, ConfigSourceKind::None | ConfigSourceKind::Unusable) {
                    "no managed configuration applies"
                } else {
                    "the key is not set by any layer"
                },
            );
            return;
        }
        if !self.config_layers.is_empty() {
            let columns: [Vec<Cell>; 4] = [
                self.config_layers
                    .iter()
                    .map(|l| Cell::from(sanitize_for_terminal(&l.reference)))
                    .collect(),
                self.config_layers
                    .iter()
                    .map(|l| Cell::from(l.manifest_digest.to_string()))
                    .collect(),
                self.config_layers
                    .iter()
                    .map(|l| Cell::from(sanitize_for_terminal(l.version.as_deref().unwrap_or_default())))
                    .collect(),
                self.config_layers
                    .iter()
                    .map(|l| {
                        Cell::from(if l.verified_by.is_empty() {
                            "unverified".to_owned()
                        } else {
                            sanitize_for_terminal(&l.verified_by.join(", "))
                        })
                    })
                    .collect(),
            ];
            printer.print_table(
                &["Layer".into(), "Digest".into(), "Version".into(), "Verified by".into()],
                &columns,
            );
        }
        if !self.keys.is_empty() {
            let columns: [Vec<Cell>; 3] = [
                self.keys
                    .iter()
                    .map(|k| Cell::from(sanitize_for_terminal(&k.key)))
                    .collect(),
                self.keys
                    .iter()
                    .map(|k| Cell::from(sanitize_for_terminal(&k.value)))
                    .collect(),
                self.keys
                    .iter()
                    .map(|k| Cell::from(sanitize_for_terminal(&k.from)))
                    .collect(),
            ];
            printer.print_table(&["Key".into(), "Value".into(), "From".into()], &columns);
        }
        for pin in &self.pins {
            printer.print_hint(&sanitize_for_terminal(&format!(
                "{} is pinned by {}, replacing {} in {}",
                pin.repository,
                pin.pinned_by,
                pin.replaced_digest
                    .as_ref()
                    .map_or_else(|| "an unresolved entry".to_owned(), ToString::to_string),
                pin.replaced_in
            )));
        }
        for diamond in &self.deduplicated {
            printer.print_hint(&sanitize_for_terminal(&format!(
                "{} is reached by {} paths and loaded once",
                diamond.repository,
                diamond.paths.len()
            )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_optionals_are_omitted_and_lists_stay() {
        let report = ConfigWhyReport {
            source_kind: ConfigSourceKind::None,
            seed: None,
            root: None,
            moved: false,
            fallback: None,
            config_layers: Vec::new(),
            deduplicated: Vec::new(),
            pins: Vec::new(),
            keys: Vec::new(),
            facts: Vec::new(),
            patch_sources: Vec::new(),
            dropped_policies: Vec::new(),
        };
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["source_kind"], "none");
        assert_eq!(value["moved"], false);
        for key in ["seed", "root", "message"] {
            assert!(value.get(key).is_none(), "{key} must be omitted");
        }
        assert_eq!(value["config_layers"], serde_json::json!([]));
        assert_eq!(value["dropped_policies"], serde_json::json!([]));
    }

    #[test]
    fn why_report_uses_the_frozen_keys() {
        let shadowed = || {
            vec![ShadowedOut {
                value: "1".into(),
                from: "corp/cfg:1".into(),
            }]
        };
        let report = ConfigWhyReport {
            source_kind: ConfigSourceKind::Unusable,
            seed: None,
            root: None,
            moved: false,
            fallback: Some("a document is missing".into()),
            config_layers: vec![ConfigLayerOut {
                reference: "corp/cfg:1".into(),
                manifest_digest: ocx_oci::Digest::Sha256("a".repeat(64)),
                version: None,
                verified_by: vec!["ci@corp".into()],
                pinned_by: None,
                first_path: Vec::new(),
                unverified_keys: Vec::new(),
            }],
            deduplicated: vec![DeduplicatedOut {
                repository: "corp/cfg".into(),
                digest: ocx_oci::Digest::Sha256("a".repeat(64)),
                paths: Vec::new(),
            }],
            pins: Vec::new(),
            keys: vec![KeyOut {
                key: "k".into(),
                value: "1".into(),
                from: "corp/cfg:1".into(),
                shadowed: shadowed(),
            }],
            facts: vec![FactOut {
                name: "f".into(),
                value: "1".into(),
                from: "corp/cfg:1".into(),
                shadowed: shadowed(),
            }],
            patch_sources: vec![PatchSourceOut {
                reference: "corp/rules:1".into(),
                from: "corp/cfg:1".into(),
            }],
            dropped_policies: vec![DroppedPolicyOut {
                scope: "registries.x.signatures".into(),
                from: "corp/cfg:1".into(),
            }],
        };
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["message"], "a document is missing");
        assert!(value["deduplicated_repositories"].is_array());
        assert_eq!(value["config_layers"][0]["signer_identities"][0], "ci@corp");
        assert_eq!(value["keys"][0]["set_by"], "corp/cfg:1");
        assert_eq!(value["keys"][0]["shadowed_values"][0]["set_by"], "corp/cfg:1");
        assert_eq!(value["facts"][0]["set_by"], "corp/cfg:1");
        assert_eq!(value["facts"][0]["shadowed_values"][0]["value"], "1");
        assert_eq!(value["patch_sources"][0]["source"], "corp/rules:1");
        assert_eq!(value["patch_sources"][0]["set_by"], "corp/cfg:1");
        assert_eq!(value["dropped_policies"][0]["key"], "registries.x.signatures");
        assert_eq!(value["dropped_policies"][0]["set_by"], "corp/cfg:1");
        let text = value.to_string();
        for old in [
            "\"from\"",
            "\"shadowed\"",
            "\"deduplicated\"",
            "\"verified_by\"",
            "\"fallback\"",
            "\"scope\"",
            "\"reference\":\"corp/rules",
        ] {
            assert!(!text.contains(old), "{old} must be gone: {text}");
        }
    }

    #[test]
    fn why_report_renders_values_as_toml_strings() {
        use ocx_config::why::{ConfigExplanation, KeyProvenance, Shadowed};

        let explanation = ConfigExplanation {
            keys: vec![KeyProvenance {
                key: "registry.default".into(),
                value: "\"corp.example\"".into(),
                from: "corp/cfg:1".into(),
                shadowed: vec![Shadowed {
                    value: "\"ocx.sh\"".into(),
                    from: "default".into(),
                }],
            }],
            ..Default::default()
        };
        let report = ConfigWhyReport::from_explanation(
            explanation,
            WhyContext {
                source_kind: ConfigSourceKind::None,
                seed: None,
                chain: None,
                fallback: None,
            },
        );
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["keys"][0]["value"], "\"corp.example\"");
        assert_eq!(value["keys"][0]["shadowed_values"][0]["value"], "\"ocx.sh\"");
        assert!(value.get("root").is_none());
        assert_eq!(value["moved"], false);
        assert_eq!(value["pins"], serde_json::json!([]));
    }

    /// A rule-out row serializes snake_case keys and drops what is unset.
    #[test]
    fn report_types_serialize_snake_case_and_omit_unset() {
        use crate::api::data::patch_why::{ConditionList, DecidingOut, RuleOut, RuleOutcome};

        let rule = RuleOut {
            name: "jdk".into(),
            mode: "strict".into(),
            outcome: RuleOutcome::CannotEvaluate,
            deciding: Some(DecidingOut {
                list: ConditionList::Unless,
                index: 1,
            }),
            mark: None,
            reason: "script failed".into(),
            packages: Vec::new(),
        };
        let value = serde_json::to_value(&rule).unwrap();
        assert_eq!(value["status"], "cannot_evaluate");
        assert_eq!(
            value["deciding_condition"],
            serde_json::json!({"list": "unless", "position": 1})
        );
        assert!(value.get("detail").is_none());
    }
}
