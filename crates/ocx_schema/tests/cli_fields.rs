// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Entry fields of `cli.json`, read from the document `schema_for("cli")` builds and from no golden.

use serde_json::Value;

fn document() -> Value {
    serde_json::from_str(&ocx_schema::schema_for("cli").expect("`cli` is a known kind")).expect("cli.json is JSON")
}

/// Every command below `command`, itself included.
fn commands<'a>(command: &'a Value, out: &mut Vec<&'a Value>) {
    out.push(command);
    for sub in command["commands"].as_array().expect("commands") {
        commands(sub, out);
    }
}

#[test]
fn an_argument_that_takes_a_value_names_it_and_a_command_lists_its_aliases() {
    let document = document();
    let mut all = Vec::new();
    commands(&document["root"], &mut all);

    let mut valued = 0;
    for command in &all {
        for arg in command["args"].as_array().expect("args") {
            let kind = arg["value"]["type"].as_str().expect("value type");
            let name = arg.get("value_name").and_then(Value::as_str);
            if matches!(kind, "switch" | "count") {
                assert!(name.is_none(), "{kind} `{}` names no value", arg["id"]);
            } else {
                valued += 1;
                assert!(
                    name.is_some_and(|name| !name.is_empty()),
                    "`{}` of `{}` takes a value and names none",
                    arg["id"],
                    command["path"]
                );
            }
        }
    }
    assert!(valued > 200, "only {valued} valued arguments read");

    let aliases = |path: &[&str]| -> Vec<String> {
        let command = all
            .iter()
            .find(|command| {
                command["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .eq(path.iter().copied())
            })
            .unwrap_or_else(|| panic!("no command {path:?}"));
        command
            .get("aliases")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .map(|alias| alias.as_str().expect("alias").to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(aliases(&["remove"]), ["rm"]);
    assert_eq!(aliases(&["exec"]), ["x"]);
    assert_eq!(aliases(&["index", "list"]), ["ls"]);
    assert_eq!(aliases(&["package", "exec"]), ["x"]);
    assert!(aliases(&["add"]).is_empty());
}

#[test]
fn a_command_entry_carries_its_stability_level_and_a_flag_its_config_key() {
    let document = document();
    let mut all = Vec::new();
    commands(&document["root"], &mut all);
    let level = |path: &[&str]| -> String {
        all.iter()
            .find(|command| {
                command["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .eq(path.iter().copied())
            })
            .unwrap_or_else(|| panic!("no command {path:?}"))["stability"]
            .as_str()
            .expect("stability")
            .to_owned()
    };
    assert_eq!(level(&["vendor"]), "experimental");
    assert_eq!(level(&["launcher", "exec"]), "internal");
    assert_eq!(level(&["shell", "state"]), "internal");
    assert_eq!(level(&["add"]), "stable");
    for command in &all {
        assert!(
            matches!(
                command["stability"].as_str(),
                Some("stable" | "experimental" | "internal")
            ),
            "{}",
            command["path"]
        );
    }

    let key_of = |path: &[&str], id: &str| -> Option<String> {
        let command = all
            .iter()
            .find(|command| {
                command["path"]
                    .as_array()
                    .expect("path")
                    .iter()
                    .eq(path.iter().copied())
            })
            .expect("command");
        let arg = command["args"]
            .as_array()
            .expect("args")
            .iter()
            .find(|arg| arg["id"] == id)
            .expect("arg");
        arg.get("config_key").and_then(Value::as_str).map(str::to_owned)
    };
    assert_eq!(key_of(&[], "blob_dir").as_deref(), Some("blobs.dirs"));
    assert_eq!(
        key_of(&["self", "setup"], "no_modify_path").as_deref(),
        Some("shell.modify_path")
    );
    assert_eq!(key_of(&["exec"], "dir").as_deref(), Some("records.dir"));
    assert_eq!(key_of(&["add"], "group"), None);

    let removed = document["removed"].as_array().expect("removed");
    assert_eq!(removed.len(), 12);
    let run = removed.iter().find(|row| row["spelling"] == "run").expect("run row");
    assert_eq!(run["replacement"], "exec");
    assert_eq!(run["path"], serde_json::json!([]));
}

#[test]
fn a_user_chosen_config_key_segment_is_spelled_with_braces() {
    let document = document();
    let mut all = Vec::new();
    commands(&document["root"], &mut all);
    let mut checked = 0;
    for command in &all {
        for arg in command["args"].as_array().expect("args") {
            if let Some(key) = arg.get("config_key").and_then(Value::as_str) {
                assert!(
                    !key.contains(['<', '>']),
                    "`{key}` spells a placeholder with angle brackets"
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 17, "only {checked} config keys read");
    let sign = all
        .iter()
        .find(|command| command["path"].as_array().expect("path").iter().eq(["package", "sign"]))
        .expect("package sign");
    let rekor_url = sign["args"]
        .as_array()
        .expect("args")
        .iter()
        .find(|arg| arg["long"] == "rekor-url")
        .expect("--rekor-url");
    assert_eq!(rekor_url["config_key"], "sigstore.{name}.rekor_url");
}

#[test]
fn a_flag_in_a_window_names_the_release_that_opened_it() {
    let document = document();
    let mut all = Vec::new();
    commands(&document["root"], &mut all);
    let login = all
        .iter()
        .find(|command| command["path"] == serde_json::json!(["login"]))
        .expect("`login` is a command");
    let verify = login["args"]
        .as_array()
        .expect("args")
        .iter()
        .find(|arg| arg["long"] == "verify" || arg["id"] == "deprecated_verify")
        .expect("`login --verify` is exported");
    assert_eq!(verify["deprecated"]["since"], "0.7.0");
    assert_eq!(verify["deprecated"]["removal"], "1.0.0");
}

// ── The surface document ────────────────────────────────────────────────────

fn surface() -> Value {
    serde_json::from_str(&ocx_schema::schema_for("surface").expect("`surface` is a known kind"))
        .expect("the surface document is JSON")
}

fn path_of(command: &Value) -> Vec<&str> {
    command["path"]
        .as_array()
        .expect("path")
        .iter()
        .map(|word| word.as_str().expect("path word"))
        .collect()
}

fn command_at<'a>(all: &[&'a Value], path: &[&str]) -> &'a Value {
    all.iter()
        .copied()
        .find(|command| path_of(command) == path)
        .unwrap_or_else(|| panic!("no command {path:?}"))
}

fn arg_of<'a>(command: &'a Value, id: &str) -> &'a Value {
    command["args"]
        .as_array()
        .expect("args")
        .iter()
        .find(|arg| arg["id"] == id)
        .unwrap_or_else(|| panic!("no arg {id}"))
}

fn rows<'a>(surface: &'a Value, old: &str) -> Vec<&'a Value> {
    surface["retirements"]
        .as_array()
        .expect("retirements")
        .iter()
        .filter(|row| row["old"] == old)
        .collect()
}

#[test]
fn the_surface_document_agrees_with_cli_json_command_for_command() {
    let (cli, surface) = (document(), surface());
    assert_eq!(surface["schema_version"], 1);
    assert_eq!(surface["tool"], "ocx");
    let (mut from_cli, mut from_surface) = (Vec::new(), Vec::new());
    commands(&cli["root"], &mut from_cli);
    commands(&surface["root"], &mut from_surface);
    assert!(from_cli.len() > 80, "only {} commands read", from_cli.len());
    assert_eq!(
        from_cli.iter().map(|command| path_of(command)).collect::<Vec<_>>(),
        from_surface.iter().map(|command| path_of(command)).collect::<Vec<_>>()
    );
    for (cli_command, surface_command) in from_cli.iter().zip(&from_surface) {
        let ids = |command: &Value| -> Vec<String> {
            command["args"]
                .as_array()
                .expect("args")
                .iter()
                .map(|arg| arg["id"].as_str().expect("id").to_owned())
                .collect()
        };
        assert_eq!(
            ids(cli_command),
            ids(surface_command),
            "args of {:?}",
            path_of(cli_command)
        );
    }
}

#[test]
fn the_surface_document_states_what_it_lost() {
    let surface = surface();
    let extractor = &surface["extractor"];
    assert_eq!(extractor["kind"], "clap");
    assert_eq!(extractor["framework"], "clap");
    let names = |key: &str| -> Vec<String> {
        extractor[key]
            .as_array()
            .unwrap_or_else(|| panic!("{key}"))
            .iter()
            .map(|name| name.as_str().expect("field name").to_owned())
            .collect()
    };
    let lost = names("lost_fields");
    assert_eq!(lost, ["delimiter", "exit_codes", "negates"]);
    let recovered = names("recovered_fields");
    // `aliases` names one schema field for commands and arguments; only commands carry it, so it is recovered.
    for field in ["aliases", "output_mode", "value_optional", "retirements", "env_vars"] {
        assert!(recovered.iter().any(|name| name == field), "{field} is recovered");
    }
    assert!(recovered.iter().all(|name| !lost.contains(name)));

    let mut all = Vec::new();
    commands(&surface["root"], &mut all);
    for command in &all {
        for arg in command["args"].as_array().expect("args") {
            for key in &lost {
                assert!(arg.get(key).is_none(), "arg {} holds lost `{key}`", arg["id"]);
            }
            assert!(arg.get("aliases").is_none(), "no arg carries aliases");
        }
        for key in &lost {
            assert!(command.get(key).is_none(), "{:?} holds lost `{key}`", path_of(command));
        }
    }
    assert!(surface.get("exit_codes").is_none());
    assert!(
        surface.get("tool_version").is_none(),
        "the export is a pure function of cli.json"
    );
    let remove = command_at(&all, &["remove"]);
    assert_eq!(remove["aliases"], serde_json::json!([{"name": "rm"}]));
}

#[test]
fn every_surface_field_has_a_provenance_entry() {
    let surface = surface();
    let mut all = Vec::new();
    commands(&surface["root"], &mut all);
    let mut nodes = 0;
    let check = |node: &Value, what: String| {
        let provenance = node["provenance"]
            .as_object()
            .unwrap_or_else(|| panic!("{what} has no provenance"));
        let mut fields: Vec<&str> = node
            .as_object()
            .expect("node")
            .keys()
            .map(String::as_str)
            .filter(|key| !matches!(*key, "id" | "path" | "args" | "commands" | "provenance"))
            .collect();
        fields.sort_unstable();
        let mut routed: Vec<&str> = provenance.keys().map(String::as_str).collect();
        routed.sort_unstable();
        assert_eq!(fields, routed, "{what}");
        for (field, route) in provenance {
            assert_eq!(route, "native", "{what} {field}");
        }
    };
    for command in &all {
        check(command, format!("command {:?}", path_of(command)));
        nodes += 1;
        for arg in command["args"].as_array().expect("args") {
            check(arg, format!("arg {} of {:?}", arg["id"], path_of(command)));
            nodes += 1;
        }
    }
    assert!(nodes > 500, "only {nodes} nodes read");
}

#[test]
fn an_internal_command_or_flag_is_hidden_with_an_internal_retirement_row() {
    let surface = surface();
    let mut all = Vec::new();
    commands(&surface["root"], &mut all);
    for command in &all {
        assert!(
            matches!(
                command.get("stability").and_then(Value::as_str),
                None | Some("experimental")
            ),
            "{:?}",
            path_of(command)
        );
        for arg in command["args"].as_array().expect("args") {
            assert!(arg.get("stability").is_none(), "no arg is experimental today");
        }
    }
    let launcher_exec = command_at(&all, &["launcher", "exec"]);
    assert_eq!(launcher_exec["hidden"], true);
    let rows_of_command = rows(&surface, "launcher exec");
    assert_eq!(rows_of_command.len(), 1);
    assert_eq!(rows_of_command[0]["status"], "internal");
    let auth_type = arg_of(command_at(&all, &["login"]), "auth_type");
    assert_eq!(auth_type["hidden"], true);
    let rows_of_flag = rows(&surface, "login --auth-type");
    assert_eq!(rows_of_flag.len(), 1);
    assert_eq!(rows_of_flag[0]["status"], "internal");
    assert_eq!(command_at(&all, &["vendor"])["stability"], "experimental");
    assert!(command_at(&all, &["add"]).get("stability").is_none());
    // 4 internal commands and 8 internal arguments in cli.json.
    let internal = surface["retirements"]
        .as_array()
        .expect("retirements")
        .iter()
        .filter(|row| row["status"] == "internal")
        .count();
    assert_eq!(internal, 12);
}

#[test]
fn a_window_and_a_tombstone_become_retirement_rows() {
    let surface = surface();
    let window = rows(&surface, "login --verify");
    assert_eq!(window.len(), 1);
    assert_eq!(window[0]["status"], "window");
    assert_eq!(window[0]["new"], "login --probe");
    assert_eq!(window[0]["since"], "0.7.0");
    assert_eq!(window[0]["removal"], "1.0.0");

    let removed = rows(&surface, "package push -c");
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["status"], "removed");
    assert_eq!(removed[0]["since"], "0.7.0");
    assert_eq!(removed[0]["new"], "package push --cascade");
    assert_eq!(rows(&surface, "run")[0]["new"], "exec");
    // Prose is not a spelling: it goes to `reason`.
    let prose = rows(&surface, "package announce --package");
    assert_eq!(prose.len(), 1);
    assert!(prose[0].get("new").is_none());
    assert!(
        prose[0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("positional"))
    );

    let ledger = surface["retirements"].as_array().expect("retirements");
    for row in ledger {
        assert!(
            !row["old"].as_str().expect("old").starts_with("OCX_"),
            "an environment variable is not a retirement row"
        );
        if row["status"] == "window" {
            assert!(row.get("since").is_some() && row.get("removal").is_some());
        }
    }
    let count = |status: &str| ledger.iter().filter(|row| row["status"] == status).count();
    let cli = document();
    let mut all = Vec::new();
    commands(&cli["root"], &mut all);
    let windows: usize = all
        .iter()
        .map(|command| {
            usize::from(command.get("deprecated").is_some_and(|window| !window.is_null()))
                + command["args"]
                    .as_array()
                    .expect("args")
                    .iter()
                    .filter(|arg| arg.get("deprecated").is_some_and(|window| !window.is_null()))
                    .count()
        })
        .sum();
    assert!(windows > 0, "no window read in cli.json");
    assert_eq!(count("window"), windows);
    assert_eq!(
        count("removed"),
        document()["removed"].as_array().expect("removed").len()
    );
}

#[test]
fn a_value_maps_to_the_surface_grammar() {
    let (cli, surface) = (document(), surface());
    let (mut from_cli, mut from_surface) = (Vec::new(), Vec::new());
    commands(&cli["root"], &mut from_cli);
    commands(&surface["root"], &mut from_surface);
    let (mut choices, mut optional, mut operands) = (0, 0, 0);
    for (cli_command, surface_command) in from_cli.iter().zip(&from_surface) {
        for (cli_arg, arg) in cli_command["args"]
            .as_array()
            .expect("args")
            .iter()
            .zip(surface_command["args"].as_array().expect("args"))
        {
            let kind = cli_arg["value"]["type"].as_str().expect("type");
            let word = arg["value_type"].as_str().expect("value_type");
            let expected = match kind {
                "switch" => "bool",
                "integer" => "int",
                "choice" => "enum",
                "digest" => "string",
                other => other,
            };
            assert_eq!(word, expected, "{}", arg["id"]);
            if let Some(long) = arg.get("long").and_then(Value::as_str) {
                assert_eq!(long, format!("--{}", cli_arg["long"].as_str().expect("long")));
            }
            if let Some(short) = arg.get("short").and_then(Value::as_str) {
                assert!(
                    short.len() == 2 && short.starts_with('-') && !short.starts_with("--"),
                    "{short}"
                );
            }
            match cli_arg.get("position").and_then(Value::as_u64) {
                Some(position) => {
                    operands += 1;
                    assert_eq!(arg["position"].as_u64(), Some(position - 1));
                    assert!(arg.get("long").is_none());
                }
                None => assert!(arg.get("position").is_none()),
            }
            if kind == "choice" {
                choices += 1;
                let values: Vec<&str> = cli_arg["value"]["choices"]
                    .as_array()
                    .expect("choices")
                    .iter()
                    .map(|choice| choice["value"].as_str().expect("value"))
                    .collect();
                let listed: Vec<&str> = arg["choices"]
                    .as_array()
                    .expect("choices")
                    .iter()
                    .map(|choice| choice.as_str().expect("a choice is a string"))
                    .collect();
                assert_eq!(listed, values);
            } else {
                assert!(arg.get("choices").is_none());
            }
            if matches!(kind, "switch" | "count") {
                assert!(arg.get("value_name").is_none(), "{}", arg["id"]);
                assert!(arg.get("value_optional").is_none());
            } else {
                assert_eq!(arg["value_name"], cli_arg["value_name"]);
                // An operand that may be absent is not a flag with an optional value (ARGS-VAL-10 reads
                // the field as a flag's `--name[=VALUE]`), so only a flag carries it.
                let is_optional = cli_arg["num_args"]["min"] == 0 && cli_arg.get("position").is_none();
                assert_eq!(arg.get("value_optional").is_some(), is_optional, "{}", arg["id"]);
                optional += usize::from(is_optional);
            }
        }
    }
    assert!(
        choices > 30 && operands > 30,
        "{choices} choices and {operands} operands read"
    );
    assert_eq!(optional, 7);
    let list = command_at(&from_surface, &["add"]);
    assert_eq!(arg_of(list, "identifiers")["position"], 0);
}

#[test]
fn a_surface_argument_carries_each_flag_and_list_of_its_cli_json_source() {
    let (cli, surface) = (document(), surface());
    let (mut from_cli, mut from_surface) = (Vec::new(), Vec::new());
    commands(&cli["root"], &mut from_cli);
    commands(&surface["root"], &mut from_surface);

    let truth = |arg: &Value, key: &str| arg.get(key).and_then(Value::as_bool).unwrap_or(false);
    let set = |arg: &Value, key: &str| arg.get(key).is_some_and(|value| !value.is_null());
    let list = |arg: &Value, key: &str| arg.get(key).cloned().unwrap_or_else(|| Value::Array(Vec::new()));
    let mut seen = std::collections::BTreeMap::<&str, usize>::new();
    let mut tally = |name: &'static str, present: bool| {
        *seen.entry(name).or_default() += usize::from(present);
    };
    for (cli_command, surface_command) in from_cli.iter().zip(&from_surface) {
        for (source, arg) in cli_command["args"]
            .as_array()
            .expect("args")
            .iter()
            .zip(surface_command["args"].as_array().expect("args"))
        {
            let id = format!("{} of {:?}", arg["id"], path_of(cli_command));
            let valued = !matches!(source["value"]["type"].as_str(), Some("switch" | "count"));
            let switches = [
                ("required", truth(source, "required")),
                ("repeatable", truth(source, "repeatable")),
                ("hidden", truth(source, "hidden")),
                ("global", truth(source, "global")),
                ("deprecated", set(source, "deprecated")),
                ("equals_required", truth(source, "require_equals")),
                ("hyphen_values_allowed", truth(source, "allow_hyphen_values")),
                (
                    "passthrough",
                    truth(source, "last") || truth(source, "trailing_var_arg"),
                ),
            ];
            for (key, expected) in switches {
                assert_eq!(arg.get(key), expected.then(|| &Value::Bool(true)), "{key} of {id}");
                tally(key, expected);
            }
            let lists = [
                ("overrides", "overrides"),
                ("requirements", "requires"),
                ("conflicts", "conflicts"),
            ];
            for (key, from) in lists {
                let expected = list(source, from);
                assert_eq!(list(arg, key), expected, "{key} of {id}");
                tally(key, expected.as_array().is_some_and(|values| !values.is_empty()));
            }
            // A switch's `false` is no user default, so only a valued argument keeps a default.
            let expected = if valued {
                list(source, "default")
            } else {
                Value::Array(Vec::new())
            };
            assert_eq!(list(arg, "default_values"), expected, "default_values of {id}");
            tally(
                "default_values",
                expected.as_array().is_some_and(|values| !values.is_empty()),
            );
            for (key, from) in [("env", "env"), ("config_key", "config_key")] {
                assert_eq!(arg.get(key), source.get(from), "{key} of {id}");
                tally(key, set(source, from));
            }
            assert_eq!(arg["arity"]["min"], source["num_args"]["min"], "arity of {id}");
            assert_eq!(arg["arity"].get("max"), source["num_args"].get("max"), "arity of {id}");
        }
    }
    // A mutation that drops a field turns its row red only if some argument holds it.
    for (key, count) in &seen {
        assert!(*count > 0, "no argument of cli.json holds `{key}`");
    }
}

#[test]
fn env_vars_hold_public_and_plumbing_rows_only() {
    let (cli, surface) = (document(), surface());
    let wanted: Vec<&str> = cli["env"]
        .as_array()
        .expect("env")
        .iter()
        .filter(|row| matches!(row["visibility"].as_str(), Some("public" | "plumbing")))
        // A placeholder name is no variable name in the surface grammar.
        .filter(|row| !row["name"].as_str().expect("name").contains('{'))
        .map(|row| row["name"].as_str().expect("name"))
        .collect();
    let rows = surface["env_vars"].as_array().expect("env_vars");
    assert_eq!(
        rows.iter()
            .map(|row| row["name"].as_str().expect("name"))
            .collect::<Vec<_>>(),
        wanted
    );
    assert!(wanted.len() > 50);
    for row in rows {
        assert_eq!(row["source"], "native");
    }
    let offline = rows
        .iter()
        .find(|row| row["name"] == "OCX_OFFLINE")
        .expect("OCX_OFFLINE");
    assert_eq!(offline["flag"], "--offline");
}

#[expect(
    clippy::disallowed_types,
    reason = "integration test running the built schema generator binary as its subject"
)]
fn run_binary(kind: &str) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_ocx_schema"))
        .arg(kind)
        .output()
        .unwrap_or_else(|error| panic!("failed to spawn ocx_schema {kind}: {error}"))
}

#[test]
fn the_surface_binary_output_is_json_without_an_id() {
    let output = run_binary("surface");
    assert!(output.status.success(), "ocx_schema surface failed ({})", output.status);
    let printed: Value = serde_json::from_slice(&output.stdout).expect("ocx_schema surface prints JSON");
    assert_eq!(printed["tool"], "ocx");
    assert!(
        printed.get("$id").is_none(),
        "the surface document is data, not a schema"
    );
    assert_eq!(printed, surface());
}

#[test]
fn an_unknown_kind_exits_1_and_the_message_lists_surface_among_the_golden_only_kinds() {
    let output = run_binary("no-such-kind");
    assert_eq!(output.status.code(), Some(1));
    let message = String::from_utf8(output.stderr).expect("utf-8 message");
    let golden_only = message
        .split("Golden only:")
        .nth(1)
        .expect("the message names the golden-only kinds");
    assert!(golden_only.contains("surface"), "{message}");
}

#[test]
fn the_exported_documents_carry_the_generated_help_tags() {
    for kind in ["cli", "surface"] {
        let document: Value =
            serde_json::from_str(&ocx_schema::schema_for(kind).expect("a known kind")).expect("the document is JSON");
        let mut all = Vec::new();
        commands(&document["root"], &mut all);
        let help_of = |path: &[&str], flag: &str| -> String {
            let command = all
                .iter()
                .find(|command| {
                    command["path"]
                        .as_array()
                        .expect("path")
                        .iter()
                        .eq(path.iter().copied())
                })
                .unwrap_or_else(|| panic!("{kind}: no command {path:?}"));
            let arg = command["args"]
                .as_array()
                .expect("args")
                .iter()
                .find(|arg| {
                    arg["long"]
                        .as_str()
                        .is_some_and(|long| long.trim_start_matches('-') == flag)
                })
                .unwrap_or_else(|| panic!("{kind}: no `--{flag}` on {path:?}"));
            arg["help"].as_str().expect("help").to_owned()
        };
        let jobs = help_of(&[], "jobs");
        assert!(jobs.contains("[env: OCX_JOBS]"), "{kind}: {jobs}");
        let rekor = help_of(&["package", "sign"], "rekor-url");
        assert!(rekor.contains("[config: sigstore.{name}.rekor_url]"), "{kind}: {rekor}");
    }
}
