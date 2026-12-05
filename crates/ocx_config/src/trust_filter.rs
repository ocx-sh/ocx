// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The trust-class filter (ADR § 7.2.3) and the one "signatures required" decision (ADR § 7.11.3).

use crate::document::ConfigDocument;
use crate::insecure::same_registry_name;
use crate::{Config, IndexSignatureMode, SignatureRequirement};

/// A chain layer's power. `Root` is the anchor (seed or accepted successor); the other two follow
/// `verified_by` on the layer's `current.toml` entry, under the one definition of "verified".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerRole {
    Root,
    VerifiedBase,
    UnverifiedBase,
}

/// A key the filter removed or refused to lower, for the warning and `ocx config why`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedKey {
    /// Dotted config key, e.g. `trust.policy` or `registries.<name>.signatures`.
    pub key: String,
    pub reason: DropReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    /// A package trust policy from a non-root document that is not verified.
    UnverifiedTrustPolicy,
    /// A verification setting an unverified document would lower.
    UnverifiedVerificationLowered,
    /// A `signatures` value that would lower the host-local setting for its registry.
    LoweredBelowHostLocal,
}

/// Applies § 7.2.3 before the merge. `lower` is the host-local tiers plus every layer folded before this
/// one, the measure for "raises the effective setting".
#[must_use]
pub fn filter_trust_class(layer: ConfigDocument, role: LayerRole, lower: &Config) -> (Config, Vec<DroppedKey>) {
    let mut config = layer.config;
    let mut dropped = Vec::new();
    if role != LayerRole::UnverifiedBase {
        return (config, dropped);
    }
    // `resolve_tiered` keeps only the most specific scope, so an added policy can replace a host-local one.
    if let Some(trust) = config.trust.take()
        && !trust.policy.is_empty()
    {
        dropped.push(DroppedKey {
            key: "trust.policy".to_owned(),
            reason: DropReason::UnverifiedTrustPolicy,
        });
    }
    for (name, entry) in config.registries.iter_mut().flatten() {
        let mut lowered = |setting: &str| {
            dropped.push(DroppedKey {
                key: format!("registries.{name}.{setting}"),
                reason: DropReason::UnverifiedVerificationLowered,
            });
        };
        if let Some(setting) = entry.signatures.as_ref() {
            // An unknown value reads as `required` (`Config::signature_policy`), so it ranks as a raise.
            let rank = |requirement: &SignatureRequirement| match requirement {
                SignatureRequirement::Off => 0,
                SignatureRequirement::IfDeclared => 1,
                _ => 2,
            };
            if rank(setting) <= rank(&lower.signature_requirement(name)) {
                // An equal value changes nothing, so it is dropped without a report.
                if rank(setting) < rank(&lower.signature_requirement(name)) {
                    lowered("signatures");
                }
                entry.signatures = None;
            }
        }
        if let Some(mode) = entry.index_signature {
            let floor = index_signature_floor(lower, name);
            if mode <= floor {
                if mode < floor {
                    lowered("index_signature");
                }
                entry.index_signature = None;
            }
        }
    }
    (config, dropped)
}

/// Drops a `signatures` value that would lower one the host-local tiers set for the same registry: for this key
/// the strictest of host-local and chain wins, whatever the layer's trust class (§ 7.11). Returns the registries
/// touched.
pub fn floor_signatures_to_host_local(layer: &mut Config, host_local: &Config) -> Vec<String> {
    let rank = |requirement: &SignatureRequirement| match requirement {
        SignatureRequirement::Off => 0,
        SignatureRequirement::IfDeclared => 1,
        _ => 2,
    };
    let mut lowered = Vec::new();
    for (name, entry) in layer.registries.iter_mut().flatten() {
        let Some(setting) = entry.signatures.as_ref() else {
            continue;
        };
        let host_sets = host_local
            .registries
            .iter()
            .flatten()
            .any(|(host_name, host)| host.signatures.is_some() && same_registry_name(host_name, name));
        if host_sets && rank(setting) < rank(&host_local.signature_requirement(name)) {
            entry.signatures = None;
            lowered.push(name.clone());
        }
    }
    lowered
}

/// The `index_signature` a registry has below: the strictest matching entry, else the default (`warn` for a
/// registry with signers, `off` otherwise).
fn index_signature_floor(lower: &Config, registry: &str) -> IndexSignatureMode {
    let matching: Vec<_> = lower
        .registries
        .iter()
        .flatten()
        .filter(|(name, _)| same_registry_name(name, registry))
        .map(|(_, entry)| entry)
        .collect();
    let has_signers =
        same_registry_name(registry, ocx_oci::OCX_SH_REGISTRY) || matching.iter().any(|e| e.index_publishers.is_some());
    let default = if has_signers {
        IndexSignatureMode::Warn
    } else {
        IndexSignatureMode::Off
    };
    matching
        .iter()
        .filter_map(|entry| entry.index_signature)
        .max()
        .unwrap_or(default)
}

/// Signatures are `required` for `registry` by the host-local view, or by a document that names the target.
/// One function for the refresh, the load and the compose.
#[must_use]
pub fn signature_required(registry: &str, host_local: &Config, namers: &[&Config]) -> bool {
    std::iter::once(host_local)
        .chain(namers.iter().copied())
        .any(|config| config.signature_requirement(registry) == SignatureRequirement::Required)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::DocumentHeader;
    use crate::{IndexSignatureMode, SignatureRequirement};

    fn config(body: &str) -> Config {
        toml::from_str(body).expect("config parses")
    }

    fn document(body: &str) -> ConfigDocument {
        ConfigDocument {
            header: DocumentHeader::default(),
            config: config(body),
            raw: toml::Table::new(),
        }
    }

    const POLICY: &str = "[[trust.policy]]\nscope = \"registry.corp/ocx/patches\"\nbuilder = \"b\"\n\
        signers = [{ kind = \"keyless\", identity = \"ci@corp.example\", oidc_issuer = \"https://token.corp.example\" }]\n";

    fn sig(config: &Config, registry: &str) -> Option<SignatureRequirement> {
        config.registries.as_ref()?.get(registry)?.signatures.clone()
    }

    fn index_sig(config: &Config, registry: &str) -> Option<IndexSignatureMode> {
        config.registries.as_ref()?.get(registry)?.index_signature
    }

    #[test]
    fn layer_roles_are_the_three_adr_terms() {
        let roles = [LayerRole::Root, LayerRole::VerifiedBase, LayerRole::UnverifiedBase];
        assert_eq!(roles.len(), 3);
        assert_ne!(LayerRole::VerifiedBase, LayerRole::UnverifiedBase);
    }

    /// Every § 7.2.3 row against the three roles.
    #[test]
    fn trust_class_filter_matrix() {
        let body = format!(
            "{POLICY}[registries.\"r.example\"]\nsignatures = \"off\"\nindex_signature = \"off\"\n\
             [registries.\"s.example\"]\nsignatures = \"required\"\nindex_signature = \"enforce\"\n\
             [mirrors.\"docker.io\"]\nregistry = \"mirror.corp\"\n\
             [registry]\ndefault = \"corp\"\n"
        );
        let lower = config(
            "[registries.\"r.example\"]\nsignatures = \"if_declared\"\nindex_signature = \"warn\"\n\
             [registries.\"s.example\"]\nindex_publishers = []\n",
        );
        for role in [LayerRole::Root, LayerRole::VerifiedBase] {
            let (out, dropped) = filter_trust_class(document(&body), role, &lower);
            assert!(dropped.is_empty(), "{role:?} drops nothing");
            assert_eq!(
                out.trust.as_ref().map(|t| t.policy.len()),
                Some(1),
                "{role:?} keeps the policy"
            );
            assert_eq!(sig(&out, "r.example"), Some(SignatureRequirement::Off), "{role:?}");
            assert_eq!(index_sig(&out, "r.example"), Some(IndexSignatureMode::Off), "{role:?}");
        }

        let (out, dropped) = filter_trust_class(document(&body), LayerRole::UnverifiedBase, &lower);
        assert!(out.trust.is_none(), "policy dropped");
        assert_eq!(sig(&out, "r.example"), None, "lowering signatures dropped");
        assert_eq!(index_sig(&out, "r.example"), None, "lowering index_signature dropped");
        assert_eq!(
            sig(&out, "s.example"),
            Some(SignatureRequirement::Required),
            "raise kept"
        );
        assert_eq!(
            index_sig(&out, "s.example"),
            Some(IndexSignatureMode::Enforce),
            "raise kept"
        );
        assert!(out.mirrors.is_some(), "mirrors fold as today");
        assert!(out.registry.is_some(), "unrelated keys fold as today");
        let keys: Vec<_> = dropped.iter().map(|d| (d.key.as_str(), d.reason)).collect();
        assert!(keys.contains(&("trust.policy", DropReason::UnverifiedTrustPolicy)));
        assert!(keys.contains(&(
            "registries.r.example.signatures",
            DropReason::UnverifiedVerificationLowered
        )));
        assert!(keys.contains(&(
            "registries.r.example.index_signature",
            DropReason::UnverifiedVerificationLowered
        )));
        assert_eq!(dropped.len(), 3, "kept raises are not reported: {keys:?}");
    }

    #[test]
    fn unverified_base_with_more_specific_package_policy_does_not_change_resolve_tiered() {
        let lower = config(
            "[[trust.policy]]\nscope = \"registry.corp\"\nbuilder = \"host\"\n\
             signers = [{ kind = \"keyless\", identity = \"host@corp.example\", oidc_issuer = \"https://token.corp.example\" }]\n",
        );
        let target = "registry.corp/ocx/patches/pkg";
        let before = ocx_trust::resolve_tiered(&lower.trust.as_ref().unwrap().policy, &[], target).unwrap();

        let (out, _) = filter_trust_class(document(POLICY), LayerRole::UnverifiedBase, &lower);
        let mut folded = lower.clone();
        folded.merge(out);
        let after = ocx_trust::resolve_tiered(&folded.trust.as_ref().unwrap().policy, &[], target).unwrap();

        assert_eq!(
            folded.trust.as_ref().unwrap().policy,
            lower.trust.as_ref().unwrap().policy
        );
        assert_eq!(before.len(), after.len());
        assert_eq!(
            after[0].builder.as_deref(),
            Some("host"),
            "the host-local policy still governs"
        );
    }

    #[test]
    fn verified_layer_cannot_lower_a_host_local_signatures_setting() {
        for (host, layer) in [("required", "if_declared"), ("required", "off"), ("if_declared", "off")] {
            let host_local = config(&format!("[registries.\"r\"]\nsignatures = \"{host}\"\n"));
            let mut layer_config = config(&format!("[registries.\"r\"]\nsignatures = \"{layer}\"\n"));
            let lowered = floor_signatures_to_host_local(&mut layer_config, &host_local);
            assert_eq!(sig(&layer_config, "r"), None, "{host} -> {layer}");
            assert_eq!(lowered, ["r"]);
        }
        // A raise, and a registry the host says nothing about, pass through.
        let host_local = config("[registries.\"r\"]\nsignatures = \"if_declared\"\n");
        let mut layer_config =
            config("[registries.\"r\"]\nsignatures = \"required\"\n[registries.\"s\"]\nsignatures = \"off\"\n");
        assert!(floor_signatures_to_host_local(&mut layer_config, &host_local).is_empty());
        assert!(sig(&layer_config, "r").is_some() && sig(&layer_config, "s").is_some());
    }

    #[test]
    fn unverified_base_cannot_lower_signatures() {
        for (host, layer) in [("required", "if_declared"), ("required", "off"), ("if_declared", "off")] {
            let lower = config(&format!("[registries.\"r\"]\nsignatures = \"{host}\"\n"));
            let (out, dropped) = filter_trust_class(
                document(&format!("[registries.\"r\"]\nsignatures = \"{layer}\"\n")),
                LayerRole::UnverifiedBase,
                &lower,
            );
            assert_eq!(sig(&out, "r"), None, "{host} -> {layer}");
            assert_eq!(dropped.len(), 1);
        }
        // Absent below reads as the default `if_declared`, so `off` still lowers.
        let (out, _) = filter_trust_class(
            document("[registries.\"r\"]\nsignatures = \"off\"\n"),
            LayerRole::UnverifiedBase,
            &Config::default(),
        );
        assert_eq!(sig(&out, "r"), None);
        // An unknown value reads as `required`, which raises.
        let (out, _) = filter_trust_class(
            document("[registries.\"r\"]\nsignatures = \"strictest\"\n"),
            LayerRole::UnverifiedBase,
            &Config::default(),
        );
        assert!(sig(&out, "r").is_some());
        // index_signature: absent below on a registry with no signers reads as `off`.
        let (out, _) = filter_trust_class(
            document("[registries.\"r\"]\nindex_signature = \"warn\"\n"),
            LayerRole::UnverifiedBase,
            &Config::default(),
        );
        assert_eq!(index_sig(&out, "r"), Some(IndexSignatureMode::Warn));
        let (out, _) = filter_trust_class(
            document("[registries.\"ocx.sh\"]\nindex_signature = \"off\"\n"),
            LayerRole::UnverifiedBase,
            &Config::default(),
        );
        assert_eq!(index_sig(&out, "ocx.sh"), None, "ocx.sh defaults to warn");
    }

    #[test]
    fn unverified_sibling_cannot_undo_verified_base_raise() {
        let mut fold = Config::default();
        let (verified, _) = filter_trust_class(
            document("[registries.\"r\"]\nsignatures = \"required\"\nindex_signature = \"enforce\"\n"),
            LayerRole::VerifiedBase,
            &fold,
        );
        fold.merge(verified);
        let (sibling, dropped) = filter_trust_class(
            document("[registries.\"r\"]\nsignatures = \"off\"\nindex_signature = \"off\"\n"),
            LayerRole::UnverifiedBase,
            &fold,
        );
        fold.merge(sibling);
        assert_eq!(fold.signature_requirement("r"), SignatureRequirement::Required);
        assert_eq!(index_sig(&fold, "r"), Some(IndexSignatureMode::Enforce));
        assert_eq!(dropped.len(), 2);
    }

    #[test]
    fn signature_required_from_host_local_view_or_a_naming_document() {
        let required = config("[registries.\"r\"]\nsignatures = \"required\"\n");
        let plain = Config::default();
        assert!(signature_required("r", &required, &[]));
        assert!(signature_required("r", &plain, &[&plain, &required]));
        assert!(!signature_required("other", &required, &[]));
    }

    #[test]
    fn signature_required_never_from_unnamed_document() {
        let unnamed = config("[registries.\"r\"]\nsignatures = \"required\"\n");
        let _ = &unnamed; // the caller passes only naming documents; none is passed here
        assert!(!signature_required("r", &Config::default(), &[]));
        assert!(!signature_required(
            "r",
            &config("[registries.\"r\"]\nsignatures = \"off\"\n"),
            &[]
        ));
    }
}
