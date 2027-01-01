// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Lays a [`DocsModel`] out as reference pages: one entry per command, flag, variable, key or exit code,
//! each a heading with an explicit anchor followed by a short description and facts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::{
    CommandEntry, DocsError, DocsModel, EnvVarEntry, ExitCodeEntry, FlagEntry, KeyEntry, MAX_ENTRIES_PER_PAGE, Page,
    VersionVector,
};

const COMMAND_DIR: &str = "reference/command-line";
/// The group that spans pages, and the pages it spans: `(page suffix, subcommands)`.
///
/// A subcommand is placed by its first word below `package`, so `cascade check` follows `cascade`. The bare
/// `ocx package` entry opens the first page. A subcommand missing here is an error; any other group over the
/// entry cap is too.
const SPLIT_GROUP: &str = "package";
const SPLIT_PAGES: &[(&str, &[&str])] = &[
    (
        "publishing",
        &[
            "announce",
            "attest",
            "cascade",
            "claim",
            "copy",
            "create",
            "description",
            "export",
            "push",
            "sign",
            "test",
            "vendor",
        ],
    ),
    (
        "consuming",
        &[
            "deps",
            "deselect",
            "env",
            "exec",
            "import",
            "inspect",
            "install",
            "prune",
            "pull",
            "receipt",
            "sbom",
            "select",
            "uninstall",
            "verify",
            "which",
        ],
    ),
];
/// Page for the top-level commands that are not a group.
const LEAF_GROUP: &str = "commands";

/// Ids that keep a lowercase underscore, as the pages they replace spelled them.
const CONFIG_ID_OVERRIDES: &[(&str, &str)] = &[
    ("toolchain_dir", "keys-toolchain_dir"),
    ("extra_ca_certs", "keys-extra_ca_certs"),
];
const PROJECT_ID_OVERRIDES: &[(&str, &str)] = &[
    ("group.<name>", "project-config-groups"),
    ("package.<name>", "project-config-package"),
    ("env.<name>", "project-config-env"),
    ("lazy-mode", "project-config-toolchain-lazy"),
    ("activate", "project-config-activate"),
    ("pinned", "project-config-pinned"),
];

/// `(key prefix, link text, target)`: the guide or explanation that uses a key, one See line per entry.
const CONFIG_SEE: &[(&str, &str, &str)] = &[
    (
        "extra_ca_certs",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    (
        "extra_ca_certs_pem",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    (
        "managed",
        "Manage configuration for a fleet",
        "../guides/manage-config-centrally.mdx",
    ),
    ("mirrors", "Use a corporate mirror", "../guides/corporate-mirror.mdx"),
    (
        "patches",
        "Patch packages for your infrastructure",
        "../guides/patch-packages.mdx",
    ),
    ("records", "Execution records", "../explanation/execution-records.mdx"),
    (
        "registries.<name>.index",
        "Public index",
        "../explanation/public-index.mdx",
    ),
    (
        "registries.<name>.index",
        "Serve an index",
        "../guides/serve-an-index.mdx",
    ),
    (
        "registries.<name>.insecure",
        "Use a corporate mirror",
        "../guides/corporate-mirror.mdx",
    ),
    (
        "registries.<name>.trusted_hosts",
        "Use a corporate mirror",
        "../guides/corporate-mirror.mdx",
    ),
    ("registry", "Configure OCX defaults", "../guides/configure-ocx.mdx"),
    (
        "shell.completions",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    ("shell.consent", "Consent grammar", "../explanation/shell-consent.mdx"),
    (
        "shell.hook",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    (
        "shell.modify_path",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    (
        "shell.profiles",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    // After the `shell.*` rows: the first covering row wins, so the section itself gets the general page.
    ("shell", "Shell integration", "../explanation/shell-integration.mdx"),
    ("toolchain_dir", "ocx.toml in depth", "../guides/project-toolchain.mdx"),
    (
        "trust.policy",
        "Trust signers with a policy",
        "../guides/pin-signer-identity.mdx",
    ),
    ("sigstore", "Self-hosted Sigstore", "../guides/self-hosted-sigstore.mdx"),
    (
        "trust",
        "Trust signers with a policy",
        "../guides/pin-signer-identity.mdx",
    ),
    ("update", "Update or uninstall OCX", "../guides/update-ocx.mdx"),
];

/// `(key, anchor)`: the keys that take a value of `reference/value-formats.md`.
const VALUE_FORMAT_KEYS: &[(&str, &str)] = &[
    ("cache.max_age", "duration"),
    ("cache.max_size", "size"),
    ("cache.prune_interval", "prune-interval"),
    ("managed.interval", "duration"),
    ("update.interval", "duration"),
];
/// `(variable, anchor)`: the same for variables.
const VALUE_FORMAT_VARIABLES: &[(&str, &str)] = &[("OCX_UPDATE_CHECK_INTERVAL", "duration")];

/// A flag's value placeholder as code, linked when `reference/value-formats.md` describes it.
fn flag_value(value: &str) -> String {
    match value {
        "DURATION" => format!("[`{value}`](../value-formats.md#duration)"),
        "SIZE" => format!("[`{value}`](../value-formats.md#size)"),
        _ => format!("`{value}`"),
    }
}

/// The fact line that links the format of a key or variable, if `formats` lists `name`.
fn format_fact(formats: &[(&str, &str)], name: &str) -> Option<String> {
    formats
        .iter()
        .find(|(listed, _)| *listed == name)
        .map(|(_, anchor)| format!("- Format: [{anchor}](./value-formats.md#{anchor})"))
}

/// `(key, default)`: the default a key has when its schema states none, as the page prints it.
const CONFIG_EFFECTIVE_DEFAULTS: &[(&str, &str)] = &[
    ("shell.completions", "unset (follows session interactivity)"),
    ("shell.hook", "unset (follows session interactivity)"),
    ("shell.modify_path", "`true`"),
    ("shell.profiles", "unset (detected on every run)"),
    (
        "toolchain_dir",
        "unset (each project renders at `<project>/.ocx/toolchain`)",
    ),
];
/// `(key, relation, variable, note)`: an environment variable that overrides or joins a key, printed
/// as one fact line. The environment page maps only the variable to the key, so this is the way back.
const CONFIG_VARIABLES: &[(&str, &str, &str, &str)] = &[
    (
        "mirrors.<name>",
        "Overridden by",
        "OCX_MIRRORS",
        "per host and role; a role it omits still comes from `[mirrors]`",
    ),
    ("patches.registry", "Overridden by", "OCX_PATCHES", ""),
    (
        "shell.consent.namespaces",
        "Joined by",
        "OCX_CONSENT_NAMESPACES",
        "the two are unioned across tiers",
    ),
    (
        "shell.consent.paths",
        "Joined by",
        "OCX_CONSENT_PATHS",
        "the two are unioned across tiers",
    ),
    (
        "shell.modify_path",
        "Overridden by",
        "OCX_NO_MODIFY_PATH",
        "outranks this key; `--no-modify-path` outranks both and writes `false`",
    ),
    (
        "toolchain_dir",
        "Environment fallback",
        "OCX_TOOLCHAIN_DIR",
        "read only when no config file sets the key",
    ),
];
const PROJECT_SEE: &[(&str, &str, &str)] = &[
    ("env", "Environments", "../explanation/environments.mdx"),
    ("tools", "ocx.toml in depth", "../guides/project-toolchain.mdx"),
    (
        "activate",
        "Toolchain activation",
        "../explanation/toolchain-activation.mdx",
    ),
    ("group", "Project groups", "../explanation/project-groups.mdx"),
    ("lazy-mode", "Deferred packages", "../explanation/deferred-packages.mdx"),
    (
        "lazy-report",
        "Deferred packages",
        "../explanation/deferred-packages.mdx",
    ),
    ("package", "Patches", "../explanation/patches.mdx"),
    (
        "pinned",
        "Toolchain activation",
        "../explanation/toolchain-activation.mdx",
    ),
    (
        "trust",
        "Trust signers with a policy",
        "../guides/pin-signer-identity.mdx",
    ),
];

/// Where a `config.toml` is read from, and the size cap every file obeys.
fn config_locations() -> String {
    entry(vec![
        "## Config file locations {#config-file-locations}".to_owned(),
        format!(
            "OCX reads each file that exists, lowest precedence first. A file over {} KiB is refused with exit 78.",
            ocx_config::loader::MAX_CONFIG_SIZE / 1024
        ),
        "| Tier | Path |\n| --- | --- |\n| System | `/etc/ocx/config.toml`, on Windows `%ProgramFiles%\\ocx\\config.toml` |\n| User on Linux | `$XDG_CONFIG_HOME/ocx/config.toml`, else `~/.config/ocx/config.toml` |\n| User on macOS | `~/Library/Application Support/ocx/config.toml` |\n| User on Windows | `%APPDATA%\\ocx\\config.toml` |\n| OCX home | `$OCX_HOME/config.toml`, default `~/.ocx/config.toml` |\n| Explicit | [`OCX_CONFIG`](./environment.md#ocx-config) and [`--config`](./command-line/index.md#arg-config) |".to_owned(),
    ])
}

pub(super) fn pages(model: &DocsModel) -> Result<Vec<Page>, DocsError> {
    let mut ids = Ids::default();
    let mut out = Vec::new();

    let mut global = model.global_flags.iter().collect::<Vec<_>>();
    global.sort_by(|a, b| a.long.cmp(&b.long));
    let mut index_entries: Vec<String> = global
        .into_iter()
        .map(|flag| global_flag_entry(flag, &ids.claim(&global_flag_base(&flag.long), "global")))
        .collect();

    let mut groups: BTreeMap<String, Vec<&CommandEntry>> = BTreeMap::new();
    for command in &model.commands {
        let Some(first) = command.path.first() else {
            continue;
        };
        let nested = command.path.len() > 1
            || model
                .commands
                .iter()
                .any(|other| other.path.len() > command.path.len() && other.path.starts_with(&command.path));
        let group = if nested { first.clone() } else { LEAF_GROUP.to_owned() };
        groups.entry(group).or_default().push(command);
    }

    let mut listing: Vec<(String, String, String)> = Vec::new();
    let mut moved: Vec<(String, String)> = Vec::new();
    for (name, mut commands) in groups {
        commands.sort_by(|a, b| a.path.cmp(&b.path));
        // Claimed in path order before the split, so an anchor never depends on which page its command lands on.
        let claimed: Vec<(&CommandEntry, String)> = commands
            .into_iter()
            .map(|command| {
                let id = ids.claim(&command_id(&command.path), &command.path.join("-"));
                (command, id)
            })
            .collect();
        for (suffix, file, chunk) in split(&name, claimed)? {
            let title = match (name.as_str(), suffix) {
                (LEAF_GROUP, _) => "Top-level commands".to_owned(),
                (_, "") => format!("ocx {name}"),
                (_, suffix) => format!("ocx {name}: {suffix}"),
            };
            let mut entries = Vec::new();
            for (command, id) in &chunk {
                moved.push((id.clone(), format!("./{file}#{id}")));
                entries.push(command_entry(command, id));
            }
            let names = chunk
                .iter()
                .map(|(command, _)| format!("`ocx {}`", command.path.join(" ")))
                .collect::<Vec<_>>()
                .join(", ");
            listing.push((title.clone(), file.clone(), names));
            out.push(page(&format!("{COMMAND_DIR}/{file}"), &title, "", entries));
        }
    }

    if !listing.is_empty() {
        let rows = listing
            .iter()
            .map(|(title, file, names)| {
                // The command is code; a suffix such as ": consuming" stays prose.
                let text = match title.split_once(':') {
                    Some((command, rest)) if command.starts_with("ocx ") => format!("`{command}`:{rest}"),
                    _ if title.starts_with("ocx ") => format!("`{title}`"),
                    _ => title.clone(),
                };
                format!("| [{text}](./{file}) | {names} |")
            })
            .collect::<Vec<_>>()
            .join("\n");
        index_entries.push(entry(vec![
            "## Command pages {#command-pages}".to_owned(),
            "Every command is documented on the page of its group.".to_owned(),
            format!("| Page | Commands |\n| --- | --- |\n{rows}"),
        ]));
    }
    let levels = model
        .commands
        .iter()
        .filter(|command| command.stability != "stable")
        .map(|command| format!("| `ocx {}` | {} |", command.path.join(" "), command.stability))
        .collect::<Vec<_>>()
        .join("\n");
    if !levels.is_empty() {
        index_entries.push(entry(vec![
            "## Stability levels {#stability-levels}".to_owned(),
            "Every other command this reference documents is stable. See [Stability](../../stability.md#levels) for what each level promises."
                .to_owned(),
            format!("| Command | Level |\n| --- | --- |\n{levels}"),
        ]));
    }
    moved.push(("exit-codes".to_owned(), "../exit-codes.md".to_owned()));
    moved.sort();
    let rows = moved
        .iter()
        .map(|(id, target)| format!("| `{id}` | [{}]({target}) |", target.trim_start_matches("./")))
        .collect::<Vec<_>>()
        .join("\n");
    index_entries.push(entry(vec![
        "## Anchors on other pages {#moved-anchors}".to_owned(),
        "These anchors resolve on the page listed.".to_owned(),
        format!("| Anchor | Page |\n| --- | --- |\n{rows}"),
    ]));
    out.push(page(
        &format!("{COMMAND_DIR}/index.md"),
        "Command line",
        "Options before the command name apply to every command, and those marked below also work after it. Each command group has its own page.",
        index_entries,
    ));

    out.push(env_page(&model.env_vars));
    out.push(keys_page(
        &KeysPage {
            path: "reference/configuration.md",
            title: "Configuration",
            intro: "Keys of `config.toml`, from the published config schema. Tiers, precedence and the kill switch are in [Configuration](../explanation/configuration.mdx).",
            prefix: "keys",
            overrides: CONFIG_ID_OVERRIDES,
            see: CONFIG_SEE,
            defaults: CONFIG_EFFECTIVE_DEFAULTS,
            variables: CONFIG_VARIABLES,
        },
        &model.config_keys,
        vec![config_locations()],
    ));
    out.push(keys_page(
        &KeysPage {
            path: "reference/project-file.md",
            title: "Project file",
            intro: "Keys of `ocx.toml`, from the published project schema. An unknown key is a parse error (exit 78), except in a `[trust]` table, where OCX ignores it and warns on stderr; `config.toml`-only keys such as `[shell]`, `[update]` and `toolchain_dir` are refused here.\n\nA `[telemetry]` table is refused too, with exit 78 (`telemetry_section_in_project`). [Telemetry](../guides/telemetry.mdx) is configured in `config.toml`.",
            prefix: "project",
            overrides: PROJECT_ID_OVERRIDES,
            see: PROJECT_SEE,
            defaults: &[],
            variables: &[],
        },
        &model.project_keys,
        Vec::new(),
    ));
    out.push(config_document_page(&model.config_document_keys));
    out.push(rule_document_page(&model.rule_document_keys, &model.version_vectors));
    out.push(exit_page(&model.exit_codes));
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// A command with its claimed anchor.
type Claimed<'a> = (&'a CommandEntry, String);

/// `(page suffix, file, commands)`: one page of a command group.
type GroupPage<'a> = (&'static str, String, Vec<Claimed<'a>>);

/// The pages of one group; only [`SPLIT_GROUP`] spans more than one.
fn split<'a>(name: &str, commands: Vec<Claimed<'a>>) -> Result<Vec<GroupPage<'a>>, DocsError> {
    // `index.md` is the landing page, so the `index` group cannot take its own name.
    let stem = if name == "index" { "index-commands" } else { name };
    let pages = if name == SPLIT_GROUP {
        let mut pages: Vec<GroupPage<'a>> = SPLIT_PAGES
            .iter()
            .map(|(suffix, _)| (*suffix, format!("{stem}-{suffix}.md"), Vec::new()))
            .collect();
        for claimed in commands {
            let word = claimed.0.path.get(1).map(String::as_str);
            let index = match word {
                None => 0,
                Some(word) => SPLIT_PAGES
                    .iter()
                    .position(|(_, members)| members.contains(&word))
                    .ok_or_else(|| DocsError::UngroupedCommand {
                        command: claimed.0.path.join(" "),
                    })?,
            };
            pages[index].2.push(claimed);
        }
        pages
    } else {
        vec![("", format!("{stem}.md"), commands)]
    };
    for (_, file, chunk) in &pages {
        if chunk.len() > MAX_ENTRIES_PER_PAGE {
            return Err(DocsError::PageTooLarge {
                page: PathBuf::from(format!("{COMMAND_DIR}/{file}")),
                entries: chunk.len(),
            });
        }
    }
    Ok(pages)
}

/// Hands out anchors; a taken one is retried behind the owner's prefix, then numbered.
#[derive(Default)]
struct Ids(BTreeSet<String>);

impl Ids {
    fn claim(&mut self, base: &str, prefix: &str) -> String {
        let mut id = base.to_owned();
        if self.0.contains(&id) {
            id = format!("{prefix}-{base}");
        }
        let mut number = 2;
        while self.0.contains(&id) {
            id = format!("{prefix}-{base}-{number}");
            number += 1;
        }
        self.0.insert(id.clone());
        id
    }
}

/// The id a global flag heading claims first; `--global` would collide with the `global-` prefix.
fn global_flag_base(long: &str) -> String {
    if long == "global" {
        "global-flag".to_owned()
    } else {
        format!("arg-{long}")
    }
}

/// The anchor the command had on the single command page.
fn command_id(path: &[String]) -> String {
    match path.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["env"] => "env-root".to_owned(),
        ["package", "deps"] => "deps".to_owned(),
        ["package", "which"] => "which".to_owned(),
        _ => path.join("-"),
    }
}

/// The anchor of a variable declared by OCX; foreign ones take `external-` on top.
fn env_slug(name: &str) -> String {
    if name == "OCX_TOOLCHAIN_DIR" {
        return "ocx-toolchain_dir".to_owned();
    }
    kebab(&name.replace(['{', '}'], ""))
}

fn env_id(var: &EnvVarEntry) -> String {
    let slug = env_slug(&var.name);
    if var.visibility == "foreign" {
        format!("external-{slug}")
    } else {
        slug
    }
}

fn key_id(key: &str, prefix: &str, overrides: &[(&str, &str)]) -> String {
    if let Some((_, id)) = overrides.iter().find(|(name, _)| *name == key) {
        return (*id).to_owned();
    }
    let segments: Vec<String> = key
        .split('.')
        .filter(|segment| *segment != "<name>")
        .map(kebab)
        .collect();
    format!("{prefix}-{}", segments.join("-"))
}

/// Lowercase, every run of non-alphanumerics a single hyphen, none at either end.
fn kebab(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn page(path: &str, title: &str, intro: &str, entries: Vec<String>) -> Page {
    let mut body = format!("---\ntitle: \"{title}\"\n---\n<!-- doc_type: reference -->\n");
    if !intro.is_empty() {
        body.push('\n');
        body.push_str(intro);
        body.push('\n');
    }
    for entry in entries {
        body.push('\n');
        body.push_str(&entry);
    }
    Page {
        path: PathBuf::from(path),
        body,
    }
}

/// Blocks joined by blank lines, ending in one newline.
fn entry(blocks: Vec<String>) -> String {
    let mut text = blocks
        .into_iter()
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    text.push('\n');
    text
}

fn command_entry(command: &CommandEntry, id: &str) -> String {
    let mut blocks = vec![
        format!("## `ocx {}` {{#{id}}}", command.path.join(" ")),
        prose(&sentence(&command.summary)),
        prose(&command.description),
    ];
    if !command.aliases.is_empty() {
        let aliases = command
            .aliases
            .iter()
            .map(|alias| format!("`{alias}`"))
            .collect::<Vec<_>>();
        blocks.push(format!("- Alias: {}", aliases.join(", ")));
    }
    if !command.usage.is_empty() {
        blocks.push(format!("```text\n{}\n```", command.usage));
    }
    if !command.flags.is_empty() {
        let mut flags = command.flags.iter().collect::<Vec<_>>();
        flags.sort_by(|a, b| a.long.cmp(&b.long));
        let rows = flags
            .into_iter()
            .map(|flag| {
                format!(
                    "| {} | {} | {} |",
                    flag_name(flag),
                    pipe_safe(&flag.value.as_ref().map(|value| flag_value(value)).unwrap_or_default()),
                    cell(&flag.help)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        blocks.push(format!("| Flag | Value | Description |\n| --- | --- | --- |\n{rows}"));
    }
    entry(blocks)
}

fn global_flag_entry(flag: &FlagEntry, id: &str) -> String {
    let mut facts = Vec::new();
    if let Some(short) = flag.short {
        facts.push(format!("- Short: `-{short}`"));
    }
    if let Some(value) = &flag.value {
        facts.push(format!("- Value: {}", flag_value(value)));
    }
    if let Some(var) = &flag.env {
        facts.push(format!("- Environment: [`{var}`](../environment.md#{})", env_slug(var)));
    }
    if flag.global {
        facts.push("- Also accepted after the command name".to_owned());
    }
    entry(vec![
        format!("## `--{}` {{#{id}}}", flag.long),
        prose(&sentence(&flag.help)),
        prose(&flag.description),
        facts.join("\n"),
    ])
}

fn flag_name(flag: &FlagEntry) -> String {
    match flag.short {
        Some(short) => format!("`--{}`, `-{short}`", flag.long),
        None => format!("`--{}`", flag.long),
    }
}

/// A heading that gathers the variables below it; `members` is empty for a visibility group.
struct EnvGroup {
    id: &'static str,
    title: &'static str,
    intro: &'static str,
    members: &'static [&'static str],
}

const INTERNAL_GROUP: EnvGroup = EnvGroup {
    id: "internal",
    title: "Internal",
    intro: "Variables OCX writes and reads for its own plumbing. Do not set them by hand unless an entry says so.",
    members: &[],
};
const EXTERNAL_GROUP: EnvGroup = EnvGroup {
    id: "external",
    title: "External",
    intro: "Variables set by the system or by other tools, which OCX reads.",
    members: &[],
};
/// Foreign variables that share one heading, in page order.
const EXTERNAL_THEMES: &[EnvGroup] = &[
    EnvGroup {
        id: "external-shell-terminal",
        title: "Shell and terminal",
        intro: "The login shell, the terminal type and the directory zsh reads its startup files from.",
        members: &["SHELL", "TERM", "ZDOTDIR"],
    },
    EnvGroup {
        id: "external-user-name",
        title: "User name",
        intro: "The account name, which execution records store as a readable label.",
        members: &["LOGNAME", "USER", "USERNAME"],
    },
    EnvGroup {
        id: "external-windows-directories",
        title: "Windows system directories",
        intro: "Directories Windows sets, which OCX reads to refuse a system location for `toolchain_dir`.",
        members: &[
            "APPDATA",
            "ProgramData",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "SYSTEMROOT",
            "SystemRoot",
        ],
    },
];

/// `(variable, "--long", target)`: a variable that mirrors a flag of one command rather than a root flag.
const COMMAND_FLAGS: &[(&str, &str, &str)] = &[(
    "OCX_NO_MODIFY_PATH",
    "--no-modify-path",
    "./command-line/self.md#self-setup",
)];

/// The four value forms a secret variable accepts, and how a reference resolves or fails.
const SECRET_REFERENCES: &str = "A secret variable, and a few user-name variables, accept a reference in place of the value.\n\n| Form | Reads |\n| --- | --- |\n| literal | The value as written |\n| `file://<path>` | The file's contents |\n| `env://<NAME>` | The value of the variable `NAME` |\n| `plain://<text>` | The text after the prefix, taken literally |\n\n- Resolution: one step. A reference never chains, so a target that is itself a reference is read literally.\n- File size: at most 64 KiB, with trailing CR and LF characters removed.\n- Encoding: a file is read as UTF-8, with one leading byte order mark removed. A UTF-16 file is refused.\n- Failure: a reference that cannot be resolved fails the command, never an anonymous request. The exception is `OCX_TELEMETRY_HEADERS`: telemetry turns off for the run with one warning, and the exit code is unchanged.\n- Targets: an `env://` target is an ordinary variable. Children inherit it, as they inherit the variable that carries the reference, and a nested `ocx` resolves the reference against its own environment.\n- Not Unicode: a reference or an `env://` target that is not valid Unicode fails the command. Any other such value reads as unset.\n- `ocx exec --env NAME`: the child receives the reference text, not the resolved value, and may resolve it itself.";

/// The boolean vocabulary every `Bool` variable shares, and the four that refuse a value outside it.
const TRUTHY_VALUES: &str = "A boolean variable reads these spellings in any case.\n\n| Reads as | Spellings |\n| --- | --- |\n| On | `1`, `y`, `yes`, `on`, `true` |\n| Off | `0`, `n`, `no`, `off`, `false` |\n\n- A public `OCX_*` boolean exits 78 naming the variable on any other value.\n- A boolean owned by another tool, such as `CI`, logs a warning and uses its default.";

/// `(variable, link text, target)`: the command reference or guide that uses a variable that names no flag.
const ENV_SEE: &[(&str, &str, &str)] = &[
    ("ALL_PROXY", "Proxy and corporate CA", "../integration/proxy-and-ca.mdx"),
    (
        "CI",
        "Run OCX unattended in a pipeline",
        "../integration/unattended-ci.mdx",
    ),
    (
        "DOCKER_CONFIG",
        "Authenticate with a private registry",
        "../guides/authenticate.mdx",
    ),
    (
        "HTTPS_PROXY",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    (
        "HTTP_PROXY",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    ("NO_PROXY", "Proxy and corporate CA", "../integration/proxy-and-ca.mdx"),
    ("OCX_ALLOW_YANKED", "Public index", "../explanation/public-index.mdx"),
    (
        "OCX_ANNOUNCE_GIT_TOKEN",
        "Announce from CI",
        "../publishing/announce-from-ci.md",
    ),
    (
        "OCX_ANNOUNCE_GIT_USERNAME",
        "Announce from CI",
        "../publishing/announce-from-ci.md",
    ),
    (
        "OCX_ANNOUNCE_TOKEN",
        "Announce from CI",
        "../publishing/announce-from-ci.md",
    ),
    (
        "OCX_AUTH_{REGISTRY}_TOKEN",
        "Authenticate with a private registry",
        "../guides/authenticate.mdx",
    ),
    (
        "OCX_AUTH_{REGISTRY}_TYPE",
        "Authenticate with a private registry",
        "../guides/authenticate.mdx",
    ),
    (
        "OCX_AUTH_{REGISTRY}_USER",
        "Authenticate with a private registry",
        "../guides/authenticate.mdx",
    ),
    (
        "OCX_BINARY_PIN",
        "Launcher forwarding",
        "../explanation/launcher-forwarding.md",
    ),
    (
        "OCX_CEILING_PATH",
        "ocx.toml in depth",
        "../guides/project-toolchain.mdx",
    ),
    (
        "OCX_CONSENT_NAMESPACES",
        "Consent grammar",
        "../explanation/shell-consent.mdx",
    ),
    (
        "OCX_CONSENT_PATHS",
        "Consent grammar",
        "../explanation/shell-consent.mdx",
    ),
    (
        "OCX_DEFAULT_REGISTRY",
        "Configure OCX defaults",
        "../guides/configure-ocx.mdx",
    ),
    (
        "OCX_EXTRA_CA_CERTS",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    ("OCX_HOME", "Storage", "../explanation/storage.mdx"),
    (
        "OCX_IDENTITY_TOKEN",
        "Sign a release",
        "../publishing/sign-a-release.mdx",
    ),
    (
        "OCX_INSECURE_REGISTRIES",
        "Use a corporate mirror",
        "../guides/corporate-mirror.mdx",
    ),
    ("OCX_KEY_PASSWORD", "Sign a release", "../publishing/sign-a-release.mdx"),
    (
        "OCX_LAZY_MODE",
        "Deferred packages",
        "../explanation/deferred-packages.mdx",
    ),
    (
        "OCX_LAZY_REPORT",
        "Deferred packages",
        "../explanation/deferred-packages.mdx",
    ),
    (
        "OCX_LOG_CONSOLE",
        "`--log-level`",
        "./command-line/index.md#arg-log-level",
    ),
    (
        "OCX_MANAGED_CONFIG",
        "Manage configuration for a fleet",
        "../guides/manage-config-centrally.mdx",
    ),
    (
        "OCX_MIRRORS",
        "Use a corporate mirror",
        "../guides/corporate-mirror.mdx",
    ),
    (
        "OCX_NO_CODESIGN",
        "Platform problems",
        "../troubleshooting/platforms.mdx",
    ),
    (
        "OCX_NO_COMPLETION",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    ("OCX_NO_CONFIG", "Configuration", "../explanation/configuration.mdx"),
    (
        "OCX_NO_CONFIG_REFRESH",
        "Managed configuration",
        "../explanation/managed-configuration.md",
    ),
    ("OCX_NO_CONSENT", "Consent grammar", "../explanation/shell-consent.mdx"),
    (
        "OCX_NO_HOOK",
        "Shell integration",
        "../explanation/shell-integration.mdx",
    ),
    ("OCX_NO_PROJECT", "ocx.toml in depth", "../guides/project-toolchain.mdx"),
    (
        "OCX_NO_UPDATE_CHECK",
        "Update or uninstall OCX",
        "../guides/update-ocx.mdx",
    ),
    (
        "OCX_NO_VERIFY",
        "Verify what you install",
        "../guides/verify-installs.mdx",
    ),
    (
        "OCX_PATCHES",
        "Patch packages for your infrastructure",
        "../guides/patch-packages.mdx",
    ),
    (
        "OCX_PATCH_SNAPSHOT",
        "Patch packages for your infrastructure",
        "../guides/patch-packages.mdx",
    ),
    (
        "OCX_RECORDS_DIR",
        "Execution records",
        "../explanation/execution-records.mdx",
    ),
    (
        "OCX_RECORDS_NAME",
        "Execution records",
        "../explanation/execution-records.mdx",
    ),
    ("OCX_SELF_UPDATE", "Update or uninstall OCX", "../guides/update-ocx.mdx"),
    ("OCX_SIGNING_KEY", "Sign a release", "../publishing/sign-a-release.mdx"),
    (
        "OCX_SIGSTORE_TRUSTED_ROOT",
        "Self-hosted Sigstore",
        "../guides/self-hosted-sigstore.mdx",
    ),
    (
        "OCX_TOOLCHAIN_ACTIVATE",
        "Toolchain activation",
        "../explanation/toolchain-activation.mdx",
    ),
    (
        "OCX_TOOLCHAIN_DIR",
        "ocx.toml in depth",
        "../guides/project-toolchain.mdx",
    ),
    (
        "OCX_TOOLCHAIN_PINNED",
        "Toolchain activation",
        "../explanation/toolchain-activation.mdx",
    ),
    (
        "OCX_TOOLCHAIN_UPDATE",
        "Update or uninstall OCX",
        "../guides/update-ocx.mdx",
    ),
    (
        "OCX_UPDATE_CHECK_INTERVAL",
        "Update or uninstall OCX",
        "../guides/update-ocx.mdx",
    ),
    (
        "SSL_CERT_DIR",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    (
        "SSL_CERT_FILE",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    ("all_proxy", "Proxy and corporate CA", "../integration/proxy-and-ca.mdx"),
    (
        "http_proxy",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    (
        "https_proxy",
        "Proxy and corporate CA",
        "../integration/proxy-and-ca.mdx",
    ),
    ("no_proxy", "Proxy and corporate CA", "../integration/proxy-and-ca.mdx"),
];

fn env_page(vars: &[EnvVarEntry]) -> Page {
    let named = |visibility: &str, keep: &dyn Fn(&EnvVarEntry) -> bool| {
        let mut found = vars
            .iter()
            .filter(|var| var.visibility == visibility && keep(var))
            .collect::<Vec<_>>();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    };
    let themed = |var: &EnvVarEntry| {
        EXTERNAL_THEMES
            .iter()
            .any(|group| group.members.contains(&var.name.as_str()))
    };
    let mut sections = vec![
        (None, named("public", &|_| true)),
        (Some(&INTERNAL_GROUP), named("plumbing", &|_| true)),
        (Some(&EXTERNAL_GROUP), named("foreign", &|var| !themed(var))),
    ];
    for group in EXTERNAL_THEMES {
        let members = named("foreign", &|var| group.members.contains(&var.name.as_str()));
        sections.push((Some(group), members));
    }
    let mut ids = Ids::default();
    let mut entries = vec![
        entry(vec![
            format!("## Truthy values {{#{}}}", ids.claim("truthy-values", "group")),
            TRUTHY_VALUES.to_owned(),
        ]),
        entry(vec![
            format!("## Secret references {{#{}}}", ids.claim("secret-references", "group")),
            SECRET_REFERENCES.to_owned(),
        ]),
    ];
    for (group, members) in sections {
        if members.is_empty() {
            continue;
        }
        if let Some(group) = group {
            let id = ids.claim(group.id, "group");
            entries.push(entry(vec![
                format!("## {} {{#{id}}}", group.title),
                group.intro.to_owned(),
            ]));
        }
        for var in members {
            let id = ids.claim(&env_id(var), &kebab(&var.name));
            let mut facts = vec![
                format!("- Audience: {}", var.visibility),
                format!("- Value: `{}`", var.value),
            ];
            facts.extend(format_fact(VALUE_FORMAT_VARIABLES, &var.name));
            if var.accepts_reference {
                facts.push(
                    "- Value forms: literal, `file://<path>`, `env://<NAME>`, `plain://<text>`; see [Secret references](#secret-references)"
                        .to_owned(),
                );
            }
            if let Some(flag) = &var.flag {
                facts.push(format!(
                    "- Flag: [`{flag}`](./command-line/index.md#{})",
                    global_flag_base(flag.trim_start_matches('-'))
                ));
            }
            if let Some((_, flag, target)) = COMMAND_FLAGS.iter().find(|(name, _, _)| *name == var.name) {
                facts.push(format!("- Flag: [`{flag}`]({target})"));
            }
            if let Some((_, label, target)) = ENV_SEE.iter().find(|(name, _, _)| *name == var.name) {
                facts.push(format!("- See: [{label}]({target})"));
            }
            entries.push(entry(vec![
                format!("## `{}` {{#{id}}}", var.name.replace('{', "<").replace('}', ">")),
                prose(&var.summary),
                prose(&var.description),
                facts.join("\n"),
            ]));
        }
    }
    page(
        "reference/environment.md",
        "Environment",
        "Every variable OCX reads, sets or lists as external, public ones first, linking the root flag a variable stands in for; test seams are excluded. [ocx-mirror](https://github.com/ocx-sh/ocx-mirror/blob/main/docs/reference/environment.md) documents its own variables.",
        entries,
    )
}

/// The fixed text and lookup tables of one keys page; the keys themselves come from the model.
#[derive(Clone, Copy)]
struct KeysPage<'a> {
    path: &'a str,
    title: &'a str,
    intro: &'a str,
    prefix: &'a str,
    overrides: &'a [(&'a str, &'a str)],
    see: &'a [(&'a str, &'a str, &'a str)],
    defaults: &'a [(&'a str, &'a str)],
    variables: &'a [(&'a str, &'a str, &'a str, &'a str)],
}

fn keys_page(spec: &KeysPage, keys: &[KeyEntry], leading: Vec<String>) -> Page {
    let KeysPage {
        path,
        title,
        intro,
        prefix,
        overrides,
        see,
        defaults,
        variables,
    } = *spec;
    let mut keys = keys.iter().collect::<Vec<_>>();
    keys.sort_by(|a, b| a.key.cmp(&b.key));
    let mut ids = Ids::default();
    let entries = leading
        .into_iter()
        .chain(keys.into_iter().map(|key| {
            let id = ids.claim(&key_id(&key.key, prefix, overrides), &kebab(&key.key));
            let mut facts = Vec::new();
            if !key.type_name.is_empty() {
                facts.push(format!("- Type: `{}`", key.type_name));
            }
            facts.extend(format_fact(VALUE_FORMAT_KEYS, &key.key));
            if !key.values.is_empty() {
                facts.push(values_fact(&key.values));
            }
            if let Some((_, effective)) = defaults.iter().find(|(name, _)| *name == key.key) {
                facts.push(format!("- Default: {effective}"));
            } else if let Some(default) = &key.default {
                facts.push(match default.as_str() {
                    "null" => "- Default: unset".to_owned(),
                    other => format!("- Default: `{other}`"),
                });
            }
            if let Some(var) = &key.env {
                facts.push(format!("- Environment: `{var}`"));
            }
            for (_, relation, var, note) in variables.iter().filter(|(name, ..)| *name == key.key) {
                let note = if note.is_empty() {
                    String::new()
                } else {
                    format!(" ({note})")
                };
                facts.push(format!(
                    "- {relation}: [`{var}`](./environment.md#{}){note}",
                    env_slug(var)
                ));
            }
            let exact = see.iter().filter(|(prefix, ..)| *prefix == key.key).collect::<Vec<_>>();
            let rows = if exact.is_empty() {
                see.iter()
                    .find(|(prefix, ..)| covers(prefix, &key.key))
                    .into_iter()
                    .collect()
            } else {
                exact
            };
            if !rows.is_empty() {
                let links = rows
                    .iter()
                    .map(|(_, label, target)| format!("[{label}]({target})"))
                    .collect::<Vec<_>>();
                facts.push(format!("- See: {}", links.join(", ")));
            }
            entry(vec![
                format!("## `{}` {{#{id}}}", key.key),
                prose(&key.summary),
                facts.join("\n"),
            ])
        }))
        .collect();
    page(path, title, intro, entries)
}

/// Whether `key` is `prefix` or nested under it.
fn covers(prefix: &str, key: &str) -> bool {
    key == prefix || key.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.'))
}

/// The accepted values of a key, one line when none has a meaning and a nested list when any does.
fn values_fact(values: &[(String, String)]) -> String {
    if values.iter().all(|(_, meaning)| meaning.is_empty()) {
        let names = values.iter().map(|(value, _)| format!("`{value}`")).collect::<Vec<_>>();
        return format!("- Values: {}", names.join(", "));
    }
    let rows = values
        .iter()
        .map(|(value, meaning)| match meaning.is_empty() {
            true => format!("  - `{value}`"),
            false => format!("  - `{value}`: {}", escape(meaning)),
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("- Values:\n{rows}")
}

/// `reference/config-document.md`: the keys a `config.v2` document adds to `config.toml`.
fn config_document_page(keys: &[KeyEntry]) -> Page {
    keys_page(
        &KeysPage {
            path: "reference/config-document.md",
            title: "Config document",
            intro: "A `config.v2` document is a TOML document published as an OCI artifact. It carries the three header keys `requires`, `extends` and `successor`, the new `[facts]` and `patches.sources` keys, and every key of `config.toml`, which [Configuration](./configuration.md) lists; unknown keys are ignored, so the published JSON schema is where a typo shows.",
            prefix: "config-document",
            overrides: &[],
            see: &[
                (
                    "requires",
                    "Manage configuration for a fleet",
                    "../guides/manage-config-centrally.mdx",
                ),
                (
                    "extends",
                    "Manage configuration for a fleet",
                    "../guides/manage-config-centrally.mdx",
                ),
                ("successor", "Move to config.v2", "../guides/move-to-config-v2.mdx"),
                ("facts", "Configure OCX defaults", "../guides/configure-ocx.mdx"),
                (
                    "patches.sources",
                    "Patch packages for your infrastructure",
                    "../guides/patch-packages.mdx",
                ),
            ],
            defaults: &[],
            variables: &[],
        },
        keys,
        Vec::new(),
    )
}

/// `reference/rule-document.md`: the fields of a `patch.v2` rule document, the version grammar and its vectors.
fn rule_document_page(keys: &[KeyEntry], vectors: &[VersionVector]) -> Page {
    let mut page = keys_page(
        &KeysPage {
            path: "reference/rule-document.md",
            title: "Rule document",
            intro: "A rule document is the TOML content of a `patch.v2` rule set. Each `[[rule]]` names companion packages and the conditions under which they apply, and its `when` and `unless` are lists of conditions that take the same fields.",
            prefix: "rule-document",
            overrides: &[],
            see: &[(
                "rule",
                "Patch packages for your infrastructure",
                "../guides/patch-packages.mdx",
            )],
            defaults: &[],
            variables: &[],
        },
        keys,
        Vec::new(),
    );
    page.body.push('\n');
    page.body.push_str(&version_grammar_entry(vectors));
    page
}

const VERSION_GRAMMAR: &str = "An entry of `values` under `match = \"version\"`, and the `ocx` key of `requires`, is a version line or a range.\n\n```text\nentry      = line | range\nline       = version\nrange      = comparator *( 1*SP comparator )\ncomparator = op version\nop         = \">=\" | \">\" | \"<=\" | \"<\"\nversion    = [variant-]major[.minor[.patch[-prerelease][_build]]]\n```\n\n- A list of entries means any of. A space inside a range means all of.\n- No other operator exists: `~`, `^`, `!=`, `||`, `,`, `*` and `=` are refused.\n- A bound denotes its whole line, so `>=17` admits `17.0.0-rc1` and `<17` excludes every `17.x`.\n- A candidate with a missing minor or patch reads it as `0`.\n- The candidate variant must equal the entry variant, and every comparator of one range states the same variant.\n- Prerelease and build ids compare part by part between dots. Two numbers compare as numbers, a number sorts before text, and digits inside text compare as numbers, so `rc2` sorts before `rc10`.\n- Entries are not trimmed. A refused entry is cannot-evaluate with the reason `invalid_value`.";

/// The grammar and the test vectors, every row of the version-matcher table.
fn version_grammar_entry(vectors: &[VersionVector]) -> String {
    let rows = vectors
        .iter()
        .map(|row| format!("| {} | {} | {} | {} |", row.entry, row.candidate, row.result, row.note))
        .collect::<Vec<_>>()
        .join("\n");
    entry(vec![
        "## Version matcher {#rule-document-version-matcher}".to_owned(),
        VERSION_GRAMMAR.to_owned(),
        format!(
            "The test vectors every implementation must reproduce:\n\n| Entry | Candidate | Result | Note |\n| --- | --- | --- | --- |\n{rows}"
        ),
    ])
}

fn exit_page(codes: &[ExitCodeEntry]) -> Page {
    let retired = ocx_exit::RETIRED
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let mut codes = codes.iter().collect::<Vec<_>>();
    codes.sort_by_key(|code| code.code);
    let range = specific_codes_sentence(codes.iter().map(|code| code.code).filter(|code| *code > SYSEXITS_MAX));
    let entries = codes
        .into_iter()
        .map(|code| {
            let facts = if code.kind.is_empty() {
                String::new()
            } else {
                format!("- Error kind: `{}`", code.kind)
            };
            let slugs = if code.slugs.is_empty() {
                String::new()
            } else {
                let rows = code
                    .slugs
                    .iter()
                    .map(|slug| format!("| `{}` | {} |", slug.slug, cell(&slug.summary)))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!("| Slug | Meaning |\n| --- | --- |\n{rows}")
            };
            entry(vec![
                format!("## `{}` {} {{#exit-{}}}", code.code, code.name, code.code),
                sentence(&code.summary),
                facts,
                slugs,
            ])
        })
        .collect();
    page(
        "reference/exit-codes.md",
        "Exit codes",
        &format!(
            "Codes follow BSD sysexits.h where one fits.{range}\n\nValues are frozen from 0.7.0 ([stability](../stability.md#release-line)), so branching on `$?` is supported. Exit numbers {retired} are retired and never reused.\n\nUnder `--format json` a failure names its code's kind and its slug in the [error document](./machine-interface.md#machine-interface-error-document)."
        ),
        entries,
    )
}

/// The highest number BSD `sysexits.h` assigns.
const SYSEXITS_MAX: u8 = 78;

/// Names the OCX-specific codes as runs, so a gap left by a retired number never reads as a live code.
///
/// `codes` is ascending; the result is empty for none, else a sentence with a leading space.
fn specific_codes_sentence(codes: impl Iterator<Item = u8>) -> String {
    let mut runs: Vec<(u8, u8)> = Vec::new();
    for code in codes {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == code => *last = code,
            _ => runs.push((code, code)),
        }
    }
    let names: Vec<String> = runs
        .iter()
        .map(|(first, last)| match last - first {
            0 => first.to_string(),
            _ => format!("{first} to {last}"),
        })
        .collect();
    let (list, plural) = match names.as_slice() {
        [] => return String::new(),
        [only] => (only.clone(), runs[0].0 != runs[0].1),
        [head @ .., tail] => (format!("{} and {tail}", head.join(", ")), true),
    };
    match plural {
        true => format!(" Codes {list} are specific to OCX."),
        false => format!(" Code {list} is specific to OCX."),
    }
}

/// Ends the text with a full stop unless it already ends a sentence.
fn sentence(text: &str) -> String {
    let text = text.trim();
    match text.chars().last() {
        None => String::new(),
        Some('.' | '!' | '?' | ':') => text.to_owned(),
        Some(_) => format!("{text}."),
    }
}

/// Markdown-safe prose: a `<` outside a code span or a leading `#` would be read as markup.
fn prose(text: &str) -> String {
    let mut fenced = false;
    let mut lines = Vec::new();
    for line in text.trim().lines() {
        let line = line.trim_end();
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            lines.push(line.to_owned());
        } else if fenced || line.starts_with("    ") {
            lines.push(line.to_owned());
        } else {
            lines.push(escape(line));
        }
    }
    split_paragraphs(&lines.join("\n"))
}

/// Sentences a paragraph may hold on a reference page, as `test/lint/test_reference_shape.py` counts them.
const MAX_SENTENCES_PER_PARAGRAPH: usize = 2;

/// Starts a new paragraph after every second sentence of a run of prose lines; a shorter run is left as written.
fn split_paragraphs(text: &str) -> String {
    let mut out = Vec::new();
    let mut run: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let opens_fence = line.trim_start().starts_with("```");
        if opens_fence {
            fenced = !fenced;
        }
        if opens_fence || fenced || is_not_prose(line) {
            flush_run(&mut run, &mut out);
            out.push(line.to_owned());
        } else {
            run.push(line);
        }
    }
    flush_run(&mut run, &mut out);
    out.join("\n")
}

fn flush_run(run: &mut Vec<&str>, out: &mut Vec<String>) {
    if run.is_empty() {
        return;
    }
    let joined = run.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ");
    let sentences = sentences(&joined);
    if sentences.len() <= MAX_SENTENCES_PER_PARAGRAPH {
        out.extend(run.iter().map(|line| (*line).to_owned()));
    } else {
        let paragraphs = sentences
            .chunks(MAX_SENTENCES_PER_PARAGRAPH)
            .map(|group| group.join(" "));
        out.push(paragraphs.collect::<Vec<_>>().join("\n\n"));
    }
    run.clear();
}

/// A blank line, table row, list item, heading or markup line: not part of a paragraph.
fn is_not_prose(line: &str) -> bool {
    let line = line.trim_start();
    let list_marker = line
        .strip_prefix(['-', '*', '+'])
        .is_some_and(|rest| rest.starts_with(char::is_whitespace));
    let digits = line.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let numbered = digits.len() < line.len()
        && digits
            .strip_prefix(['.', ')'])
            .is_some_and(|rest| rest.starts_with(char::is_whitespace));
    line.is_empty() || line.starts_with(['|', '<', '#']) || line.starts_with(":::") || list_marker || numbered
}

/// The sentences of one paragraph. A terminator inside a code span or a link target, or ending `e.g.`, `i.e.`,
/// `etc.` or `vs.`, does not end one.
fn sentences(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let (mut found, mut start, mut index, mut code) = (Vec::new(), 0, 0, false);
    while index < bytes.len() {
        match bytes[index] {
            b'`' => code = !code,
            b']' if !code && text[index..].starts_with("](") => {
                index += text[index..].find(')').unwrap_or(0);
            }
            b'.' | b'!' | b'?' if !code => {
                while index + 1 < bytes.len() && matches!(bytes[index + 1], b'.' | b'!' | b'?') {
                    index += 1;
                }
                let ends_word = index + 1 == bytes.len() || bytes[index + 1].is_ascii_whitespace();
                if ends_word && !ends_abbreviation(&text[..=index]) {
                    found.push(text[start..=index].trim());
                    start = index + 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    let tail = text[start..].trim();
    if tail.chars().any(|ch| ch.is_alphanumeric() || ch == '_') {
        found.push(tail);
    }
    found
}

fn ends_abbreviation(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["e.g.", "i.e.", "etc.", "vs."].iter().any(|abbreviation| {
        lower
            .strip_suffix(abbreviation)
            .is_some_and(|before| !before.ends_with(|ch: char| ch.is_alphanumeric() || ch == '_'))
    })
}

fn escape(line: &str) -> String {
    let mut out = String::new();
    if line.starts_with('#') {
        out.push('\\');
    }
    let mut code = false;
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        let width = ch.len_utf8();
        match ch {
            '`' => {
                code = !code;
                out.push(ch);
            }
            '<' if !code => match autolink(rest) {
                Some(link) => {
                    out.push_str(link);
                    rest = &rest[link.len()..];
                    continue;
                }
                None => out.push_str("\\<"),
            },
            _ => out.push(ch),
        }
        rest = &rest[width..];
    }
    out
}

/// The `<https://…>` at the start of `text`, which Markdown renders as a link and must not be escaped.
fn autolink(text: &str) -> Option<&str> {
    let end = text.find('>')?;
    let target = &text[1..end];
    let is_url = target.starts_with("https://") || target.starts_with("http://");
    (is_url && !target.contains(char::is_whitespace)).then(|| &text[..=end])
}

/// One table cell: whitespace collapsed to one line, markup and pipes escaped.
fn cell(text: &str) -> String {
    pipe_safe(&escape(&text.split_whitespace().collect::<Vec<_>>().join(" ")))
}

fn pipe_safe(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_duration_and_size_links_its_format() {
        // The key names come from the published schema, so a new key of these types is found without this list.
        fn typed(node: &serde_json::Value, found: &mut BTreeSet<String>) {
            if let Some(properties) = node.get("properties").and_then(|value| value.as_object()) {
                for (name, property) in properties {
                    let text = property.to_string();
                    if ["Duration", "Size", "PruneInterval"]
                        .iter()
                        .any(|kind| text.contains(&format!("\"#/$defs/{kind}\"")))
                    {
                        found.insert(name.clone());
                    }
                }
            }
            match node {
                serde_json::Value::Object(map) => map.values().for_each(|value| typed(value, found)),
                serde_json::Value::Array(items) => items.iter().for_each(|value| typed(value, found)),
                _ => {}
            }
        }
        let schema = crate::schema_for("config").expect("the config schema");
        let mut names = BTreeSet::new();
        typed(&serde_json::from_str(&schema).expect("JSON"), &mut names);
        assert!(names.contains("max_size"), "{names:?}");

        let pages = pages(&crate::docs::read::model()).expect("the pages render");
        let (mut keys, mut flags, mut variables) = (0, 0, 0);
        for page in &pages {
            for line in page.body.lines() {
                if line.contains("`DURATION`") || line.contains("`SIZE`") {
                    assert!(line.contains("value-formats.md#"), "{}: {line}", page.path.display());
                    flags += 1;
                }
            }
            for section in page.body.split("\n## `") {
                let heading = section.split('`').next().unwrap_or_default();
                let is_key = page.path.ends_with("configuration.md")
                    && heading.rsplit('.').next().is_some_and(|last| names.contains(last));
                let is_variable = VALUE_FORMAT_VARIABLES.iter().any(|(name, _)| *name == heading);
                if is_key || is_variable {
                    assert!(
                        section.contains("value-formats.md#"),
                        "{}: {heading}",
                        page.path.display()
                    );
                    keys += usize::from(is_key);
                    variables += usize::from(is_variable);
                }
            }
        }
        // Floors, so a reader that found nothing does not pass.
        assert!(keys >= 4 && flags >= 4 && variables >= 1, "{keys} {flags} {variables}");
    }

    #[test]
    fn only_a_reference_capable_variable_renders_the_value_forms_line() {
        let var = |name: &str, accepts_reference| EnvVarEntry {
            name: name.to_owned(),
            visibility: "public".to_owned(),
            value: "string".to_owned(),
            accepts_reference,
            ..EnvVarEntry::default()
        };
        let page = env_page(&[var("OCX_WITH", true), var("OCX_WITHOUT", false)]);
        let text = page.body;
        let section = |name: &str| {
            text.split("## `")
                .find(|part| part.starts_with(name))
                .unwrap_or_default()
                .to_owned()
        };
        assert!(section("OCX_WITH`").contains("Value forms: literal, `file://<path>`"));
        assert!(!section("OCX_WITHOUT`").contains("Value forms"));
        assert!(text.contains("## Secret references {#secret-references}"));
        assert!(text.contains("The exception is `OCX_TELEMETRY_HEADERS`: telemetry turns off for the run"));
        assert!(text.contains("with one leading byte order mark removed"));
        assert!(text.contains("Any other such value reads as unset."));
        assert!(text.contains("the child receives the reference text, not the resolved value"));
    }

    #[test]
    fn a_run_of_more_than_two_sentences_becomes_paragraphs_of_two() {
        let text = "One. Two. Three.\nFour. Five.";
        assert_eq!(split_paragraphs(text), "One. Two.\n\nThree. Four.\n\nFive.");
    }

    #[test]
    fn two_sentences_keep_their_line_breaks() {
        assert_eq!(split_paragraphs("One\nand two. Three."), "One\nand two. Three.");
    }

    #[test]
    fn code_spans_and_abbreviations_do_not_end_a_sentence() {
        let text = "Reads `a. B` (e.g. here) and more, i.e. now. Two. Three.";
        assert_eq!(
            split_paragraphs(text),
            "Reads `a. B` (e.g. here) and more, i.e. now. Two.\n\nThree."
        );
    }

    #[test]
    fn lists_fences_and_blank_lines_are_left_alone() {
        let text = "- One. Two. Three.\n\n```\nA. B. C.\n```";
        assert_eq!(split_paragraphs(text), text);
    }
}
