// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The golden SDK driving a fake `ocx` (`crates/ocx_sdkgen/tests/fixtures/fake_ocx.sh`), through the public API only:
//! what a child receives, what a failing call reports and what the formatted client and errors may show. A POSIX `sh`
//! script, so Windows has no leg here.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use std::time::Duration;

use ocx_sdk_consumer::{Error, ExecArgs, Limits, Ocx, PackageCreateArgs, PackagePushArgs, contract};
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

mod removed_env {
    use super::*;

    /// The child's environment, one `NAME=value` per line.
    fn printed(ocx: Ocx) -> Vec<String> {
        let done = ocx
            .with_env("FAKE_MODE", "env")
            .exec(&ExecArgs::new(["anything"]))
            .expect("the fake child exits 0");
        String::from_utf8(done.stdout)
            .expect("utf-8")
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_later_removal_drops_the_callers_own_value_and_a_later_value_comes_back() {
        const OWN: &str = "MY_SETTING";
        let removed = fake().with_env(OWN, "1").without_env(OWN);
        assert!(
            !printed(removed.clone())
                .iter()
                .any(|line| line.starts_with("MY_SETTING="))
        );
        assert!(printed(removed.with_env(OWN, "2")).contains(&"MY_SETTING=2".to_owned()));
    }

    #[test]
    fn an_inherited_variable_is_gone_from_the_child() {
        // The test process has a PATH, and `sh` finds `env` without one: it falls back to a built-in path.
        let has_path = |ocx| printed(ocx).iter().any(|line| line.starts_with("PATH="));
        assert!(has_path(fake()), "the child inherits it by default");
        assert!(!has_path(fake().without_env("PATH")));
    }

    #[test]
    fn debug_names_a_removed_variable_and_drops_the_value_it_had() {
        let shown = format!(
            "{:?}",
            fake().with_secret_env("MY_KEY", "hunter2").without_env("MY_KEY")
        );
        assert!(shown.contains(r#""MY_KEY", "<removed>""#), "{shown}");
        assert!(!shown.contains("hunter2"), "{shown}");
    }
}

mod stderr_handler {
    use std::sync::{Arc, Mutex};

    use super::*;

    type Seen = Arc<Mutex<Vec<(&'static str, String)>>>;

    fn watched(ocx: Ocx) -> (Ocx, Seen) {
        let seen = Seen::default();
        let sink = Arc::clone(&seen);
        let ocx = ocx.with_stderr_handler(move |command, bytes| {
            let text = String::from_utf8_lossy(bytes).into_owned();
            sink.lock().expect("no test panics holding it").push((command, text));
        });
        (ocx, seen)
    }

    #[test]
    fn a_command_that_succeeds_reports_its_warnings() {
        let (ocx, seen) = watched(fake().with_env("FAKE_STDERR", "warning: careful"));
        ocx.package_create(&PackageCreateArgs::new("bundle"))
            .expect("the fake child exits 0");
        assert_eq!(
            *seen.lock().expect("lock"),
            [("package create", "warning: careful".to_owned())]
        );
    }

    #[test]
    fn a_command_that_fails_reports_too() {
        let (ocx, seen) = watched(fake().with_env("FAKE_STDERR", "boom").with_env("FAKE_EXIT", "3"));
        ocx.package_push(&PackagePushArgs::new())
            .expect_err("the fake child exits 3");
        assert_eq!(*seen.lock().expect("lock"), [("package push", "boom".to_owned())]);
    }

    #[test]
    fn a_silent_command_reports_nothing() {
        let (ocx, seen) = watched(fake());
        ocx.package_create(&PackageCreateArgs::new("bundle"))
            .expect("the fake child exits 0");
        assert!(seen.lock().expect("lock").is_empty());
    }

    /// A lost auto trait is a breaking change of the published crate.
    #[test]
    fn the_client_keeps_its_auto_traits() {
        fn check<T: Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}
        check::<Ocx>();
    }
}

mod limits_that_overflow_the_clock {
    use super::*;

    fn unbounded_grace(timeout: Option<Duration>) -> Limits {
        let mut limits = Limits::default();
        limits.cancel_grace = Duration::MAX;
        limits.timeout = timeout;
        limits
    }

    #[test]
    fn a_call_that_times_out_with_a_grace_too_large_for_the_clock_does_not_panic() {
        let directory = tempfile::tempdir().expect("temp dir");
        let started = std::time::Instant::now();
        let result = fake()
            .with_env("FAKE_MODE", "sleep")
            .with_env("FAKE_PID_FILE", directory.path().join("pid"))
            .with_limits(unbounded_grace(Some(Duration::from_millis(300))))
            .exec(&ExecArgs::new(["anything"]));
        // The interrupt ends the idle child, so an unbounded grace still returns at once.
        assert!(matches!(result, Err(Error::TimedOut { .. })), "{result:?}");
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_call_that_finishes_with_a_grace_too_large_for_the_clock_returns_its_output() {
        let done = fake()
            .with_env("FAKE_MODE", "env")
            .with_limits(unbounded_grace(None))
            .exec(&ExecArgs::new(["anything"]));
        assert!(done.is_ok(), "{done:?}");
    }
}

/// The message of each failure says what happened, names the command where there is one and says what to do, in lowercase
/// and without a closing period. The tests pin those facts, never a whole string.
mod error_messages {
    use super::*;

    fn assert_house_style(shown: &str) {
        let first = shown.chars().next().expect("a message");
        assert!(!first.is_uppercase(), "starts lowercase: {shown}");
        assert!(!shown.ends_with('.'), "no trailing period: {shown}");
    }

    fn exited(stderr: &str, status: Option<&str>) -> Error {
        let ocx = fake().with_env("FAKE_STDERR", stderr);
        match status {
            Some(status) => ocx.with_env("FAKE_EXIT", status),
            None => ocx.with_env("FAKE_MODE", "selfkill"),
        }
        .package_push(&PackagePushArgs::new())
        .expect_err("the fake child fails")
    }

    #[test]
    fn a_missing_binary_names_the_lookup_order() {
        let shown = Error::BinaryNotFound.to_string();
        let pin = shown.find("OCX_BINARY_PIN").expect("names the pin");
        assert!(
            shown.find("PATH").expect("names PATH") > pin,
            "the pin comes first: {shown}"
        );
        assert_house_style(&shown);
    }

    #[test]
    fn output_over_the_limit_names_the_stream_and_the_limit() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut limits = Limits::default();
        limits.max_stdout = 4096;
        let failed = fake()
            .with_env("FAKE_MODE", "flood")
            .with_env("FAKE_PID_FILE", directory.path().join("pid"))
            .with_limits(limits)
            .exec(&ExecArgs::new(["anything"]))
            .expect_err("the child floods stdout");
        assert!(
            matches!(
                &failed,
                Error::OutputTooLarge {
                    stream: "stdout",
                    limit: 4096,
                    ..
                }
            ),
            "{failed:?}"
        );
        let shown = failed.to_string();
        assert!(shown.contains("stdout") && shown.contains("4096"), "{shown}");
        assert_house_style(&shown);
    }

    #[test]
    fn a_timeout_names_the_command_and_the_duration() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut limits = Limits::default();
        limits.timeout = Some(Duration::from_millis(300));
        let failed = fake()
            .with_env("FAKE_MODE", "sleep")
            .with_env("FAKE_PID_FILE", directory.path().join("pid"))
            .with_limits(limits)
            .exec(&ExecArgs::new(["anything"]))
            .expect_err("the child outlasts the deadline");
        let shown = failed.to_string();
        assert!(shown.contains("exec") && shown.contains("300ms"), "{shown}");
        assert_house_style(&shown);
    }

    #[test]
    fn an_exit_without_a_document_names_the_command_and_the_status() {
        let failed = exited("the registry said no", Some("3"));
        assert!(
            matches!(
                &failed,
                Error::Exited {
                    command: "package push",
                    ..
                }
            ),
            "{failed:?}"
        );
        let shown = failed.to_string();
        for fact in ["package push", "status 3", "the registry said no"] {
            assert!(shown.contains(fact), "{fact} missing: {shown}");
        }
        assert_house_style(&shown);
    }

    #[test]
    fn a_signal_is_named_as_one() {
        let shown = exited("", None).to_string();
        assert!(shown.contains("package push") && shown.contains("signal"), "{shown}");
        assert_house_style(&shown);
    }

    #[test]
    fn long_stderr_is_cut_in_the_message_and_kept_whole_in_the_field() {
        let stderr = "x".repeat(5000);
        let failed = exited(&stderr, Some("1"));
        let shown = failed.to_string();
        assert!(shown.contains(&"x".repeat(2000)), "the first 2000 bytes are shown");
        assert!(!shown.contains(&"x".repeat(2001)), "no more than 2000 bytes are shown");
        assert!(shown.contains("5000"), "the total length is named: {shown}");
        assert!(shown.len() < 2500, "the message stays bounded: {} bytes", shown.len());
        assert!(
            matches!(&failed, Error::Exited { stderr: kept, .. } if *kept == stderr),
            "the field keeps all"
        );
    }

    #[test]
    fn the_cut_falls_on_a_character_boundary() {
        // Byte 2000 is inside the 1000th two-byte character, so the cut moves back one byte.
        let stderr = format!("a{}", "\u{e9}".repeat(1500));
        let shown = exited(&stderr, Some("1")).to_string();
        assert!(shown.contains(&format!("a{}", "\u{e9}".repeat(999))), "{shown}");
        assert!(!shown.contains(&format!("a{}", "\u{e9}".repeat(1000))), "{shown}");
    }

    #[test]
    fn a_contract_mismatch_names_the_command_the_two_versions_and_the_remedy() {
        let bumped: Vec<_> = contract::COMMANDS
            .iter()
            .map(|(name, version)| (*name, if *name == "package push" { version + 1 } else { *version }))
            .collect();
        let handshake = json!({
            "schema_version": 2,
            "version": "0.7.0",
            "contract": {
                "commands": table(&bumped),
                "reports": table(contract::REPORTS),
                "errors": contract::ERRORS,
            },
        });
        let failed = fake()
            .with_env("FAKE_HANDSHAKE", handshake.to_string())
            .package_push(&PackagePushArgs::new())
            .expect_err("the version differs");
        let expected = contract::command_version("package push");
        assert!(matches!(&failed, Error::ContractMismatch { .. }), "{failed:?}");
        let shown = failed.to_string();
        for fact in [
            "package push".to_owned(),
            expected.to_string(),
            (expected + 1).to_string(),
        ] {
            assert!(shown.contains(&fact), "{fact} missing: {shown}");
        }
        assert!(shown.contains("update ocx or the SDK"), "{shown}");
        assert_house_style(&shown);
    }

    #[test]
    fn an_old_binary_names_its_version_the_first_supported_one_and_the_remedy() {
        let failed = fake()
            .with_env("FAKE_HANDSHAKE", r#"{"schema_version":2,"version":"0.6.0"}"#)
            .package_push(&PackagePushArgs::new())
            .expect_err("the binary predates the contract");
        assert!(matches!(&failed, Error::Unsupported { .. }), "{failed:?}");
        let shown = failed.to_string();
        for fact in ["version", "0.6.0", contract::MINIMUM_OCX, "update ocx"] {
            assert!(shown.contains(fact), "{fact} missing: {shown}");
        }
        assert_house_style(&shown);
    }
}
