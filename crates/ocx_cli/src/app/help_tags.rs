// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Generates the `[env: NAME]` and `[config: KEY]` tags of flag help from the variable table and the config key
//! table, so no help text types a variable or a key by hand.

use clap::{Arg, Command};

/// Appends `[env: NAME]` to the first paragraph of the help and of the long help of every flag that has a public
/// variable named `OCX_` plus its upper-cased long name, then `[config: KEY]` for a row of `config_keys` that names
/// the flag on the command's path. The trailing period of that paragraph is dropped, so the short help still equals
/// the first paragraph of the long help. A flag with neither gets no tag.
pub(super) fn apply(command: Command, public_variables: &[&str], config_keys: &[(&str, &str, &[&str])]) -> Command {
    tag_command(command, "", public_variables, config_keys)
}

fn tag_command(
    command: Command,
    path: &str,
    public_variables: &[&str],
    config_keys: &[(&str, &str, &[&str])],
) -> Command {
    command
        .mut_args(|arg| tag_arg(arg, path, public_variables, config_keys))
        .mut_subcommands(|sub| {
            let here = if path.is_empty() {
                sub.get_name().to_owned()
            } else {
                format!("{path} {}", sub.get_name())
            };
            tag_command(sub, &here, public_variables, config_keys)
        })
}

fn tag_arg(arg: Arg, path: &str, public_variables: &[&str], config_keys: &[(&str, &str, &[&str])]) -> Arg {
    let Some(long) = arg.get_long().map(str::to_owned) else {
        return arg;
    };
    let mut tags = Vec::new();
    let variable = format!("OCX_{}", long.to_uppercase().replace('-', "_"));
    if public_variables.contains(&variable.as_str()) {
        tags.push(format!("[env: {variable}]"));
    }
    if let Some((_, key, _)) = config_keys.iter().find(|(flag, _, commands)| {
        flag.strip_prefix("--") == Some(long.as_str()) && (commands.is_empty() || commands.contains(&path))
    }) {
        tags.push(format!("[config: {key}]"));
    }
    if tags.is_empty() {
        return arg;
    }
    let tags = tags.join(" ");
    let help = arg.get_help().map(|text| tagged(&text.to_string(), &tags));
    let long_help = arg.get_long_help().map(|text| tagged(&text.to_string(), &tags));
    let mut arg = arg;
    if let Some(text) = help {
        arg = arg.help(text);
    }
    if let Some(text) = long_help {
        arg = arg.long_help(text);
    }
    arg
}

/// `text` with `tags` after its first paragraph, that paragraph's trailing period dropped.
fn tagged(text: &str, tags: &str) -> String {
    let (first, rest) = match text.split_once("\n\n") {
        Some((first, rest)) => (first, Some(rest)),
        None => (text, None),
    };
    let first = first.trim_end();
    let first = match first.strip_suffix('.') {
        Some(stem) if !stem.ends_with('.') => stem,
        _ => first,
    };
    match rest {
        Some(rest) => format!("{first} {tags}\n\n{rest}"),
        None => format!("{first} {tags}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tags_follow_the_first_paragraph_and_drop_its_period() {
        assert_eq!(
            tagged("Number of jobs.", "[env: OCX_JOBS]"),
            "Number of jobs [env: OCX_JOBS]"
        );
        assert_eq!(
            tagged("Number of jobs.\n\nMore detail.", "[env: OCX_JOBS]"),
            "Number of jobs [env: OCX_JOBS]\n\nMore detail."
        );
        assert_eq!(tagged("Wait...", "[env: X]"), "Wait... [env: X]");
    }
}
