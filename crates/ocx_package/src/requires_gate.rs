// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `requires` gate the config loader is handed: a running version against a document's `requires.ocx`.
//!
//! Lives here, not in the binary's crates, so a satellite that links only ecosystem crates answers the same
//! as `ocx` on the same host.

use crate::version_spec::{VersionSpec, parse_candidate};
use ocx_config::document::{GateRefusal, Requires, RequiresGate};

/// Gates a document on the version of the running binary.
pub struct OcxRequiresGate {
    running: String,
}

impl OcxRequiresGate {
    pub fn new(running: &str) -> Self {
        Self {
            running: running.to_owned(),
        }
    }

    /// The vendored workspace version this crate was built at: what a satellite linking `ocx_config` can parse.
    pub fn linked_workspace() -> Self {
        Self::new(env!("CARGO_PKG_VERSION"))
    }
}

impl RequiresGate for OcxRequiresGate {
    fn check(&self, requires: &Requires) -> Result<(), GateRefusal> {
        // An older binary must refuse a requirement kind it cannot evaluate, never skip it.
        if let Some(key) = requires.unknown_keys.first() {
            return Err(GateRefusal::UnknownKey { key: key.clone() });
        }
        let Some(requirement) = requires.ocx.as_deref() else {
            return Ok(());
        };
        let Some(running) = parse_candidate(&self.running) else {
            return Err(GateRefusal::UnparseableRunningVersion {
                running: self.running.clone(),
            });
        };
        let spec = VersionSpec::parse([requirement]).map_err(|_| GateRefusal::InvalidRequirement {
            requirement: requirement.to_owned(),
        })?;
        if spec.admits(&running).admitted {
            Ok(())
        } else {
            Err(GateRefusal::Unmet {
                requirement: requirement.to_owned(),
                running: self.running.clone(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needs(ocx: &str) -> Requires {
        Requires {
            ocx: Some(ocx.to_owned()),
            unknown_keys: vec![],
        }
    }

    #[test]
    fn gate_admits_prerelease_and_development_build_of_the_bound() {
        for running in ["0.7.0-rc1", "0.7.0-dev+20261204120000", "0.7.0", "0.8.1"] {
            assert_eq!(
                OcxRequiresGate::new(running).check(&needs(">=0.7.0")),
                Ok(()),
                "{running}"
            );
        }
    }

    #[test]
    fn gate_uses_version_spec_comparison_not_version_ord() {
        // Version's own ordering would put 0.7.0-rc1 below 0.7.0 and refuse it.
        assert!(OcxRequiresGate::new("0.7.0-rc1").check(&needs(">=0.7.0")).is_ok());
        assert!(matches!(
            OcxRequiresGate::new("0.6.9").check(&needs(">=0.7.0")),
            Err(GateRefusal::Unmet { .. })
        ));
        assert!(matches!(
            OcxRequiresGate::new("0.7.0-rc1").check(&needs("<0.7.0")),
            Err(GateRefusal::Unmet { .. })
        ));
    }

    #[test]
    fn gate_unparseable_running_version_fails_closed() {
        assert_eq!(
            OcxRequiresGate::new("not-a-version").check(&needs(">=0.1.0")),
            Err(GateRefusal::UnparseableRunningVersion {
                running: "not-a-version".into()
            })
        );
    }

    #[test]
    fn gate_unknown_requires_key_refuses() {
        let requires = Requires {
            ocx: None,
            unknown_keys: vec!["grim".into()],
        };
        assert_eq!(
            OcxRequiresGate::new("0.7.0").check(&requires),
            Err(GateRefusal::UnknownKey { key: "grim".into() })
        );
    }

    #[test]
    fn gate_invalid_requirement_refuses_and_empty_requires_passes() {
        assert!(matches!(
            OcxRequiresGate::new("0.7.0").check(&needs(">=")),
            Err(GateRefusal::InvalidRequirement { .. })
        ));
        assert_eq!(OcxRequiresGate::new("0.7.0").check(&Requires::default()), Ok(()));
    }

    // The seam a satellite relies on: `ConfigLoader::load` with the linked-workspace gate, as the mirror calls it.
    mod linked_workspace_seam {
        use ocx_config::chain_state::{ChainLayerState, ChainPaths, ChainState, write_document, write_pointer};
        use ocx_config::loader::{ConfigInputs, ConfigLoader};
        use ocx_oci::digest::Algorithm;

        use super::super::OcxRequiresGate;

        const SEED: &str = "registry.test/ocx/config:1";

        /// Loads a one-layer stored chain whose document carries `requires` and a default registry; returns that registry.
        async fn chain_default_registry(requires_ocx: &str) -> Option<String> {
            let env = ocx_env::overrides::lock();
            let home = tempfile::TempDir::new().unwrap();
            env.set(&ocx_env::OCX_HOME, home.path().to_str().unwrap());
            env.remove(&ocx_env::OCX_CONFIG);
            env.remove(&ocx_env::OCX_NO_CONFIG);
            env.set(&ocx_env::OCX_MANAGED_CONFIG, SEED);
            env.remove(&ocx_env::OCX_MIRRORS);
            env.remove(&ocx_env::OCX_INSECURE_REGISTRIES);
            env.set(
                &ocx_env::__OCX_TESTING_SYSTEM_CONFIG,
                "/nonexistent/ocx-test-system/config.toml",
            );

            let reference = "registry.test/ocx/root:1";
            let document =
                format!("requires = {{ ocx = \"{requires_ocx}\" }}\n[registry]\ndefault = \"chain.example\"\n");
            let paths = ChainPaths::for_home(home.path());
            let config_digest = Algorithm::Sha256.hash(document.as_bytes());
            write_document(&paths, &config_digest, document.as_bytes()).unwrap();
            let layer = ChainLayerState {
                reference: reference.to_owned(),
                manifest_digest: Algorithm::Sha256.hash(reference.as_bytes()),
                config_digest,
                version: None,
                verified_by: Some(vec!["ci@corp.example".to_owned()]),
                first_path: vec![reference.to_owned()],
                pinned_by: None,
                pin_entry: None,
                replaced_digest: None,
                replaced_in: None,
                also_via: Vec::new(),
                pinned_path: false,
            };
            let state = ChainState {
                format: ChainState::FORMAT,
                written_by: "0.7.0".to_owned(),
                resolved_at: "2026-12-04T10:00:00Z".to_owned(),
                seed: SEED.to_owned(),
                seed_digest: None,
                root: reference.to_owned(),
                root_version: None,
                moved: false,
                seed_config_digest: None,
                config_layers: vec![layer],
            };
            write_pointer(&paths, &state).unwrap();

            let gate = OcxRequiresGate::linked_workspace();
            let config = ConfigLoader::load(ConfigInputs {
                explicit_path: None,
                explicit_project_path: None,
                cwd: None,
                received_config_list: None,
                requires_gate: &gate,
            })
            .await
            .expect("load succeeds");
            config.registry.and_then(|registry| registry.default)
        }

        #[tokio::test]
        async fn linked_workspace_gate_admits_a_chain_requiring_the_workspace_version() {
            let requirement = format!(">={}", env!("CARGO_PKG_VERSION"));
            assert_eq!(
                chain_default_registry(&requirement).await.as_deref(),
                Some("chain.example")
            );
        }

        #[tokio::test]
        async fn linked_workspace_gate_refuses_a_chain_requiring_a_future_version() {
            assert_eq!(chain_default_registry(">=99.0.0").await, None);
        }
    }
}
