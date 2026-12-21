// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The golden SDK as a dependent crate sees it: only what the crate root exports, built with `new` and the `with_*`
//! setters. If this file compiles, a published SDK's callers can write the same code.

use std::time::Duration;

use ocx_sdk_consumer::env::{self, EnvName, EnvPattern};
use ocx_sdk_consumer::{
    CiChoice, EnvArgs, Error, GlobalOptions, LazyModeChoice, Limits, Ocx, Outcome, PackagePullArgs, VersionArgs,
    contract,
};

#[test]
fn required_arguments_go_into_new_and_optional_ones_into_setters() {
    let args = PackagePullArgs::new(["cmake:3.28", "ninja:1.12"])
        .with_platform("linux/amd64")
        .with_verify(false);
    let same = PackagePullArgs::new(vec!["cmake:3.28".to_owned(), "ninja:1.12".to_owned()])
        .with_verify(false)
        .with_platform("linux/amd64");
    // Setters commute and the value compares: argument structs derive `PartialEq`.
    assert_eq!(args, same);
    assert_ne!(args, PackagePullArgs::new(["cmake:3.28"]));
}

#[test]
fn a_command_without_required_arguments_starts_from_new() {
    assert_eq!(VersionArgs::new(), VersionArgs::default());
    assert_ne!(VersionArgs::new(), VersionArgs::new().with_verbose(true));
}

#[test]
fn a_list_argument_takes_any_iterator_of_strings() {
    let from_array = EnvArgs::new().with_groups(["lint", "test"]).with_env(["CI=1"]);
    let from_vec = EnvArgs::new()
        .with_groups(vec!["lint".to_owned(), "test".to_owned()])
        .with_env(vec!["CI=1".to_owned()]);
    assert_eq!(from_array, from_vec);
    assert_ne!(from_array, EnvArgs::new().with_groups(["lint"]));
}

#[test]
fn global_options_build_the_same_way() {
    let options = GlobalOptions::default().with_offline(true).with_jobs(2);
    assert_ne!(options, GlobalOptions::default());
}

#[test]
fn limits_carry_a_timeout_that_is_set_by_assignment() {
    let mut limits = Limits::default();
    assert_eq!(limits.timeout, None, "no deadline unless the caller sets one");
    limits.timeout = Some(Duration::from_secs(30));
    let ocx = Ocx::new(std::env::current_exe().expect("the test binary path"));
    // A binary that is not `ocx` is still accepted: the handshake runs on the first call, not here.
    assert!(ocx.is_ok_and(|ocx| format!("{:?}", ocx.with_limits(limits)).contains("30")));
}

#[test]
fn environment_names_come_from_constants_and_patterns() {
    let offline: EnvName = env::OCX_OFFLINE;
    assert_eq!(offline.as_str(), "OCX_OFFLINE");
    assert_eq!(offline.to_string(), "OCX_OFFLINE");
    let token: EnvName = env::OCX_AUTH_REGISTRY_TOKEN.fill("docker_io");
    assert_eq!(token.as_str(), "OCX_AUTH_docker_io_TOKEN");
    let pattern: EnvPattern = env::OCX_AUTH_REGISTRY_TOKEN;
    assert_eq!(pattern.pattern(), "OCX_AUTH_{REGISTRY}_TOKEN");
    assert!(env::PUBLIC.iter().any(|variable| variable.name == pattern.pattern()));
}

#[test]
fn the_command_traits_are_readable_constants() {
    assert!(contract::PASSTHROUGH.contains(&"exec"));
    assert!(contract::MUTATING.contains(&"package push"));
    for command in contract::PASSTHROUGH.iter().chain(contract::MUTATING) {
        assert!(
            contract::COMMANDS.iter().any(|(known, _)| known == command),
            "`{command}` is a command of the contract"
        );
    }
}

#[test]
fn a_match_on_error_needs_its_wildcard_and_so_survives_a_new_variant() {
    let error = Error::Cancelled;
    let kind = match error {
        Error::Cancelled => "cancelled",
        Error::TimedOut { .. } => "timed out",
        _ => "other",
    };
    assert_eq!(kind, "cancelled");
}

#[test]
fn a_match_on_outcome_needs_its_wildcard_and_so_survives_a_new_variant() {
    let outcome: Outcome<u8> = Outcome::Success(7);
    let report = match outcome {
        Outcome::Success(report) => Some(report),
        _ => None,
    };
    assert_eq!(report, Some(7));
}

#[test]
fn each_item_has_one_public_path() {
    // Root items at the root, the namespaces under their module; no item is reachable by both.
    let _: fn(&Ocx) -> &std::path::Path = Ocx::binary;
    let _ = ocx_sdk_consumer::GlobalOptions::default();
    let _: Option<ocx_sdk_consumer::types::ExitCode> = None;
    assert_eq!(ocx_sdk_consumer::env::OCX_OFFLINE.as_str(), "OCX_OFFLINE");
    assert_eq!(ocx_sdk_consumer::contract::ERRORS, contract::ERRORS);
}

#[test]
fn a_choice_flag_takes_its_typed_enum_and_a_bare_flag_has_its_own_setter() {
    let never = EnvArgs::new().with_lazy_mode(LazyModeChoice::Never);
    assert_ne!(never, EnvArgs::new().with_lazy_mode(LazyModeChoice::Always));
    assert_eq!(LazyModeChoice::Never.as_str(), "never");
    // The bare form is not the valued one: `--ci` alone versus `--ci=github`.
    let bare = EnvArgs::new().with_ci_bare();
    assert_ne!(bare, EnvArgs::new());
    assert_ne!(bare, EnvArgs::new().with_ci(CiChoice::Github));
    // The last call decides.
    assert_eq!(EnvArgs::new().with_ci(CiChoice::Github).with_ci_bare(), bare);
}
