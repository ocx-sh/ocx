// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! A state file with the keys an earlier build wrote is never read as an alias, and the next write rebuilds it.
//!
//! The pause file shipped in 0.6.8. The chain pointer is new in 0.7.0: only a development build can have
//! left an old-key one, and it reads as torn (a refresh rewrites it) rather than as absent.

use ocx_config::chain_state::{ChainPaths, ChainState, ChainUnusable, read_chain, read_pointer, write_pointer};
use ocx_config::managed_config::{ManagedConfigPaths, ManagedConfigPause, read_pause, write_pause};

const DEV_BUILD_POINTER: &str = r#"format = 1
written_by = "0.7.0-dev"
resolved_at = "2026-12-04T10:00:00Z"
seed = "registry.corp/ocx/config:1"
root = "registry.corp/ocx/config:1"
moved = false

[[config_layer]]
reference = "registry.corp/ocx/config-v2/org:1"
manifest_digest = "sha256:3333333333333333333333333333333333333333333333333333333333333333"
config_digest = "sha256:4444444444444444444444444444444444444444444444444444444444444444"
verified_by = ["org-ci@corp.example"]
first_path = ["registry.corp/ocx/config-v2/org:1"]
# ocx-chain-end
"#;

fn pointer_with(text: &str) -> (tempfile::TempDir, ChainPaths) {
    let home = tempfile::tempdir().unwrap();
    let paths = ChainPaths::for_home(home.path());
    std::fs::create_dir_all(paths.root()).unwrap();
    std::fs::write(paths.pointer(), text).unwrap();
    (home, paths)
}

#[test]
fn an_old_key_pointer_is_torn_and_the_next_write_rebuilds_it() {
    let (_home, paths) = pointer_with(DEV_BUILD_POINTER);
    assert_eq!(read_chain(&paths).err(), Some(ChainUnusable::PointerTorn));

    let state = ChainState {
        format: ChainState::FORMAT,
        written_by: "0.7.0".to_owned(),
        resolved_at: "2026-12-05T10:00:00Z".to_owned(),
        seed: "registry.corp/ocx/config:1".to_owned(),
        seed_digest: None,
        root: "registry.corp/ocx/config:1".to_owned(),
        root_version: None,
        moved: false,
        seed_config_digest: None,
        config_layers: Vec::new(),
    };
    write_pointer(&paths, &state).unwrap();

    assert_eq!(read_pointer(&paths).unwrap(), Some(state));
    let text = std::fs::read_to_string(paths.pointer()).unwrap();
    assert!(
        text.contains("schema_version"),
        "the rebuilt pointer uses the final keys: {text}"
    );
}

#[test]
fn a_future_schema_version_is_no_chain() {
    let (_home, paths) = pointer_with("schema_version = 99\nsomething_new = [1, 2]\n# ocx-chain-end\n");
    assert!(read_chain(&paths).unwrap().is_none());
}

#[tokio::test]
async fn an_old_key_pause_file_reads_as_absent() {
    let home = tempfile::tempdir().unwrap();
    let paths = ManagedConfigPaths::new(home.path());
    std::fs::create_dir_all(paths.dir()).unwrap();
    let until = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    std::fs::write(paths.pause_file(), format!(r#"{{"paused_until":"{until}"}}"#)).unwrap();
    assert!(read_pause(&paths).await.is_none());

    let pause = ManagedConfigPause::for_duration(std::time::Duration::from_secs(3600), None);
    write_pause(&paths, &pause).await.unwrap();
    assert!(read_pause(&paths).await.is_some(), "the next write rebuilds the file");
}

#[tokio::test]
async fn a_written_pause_has_the_final_keys_in_whole_seconds() {
    let home = tempfile::tempdir().unwrap();
    let paths = ManagedConfigPaths::new(home.path());
    let pause = ManagedConfigPause::for_duration(std::time::Duration::from_secs(3600), Some("v".to_string()));
    write_pause(&paths, &pause).await.unwrap();

    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(paths.pause_file()).unwrap()).unwrap();
    let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["pause_ends_at", "pinned_version"]);
    let stamp = value["pause_ends_at"].as_str().unwrap();
    assert!(
        chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%SZ").is_ok() && stamp.len() == 20,
        "not a whole-second UTC stamp: {stamp}"
    );
    assert!(read_pause(&paths).await.is_some());
}
