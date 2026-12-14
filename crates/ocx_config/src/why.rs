// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx config why`: where each effective key came from (ADR § 7.14).
//!
//! Reads the raw TOML each tier and chain layer wrote, in load order, so every key (including the
//! structured tables the typed `Config` does not serialise) names the source that set it.

use crate::chain_state::LoadedChain;
use crate::loader::LoadedConfig;
use crate::patch::{IgnoredPatchStatement, patch_world};
use crate::trust_filter::DroppedKey;

/// Header keys of a chain document: structure, not settings.
const HEADER_KEYS: [&str; 3] = ["requires", "extends", "successor"];

/// Key-name fragments whose values are never printed.
const SECRET_FRAGMENTS: [&str; 5] = ["header", "password", "token", "secret", "authorization"];

const REDACTED: &str = "\"<redacted>\"";

/// One value a higher source overrode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shadowed {
    /// TOML inline rendering.
    pub value: String,
    pub from: String,
}

/// Where one value was set, and the lower sources that also set it, nearest first.
///
/// A list (`trust.policy`, `patches.sources`) appends across sources, so its `shadowed` entries are
/// contributions, not overridden values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyProvenance {
    pub key: String,
    /// TOML inline rendering; `"<redacted>"` for a secret.
    pub value: String,
    pub from: String,
    pub shadowed: Vec<Shadowed>,
}

/// An effective fact and the source that set it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactOrigin {
    pub name: String,
    pub value: String,
    pub from: String,
    /// A system tier set it, so no other tier may override it.
    pub locked: bool,
    /// The other sources that set the fact and lost.
    pub shadowed: Vec<Shadowed>,
}

/// A rule source and the nearest source that names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchSourceOrigin {
    pub reference: String,
    pub from: String,
}

/// Keys an unverified chain layer sets, which no signature covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnverifiedKeys {
    pub layer: String,
    pub keys: Vec<String>,
}

/// A layer whose digest a pin fixed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerPin {
    /// `registry/repository` of the layer.
    pub repository: String,
    pub pinned_by: String,
    pub digest: ocx_oci::Digest,
}

/// A key a layer set that a host-local tier overrode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedPolicy {
    /// The overridden config key, e.g. `registries.<name>.signatures`.
    pub scope: String,
    /// The layer reference that set it.
    pub from: String,
}

/// One chain document, as the pointer recorded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerOrigin {
    pub reference: String,
    pub manifest_digest: ocx_oci::Digest,
    pub version: Option<String>,
    pub verified_by: Vec<String>,
    pub pinned_by: Option<String>,
    pub first_path: Vec<String>,
}

/// Layers, per-key provenance, facts, patch sources, dropped policies, unverified keys and pins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigExplanation {
    /// Chain documents in load order; empty unless `key` is `None`.
    pub layers: Vec<LayerOrigin>,
    pub keys: Vec<KeyProvenance>,
    pub facts: Vec<FactOrigin>,
    pub patch_sources: Vec<PatchSourceOrigin>,
    /// Patch statements of the world the host did not choose, nearest tier first.
    pub ignored_patch_statements: Vec<IgnoredPatchStatement>,
    pub dropped_policies: Vec<DroppedPolicy>,
    pub unverified: Vec<UnverifiedKeys>,
    pub pins: Vec<LayerPin>,
}

/// One source of settings: a tier or a chain layer.
struct Source<'a> {
    from: String,
    raw: std::borrow::Cow<'a, toml::Table>,
    /// Keys a host-local tier overrode; they never took effect.
    dropped: &'a [DroppedKey],
}

impl Source<'_> {
    fn sets_fact(&self, name: &str) -> bool {
        self.raw
            .get("facts")
            .and_then(toml::Value::as_table)
            .is_some_and(|facts| facts.contains_key(name))
    }

    fn names_patch_source(&self, reference: &str) -> bool {
        self.raw
            .get("patches")
            .and_then(|patches| patches.get("sources"))
            .and_then(toml::Value::as_array)
            .is_some_and(|sources| sources.iter().any(|source| source.as_str() == Some(reference)))
    }

    /// Dotted leaf keys and TOML inline values, header keys and dropped keys left out.
    fn settings(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        flatten("", &self.raw, &mut out);
        out.retain(|(key, _)| {
            !HEADER_KEYS.contains(&key.split('.').next().unwrap_or_default())
                && !self
                    .dropped
                    .iter()
                    .any(|d| key == &d.key || key.strip_prefix(d.key.as_str()).is_some_and(|r| r.starts_with('.')))
        });
        out
    }
}

/// A key or fact name that says its value is a credential.
fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SECRET_FRAGMENTS.iter().any(|fragment| lower.contains(fragment))
}

/// Tables recurse into dotted keys; scalars and arrays are leaves.
fn flatten(prefix: &str, table: &toml::Table, out: &mut Vec<(String, String)>) {
    for (name, value) in table {
        let key = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        match value {
            toml::Value::Table(inner) => flatten(&key, inner, out),
            leaf => {
                let shown = if is_secret_name(&key) {
                    REDACTED.to_owned()
                } else {
                    redact_url(leaf)
                };
                out.push((key, shown));
            }
        }
    }
}

/// Renders a value with every URL in it stripped of userinfo, query and fragment, which carry
/// credentials under a non-secret key. Reaches into arrays and inline tables.
fn redact_url(leaf: &toml::Value) -> String {
    redact_value(leaf).to_string()
}

fn redact_value(value: &toml::Value) -> toml::Value {
    match value {
        toml::Value::String(text) => toml::Value::String(redact_text(text)),
        toml::Value::Array(items) => toml::Value::Array(items.iter().map(redact_value).collect()),
        toml::Value::Table(table) => {
            toml::Value::Table(table.iter().map(|(k, v)| (k.clone(), redact_value(v))).collect())
        }
        other => other.clone(),
    }
}

/// Punctuation that follows a URL in prose; a candidate is shortened from the end only by these.
const TRAILING_PROSE: &[char] = &['.', ',', ';', ':', '!', '?', '"', '\'', ')', ']', '}', '>', '`'];

/// Text that is one URL, or prose some of which are URLs (a fact value is free text).
///
/// Fails closed: a `://` whose candidate parses in no tried form is masked, never printed.
/// Nothing marks where a URL ends in prose, so these stay visible: text after a space inside a
/// URL that follows other text, a scheme-less `user:token@host/path`, a prefix glued to the
/// scheme (`token@https://h`), and a token in a URL path.
fn redact_text(text: &str) -> String {
    // A whole value the parser accepts as a URL can hold whitespace or omit `//`, which the scan misses.
    let trimmed = text.trim();
    if let Ok(url) = url::Url::parse(trimmed)
        && url.has_host()
    {
        return redact_parsed(trimmed, url);
    }
    // One wrapping pair (`"…"`, `<…>`) hides a whole-value URL from the parse above, and the scan
    // would end it at an inner space.
    if let Some((open, inner, close)) = unwrap_pair(trimmed)
        && let Ok(url) = url::Url::parse(inner)
        && url.has_host()
    {
        return format!("{open}{}{close}", redact_parsed(inner, url));
    }
    scan(text)
}

/// `text` without one matching pair of wrapping characters.
fn unwrap_pair(text: &str) -> Option<(char, &str, char)> {
    let mut chars = text.chars();
    let (open, close) = (chars.next()?, chars.next_back()?);
    matches!(
        (open, close),
        ('"', '"') | ('\'', '\'') | ('`', '`') | ('<', '>') | ('(', ')') | ('[', ']')
    )
    .then(|| (open, chars.as_str(), close))
}

/// Redacts every `://` candidate in `text`, keeping the prose between them.
fn scan(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(sep) = rest.find("://") {
        let scheme_start = rest[..sep]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
            .map_or(0, |i| i + 1);
        let tail = &rest[sep + 3..];
        let end = sep + 3 + tail.find(char::is_whitespace).unwrap_or(tail.len());
        out.push_str(&rest[..scheme_start]);
        out.push_str(&redact_candidate(&rest[scheme_start..end]));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Longest form first, then shortened from the end by prose punctuation only. The candidate
/// runs to whitespace because `(`, `"`, `/` and `[` are legal in a password or an IPv6 host.
fn redact_candidate(candidate: &str) -> String {
    let mut form = candidate;
    loop {
        if let Ok(url) = url::Url::parse(form)
            && url.has_host()
        {
            return redact_parsed(form, url) + &candidate[form.len()..];
        }
        match form.strip_suffix(TRAILING_PROSE) {
            Some(shorter) => form = shorter,
            None => break,
        }
    }
    let scheme = &candidate[..candidate.find("://").map_or(0, |i| i + 3)];
    format!("{scheme}***")
}

/// A parsed URL without userinfo, query or fragment. One that carries none is returned as written.
/// Either way a URL nested in the path gets the same treatment.
fn redact_parsed(written: &str, mut url: url::Url) -> String {
    let redacted = if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        let _ = url.set_username("");
        let _ = url.set_password(None);
        url.set_query(None);
        url.set_fragment(None);
        url.to_string()
    } else {
        written.to_owned()
    };
    match redacted.split_once("://") {
        Some((scheme, after)) => format!("{scheme}://{}", redact_text(after)),
        None => redacted,
    }
}

/// Explains every effective key, or only `key` (a dotted config key, or a section such as `patches`).
/// A key nothing sets gives an empty result.
#[must_use]
pub fn explain(loaded: &LoadedConfig, key: Option<&str>) -> ConfigExplanation {
    let selected =
        |name: &str| key.is_none_or(|k| name == k || name.strip_prefix(k).is_some_and(|r| r.starts_with('.')));
    let sources = sources(loaded);
    let mut explanation = ConfigExplanation::default();

    // `facts.*` and `patches.sources` merge instead of override; they have their own lists.
    let own_list = |name: &str| name.starts_with("facts.") || name == "patches.sources";
    let per_source: Vec<Vec<(String, String)>> = sources.iter().map(Source::settings).collect();
    let mut names: Vec<&String> = per_source
        .iter()
        .flatten()
        .map(|(name, _)| name)
        .filter(|name| selected(name) && !own_list(name))
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        // Highest precedence first: the first hit wins, the rest are shadowed.
        let mut hits = sources.iter().zip(&per_source).rev().filter_map(|(source, settings)| {
            settings
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, value)| (value.clone(), source.from.clone()))
        });
        if let Some((value, from)) = hits.next() {
            let shadowed = hits.map(|(value, from)| Shadowed { value, from }).collect();
            explanation.keys.push(KeyProvenance {
                key: name.clone(),
                value,
                from,
                shadowed,
            });
        }
    }

    if let Some(facts) = loaded.merged.facts.as_ref() {
        for (name, value) in &facts.0 {
            if !selected(&format!("facts.{name}")) {
                continue;
            }
            let secret_fact = is_secret_name(name);
            let locked = facts.is_locked(name);
            let from = if locked {
                crate::ConfigTier::System.to_string()
            } else {
                // Host-local tiers fold above the chain, whatever order `sources` lists them in.
                let host = loaded
                    .overlay_tier_sources
                    .iter()
                    .rev()
                    .chain(loaded.base_tier_sources.iter().rev())
                    .map(tier_source)
                    .find(|source| source.sets_fact(name))
                    .map(|source| source.from);
                host.or_else(|| {
                    sources
                        .iter()
                        .rev()
                        .find(|source| source.sets_fact(name))
                        .map(|source| source.from.clone())
                })
                .unwrap_or_else(|| "compiled-in default".to_owned())
            };
            let shadowed = sources
                .iter()
                .rev()
                .filter(|source| source.from != from)
                .filter_map(|source| {
                    let lost = source.raw.get("facts")?.as_table()?.get(name)?;
                    Some(Shadowed {
                        value: if secret_fact {
                            REDACTED.to_owned()
                        } else {
                            redact_url(lost)
                        },
                        from: source.from.clone(),
                    })
                })
                .collect();
            explanation.facts.push(FactOrigin {
                name: name.clone(),
                value: if secret_fact {
                    REDACTED.to_owned()
                } else {
                    redact_text(value)
                },
                from,
                locked,
                shadowed,
            });
        }
    }

    if selected("patches.sources")
        && let Some(patches) = loaded.merged.patches.as_ref()
    {
        for reference in &patches.sources {
            let from = sources
                .iter()
                .rev()
                .find(|source| source.names_patch_source(reference))
                .map_or_else(|| "compiled-in default".to_owned(), |source| source.from.clone());
            explanation.patch_sources.push(PatchSourceOrigin {
                reference: reference.clone(),
                from,
            });
        }
        explanation.ignored_patch_statements = patch_world(Some(patches), false, None).ignored;
    }

    if let Some(chain) = loaded.chain.as_ref() {
        explanation.unverified = unverified_keys(chain, &selected);
        explanation.dropped_policies = chain
            .layers
            .iter()
            .flat_map(|layer| {
                layer.dropped.iter().map(|dropped| DroppedPolicy {
                    scope: dropped.key.clone(),
                    from: layer.entry.reference.clone(),
                })
            })
            .filter(|dropped| selected(&dropped.scope))
            .collect();
        if key.is_none() {
            explanation.layers = chain
                .layers
                .iter()
                .map(|layer| LayerOrigin {
                    reference: layer.entry.reference.clone(),
                    manifest_digest: layer.entry.manifest_digest.clone(),
                    version: layer.entry.version.clone(),
                    verified_by: layer.entry.verified_by.clone().unwrap_or_default(),
                    pinned_by: layer.entry.pinned_by.clone(),
                    first_path: layer.entry.first_path.clone(),
                })
                .collect();
            explanation.pins = chain
                .layers
                .iter()
                .filter_map(|layer| {
                    Some(LayerPin {
                        repository: repository_of(&layer.entry.reference),
                        pinned_by: layer.entry.pinned_by.clone()?,
                        digest: layer.entry.manifest_digest.clone(),
                    })
                })
                .collect();
        }
    }
    explanation
}

/// Lowest precedence first: the compiled-in default and host tiers, the managed layers (chain documents in
/// load order, or the legacy snapshot payload), then `OCX_CONFIG` and `--config`.
fn sources(loaded: &LoadedConfig) -> Vec<Source<'_>> {
    let mut sources: Vec<Source> = loaded.base_tier_sources.iter().map(tier_source).collect();
    if let Some(chain) = loaded.chain.as_ref() {
        sources.extend(chain.layers.iter().map(|layer| Source {
            from: layer.entry.reference.clone(),
            raw: std::borrow::Cow::Borrowed(&layer.raw),
            dropped: &layer.dropped,
        }));
    } else if loaded.managed_snapshot_state == crate::managed::ManagedSnapshotState::Applied
        && let Some(snapshot) = loaded.managed_config_snapshot.as_ref()
        && let Ok(raw) = toml::from_str::<toml::Table>(&snapshot.config)
    {
        sources.push(Source {
            from: crate::ConfigTier::Managed.to_string(),
            raw: std::borrow::Cow::Owned(raw),
            dropped: &[],
        });
    }
    sources.extend(loaded.overlay_tier_sources.iter().map(tier_source));
    sources
}

fn tier_source(tier: &crate::loader::TierSource) -> Source<'_> {
    Source {
        from: tier.from.clone(),
        raw: std::borrow::Cow::Borrowed(&tier.raw),
        dropped: &[],
    }
}

fn unverified_keys(chain: &LoadedChain, selected: &dyn Fn(&str) -> bool) -> Vec<UnverifiedKeys> {
    chain
        .layers
        .iter()
        .filter(|layer| layer.entry.verified_by.is_none())
        .filter_map(|layer| {
            let source = Source {
                from: layer.entry.reference.clone(),
                raw: std::borrow::Cow::Borrowed(&layer.raw),
                dropped: &layer.dropped,
            };
            let mut keys: Vec<String> = source.settings().into_iter().map(|(name, _)| name).collect();
            keys.retain(|k| selected(k));
            keys.sort();
            (!keys.is_empty()).then(|| UnverifiedKeys {
                layer: layer.entry.reference.clone(),
                keys,
            })
        })
        .collect()
}

fn repository_of(reference: &str) -> String {
    ocx_oci::OciIdentifier::parse_target(reference, ocx_oci::DEFAULT_REGISTRY)
        .map_or_else(|_| reference.to_owned(), |id| id.without_specifiers().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use crate::chain_state::{ChainLayerState, ChainState, LoadedLayer};
    use crate::managed::ManagedSnapshotState;
    use ocx_oci::Digest;

    const HOST: &str = "user config.toml";

    fn digest(c: char) -> Digest {
        Digest::Sha256(c.to_string().repeat(64))
    }

    fn cfg(toml: &str) -> Config {
        toml::from_str(toml).unwrap()
    }

    fn layer(reference: &str, verified: bool, pinned_by: Option<&str>, toml: &str) -> LoadedLayer {
        LoadedLayer {
            entry: ChainLayerState {
                reference: reference.into(),
                manifest_digest: digest('a'),
                config_digest: digest('b'),
                version: None,
                verified_by: verified.then(|| vec!["ci@corp".to_owned()]),
                first_path: vec![reference.into()],
                pinned_by: pinned_by.map(Into::into),
                pin_entry: None,
                replaced_digest: None,
                replaced_in: None,
                also_via: Vec::new(),
            },
            config: cfg(toml),
            raw: toml::from_str(toml).unwrap(),
            dropped: Vec::new(),
        }
    }

    fn loaded(base: &str, layers: Vec<LoadedLayer>, overlay: &str) -> LoadedConfig {
        let mut merged = cfg(base);
        for l in &layers {
            merged.merge(l.config.clone());
        }
        merged.merge(cfg(overlay));
        LoadedConfig {
            merged,
            local_only: Config::default(),
            base: cfg(base),
            overlay: cfg(overlay),
            base_tier_sources: vec![crate::loader::TierSource {
                from: HOST.into(),
                raw: toml::from_str(base).unwrap(),
            }],
            overlay_tier_sources: vec![crate::loader::TierSource {
                from: "--config".into(),
                raw: toml::from_str(overlay).unwrap(),
            }],
            managed_config_snapshot: None,
            resolved_managed_config: None,
            managed_snapshot_state: ManagedSnapshotState::Applied,
            chain: Some(LoadedChain {
                state: ChainState {
                    format: 1,
                    written_by: "0".into(),
                    resolved_at: "t".into(),
                    seed: "r/s:1".into(),
                    seed_digest: None,
                    root: "r/s:1".into(),
                    root_version: None,
                    moved: false,
                    seed_config_digest: None,
                    config_layers: layers.iter().map(|l| l.entry.clone()).collect(),
                },
                layers,
            }),
            chain_unusable: None,
            config_tier_paths: Vec::new(),
            extra_ca_certs_tier: None,
            extra_ca_certs_tier_local: None,
        }
    }

    #[test]
    fn explain_reports_key_origin_and_shadowed_values() {
        let l = loaded(
            "[registry]\ndefault = \"host.example\"\n",
            vec![
                layer("r/org:1", true, None, "[registry]\ndefault = \"org.example\"\n"),
                layer("r/leaf:1", true, None, "[registry]\ndefault = \"leaf.example\"\n"),
            ],
            "",
        );
        let e = explain(&l, Some("registry.default"));
        assert_eq!(e.keys.len(), 1);
        let k = &e.keys[0];
        assert_eq!((k.value.as_str(), k.from.as_str()), ("\"leaf.example\"", "r/leaf:1"));
        let shadowed: Vec<_> = k.shadowed.iter().map(|s| (s.value.as_str(), s.from.as_str())).collect();
        assert_eq!(shadowed, [("\"org.example\"", "r/org:1"), ("\"host.example\"", HOST)]);
    }

    #[test]
    fn explain_names_the_host_tier_for_a_fact_a_chain_layer_also_sets() {
        let l = loaded(
            "[facts]\nsite = \"ber\"\n",
            vec![layer("r/org:1", true, None, "[facts]\nsite = \"muc\"\n")],
            "",
        );
        let e = explain(&l, None);
        assert_eq!(e.facts[0].from, HOST, "host-local facts rank above every chain layer");
    }

    #[test]
    fn explain_lists_facts_sources_and_ignored_statements() {
        let l = loaded(
            "[facts]\nsite = \"ber\"\n",
            vec![layer(
                "r/org:1",
                true,
                None,
                "[facts]\nteam = \"core\"\n[patches]\nsources = [\"r/rules:1\"]\n",
            )],
            "",
        );
        let e = explain(&l, None);
        let facts: Vec<_> = e.facts.iter().map(|f| (f.name.as_str(), f.from.as_str())).collect();
        assert_eq!(facts, [("site", HOST), ("team", "r/org:1")]);
        assert_eq!(
            e.patch_sources,
            [PatchSourceOrigin {
                reference: "r/rules:1".into(),
                from: "r/org:1".into()
            }]
        );
    }

    #[test]
    fn explain_marks_unverified_keys() {
        let l = loaded(
            "",
            vec![layer(
                "r/org:1",
                false,
                None,
                "[registry]\ndefault = \"x\"\n[facts]\na = \"1\"\n",
            )],
            "",
        );
        let e = explain(&l, None);
        assert_eq!(
            e.unverified,
            [UnverifiedKeys {
                layer: "r/org:1".into(),
                keys: vec!["facts.a".into(), "registry.default".into()]
            }]
        );
    }

    #[test]
    fn explain_pins_from_chain_layers() {
        let l = loaded("", vec![layer("r/org:1", true, Some("r/leaf:1"), "")], "");
        let e = explain(&l, None);
        assert_eq!(e.pins.len(), 1);
        assert_eq!(e.pins[0].pinned_by, "r/leaf:1");
        assert!(e.pins[0].repository.ends_with("r/org") || e.pins[0].repository.contains("org"));
        assert!(explain(&l, Some("registry.default")).pins.is_empty());
    }

    #[test]
    fn explain_values_rendered_as_toml_inline_strings() {
        let l = loaded("[patches]\nrequired = false\nregistry = \"a\\\"b\"\n", vec![], "");
        let e = explain(&l, Some("patches"));
        let by: std::collections::BTreeMap<_, _> = e.keys.iter().map(|k| (k.key.as_str(), k.value.as_str())).collect();
        assert_eq!(by["patches.required"], "false");
        assert_eq!(toml::Value::String("a\"b".into()).to_string(), by["patches.registry"]);
    }

    #[test]
    fn explain_unknown_key_is_empty() {
        let l = loaded("[registry]\ndefault = \"x\"\n", vec![], "");
        assert_eq!(explain(&l, Some("nope.nothing")), ConfigExplanation::default());
    }

    #[test]
    fn explain_covers_structured_tables_with_per_layer_origin() {
        let l = loaded(
            "[mirrors.\"a.example\"]\nurl = \"https://m1\"\n[managed]\nsource = \"r/seed:1\"\n",
            vec![layer(
                "r/org:1",
                true,
                None,
                "[mirrors.\"a.example\"]\nurl = \"https://m2\"\n[sigstore.fulcio]\nurl = \"https://f\"\n",
            )],
            "[registries.\"r.example\"]\nindex = \"x\"\n",
        );
        let e = explain(&l, None);
        let by: std::collections::BTreeMap<_, _> = e.keys.iter().map(|k| (k.key.as_str(), k)).collect();
        let mirror = by["mirrors.a.example.url"];
        assert_eq!(
            (mirror.value.as_str(), mirror.from.as_str()),
            ("\"https://m2\"", "r/org:1")
        );
        assert_eq!(mirror.shadowed[0].from, HOST);
        assert_eq!(by["sigstore.fulcio.url"].from, "r/org:1");
        assert_eq!(by["managed.source"].from, HOST);
        assert_eq!(by["registries.r.example.index"].from, "--config");
    }

    #[test]
    fn explain_never_prints_secret_values() {
        let l = loaded("[telemetry.headers]\nAuthorization = \"Bearer hunter2\"\n", vec![], "");
        let e = explain(&l, None);
        assert_eq!(e.keys.len(), 1);
        assert_eq!(e.keys[0].value, REDACTED);
    }

    #[test]
    fn redact_text_strips_urls_glued_to_punctuation() {
        for text in [
            "see https://user:tok@host/p?sig=abc, then retry",
            "(https://user:tok@host/p)",
            "mirror=https://user:tok@host/x",
            "\"https://user:tok@host/x\"",
            "'https://user:tok@host/x'",
            "<https://user:tok@host/x>.",
            "a https://user:tok@host/x?sig=abc; b https://u2:tok@host/y?sig=abc.",
        ] {
            let shown = redact_text(text);
            assert!(
                !shown.contains("tok") && !shown.contains("sig=abc"),
                "leaked: {text} -> {shown}"
            );
            assert!(shown.contains("host"), "host stays: {shown}");
        }
        assert!(redact_text("see https://host/x?sig=abc, ok").starts_with("see https://host/x"));
        assert!(!redact_text("see https://host/x?sig=abc, ok").contains("sig=abc"));
    }

    #[test]
    fn redact_text_hides_credentials_a_url_may_legally_carry() {
        for (text, secret) in [
            ("https://[fd00::1]:4318/v1/logs?api_key=SECRET", "SECRET"),
            ("https://user:pa(ss@host/x", "pa(ss"),
            ("https://user:pa\"ss@host/x", "pa\"ss"),
            ("https://user:pa/ss@host/x", "pa/ss"),
            ("https://user:pa[ss@host/x", "pa[ss"),
            ("https://user:pa]ss@host/x", "pa]ss"),
            ("https://user:pa{ss}@host/x", "pa{ss}"),
            ("https://user:SECRET@[bad/x?t=1", "SECRET"),
            ("https://user:SECRET@[bad/x?t=SECRET2", "SECRET2"),
            ("https://user:SECRET@host/x?t=1 and more", "SECRET"),
            ("endpoint is https://[fd00::1]:4318/v1/logs?api_key=SECRET.", "SECRET"),
            ("see (https://[fd00::1]/p?api_key=SECRET), ok", "SECRET"),
            (
                "https://a.example/x?k=SECRET1 then https://[fd00::1]/y?k=SECRET2",
                "SECRET",
            ),
            ("not a url but ://SECRET trailing", "SECRET"),
            ("not a url but https://SECRET:%zz@:99999999/x", "SECRET"),
            ("a mail ftp://x@/SECRET and https://%zz:SECRET@/x", "SECRET"),
        ] {
            let shown = redact_text(text);
            assert!(!shown.contains(secret), "leaked {secret}: {text} -> {shown}");
        }
    }

    #[test]
    fn redact_text_hides_every_url_in_one_string() {
        let shown = redact_text("see https://u1:SECRET1@h1/p?k=SECRET2 and https://[fd00::1]/q?k=SECRET3 end");
        assert!(!shown.contains("SECRET"), "leaked: {shown}");
        assert!(
            shown.contains("h1/p") && shown.contains("[fd00::1]/q"),
            "hosts stay: {shown}"
        );
    }

    #[test]
    fn redact_text_shows_nothing_from_a_query_or_fragment_of_a_whole_url() {
        let shown =
            redact_text("https://h/x?next=sk://SECRET1&u=https%3A%2F%2Fhooks.example%2FSECRET2#cb=https://h3/SECRET3");
        assert_eq!(shown, "https://h/x");
        assert!(
            !shown.contains("SECRET") && !shown.contains("hooks.example") && !shown.contains("h3"),
            "leaked: {shown}"
        );
    }

    #[test]
    fn redact_text_hides_a_credential_in_a_wrapped_url_with_an_inner_space() {
        for text in [
            "\"https://h/x?a=b c&k=SECRET\"",
            "<https://u:SECRET@h/x y>",
            "'https://h/x?a=b c&k=SECRET'",
            "`https://h/x?a=b c&k=SECRET`",
            "(https://h/x?a=b c&k=SECRET)",
            "[https://h/x?a=b c&k=SECRET]",
            "  \"https://h/x?a=b c&k=SECRET\"  ",
        ] {
            let shown = redact_text(text);
            assert!(!shown.contains("SECRET"), "{text:?} leaked: {shown}");
            assert!(shown.contains("h/x"), "{text:?} lost its host: {shown}");
        }
    }

    #[test]
    fn redact_text_leaves_a_wrapped_value_that_is_not_a_url() {
        for text in ["(see notes)", "\"a b\"", "<x>", "[a:b]"] {
            assert_eq!(redact_text(text), text);
        }
    }

    #[test]
    fn redact_text_prose_before_a_url_with_an_inner_space_is_a_known_limit() {
        // The scan ends the candidate at the space, so the rest of the query is prose it keeps.
        assert_eq!(
            redact_text("see https://h/x?a=b c&k=SECRET"),
            "see https://h/x c&k=SECRET"
        );
    }

    #[test]
    fn redact_text_masks_a_candidate_that_does_not_parse() {
        assert_eq!(redact_text("https://user:tok@[bad/x?t=1"), "https://***");
        assert_eq!(redact_text("see ://SECRET here"), "see ://*** here");
    }

    #[test]
    fn redact_text_hides_a_credential_url_nested_in_a_path() {
        let shown = redact_text("https://host/redirect/https://u:SECRET@other/x");
        assert!(!shown.contains("SECRET"), "leaked: {shown}");
    }

    #[test]
    fn redact_text_leaves_plain_text_and_clean_urls() {
        for text in ["no url here: a, b.", "see https://host/p, then", "(https://host/p/q)"] {
            assert_eq!(redact_text(text), text);
        }
    }

    #[test]
    fn redact_text_hides_a_credential_in_a_whole_value_the_url_parser_accepts() {
        for text in [
            "https://h/v1/logs?a=b c&api_key=SECRET",
            "https://user:my SECRET@h/x",
            "https:/u:SECRET@h/x",
            "https:u:SECRET@h/x",
            "https:\\\\u:SECRET@h/x",
        ] {
            let shown = redact_text(text);
            assert!(!shown.contains("SECRET"), "{text:?} leaked: {shown}");
            assert!(shown.contains("h/"), "{text:?} lost its host: {shown}");
        }
    }

    #[test]
    fn redact_text_still_scans_prose_that_is_not_a_url() {
        let shown = redact_text("see https://u:SECRET@h/x, then retry");
        assert!(!shown.contains("SECRET"), "{shown}");
        assert!(shown.starts_with("see https://h/x"), "{shown}");
    }

    #[test]
    fn redact_text_masks_a_json_style_value_with_a_stray_separator() {
        assert_eq!(redact_text("ftp-ish ://x"), "ftp-ish ://***");
    }

    #[test]
    fn explain_redacts_url_userinfo_and_query() {
        let l = loaded(
            "[mirrors.\"registry.corp\"]\nurl = \"https://user:pw@mirror.example/p?token=abc\"\n",
            vec![],
            "",
        );
        let e = explain(&l, None);
        let value = &e.keys[0].value;
        assert!(!value.contains("pw") && !value.contains("abc"), "leaked: {value}");
        assert!(value.contains("mirror.example/p"), "host and path stay: {value}");
    }

    const CREDENTIAL_URL: &str = "https://user:tok3n@mirror.example/p?sig=abc123#frag9";

    fn assert_clean(shown: &str) {
        for secret in ["user", "tok3n", "abc123", "frag9"] {
            assert!(!shown.contains(secret), "leaked {secret}: {shown}");
        }
        assert!(shown.contains("mirror.example/p"), "host and path stay: {shown}");
    }

    #[test]
    fn explain_redacts_a_url_inside_a_list_value() {
        let l = loaded(
            &format!("[custom]\nurls = [\"{CREDENTIAL_URL}\", \"plain\"]\n"),
            vec![],
            "",
        );
        let e = explain(&l, None);
        assert_clean(&e.keys[0].value);
        assert!(e.keys[0].value.contains("plain"));
    }

    #[test]
    fn explain_redacts_a_url_in_a_fact_and_in_a_shadowed_fact() {
        let l = loaded(
            &format!("[facts]\nendpoint = \"{CREDENTIAL_URL}\"\n"),
            vec![layer(
                "r/org:1",
                false,
                None,
                &format!("[facts]\nendpoint = \"{CREDENTIAL_URL}\"\n"),
            )],
            "",
        );
        let e = explain(&l, None);
        let fact = e.facts.iter().find(|f| f.name == "endpoint").unwrap();
        assert_clean(&fact.value);
        assert!(!fact.shadowed.is_empty(), "the lower source must be listed");
        for lost in &fact.shadowed {
            assert_clean(&lost.value);
        }
    }

    #[test]
    fn explain_drops_the_fragment_of_a_scalar_url() {
        let l = loaded(
            "[mirrors.\"registry.corp\"]\nurl = \"https://mirror.example/p#frag9\"\n",
            vec![],
            "",
        );
        let e = explain(&l, None);
        assert!(!e.keys[0].value.contains("frag9"), "{}", e.keys[0].value);
    }

    #[test]
    fn explain_reports_a_host_overridden_key_and_excludes_it_from_keys() {
        let mut l = layer("r/org:1", false, None, "[registries.r]\nsignatures = \"off\"\n");
        l.dropped.push(DroppedKey {
            key: "registries.r.signatures".into(),
        });
        let e = explain(&loaded("", vec![l], ""), None);
        assert_eq!(
            e.dropped_policies,
            [DroppedPolicy {
                scope: "registries.r.signatures".into(),
                from: "r/org:1".into(),
            }]
        );
        assert!(e.keys.is_empty());
        assert!(e.unverified.is_empty());
    }

    #[test]
    fn explain_lists_chain_layers_in_load_order() {
        let l = loaded(
            "",
            vec![layer("r/org:1", true, None, ""), layer("r/leaf:1", true, None, "")],
            "",
        );
        let e = explain(&l, None);
        let refs: Vec<_> = e.layers.iter().map(|l| l.reference.as_str()).collect();
        assert_eq!(refs, ["r/org:1", "r/leaf:1"]);
        assert_eq!(e.layers[0].verified_by, ["ci@corp"]);
    }

    #[test]
    fn explain_masks_a_fact_whose_name_is_secret_and_its_shadowed_value() {
        let l = loaded(
            "[facts]\napi_token = \"hunter2\"\n",
            vec![layer("r/org:1", false, None, "[facts]\napi_token = \"lower3\"\n")],
            "",
        );
        let e = explain(&l, None);
        let fact = e.facts.iter().find(|f| f.name == "api_token").unwrap();
        assert_eq!(fact.value, REDACTED);
        assert!(!fact.shadowed.is_empty(), "the lower source must be listed");
        for lost in &fact.shadowed {
            assert_eq!(lost.value, REDACTED);
        }
        let json = format!("{e:?}");
        assert!(!json.contains("hunter2") && !json.contains("lower3"), "leaked: {json}");
    }

    #[test]
    fn explain_redacts_a_url_in_an_inline_table_inside_an_array() {
        let l = loaded(
            &format!("[custom]\nentries = [{{ url = \"{CREDENTIAL_URL}\" }}]\n"),
            vec![],
            "",
        );
        let e = explain(&l, None);
        assert_clean(&e.keys[0].value);
    }
}
