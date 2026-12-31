// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The pieces of the spawn-site adapter that do not need the codec.

use ocx_config::exec_state::{
    ExecState, IdentityRecord, Inherited, Owner, PolicyLayer, Prior, RecordedValue, ScopeId, Selection, SessionSource,
    ValueKind, decode,
};
use ocx_package::launch::LaunchIdentities;
use ocx_package::metadata::env::entry::Entry;
use ocx_package::metadata::env::modifier::ModifierKind;

use super::compose_tests::{ambient, constant_record, get, hermetic, readable};
use super::{ChildEnvInputs, ChildEnvironment, ExecMode, LaunchIdentity, apply_child_env, launch_identities_of};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";

#[test]
fn a_site_that_composed_no_identities_passes_none() {
    assert!(launch_identities_of(None).is_empty());
}

#[test]
fn identities_become_one_digest_names_and_opt_out_entry_each() {
    let record = IdentityRecord {
        digest: DIGEST.to_owned(),
        names: vec!["example.com/tool:1".to_owned()],
        owner: Owner::Inherited,
        no_patches: true,
    };
    let identities = LaunchIdentities::from_replay(&[record]);

    assert_eq!(
        launch_identities_of(Some(&identities)),
        vec![LaunchIdentity {
            digest: DIGEST.to_owned(),
            names: vec!["example.com/tool:1".to_owned()],
            no_patches: true,
        }]
    );
}

// ── The default modifier at the spawn boundary ──────────────────────────────────────────────────

const KEY: &str = "ACME_LICENSE_FILE";

fn entry(key: &str, kind: ModifierKind, value: &str) -> Entry {
    Entry {
        key: key.to_owned(),
        value: value.to_owned(),
        kind,
        separator: None,
        package: None,
    }
}

fn run(
    inherited: &Inherited,
    mode: ExecMode,
    composed: &[Entry],
    invocation: &[Entry],
    replay_env: &[Entry],
) -> ChildEnvironment {
    let written = PolicyLayer::default();
    apply_child_env(
        inherited,
        &ChildEnvInputs {
            mode,
            written: &written,
            binary_pin: None,
            composed,
            composed_owner: Owner::Inherited,
            composed_scope: None,
            invocation,
            replay_env,
            identities: None,
            selection: Selection::FollowCwd,
            ocx: Default::default(),
        },
    )
}

fn state_of(child: &ChildEnvironment) -> ExecState {
    let raw = child.env.get(ocx_env::__OCX_ENV_STATE.name);
    match decode(raw) {
        Inherited::Readable(state) => state,
        _ => panic!("the child carries a readable state"),
    }
}

#[test]
fn clean_mode_applies_default() {
    let lock = hermetic();
    ambient(&lock, KEY, "caller");
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];

    let child = run(&Inherited::Absent, ExecMode::Clean, &composed, &[], &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some("pkg"));
}

#[test]
fn layer_mode_outer_value_blocks_default() {
    let lock = hermetic();
    ambient(&lock, KEY, "caller");
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];

    let child = run(&Inherited::Absent, ExecMode::Layer, &composed, &[], &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some("caller"));
    assert!(state_of(&child).applied.iter().all(|record| record.key != KEY));
}

#[test]
fn an_empty_caller_value_still_blocks_default() {
    let lock = hermetic();
    ambient(&lock, KEY, "");
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];

    let child = run(&Inherited::Absent, ExecMode::Layer, &composed, &[], &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some(""));
}

#[test]
fn isolate_reverts_then_default_applies() {
    let lock = hermetic();
    ambient(&lock, KEY, "outer");
    let inherited = readable(vec![constant_record(KEY, "outer", Prior::Unset)]);
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];

    let child = run(&inherited, ExecMode::Isolate, &composed, &[], &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some("pkg"));
}

#[test]
fn default_recorded_as_constant_prior_unset() {
    let _lock = hermetic();
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];

    let child = run(&Inherited::Absent, ExecMode::Layer, &composed, &[], &[]);

    let state = state_of(&child);
    let records: Vec<_> = state.applied.iter().filter(|record| record.key == KEY).collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, ValueKind::Constant);
    assert_eq!(records[0].value, RecordedValue::Literal("pkg".to_owned()));
    assert_eq!(records[0].prior, Some(Prior::Unset));
}

#[test]
fn replay_omits_defaults() {
    let _lock = hermetic();
    let replay = [
        entry(KEY, ModifierKind::Default, "pkg"),
        entry("OTHER", ModifierKind::Constant, "kept"),
    ];

    let child = run(&Inherited::Absent, ExecMode::Layer, &[], &[], &replay);

    let state = state_of(&child);
    assert_eq!(state.replay.env.len(), 1);
    assert_eq!(state.replay.env[0].key, "OTHER");
}

#[test]
fn invocation_constant_suppresses_composed_default() {
    let _lock = hermetic();
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];
    let invocation = [entry(KEY, ModifierKind::Constant, "flag")];

    let child = run(&Inherited::Absent, ExecMode::Layer, &composed, &invocation, &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some("flag"));
    assert_eq!(applied_count(&child), 1);
}

#[test]
fn invocation_default_beats_composed_default() {
    let _lock = hermetic();
    let composed = [entry(KEY, ModifierKind::Default, "pkg")];
    let invocation = [entry(KEY, ModifierKind::Default, "flag")];

    let child = run(&Inherited::Absent, ExecMode::Layer, &composed, &invocation, &[]);

    assert_eq!(get(&child.env, KEY).as_deref(), Some("flag"));
    assert_eq!(applied_count(&child), 1);
}

fn applied_count(child: &ChildEnvironment) -> usize {
    state_of(child)
        .applied
        .iter()
        .filter(|record| record.key == KEY)
        .count()
}

#[test]
fn an_invocation_default_settled_ahead_of_a_composed_row_keeps_the_invocation_owner() {
    let _lock = hermetic();
    let composed_owner = Owner::Session {
        scope: ScopeId::Global,
        source: SessionSource::Composed,
    };
    let invocation_owner = Owner::Session {
        scope: ScopeId::Global,
        source: SessionSource::Invocation,
    };
    let composed = [entry(KEY, ModifierKind::Path, "/p")];
    let invocation = [entry(KEY, ModifierKind::Default, "v")];
    let written = PolicyLayer::default();

    let child = apply_child_env(
        &Inherited::Absent,
        &ChildEnvInputs {
            mode: ExecMode::Layer,
            written: &written,
            binary_pin: None,
            composed: &composed,
            composed_owner: composed_owner.clone(),
            composed_scope: None,
            invocation: &invocation,
            replay_env: &[],
            identities: None,
            selection: Selection::FollowCwd,
            ocx: Default::default(),
        },
    );

    let expected = std::env::join_paths(["/p", "v"]).unwrap();
    assert_eq!(get(&child.env, KEY), Some(expected.to_string_lossy().into_owned()));
    let state = state_of(&child);
    let owner_of = |kind: ValueKind| {
        state
            .applied
            .iter()
            .find(|record| record.key == KEY && record.kind == kind)
            .map(|record| record.owner.clone())
    };
    assert_eq!(owner_of(ValueKind::Constant), Some(invocation_owner));
    assert_eq!(owner_of(ValueKind::Path), Some(composed_owner));
}
