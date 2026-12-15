// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The golden SDK driving a fake `ocx` (`crates/ocx_sdkgen/tests/fixtures/fake_ocx.sh`), through the public API only:
//! what a child receives, what a failing call reports and what the formatted client and errors may show. A POSIX `sh`
//! script, so Windows has no leg here.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use ocx_sdk_consumer::{Error, ExecArgs, Ocx, PackagePushArgs, contract};
use serde_json::json;

/// The fake child, found from this crate's manifest directory; under Bazel that is a path below the runfiles root.
fn script() -> PathBuf {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates directory");
    crates.join("ocx_sdkgen/tests/fixtures/fake_ocx.sh")
}

fn table<'a>(entries: &[(&'a str, u32)]) -> BTreeMap<&'a str, u32> {
    entries.iter().copied().collect()
}

/// The answer of a binary at exactly the contract this SDK was generated for.
fn handshake() -> String {
    json!({
        "schema_version": 2,
        "version": "0.7.0",
        "contract": {
            "commands": table(contract::COMMANDS),
            "reports": table(contract::REPORTS),
            "errors": contract::ERRORS,
        },
    })
    .to_string()
}

fn fake() -> Ocx {
    Ocx::new(script())
        .expect("the fake binary exists")
        .with_env("FAKE_HANDSHAKE", handshake())
}

mod secret_env {
    use super::*;

    /// A name `ocx` does not declare secret, so only the mark can hide its value.
    const NAME: &str = "MY_DEPLOY_PASSPHRASE";
    const VALUE: &str = "hunter2-not-for-logs";

    fn printed(ocx: &Ocx) -> String {
        format!("{ocx:?}")
    }

    #[test]
    fn debug_prints_the_name_of_a_secret_and_never_its_value() {
        let ocx = Ocx::new(script())
            .expect("the fake binary exists")
            .with_secret_env(NAME, VALUE)
            .with_env("PLAIN_SETTING", "visible");
        for shown in [printed(&ocx), format!("{ocx:#?}")] {
            assert!(shown.contains(NAME), "{shown}");
            assert!(shown.contains("<redacted>"), "{shown}");
            assert!(!shown.contains(VALUE), "{shown}");
            assert!(shown.contains("visible"), "an unmarked value stays readable: {shown}");
        }
    }

    #[test]
    fn a_later_plain_write_replaces_the_value_and_clears_the_mark() {
        let ocx = Ocx::new(script())
            .expect("the fake binary exists")
            .with_secret_env(NAME, VALUE)
            .with_env(NAME, "now-public");
        let shown = printed(&ocx);
        assert!(shown.contains("now-public"), "{shown}");
        assert!(!shown.contains(VALUE), "the old value is gone: {shown}");
        assert_eq!(shown.matches(NAME).count(), 1, "one entry per name: {shown}");
    }

    #[test]
    fn a_later_secret_write_replaces_the_value_and_sets_the_mark() {
        let ocx = Ocx::new(script())
            .expect("the fake binary exists")
            .with_env(NAME, "was-public")
            .with_secret_env(NAME, VALUE);
        let shown = printed(&ocx);
        assert!(!shown.contains("was-public"), "{shown}");
        assert!(!shown.contains(VALUE), "{shown}");
        assert_eq!(shown.matches(NAME).count(), 1, "one entry per name: {shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }

    #[test]
    fn the_child_receives_the_real_value_of_a_secret() {
        let done = fake()
            .with_env("FAKE_MODE", "env")
            .with_secret_env(NAME, VALUE)
            .exec(&ExecArgs::new(["anything"]))
            .expect("the fake child exits 0");
        let printed = String::from_utf8(done.stdout).expect("utf-8");
        assert!(
            printed.lines().any(|line| line == format!("{NAME}={VALUE}")),
            "{printed}"
        );
    }

    #[test]
    fn the_child_gets_the_last_value_written_under_a_name() {
        let done = fake()
            .with_env("FAKE_MODE", "env")
            .with_env(NAME, "first")
            .with_secret_env(NAME, VALUE)
            .exec(&ExecArgs::new(["anything"]))
            .expect("the fake child exits 0");
        let printed = String::from_utf8(done.stdout).expect("utf-8");
        assert_eq!(printed.matches(&format!("{NAME}=")).count(), 1, "{printed}");
        assert!(printed.contains(&format!("{NAME}={VALUE}")), "{printed}");
    }

    #[test]
    fn a_failed_call_carries_the_value_nowhere() {
        let failed = fake()
            .with_env("FAKE_EXIT", "3")
            .with_secret_env(NAME, VALUE)
            .package_push(&PackagePushArgs::new())
            .expect_err("the fake child exits 3");
        assert!(matches!(failed, Error::Exited { .. }), "{failed:?}");
        for shown in [failed.to_string(), format!("{failed:?}")] {
            assert!(!shown.contains(VALUE), "{shown}");
        }
    }
}
