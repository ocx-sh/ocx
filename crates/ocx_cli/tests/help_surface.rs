// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Gate: what a command's `--help` actually renders.
//!
//! clap takes a subcommand's `about` / `long_about` from the **variant** that
//! holds the args struct, and a `///` on the struct itself is orphaned rustdoc
//! nobody can reach from a terminal. Three contracts on this branch were
//! authored on the struct — `ocx shell state`'s entire contract, `ocx self
//! setup`'s two sentences answering "why is nothing on my PATH", and `ocx
//! pull`'s scoping clause, whose absence turned an inaccurate about line into a
//! statement no correction could reach. Nothing tied the authored text to the
//! rendered text, so all three passed review.
//!
//! This ties them. Every assertion below runs against the string clap renders,
//! never against a source file: a phrase moved back onto a struct doc, or
//! deleted, fails here even though it is still spelled somewhere in the crate.
//!
//! ponytail: a required-phrase table, not a grammar. It catches the class that
//! actually recurred — a contract sentence going missing from the rendered
//! surface — and costs one line per phrase.

use clap::CommandFactory;
use ocx::app::Cli;

/// The rendered long help of the command at `path`, whitespace-normalised.
///
/// clap hard-wraps to the terminal width, so a phrase that fits on one line
/// here can be split across two on a narrower terminal. Collapsing every
/// whitespace run to a single space makes a needle match the words rather than
/// the layout.
fn long_help(path: &[&str]) -> String {
    let mut command = Cli::command();
    for name in path {
        command = command
            .find_subcommand(name)
            .unwrap_or_else(|| panic!("no such subcommand: `ocx {}`", path.join(" ")))
            .clone();
    }
    normalize(&command.render_long_help().to_string())
}

/// The rendered help of the root command, whitespace-normalised — the listing
/// that carries every subcommand's `about` line.
fn root_help() -> String {
    normalize(&Cli::command().render_help().to_string())
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One required phrase per command: `(subcommand path, phrase)`.
///
/// A phrase is chosen so it can only occur in help text — never a symbol name,
/// never a string this test file could match against itself, since the haystack
/// is the rendered output and not any file on disk.
const REQUIRED: &[(&[&str], &str)] = &[
    // V-17 / V-18 — the five commands that render a link tree and a `bin/`
    // launcher set into the user's checkout must say so, and name the directory.
    (&["add"], "<project>/.ocx/toolchain/"),
    (&["remove"], "<project>/.ocx/toolchain/"),
    (&["lock"], "<project>/.ocx/toolchain/"),
    (&["update"], "<project>/.ocx/toolchain/"),
    (&["pull"], "<project>/.ocx/toolchain/"),
    // V-17 — `pull` renders; the about line has to lead with that, not deny it.
    (&["pull"], "render the project toolchain"),
    // V-20 — `ocx shell state`'s contract: read-only, the repair gesture, the
    // exit rule.
    (&["shell", "state"], "unset __OCX_ENV_STATE"),
    (&["shell", "state"], "never writes a consent stamp"),
    (&["shell", "state"], "Exits 0 in every reportable state"),
    // V-20 — `ocx self setup`'s two sentences answering "why is nothing on my
    // PATH", plus the non-fatal session-PATH rule.
    (&["self", "setup"], "already open see nothing until they are restarted"),
    (&["self", "setup"], "only after the next login"),
    (&["self", "setup"], "reported and warned about, never fatal"),
];

#[test]
fn every_listed_command_renders_its_required_phrase() {
    assert!(
        !REQUIRED.is_empty(),
        "an empty table would pass without checking anything"
    );
    let mut missing = Vec::new();
    for (path, phrase) in REQUIRED {
        let rendered = long_help(path);
        if !rendered.contains(&normalize(phrase)) {
            missing.push(format!("`ocx {} --help` does not render: {phrase}", path.join(" ")));
        }
    }
    assert!(
        missing.is_empty(),
        "help text is authored where clap does not render it, or was deleted:\n  {}",
        missing.join("\n  ")
    );
}

/// V-17's own half: the about line is what `ocx -h` prints for `pull`, and it
/// used to state the opposite of what the command does.
///
/// Asserted against the **root** listing rather than `pull --help`, because the
/// about line is the only part of `pull`'s help that reaches a user who has not
/// asked about `pull` yet.
#[test]
fn the_root_listing_does_not_claim_pull_creates_no_symlinks() {
    let rendered = root_help();
    assert!(
        rendered.contains("render the project toolchain"),
        "the root listing must describe what `pull` does; got:\n{rendered}"
    );
    assert!(
        !rendered.contains("without creating symlinks"),
        "`pull` renders a link tree, so the root listing must not claim otherwise; got:\n{rendered}"
    );
}

/// `--handoff` is `hide = true`: machine surface `ocx self update`'s post-swap
/// hand-off spawns, never something a user should be offered. `hide = true`
/// is a claim nothing checks unless something greps the rendered surface for
/// it — this is that check.
#[test]
fn self_setup_help_never_renders_the_hidden_handoff_flag() {
    let rendered = long_help(&["self", "setup"]);
    assert!(
        !rendered.contains("--handoff"),
        "`--handoff` must stay hidden from `ocx self setup --help`; got:\n{rendered}"
    );
}

/// The `(experimental)` prefix is the level made visible: the about and the
/// long about open with it exactly when the leaf table says experimental.
/// Walks the live clap tree both ways, so a prefix without a row and a row
/// without a prefix both fail.
#[test]
fn an_experimental_leaf_opens_its_help_with_the_prefix_and_no_other_leaf_does() {
    use ocx::command::leaf::Leaf;
    use ocx::command::stability::Stability;

    let root = Cli::command();
    for leaf in Leaf::ALL {
        let mut command = &root;
        for word in leaf.path() {
            command = command
                .find_subcommand(word)
                .unwrap_or_else(|| panic!("`ocx {}` is not in the clap tree", leaf.path().join(" ")));
        }
        let experimental = leaf.stability() == Stability::Experimental;
        let texts = [
            command.get_about().map(ToString::to_string),
            command.get_long_about().map(ToString::to_string),
        ];
        for text in texts.iter().flatten() {
            assert_eq!(
                text.starts_with("(experimental) "),
                experimental,
                "`ocx {}`: help `{text}` and its stability level disagree",
                leaf.path().join(" ")
            );
        }
        if experimental {
            assert!(
                texts.iter().all(Option::is_some),
                "`ocx {}` is experimental and needs both an about and a long about",
                leaf.path().join(" ")
            );
        }
    }
}

// ── Generated `[env: ...]` and `[config: ...]` tags ──────────────────────────

/// Every `(path, argument)` of the unbuilt tree `app::command()` returns, `path` space-joined and empty for the root.
fn tree_args(command: &clap::Command, path: &str, out: &mut Vec<(String, clap::Arg)>) {
    for arg in command.get_arguments() {
        out.push((path.to_owned(), arg.clone()));
    }
    for sub in command.get_subcommands() {
        let here = if path.is_empty() {
            sub.get_name().to_owned()
        } else {
            format!("{path} {}", sub.get_name())
        };
        tree_args(sub, &here, out);
    }
}

fn all_args() -> Vec<(String, clap::Arg)> {
    let mut out = Vec::new();
    tree_args(&ocx::app::command(), "", &mut out);
    out
}

/// The short and the long help of an argument, whichever exist.
fn help_texts(arg: &clap::Arg) -> Vec<String> {
    [arg.get_help(), arg.get_long_help()]
        .into_iter()
        .flatten()
        .map(ToString::to_string)
        .collect()
}

fn flag_of<'a>(args: &'a [(String, clap::Arg)], path: &str, flag: &str) -> &'a clap::Arg {
    let long = flag.trim_start_matches("--");
    args.iter()
        .find(|(here, arg)| here == path && arg.get_long() == Some(long))
        .map(|(_, arg)| arg)
        .unwrap_or_else(|| panic!("no `{flag}` on `ocx {path}`"))
}

#[test]
fn tags_every_flag_bound_to_a_variable_carries_the_env_tag() {
    let args = all_args();
    let mut checked = 0;
    for (variable, flag) in ocx::app::ENV_FLAGS {
        let tag = format!("[env: {}]", variable.name);
        for text in help_texts(flag_of(&args, "", flag)) {
            assert!(text.contains(&tag), "root `{flag}` help lacks {tag}: {text}");
            checked += 1;
        }
    }
    const NON_ROOT: &[(&str, &str, &str)] = &[
        ("exec", "--records-dir", "OCX_RECORDS_DIR"),
        ("package exec", "--lazy-mode", "OCX_LAZY_MODE"),
        ("launcher shim", "--lazy-report", "OCX_LAZY_REPORT"),
        ("self setup", "--no-hook", "OCX_NO_HOOK"),
        ("exec", "--no-consent", "OCX_NO_CONSENT"),
        ("vendor", "--vendor-patches", "OCX_VENDOR_PATCHES"),
        ("package vendor", "--vendor-patches", "OCX_VENDOR_PATCHES"),
        ("index list", "--no-verify", "OCX_NO_VERIFY"),
        ("self setup", "--toolchain-activate", "OCX_TOOLCHAIN_ACTIVATE"),
        ("config setup", "--managed-config", "OCX_MANAGED_CONFIG"),
        ("package verify", "--sigstore-trusted-root", "OCX_SIGSTORE_TRUSTED_ROOT"),
    ];
    for (path, flag, name) in NON_ROOT {
        let tag = format!("[env: {name}]");
        for text in help_texts(flag_of(&args, path, flag)) {
            assert!(text.contains(&tag), "`ocx {path} {flag}` help lacks {tag}: {text}");
            checked += 1;
        }
    }
    assert!(checked >= 20, "only {checked} help texts read");
}

#[test]
fn tags_every_config_key_row_tags_each_flag_it_names() {
    let args = all_args();
    let mut tagged = 0;
    for (flag, key, commands) in ocx::app::config_keys::CONFIG_KEYS {
        let long = flag.trim_start_matches("--");
        let tag = format!("[config: {key}]");
        for (path, arg) in &args {
            if arg.get_long() != Some(long) || !(commands.is_empty() || commands.contains(&path.as_str())) {
                continue;
            }
            for text in help_texts(arg) {
                assert!(text.contains(&tag), "`ocx {path} {flag}` help lacks {tag}: {text}");
            }
            tagged += 1;
        }
    }
    assert!(tagged >= 40, "only {tagged} tagged instances read");
    let blob_dir = help_texts(flag_of(&args, "", "--blob-dir")).join(" ");
    assert!(
        blob_dir.contains("[env: OCX_BLOB_DIR] [config: blobs.dirs]"),
        "the env tag comes first: {blob_dir}"
    );
}

#[test]
fn tags_a_flag_without_a_variable_or_key_carries_no_tag() {
    let args = all_args();
    let mut untagged = 0;
    for (path, arg) in &args {
        if matches!(arg.get_long(), Some("format" | "platform")) {
            for text in help_texts(arg) {
                assert!(
                    !text.contains("[env:") && !text.contains("[config:"),
                    "`ocx {path} --{}` carries a tag: {text}",
                    arg.get_long().unwrap_or_default()
                );
                untagged += 1;
            }
        }
    }
    assert!(untagged > 0, "no `--format` or `--platform` help read");

    let hook = help_texts(flag_of(&args, "self setup", "--hook")).join(" ");
    assert!(
        hook.contains("[config: shell.hook]"),
        "`--hook` lacks its key tag: {hook}"
    );
    assert!(!hook.contains("[env:"), "`--hook` has no variable: {hook}");

    // Every flag and operand that carries both helps: the short help is the first paragraph of the long help, tags included.
    let first_paragraph = |text: &str| {
        let first = text.split("\n\n").next().unwrap_or_default();
        first
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_end_matches('.')
            .to_owned()
    };
    let mut paired = 0;
    let mut differing = Vec::new();
    for (path, arg) in &args {
        let (Some(short), Some(long)) = (arg.get_help(), arg.get_long_help()) else {
            continue;
        };
        if short.to_string().trim_end_matches('.') != first_paragraph(&long.to_string()) {
            differing.push(format!("`ocx {path} {}`", arg.get_id()));
        }
        paired += 1;
    }
    assert!(
        differing.is_empty(),
        "the short help is not the first paragraph of the long help of {differing:?}"
    );
    assert!(paired > 0, "no argument carries both helps");
}

/// Every `[env: ...]` and `[config: ...]` tag in `text`, in order.
fn tags_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        rest = &rest[at..];
        let Some(end) = rest.find(']') else { break };
        let tag = &rest[..=end];
        if tag.starts_with("[env: ") || tag.starts_with("[config: ") {
            found.push(tag.to_owned());
        }
        rest = &rest[end + 1..];
    }
    found
}

/// The tags a flag must carry, recomputed from the variable table and the config key table.
fn expected_tags(path: &str, long: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let variable = format!("OCX_{}", long.to_uppercase().replace('-', "_"));
    if ocx_env::all().any(|v| v.name == variable && v.visibility == ocx_env::Visibility::Public) {
        tags.push(format!("[env: {variable}]"));
    }
    if let Some((_, key, _)) = ocx::app::config_keys::CONFIG_KEYS.iter().find(|(flag, _, commands)| {
        flag.trim_start_matches("--") == long && (commands.is_empty() || commands.contains(&path))
    }) {
        tags.push(format!("[config: {key}]"));
    }
    tags
}

#[test]
fn tags_every_flag_carries_exactly_the_tags_the_two_tables_give_it() {
    let (mut flags, mut tagged) = (0, 0);
    for (path, arg) in &all_args() {
        let Some(long) = arg.get_long() else { continue };
        let expected = expected_tags(path, long);
        for text in help_texts(arg) {
            assert_eq!(
                tags_in(&text),
                expected,
                "`ocx {path} --{long}` carries other tags: {text}"
            );
        }
        flags += 1;
        tagged += usize::from(!expected.is_empty());
    }
    assert!(flags > 100 && tagged >= 40, "only {tagged} of {flags} flags read");
}

#[test]
fn tags_a_config_key_row_for_some_commands_does_not_reach_the_others() {
    let args = all_args();
    for (path, flag) in [("index sign", "--registry")] {
        for text in help_texts(flag_of(&args, path, flag)) {
            assert!(
                !text.contains("[config: patches.registry]"),
                "`ocx {path} {flag}` carries the patch registry tag: {text}"
            );
        }
    }
    let on_patch = help_texts(flag_of(&args, "patch publish", "--registry")).join(" ");
    assert!(on_patch.contains("[config: patches.registry]"), "{on_patch}");
}

// ── One word per role in usage lines ─────────────────────────────────────────

/// Every `(command path, argument)` of the built tree: `build()` fills in the value names clap derives and the propagated global flags.
fn built_args() -> Vec<(String, clap::Arg)> {
    let mut root = ocx::app::command();
    root.build();
    let mut out = Vec::new();
    tree_args(&root, "", &mut out);
    out
}

/// The name clap prints for an argument's value: the explicit value name, else the upper-cased id.
fn value_name(arg: &clap::Arg) -> String {
    arg.get_value_names()
        .and_then(|names| names.first())
        .map_or_else(|| arg.get_id().as_str().to_uppercase(), ToString::to_string)
}

fn takes_several(arg: &clap::Arg) -> bool {
    arg.get_num_args().is_some_and(|range| range.max_values() > 1)
}

fn is_plural(name: &str) -> bool {
    name.ends_with('S') && !["SS", "US", "IS", "AS"].iter().any(|tail| name.ends_with(tail))
}

#[test]
fn value_names_a_repeatable_operand_is_plural() {
    let offenders: Vec<String> = built_args()
        .into_iter()
        .filter(|(_, arg)| arg.is_positional() && !arg.is_last_set() && takes_several(arg))
        .filter(|(_, arg)| !is_plural(&value_name(arg)))
        .map(|(path, arg)| format!("ocx {path} {}", value_name(&arg)))
        .collect();
    assert!(
        offenders.is_empty(),
        "repeatable operands with a singular name: {offenders:#?}"
    );
}

#[test]
fn value_names_no_operand_is_named_identifier() {
    let offenders: Vec<String> = built_args()
        .into_iter()
        .filter(|(_, arg)| arg.is_positional() && value_name(arg) == "IDENTIFIER")
        .map(|(path, arg)| format!("ocx {path} {}", value_name(&arg)))
        .collect();
    assert!(offenders.is_empty(), "operands named for their id: {offenders:#?}");
}

#[test]
fn value_names_a_flag_has_one_name_on_every_command() {
    // `--registry` means a host on one command and a path on another; `package test --output` is a file the test run writes.
    let exceptions: &[(&str, Option<&str>)] = &[("registry", None), ("output", Some("package test"))];
    let mut names: std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>> =
        std::collections::BTreeMap::new();
    for (path, arg) in built_args() {
        let Some(long) = arg.get_long() else { continue };
        if !arg.get_action().takes_values() {
            continue;
        }
        if exceptions
            .iter()
            .any(|(flag, at)| *flag == long && at.is_none_or(|at| at == path))
        {
            continue;
        }
        names
            .entry(long.to_owned())
            .or_default()
            .entry(value_name(&arg))
            .or_default()
            .push(path);
    }
    let offenders: Vec<_> = names.iter().filter(|(_, by_name)| by_name.len() > 1).collect();
    assert!(offenders.is_empty(), "flags with several value names: {offenders:#?}");
}

#[test]
fn value_names_no_long_help_quotes_a_repeatable_operand_in_the_singular() {
    /// Every command path with a repeatable operand, and every normalised help text, of the tree under `command`.
    fn walk(command: &clap::Command, path: &mut Vec<String>, repeatable: &mut Vec<String>, texts: &mut Vec<String>) {
        if command
            .get_positionals()
            .any(|arg| !arg.is_last_set() && takes_several(arg))
        {
            repeatable.push(path.join(" "));
        }
        let mut text: Vec<String> = [command.get_long_about(), command.get_about()]
            .into_iter()
            .flatten()
            .map(ToString::to_string)
            .collect();
        for arg in command.get_arguments() {
            text.extend(
                [arg.get_help(), arg.get_long_help()]
                    .into_iter()
                    .flatten()
                    .map(ToString::to_string),
            );
        }
        texts.push(normalize(&text.join("\n")));
        for sub in command.get_subcommands() {
            path.push(sub.get_name().to_owned());
            walk(sub, path, repeatable, texts);
            path.pop();
        }
    }
    let mut root = ocx::app::command();
    root.build();
    let (mut repeatable, mut texts) = (Vec::new(), Vec::new());
    walk(&root, &mut Vec::new(), &mut repeatable, &mut texts);
    let mut offenders = Vec::new();
    for path in &repeatable {
        let prefix = format!("ocx {path} <");
        for text in &texts {
            let mut rest = text.as_str();
            while let Some(at) = rest.find(&prefix) {
                rest = &rest[at + prefix.len()..];
                let name = rest.split('>').next().unwrap_or_default();
                if name.to_uppercase() == name && !is_plural(name) {
                    offenders.push(format!("`{prefix}{name}>`"));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "long help quotes a repeatable operand in the singular: {offenders:#?}"
    );
}

// ── Summaries open with the command's own verb; a bounded flag shows its default ──

fn find<'a>(root: &'a clap::Command, path: &[&str]) -> &'a clap::Command {
    let mut command = root;
    for word in path {
        command = command
            .find_subcommand(word)
            .unwrap_or_else(|| panic!("no such subcommand: `ocx {}`", path.join(" ")));
    }
    command
}

/// `(path, allowed first words)`: each summary opens with a word of its own verb row.
const SUMMARY_VERBS: &[(&[&str], &[&str])] = &[
    (&["config", "push"], &["Push"]),
    (&["package", "push"], &["Push"]),
    (&["patch", "push"], &["Push"]),
    (&["config", "test"], &["Test"]),
    (&["direnv", "export"], &["Export"]),
    (&["direnv", "init"], &["Create"]),
    (&["package", "cascade", "check"], &["Check"]),
    (&["package", "description", "pull"], &["Fetch"]),
    (&["package", "deselect"], &["Unmark"]),
    (&["package", "select"], &["Mark"]),
    (&["package", "test"], &["Test"]),
    (&["patch", "sync"], &["Sync"]),
    (&["self", "setup"], &["Set"]),
];

#[test]
fn help_text_a_summary_opens_with_its_command_verb() {
    let root = Cli::command();
    let mut wrong = Vec::new();
    for (path, verbs) in SUMMARY_VERBS {
        let about = find(&root, path)
            .get_about()
            .map(ToString::to_string)
            .unwrap_or_default();
        let about = about.strip_prefix("(experimental) ").unwrap_or(&about);
        let first = about.split_whitespace().next().unwrap_or("");
        if !verbs.contains(&first) {
            wrong.push(format!(
                "`ocx {}` opens with `{first}`, wanted one of {verbs:?}",
                path.join(" ")
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "summaries without their own verb:\n  {}",
        wrong.join("\n  ")
    );
}

/// A command that carries both texts opens its long text with its summary, so `-h` and `--help` name the same verb.
#[test]
fn help_text_a_summary_is_the_first_paragraph_of_the_long_text() {
    fn walk(command: &clap::Command, path: &mut Vec<String>, checked: &mut usize, differing: &mut Vec<String>) {
        if let (Some(about), Some(long)) = (command.get_about(), command.get_long_about()) {
            let first = normalize(long.to_string().split("\n\n").next().unwrap_or_default());
            if normalize(&about.to_string()).trim_end_matches('.') != first.trim_end_matches('.') {
                differing.push(format!("`ocx {}`", path.join(" ")));
            }
            *checked += 1;
        }
        for sub in command.get_subcommands() {
            path.push(sub.get_name().to_owned());
            walk(sub, path, checked, differing);
            path.pop();
        }
    }
    let (mut checked, mut differing) = (0, Vec::new());
    walk(&ocx::app::command(), &mut Vec::new(), &mut checked, &mut differing);
    assert!(checked > 20, "only {checked} commands carry both texts");
    assert!(
        differing.is_empty(),
        "the summary is not the first paragraph of the long text of {differing:?}"
    );
}

#[test]
fn help_text_a_flag_that_names_a_bound_shows_its_default() {
    let root = Cli::command();
    let help_of = |path: &[&str], id: &str| -> String {
        let arg = find(&root, path)
            .get_arguments()
            .find(|a| a.get_id() == id)
            .unwrap_or_else(|| panic!("no argument `{id}` on `ocx {}`", path.join(" ")));
        normalize(
            &arg.get_long_help()
                .or(arg.get_help())
                .map(ToString::to_string)
                .unwrap_or_default(),
        )
    };
    let mut wrong = Vec::new();
    if !help_of(&[], "jobs").contains("(default: unbounded)") {
        wrong.push("`--jobs` lacks `(default: unbounded)`");
    }
    if !help_of(&["config", "update"], "pause").contains("(default: none") {
        wrong.push("`config update --pause` lacks `(default: none`");
    }
    if help_of(&["package", "attest"], "predicate").contains("at most") {
        wrong.push("`package attest --predicate` still says `at most`");
    }
    if help_of(&["exec"], "argv").contains("at least one") {
        wrong.push("the `exec` operand still says `at least one`");
    }
    assert!(
        wrong.is_empty(),
        "bounded flags without their default:\n  {}",
        wrong.join("\n  ")
    );
}
