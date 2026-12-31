// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Reads every file of `tests/frozen/` with this build; the README there says why none is edited.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ocx_config::loader::ConfigLoader;
use ocx_project::Found;
use ocx_project::activate::ActivateMode;
use ocx_project::consent::ConsentStamp;
use ocx_project::lock::{LockDigests, lock_path_for};
use ocx_project::use_version::{ActivateKey, activate_key, declared_text, locked_self};
use serde::Deserialize;

const A: &str = "sha256:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a";
const CANARY: &str = "0.7.0-canary+20261224155959";

fn read_use_version(bytes: &[u8], expected: &str) {
    let expected = expected.replace("{A}", A);
    assert_eq!(declared_text(bytes), Found::Value(expected));
}

fn read_self(bytes: &[u8], declared: &str, version: &str, later_fields: &str) {
    let Found::Value(locked) = locked_self(bytes) else {
        panic!("no usable `[self]`: {:?}", locked_self(bytes));
    };
    assert_eq!(locked.declared, declared.replace("{A}", A));
    assert_eq!(locked.version, version);
    assert_eq!(locked.digest.to_string(), A);
    assert_eq!(locked.other, toml::from_str::<toml::Table>(later_fields).unwrap());
}

/// The mode a file names, and the version it names beside it.
fn read_activate(bytes: &[u8], expected: ActivateKey) {
    read_use_version(bytes, "0.8");
    assert_eq!(activate_key(bytes), expected);
}

/// The two digests a stamp may carry name a lock of this directory and its OCX.
fn read_stamp(bytes: &[u8], directory: &Path, digests: bool, later: bool) {
    let stamp: ConsentStamp = serde_json::from_slice(bytes).unwrap();
    assert_eq!(stamp.v, 1);
    assert_eq!(stamp.project_dir, Path::new("/work/app"));
    assert_eq!(stamp.sources.iter().collect::<Vec<_>>(), ["ocx.sh/kitware"]);
    assert_eq!(stamp.stamped_at.to_string(), "2026-12-30T12:00:00Z");
    let expected =
        digests.then(|| LockDigests::of(&std::fs::read(directory.join("self_floating_tag.ocx.lock")).unwrap()));
    assert_eq!(stamp.lock_digest, expected.as_ref().map(|digests| digests.lock.clone()));
    assert_eq!(stamp.self_digest, expected.and_then(|digests| digests.self_digest));
    let text: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(text.get("later_grant").is_some(), later);
}

/// One directory tree and the project file it gives.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tree {
    name: String,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    directories: Vec<String>,
    /// Link to target, both below the root. Made on Unix only; a tree with one is skipped elsewhere.
    #[serde(default)]
    links: BTreeMap<String, String>,
    cwd: String,
    /// `--project`.
    #[serde(default)]
    flag: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    found: Option<String>,
    #[serde(default)]
    fails: bool,
}

async fn read_discovery(bytes: &[u8]) {
    let trees: Vec<Tree> = serde_json::from_slice(bytes).unwrap();
    assert_eq!(trees.len(), 22);
    let env = ocx_env::overrides::lock();
    for tree in trees {
        if !tree.links.is_empty() && !cfg!(unix) {
            continue;
        }
        let temporary = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temporary.path()).unwrap();
        // Nothing above the tree may answer for it.
        std::fs::create_dir(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join(&tree.cwd)).unwrap();
        for directory in &tree.directories {
            std::fs::create_dir_all(root.join(directory)).unwrap();
        }
        for file in &tree.files {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        #[cfg(unix)]
        for (link, target) in &tree.links {
            std::fs::create_dir_all(root.join(link).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(root.join(target), root.join(link)).unwrap();
        }
        let rooted = |text: &str| text.replace("$ROOT", root.to_str().unwrap());

        env.set(&ocx_env::OCX_HOME, rooted("$ROOT/home"));
        let mut given = tree.env.clone();
        for variable in [
            &ocx_env::OCX_PROJECT,
            &ocx_env::OCX_NO_PROJECT,
            &ocx_env::OCX_CEILING_PATH,
        ] {
            match given.remove(variable.name) {
                Some(value) => env.set(variable, rooted(&value)),
                None => env.remove(variable),
            }
        }
        assert!(given.is_empty(), "{}: unknown variable in {given:?}", tree.name);

        let flag = tree.flag.as_deref().map(|flag| PathBuf::from(rooted(flag)));
        let found = ConfigLoader::project_path(Some(&root.join(&tree.cwd)), flag.as_deref()).await;
        if tree.fails {
            assert!(found.is_err(), "{}: {found:?}", tree.name);
            continue;
        }
        let found = found.unwrap_or_else(|error| panic!("{}: {error}", tree.name));
        assert_eq!(found, tree.found.map(|file| root.join(file)), "{}", tree.name);
        // The lock stands beside the file that was found.
        if let Some(file) = found {
            assert_eq!(lock_path_for(&file), file.with_file_name("ocx.lock"), "{}", tree.name);
        }
    }
}

#[tokio::test]
async fn frozen_fixtures_are_read() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/frozen");
    let mut read = 0;
    for entry in std::fs::read_dir(&directory).unwrap() {
        let path = entry.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        match path.file_name().and_then(|name| name.to_str()).unwrap() {
            "README.md" => assert!(!bytes.is_empty()),
            "use_version_floating_tag.ocx.toml" => read_use_version(&bytes, "0.8"),
            "use_version_canary_tag.ocx.toml" => read_use_version(&bytes, CANARY),
            "use_version_digest.ocx.toml" => read_use_version(&bytes, "{A}"),
            "use_version_tag_and_digest.ocx.toml" => read_use_version(&bytes, "0.8.3@{A}"),
            "use_version_above_later_syntax.ocx.toml" => read_use_version(&bytes, "1.4"),
            "use_version_below_toml_1_1.ocx.toml" => read_use_version(&bytes, "0.8"),
            "activate_env.ocx.toml" => read_activate(&bytes, ActivateKey::Known(ActivateMode::Env)),
            "activate_bin.ocx.toml" => read_activate(&bytes, ActivateKey::Known(ActivateMode::Bin)),
            "activate_none.ocx.toml" => read_activate(&bytes, ActivateKey::Known(ActivateMode::None)),
            "activate_later_value.ocx.toml" => read_activate(&bytes, ActivateKey::Unknown("\"shims\"".to_owned())),
            "use_version_later_form.ocx.toml" => read_use_version(&bytes, ">=1.0"),
            "self_later_form.ocx.lock" => read_self(&bytes, ">=1.0", "1.4.0", ""),
            "self_floating_tag.ocx.lock" => read_self(&bytes, "0.8", "0.8.3", ""),
            "self_canary_tag.ocx.lock" => read_self(&bytes, CANARY, CANARY, ""),
            "self_digest.ocx.lock" => read_self(&bytes, "{A}", "0.8.3", ""),
            "self_tag_and_digest.ocx.lock" => read_self(&bytes, "0.8.3@{A}", "0.8.3", ""),
            "self_later_fields.ocx.lock" => read_self(
                &bytes,
                "0.8",
                "0.8.3",
                "released = 2026-12-30T12:00:00Z\n[origin]\nmirrors = [\"a\"]\n",
            ),
            "self_in_a_later_lock_version.ocx.lock" => read_self(&bytes, "1.4", "1.4.0", ""),
            // A pin with a typing error: the text is read, and no lock makes it start another digest.
            "pin_typo_uppercase.ocx.toml" => read_use_version(&bytes, &format!("0.8.3@sha256:{}", "1A".repeat(32))),
            "pin_typo_uppercase.ocx.lock" => assert_eq!(locked_self(&bytes), Found::Malformed),
            "consent_with_digests.json" => read_stamp(&bytes, &directory, true, false),
            "consent_without_digests.json" => read_stamp(&bytes, &directory, false, false),
            "consent_with_a_later_field.json" => read_stamp(&bytes, &directory, true, true),
            "discovery.json" => read_discovery(&bytes).await,
            _ => panic!("no reader for {}; a new fixture gets one here", path.display()),
        }
        read += 1;
    }
    assert_eq!(read, 25, "a fixture is gone from {}", directory.display());
}
