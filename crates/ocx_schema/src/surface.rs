// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `surface.json`: the `ocx` argument surface in the shape of `surface.schema.json`, a pure function of the
//! same [`Cli`] value as `cli.json` (no version, clock or host).
//!
//! A command gives `path`, `aliases`, `hidden`, `summary`, `stability`, `output_mode`, `args`, `commands`;
//! an argument gives the fields of `arg`, and a false boolean or an empty list is absent.
//! `env_vars` holds the public and plumbing variables, and a name with a placeholder is left out.
//! `delimiter`, `exit_codes` and `negates` are not in `cli.json` and are lost, as the `extractor` entry
//! says. Conditional requirements and required argument groups are left out too: the schema has no field name
//! to list them under. Every field a node holds has a `native` provenance entry.
//! Mapping rules: `.claude/artifacts/adr_ocx_interface_contract.md#surface-file-mapping`.

use serde_json::{Map, Value, json};

use crate::cli::{self, ArgSpec, Cli, CommandSpec, Deprecation, OutputMode, ValueSpec};

const SURFACE_VERSION: u32 = 1;

/// Fields the exporter fills, in the order the extractor block lists them.
const RECOVERED: &[&str] = &[
    "long",
    "short",
    "aliases",
    "value_name",
    "value_type",
    "value_optional",
    "repeatable",
    "arity",
    "required",
    "default_values",
    "choices",
    "env",
    "config_key",
    "hidden",
    "global",
    "deprecated",
    "stability",
    "overrides",
    "requirements",
    "conflicts",
    "equals_required",
    "hyphen_values_allowed",
    "passthrough",
    "position",
    "help",
    "summary",
    "output_mode",
    "env_vars",
    "retirements",
];

/// Fields `cli.json` does not hold.
const LOST: &[&str] = &["delimiter", "exit_codes", "negates"];

/// `surface.json` for this build, pretty-printed.
pub fn surface_json() -> String {
    let cli = cli::export(cli::ocx_command(), &cli::Sources::ocx());
    serde_json::to_string_pretty(&surface(&cli)).expect("the surface holds only strings, numbers and booleans")
}

/// The surface document of `cli`.
pub fn surface(cli: &Cli) -> Value {
    let mut retirements = Vec::new();
    let root = command(&cli.root, &mut retirements);
    retirements.extend(cli.removed.iter().map(removed_row));
    let env_vars: Vec<Value> = cli
        .env
        .iter()
        .filter(|var| matches!(var.visibility.as_str(), "public" | "plumbing") && !var.name.contains('{'))
        .map(|var| {
            let mut row = Map::new();
            row.insert("name".into(), json!(var.name));
            if let Some(flag) = &var.flag {
                row.insert("flag".into(), json!(flag));
            }
            row.insert("source".into(), json!("native"));
            Value::Object(row)
        })
        .collect();
    json!({
        "schema_version": SURFACE_VERSION,
        "tool": "ocx",
        "extractor": {
            "kind": "clap",
            "framework": "clap",
            "recovered_fields": RECOVERED,
            "lost_fields": LOST,
        },
        "root": root,
        "env_vars": env_vars,
        "retirements": retirements,
    })
}

fn command(spec: &CommandSpec, retirements: &mut Vec<Value>) -> Value {
    let internal = spec.stability == "internal";
    let path = spec.path.join(" ");
    if internal {
        retirements.push(json!({"old": path, "status": "internal", "reason": "plumbing"}));
    }
    if let Some(window) = &spec.deprecated {
        retirements.push(window_row(&path, window));
    }
    let mut node = Map::new();
    node.insert("path".into(), json!(spec.path));
    if !spec.aliases.is_empty() {
        node.insert(
            "aliases".into(),
            spec.aliases.iter().map(|name| json!({"name": name})).collect(),
        );
    }
    if spec.hidden || internal {
        node.insert("hidden".into(), json!(true));
    }
    flag(&mut node, "deprecated", spec.deprecated.is_some());
    node.insert("summary".into(), json!(spec.summary));
    if spec.stability == "experimental" {
        node.insert("stability".into(), json!("experimental"));
    }
    if let Some(mode) = output_mode(spec) {
        node.insert("output_mode".into(), json!(mode));
    }
    node.insert(
        "args".into(),
        spec.args.iter().map(|spec| arg(&path, spec, retirements)).collect(),
    );
    node.insert(
        "commands".into(),
        spec.commands.iter().map(|sub| command(sub, retirements)).collect(),
    );
    with_provenance(node, &["path", "args", "commands"])
}

/// The one mode a command keeps; a group with nothing to print has none, a leaf with no mode prints nothing.
fn output_mode(spec: &CommandSpec) -> Option<&'static str> {
    let rank = |mode: &OutputMode| match mode {
        OutputMode::ReportThenFail { .. } => (0, "report_then_fail"),
        OutputMode::Report { .. } | OutputMode::RawDocument => (1, "report"),
        OutputMode::ShellStream => (2, "stream"),
        OutputMode::Passthrough => (3, "passthrough"),
        OutputMode::Empty => (4, "empty"),
    };
    match spec.output.iter().map(rank).min() {
        Some((_, name)) => Some(name),
        None => spec.commands.is_empty().then_some("empty"),
    }
}

fn arg(command_path: &str, spec: &ArgSpec, retirements: &mut Vec<Value>) -> Value {
    let spelling = spec
        .long
        .as_ref()
        .map(|long| format!("--{long}"))
        .or_else(|| spec.short.map(|short| format!("-{short}")))
        .unwrap_or_else(|| spec.id.clone());
    let old = spelled(command_path, &spelling);
    if spec.stability == "internal" {
        retirements.push(json!({"old": old, "status": "internal", "reason": "plumbing"}));
    }
    if let Some(window) = &spec.deprecated {
        retirements.push(window_row(&old, window));
    }

    let mut node = Map::new();
    node.insert("id".into(), json!(spec.id));
    if let Some(long) = &spec.long {
        node.insert("long".into(), json!(format!("--{long}")));
    }
    if let Some(short) = spec.short {
        node.insert("short".into(), json!(format!("-{short}")));
    }
    if let Some(name) = &spec.value_name {
        node.insert("value_name".into(), json!(name));
    }
    let (value_type, choices) = match &spec.value {
        ValueSpec::Switch => ("bool", None),
        ValueSpec::Count => ("count", None),
        ValueSpec::String | ValueSpec::Digest => ("string", None),
        ValueSpec::Integer => ("int", None),
        ValueSpec::Path => ("path", None),
        ValueSpec::Identifier => ("identifier", None),
        ValueSpec::Platform => ("platform", None),
        ValueSpec::Choice { choices } => ("enum", Some(choices)),
    };
    node.insert("value_type".into(), json!(value_type));
    let valued = !matches!(spec.value, ValueSpec::Switch | ValueSpec::Count);
    if valued && spec.num_args.min == 0 && spec.position.is_none() {
        node.insert("value_optional".into(), json!(true));
    }
    flag(&mut node, "repeatable", spec.repeatable);
    let mut arity = Map::new();
    arity.insert("min".into(), json!(spec.num_args.min));
    if let Some(max) = spec.num_args.max {
        arity.insert("max".into(), json!(max));
    }
    node.insert("arity".into(), Value::Object(arity));
    flag(&mut node, "required", spec.required);
    if valued && !spec.default.is_empty() {
        node.insert("default_values".into(), json!(spec.default));
    }
    if let Some(choices) = choices {
        node.insert(
            "choices".into(),
            choices.iter().map(|choice| json!(choice.value)).collect(),
        );
    }
    if let Some(env) = &spec.env {
        node.insert("env".into(), json!(env));
    }
    if let Some(key) = &spec.config_key {
        node.insert("config_key".into(), json!(key));
    }
    flag(&mut node, "hidden", spec.hidden);
    flag(&mut node, "global", spec.global);
    flag(&mut node, "deprecated", spec.deprecated.is_some());
    list(&mut node, "overrides", &spec.overrides);
    list(&mut node, "requirements", &spec.requires);
    list(&mut node, "conflicts", &spec.conflicts);
    flag(&mut node, "equals_required", spec.require_equals);
    flag(&mut node, "hyphen_values_allowed", spec.allow_hyphen_values);
    flag(&mut node, "passthrough", spec.last || spec.trailing_var_arg);
    if let Some(position) = spec.position {
        node.insert("position".into(), json!(position.saturating_sub(1)));
    }
    node.insert("help".into(), json!(spec.help));
    with_provenance(node, &["id"])
}

/// A switch that is false is absent: the extractor lists the field as recovered.
fn flag(node: &mut Map<String, Value>, key: &str, set: bool) {
    if set {
        node.insert(key.into(), json!(true));
    }
}

fn list(node: &mut Map<String, Value>, key: &str, values: &[String]) {
    if !values.is_empty() {
        node.insert(key.into(), json!(values));
    }
}

/// Adds the `provenance` object: every field of `node` outside `skip` is `native`.
fn with_provenance(mut node: Map<String, Value>, skip: &[&str]) -> Value {
    let provenance: Map<String, Value> = node
        .keys()
        .filter(|key| !skip.contains(&key.as_str()))
        .map(|key| (key.clone(), json!("native")))
        .collect();
    node.insert("provenance".into(), Value::Object(provenance));
    Value::Object(node)
}

fn spelled(command_path: &str, spelling: &str) -> String {
    if command_path.is_empty() {
        spelling.to_owned()
    } else {
        format!("{command_path} {spelling}")
    }
}

fn window_row(old: &str, window: &Deprecation) -> Value {
    json!({
        "old": old,
        "new": window.replacement,
        "status": "window",
        "since": window.since,
        "removal": window.removal,
    })
}

/// A tombstone: `old` is the path plus the spelling, `new` the replacement when it is a spelling.
fn removed_row(row: &cli::RemovedSpec) -> Value {
    let path = row.path.join(" ");
    let mut out = Map::new();
    out.insert("old".into(), json!(spelled(&path, &row.spelling)));
    let is_spelling = row.replacement.split(' ').all(|word| {
        let word = word.trim_start_matches('-');
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    });
    if !is_spelling {
        out.insert("reason".into(), json!(row.replacement));
    } else if row.replacement.starts_with('-') {
        out.insert("new".into(), json!(spelled(&path, &row.replacement)));
    } else {
        out.insert("new".into(), json!(row.replacement));
    }
    out.insert("status".into(), json!("removed"));
    out.insert("since".into(), json!(row.release));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command_spec(path: &[&str], output: Vec<OutputMode>) -> CommandSpec {
        CommandSpec {
            path: path.iter().map(|word| (*word).to_owned()).collect(),
            version: 1,
            summary: "A command.".to_owned(),
            hidden: false,
            stability: "stable".to_owned(),
            aliases: Vec::new(),
            deprecated: None,
            external_subcommands: false,
            output,
            args: Vec::new(),
            groups: Vec::new(),
            commands: Vec::new(),
        }
    }

    fn document(commands: Vec<CommandSpec>) -> Value {
        let mut root = command_spec(&[], Vec::new());
        root.commands = commands;
        surface(&Cli {
            schema_version: 1,
            root,
            env: Vec::new(),
            retired: Vec::new(),
            removed: Vec::new(),
        })
    }

    #[test]
    fn a_command_in_a_deprecation_window_keeps_a_window_row() {
        let mut old = command_spec(&["fetch"], vec![OutputMode::Empty]);
        old.deprecated = Some(Deprecation {
            since: "0.7.0".to_owned(),
            replacement: "pull".to_owned(),
            removal: "1.0.0".to_owned(),
        });
        let surface = document(vec![old]);
        let rows = surface["retirements"].as_array().expect("retirements");
        assert_eq!(
            rows,
            &[json!({"old": "fetch", "new": "pull", "status": "window", "since": "0.7.0", "removal": "1.0.0"})]
        );
        let node = &surface["root"]["commands"][0];
        assert_eq!(node["deprecated"], true);
        assert_eq!(node["provenance"]["deprecated"], "native");
    }

    #[test]
    fn a_command_with_several_output_modes_keeps_the_first_in_rank_order() {
        let kept = |modes: Vec<OutputMode>| {
            let surface = document(vec![command_spec(&["run"], modes)]);
            surface["root"]["commands"][0]
                .get("output_mode")
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        assert_eq!(
            kept(vec![OutputMode::Empty, OutputMode::Passthrough]).as_deref(),
            Some("passthrough")
        );
        assert_eq!(
            kept(vec![OutputMode::Passthrough, OutputMode::ShellStream]).as_deref(),
            Some("stream")
        );
        assert_eq!(
            kept(vec![OutputMode::ShellStream, OutputMode::RawDocument]).as_deref(),
            Some("report")
        );
        assert_eq!(kept(vec![OutputMode::Empty]).as_deref(), Some("empty"));
        assert_eq!(kept(Vec::new()).as_deref(), Some("empty"));
    }

    fn argument(id: &str) -> ArgSpec {
        ArgSpec {
            id: id.to_owned(),
            long: None,
            short: None,
            position: Some(1),
            value: ValueSpec::String,
            value_name: Some("ARGV".to_owned()),
            required: false,
            required_unless: Vec::new(),
            num_args: cli::Arity { min: 1, max: None },
            repeatable: false,
            global: false,
            hidden: false,
            stability: "stable".to_owned(),
            deprecated: None,
            default: Vec::new(),
            requires: Vec::new(),
            conflicts: Vec::new(),
            overrides: Vec::new(),
            require_equals: false,
            allow_hyphen_values: false,
            last: false,
            trailing_var_arg: false,
            value_terminator: None,
            stdin_secret: false,
            help: "An argument.".to_owned(),
            env: None,
            config_key: None,
        }
    }

    #[test]
    fn a_last_or_trailing_argument_is_a_passthrough() {
        let mut last = argument("last");
        last.last = true;
        let mut trailing = argument("trailing");
        trailing.trailing_var_arg = true;
        let mut command = command_spec(&["run"], vec![OutputMode::Passthrough]);
        command.args = vec![argument("plain"), last, trailing];
        let surface = document(vec![command]);
        let args = surface["root"]["commands"][0]["args"].as_array().expect("args");
        let passthrough = |index: usize| args[index].get("passthrough").cloned();
        assert_eq!(passthrough(0), None);
        assert_eq!(passthrough(1), Some(json!(true)));
        assert_eq!(passthrough(2), Some(json!(true)));
    }
}
