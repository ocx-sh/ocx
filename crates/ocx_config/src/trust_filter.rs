// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The host-local `signatures` floor and the one "signatures required" decision (ADR § 7.11.3).

use crate::insecure::same_registry_name;
use crate::{Config, SignatureRequirement};

/// A key a chain layer set that the host-local tiers overrode, for the warning and `ocx config why`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedKey {
    /// Dotted config key, e.g. `registries.<name>.signatures`.
    pub key: String,
}

/// Drops a `signatures` value that would lower one the host-local tiers set for the same registry: for this key
/// the strictest of host-local and chain wins, whatever the layer's signature state (§ 7.11). Returns the registries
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
    use crate::SignatureRequirement;

    fn config(body: &str) -> Config {
        toml::from_str(body).expect("config parses")
    }

    fn sig(config: &Config, registry: &str) -> Option<SignatureRequirement> {
        config.registries.as_ref()?.get(registry)?.signatures.clone()
    }

    #[test]
    fn a_chain_layer_cannot_lower_a_host_local_signatures_setting() {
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
