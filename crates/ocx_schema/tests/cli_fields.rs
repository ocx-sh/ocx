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
