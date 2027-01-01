// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use clap::Parser;
use ocx_config::exec_state::{Inherited, RootFlags};
use ocx_console::{ColorMode, ColorModeConfig, DataInterface, FormatMode, Printer};

use crate::{api, options};

#[derive(Debug, Clone, Parser)]
pub struct ContextOptions {
    /// Path to the OCX configuration file.
    ///
    /// Takes one path. The `OCX_CONFIG` environment variable takes a list of paths separated like
    /// `PATH` (`:` on Unix, `;` on Windows); this flag loads after every file in that list. A path that
    /// contains the separator is refused, because a child OCX process would read it as a list (exit 78).
    /// The file must exist, or the command exits 79. To disable config discovery entirely, set `OCX_NO_CONFIG=1`.
    ///
    /// The file layers on top of the discovered system, user and `$OCX_HOME` files and of the
    /// managed tier; it does not replace them.
    // Root-only: a global arg copies its short into every subcommand, and `-c` was `--cascade` (ARGS-EVO-05).
    #[arg(short, long, value_name = "FILE")]
    pub config: Option<std::path::PathBuf>,

    /// Project directory, or the project file itself (project-tier toolchain
    /// config).
    ///
    /// A directory resolves to the `ocx.toml` inside it, so `--project .` and `--project
    /// /path/to/repo` both work; a file may have any name (like Cargo `--manifest-path`).
    /// `OCX_NO_PROJECT=1` disables project discovery.
    ///
    /// A path that does not exist exits 79, a directory with no `ocx.toml` exits 64, and an
    /// unreadable path exits 74.
    #[arg(long, value_name = "PATH")]
    pub project: Option<std::path::PathBuf>,

    /// Select the global toolchain (`$OCX_HOME/ocx.toml`) as the project
    /// file in effect, instead of discovering a project by CWD walk.
    ///
    /// Mutually exclusive with `--project`. Applies to this invocation only: a child OCX process selects its own tier.
    ///
    /// The global toolchain never composes into project resolution; `ocx exec` and `ocx package exec` stay hermetic and never read it.
    ///
    /// Before the subcommand `-g` means `--global`; after it, `-g` means `--group`. Nothing
    /// selects the global toolchain implicitly.
    // `-g` is `--group` after a subcommand (`options/group_selection.rs`); position disambiguates, do not unify.
    // Root-only for the same reason: `-g` is `--group` on subcommands (ARGS-EVO-05).
    #[arg(short = 'g', long, conflicts_with = "project")]
    pub global: bool,

    /// Run this command with another OCX version.
    ///
    /// Takes a version tag, a `sha256:` digest, both joined with `@`, or `none` for the installed OCX. Write it
    /// directly after `ocx`: it is read before the rest of the command line.
    // `app::pre_read` acts on it, on the raw arguments; declared so help, completion and `cli.json` show it.
    #[arg(long, value_name = "VERSION")]
    pub use_version: Option<String>,

    /// Route mutable lookups (tag list, catalog, tag->manifest) to the
    /// remote registry instead of the local index.
    ///
    /// Pure queries (`index list`, `index catalog`, `package description pull`) do **not** persist
    /// the result to the local index - use `ocx index update` to refresh the local index
    /// explicitly. Implies network access.
    ///
    /// Combined with `--offline` the result is "pinned-only mode": no tag or catalog lookup contacts
    /// a source. Any tag-addressed resolution that cannot be satisfied locally errors instead of
    /// silently falling back.
    #[arg(short = 'r', long, global = true)]
    pub remote: bool,

    /// Disable network access, except to read a signature or SBOM when no local copy passes the check.
    ///
    /// Tag->digest resolution must be satisfied by the local index or a digest-pinned identifier;
    /// unpinned tags missing from the local index exit 81. Run `ocx index update` online first,
    /// or switch to a digest-pinned identifier. Useful for hermetic CI runs and air-gapped
    /// environments.
    #[arg(long, global = true)]
    pub offline: bool,

    /// Freeze tag resolution to the local index; never fetch an unknown tag.
    ///
    /// A tag in the local index resolves from cache. A digest-pinned reference (or a tag
    /// `ocx.lock` pins) still fetches its content. An unpinned tag missing from the index
    /// errors. Populate the index first with `ocx index update` (refused under this flag, exit 81).
    ///
    /// Scoped to packages: patch companions and managed configuration still resolve live. Unlike
    /// `--offline` and Cargo's `--frozen`, the network stays reachable for known content.
    ///
    /// Conflicts with `--remote`.
    #[arg(long, global = true, conflicts_with = "remote")]
    pub frozen: bool,

    #[clap(flatten)]
    pub format: options::Format,

    /// Suppress the stdout report and progress bars (errors and warnings remain).
    ///
    /// When set, the CLI's structured report (table or JSON) is not printed
    /// and no transfer progress is rendered on stderr.
    #[arg(short = 'q', long, global = true)]
    pub quiet: bool,

    /// Limit how many root packages are pulled at once (default: unbounded).
    ///
    /// `0` means "use all logical cores" (GNU Parallel convention). Omitting the flag falls back to
    /// the `OCX_JOBS` environment variable; when neither is set, pulls run unbounded.
    ///
    /// Negative values are rejected at parse time.
    ///
    /// Caps only the outer dispatch - transitive dependency and layer
    /// extraction stay unbounded.
    // Capping the inner work too would deadlock it against an ancestor's permit.
    #[arg(long, value_name = "N")]
    pub jobs: Option<usize>,

    /// Overrides the local index home directory.
    ///
    /// The local index is a collection of per-source subtrees, one per configured registry or
    /// index, each holding tag roots plus their manifest data. Resolution can work fully
    /// offline once it is populated. This flag redirects the whole collection, replacing the default at
    /// `$OCX_HOME/index`.
    ///
    /// Digest-addressed lookups still consult the local index even under `--remote`; only tag
    /// listings and tag->manifest lookups route to the remote registry there.
    #[arg(long, value_name = "PATH")]
    pub index: Option<std::path::PathBuf>,

    /// Directory searched, read-only, for blobs before a registry is contacted.
    ///
    /// Repeat the flag to search several directories; any flag given replaces `OCX_BLOB_DIR` and
    /// `[blobs] dirs` whole. Every blob is checked against its digest. The directory must exist,
    /// or the command exits 79. The variable holds a list separated like `PATH`
    /// (`:` on Unix, `;` on Windows). More than 32 directories are refused (exit 78). A flag path
    /// that contains the separator is refused when a child OCX process is started, because the
    /// child would read it as a list (exit 78).
    #[arg(long, value_name = "PATH")]
    pub blob_dir: Vec<std::path::PathBuf>,

    /// Directory where blobs fetched from a registry are kept for later runs.
    ///
    /// Writable, unlike `--blob-dir`. Without a value from the flag, the variable or the config,
    /// fetched blobs are not kept.
    #[arg(long, value_name = "PATH")]
    pub cache_dir: Option<std::path::PathBuf>,

    /// The log level to use.
    ///
    /// Default `info`. Logs go to stderr, never stdout. At `info` and below a line reads `error: message` or `warning: message`;
    /// `debug` and `trace` add a timestamp and level.
    // Root-only for the same reason: `-l` was `--compression-level` (ARGS-EVO-05).
    #[arg(short, long, value_enum)]
    pub log_level: Option<crate::tracing_init::LogLevel>,

    // Read early by `ColorMode::from_args` in `App::run`; declared so clap accepts `--color` and lists it.
    /// When to use ANSI colors in output.
    ///
    /// Default `auto`: color only on a terminal. An explicit `--color` outranks `NO_COLOR`,
    /// `CLICOLOR` and `CLICOLOR_FORCE`.
    #[arg(long, global = true, value_enum, value_name = "WHEN", default_value_t = Default::default())]
    pub color: ColorMode,

    /// A root switch only the acceptance suite's second build has.
    #[cfg(feature = "__next")]
    #[arg(long)]
    pub successor_switch: bool,

    /// A root option with a value that only the acceptance suite's second build has.
    #[cfg(feature = "__next")]
    #[arg(long, value_name = "VALUE")]
    pub successor_value: Option<String>,

    /// The three switches as typed, captured by [`Self::apply_env`] before it folds the environment in.
    #[arg(skip)]
    typed: Option<TypedSwitches>,

    /// Set for the context that only downloads another version of ocx, which logs warnings only.
    #[arg(skip)]
    pub(crate) download_only: bool,
}

/// `--remote`, `--offline` and `--frozen` exactly as the command line gave them.
#[derive(Debug, Clone, Copy)]
struct TypedSwitches {
    remote: bool,
    offline: bool,
    frozen: bool,
}

/// The one refusal text for `--frozen` with `--remote`, shared by the typed and the env-sourced guard.
pub(crate) const FROZEN_REMOTE_REFUSAL: &str = "--frozen cannot be combined with --remote (OCX_FROZEN and OCX_REMOTE)";

impl ContextOptions {
    /// Turns on each root switch whose environment variable is truthy; a flag on the command line
    /// already won. Kept out of the clap build so the grammar's defaults stay literal.
    ///
    /// # Errors
    ///
    /// [`ocx_env::InvalidEnv`] when a variable declared to refuse an unparsable value holds one.
    pub fn apply_env(&mut self) -> Result<(), ocx_env::InvalidEnv> {
        ocx_env::check_declared()?;
        ocx_config::update::check_env()?;
        // An explicit `--log-level` outranks the environment filter, so a bad one is then never read.
        crate::tracing_init::LogSettings::default()
            .with_console_level(self.log_level)
            .check_env()?;
        // An ambient `OCX_*` folded in below must never read back as a flag the user typed, so the
        // first capture stands: a second call would see the first call's fold.
        let typed = *self.typed.get_or_insert(TypedSwitches {
            remote: self.remote,
            offline: self.offline,
            frozen: self.frozen,
        });
        for (flag, var) in [
            (&mut self.remote, &ocx_env::OCX_REMOTE),
            (&mut self.offline, &ocx_env::OCX_OFFLINE),
            (&mut self.frozen, &ocx_env::OCX_FROZEN),
            (&mut self.quiet, &ocx_env::OCX_QUIET),
        ] {
            *flag |= var.bool_or(false)?;
        }
        // The received header's narrowing outlives a child's `OCX_OFFLINE=0`; `credential_helper`
        // implies `offline`, so a helper's ocx never reaches the registry it resolves credentials for.
        // None of this is a typed root flag.
        let inherited = Inherited::from_process_env();
        let received = inherited.narrowing();
        self.offline |= received.offline;
        self.frozen |= received.frozen;
        // `remote` is neutral: the typed flag, then the parent's value, then the ambient variable.
        if !typed.remote
            && let Some(remote) = super::context::received_policy(&inherited).and_then(|policy| policy.remote)
        {
            self.remote = remote;
        }
        Ok(())
    }

    /// The root flags that may reach a child's policy, as typed on the command line: an ambient
    /// `OCX_OFFLINE`, `OCX_REMOTE` or `OCX_FROZEN` folded in by [`Self::apply_env`] is not one.
    pub fn root_flags(&self) -> RootFlags {
        let typed = self.typed.unwrap_or(TypedSwitches {
            remote: self.remote,
            offline: self.offline,
            frozen: self.frozen,
        });
        RootFlags {
            config: self.config.clone(),
            remote: typed.remote,
            offline: typed.offline,
            frozen: typed.frozen,
            index: self.index.clone(),
            blob_dir: (!self.blob_dir.is_empty()).then(|| self.blob_dir.clone()),
            cache_dir: self.cache_dir.clone(),
        }
    }

    /// Refuses a typed `--frozen` together with a typed `--remote`. clap's `conflicts_with` holds within
    /// one command level only, so `--frozen version --remote` passes it; the caller closes that gap.
    ///
    /// # Errors
    ///
    /// [`UsageError`](crate::error::UsageError) (exit `64`) when both were typed.
    pub fn refuse_frozen_with_remote(&self) -> Result<(), crate::error::UsageError> {
        let (frozen, remote) = self.typed.map_or((self.frozen, self.remote), |t| (t.frozen, t.remote));
        if frozen && remote {
            return Err(crate::error::UsageError::new(FROZEN_REMOTE_REFUSAL));
        }
        Ok(())
    }

    /// Builds the reporting [`Api`](api::Api); the only construction, shared by
    /// [`crate::app::Context::try_init`] and Context-free commands (`ocx version`).
    // A second construction site would drop `--color` or drift the format default.
    pub fn build_api(&self, color_config: ColorModeConfig) -> api::Api {
        // JSON is machine output: only an explicit `--color always` colours it, never env or a terminal.
        let stdout_color =
            color_config.stdout && (self.format.mode() != FormatMode::Json || matches!(self.color, ColorMode::Always));
        let printer = Printer::new(stdout_color, color_config.stderr);
        let data = DataInterface::new(printer);
        api::Api::new(self.format.mode(), data, self.quiet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_json(args: &[&str]) -> bool {
        ContextOptions::try_parse_from(args)
            .expect("args parse")
            .build_api(ColorModeConfig {
                stdout: false,
                stderr: false,
                relayed: false,
            })
            .is_json()
    }

    /// The flattened `Format` group reaches the `Api` the context builds —
    /// the wiring `options::format`'s own tests cannot see. Resolution
    /// semantics are covered there.
    /// The root switches read their variables after parsing, and a flag on the command line
    /// still turns one on when the variable is off.
    #[test]
    fn apply_env_refuses_an_invalid_update_interval() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_UPDATE_CHECK_INTERVAL, "someday");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        let error = options.apply_env().expect_err("someday is not a duration");
        assert_eq!(error.key, "OCX_UPDATE_CHECK_INTERVAL");
    }

    #[test]
    fn apply_env_turns_on_the_switches_whose_variables_are_set() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        let parsed = |args: &[&str]| {
            let mut options = ContextOptions::try_parse_from(args).expect("args parse");
            options.apply_env().expect("every variable holds a boolean");
            options
        };

        let plain = parsed(&["ocx", "--frozen"]);
        assert!(plain.frozen && !plain.offline && !plain.remote && !plain.global && !plain.quiet);

        for (key, value) in [
            (&ocx_env::OCX_OFFLINE, "1"),
            (&ocx_env::OCX_REMOTE, "yes"),
            (&ocx_env::OCX_QUIET, "on"),
        ] {
            env.set(key, value);
        }
        let from_env = parsed(&["ocx"]);
        assert!(from_env.offline && from_env.remote && from_env.quiet && !from_env.global);
        assert!(!from_env.frozen);
    }

    /// An exported `OCX_GLOBAL` selects nothing: only the `--global` flag does.
    #[test]
    fn an_exported_ocx_global_never_selects_the_global_tier() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set_raw("OCX_GLOBAL", "1");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        assert!(!options.global);

        let mut flagged = ContextOptions::try_parse_from(["ocx", "--global"]).expect("args parse");
        flagged.apply_env().expect("every variable holds a boolean");
        assert!(flagged.global);
    }

    /// A received `offline` narrowing outlives `OCX_OFFLINE=0` yet is not a typed root flag.
    #[test]
    fn a_received_offline_narrowing_holds_against_ambient_zero() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::__OCX_ENV_STATE, "2;n=offline");
        env.set(&ocx_env::OCX_OFFLINE, "0");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        assert!(options.offline);
        assert!(!options.root_flags().offline, "received narrowing is not a typed flag");
    }

    /// A received `frozen` narrowing outlives `OCX_FROZEN=0` yet is not a typed root flag.
    #[test]
    fn a_received_frozen_narrowing_holds_against_ambient_zero() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::__OCX_ENV_STATE, "2;n=frozen");
        env.set(&ocx_env::OCX_FROZEN, "0");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        assert!(options.frozen);
        assert!(!options.root_flags().frozen, "received narrowing is not a typed flag");
    }

    /// A parent's `--remote` reaches a child through the state, ahead of the ambient variable, and is no typed flag.
    #[test]
    fn a_received_remote_holds_without_the_public_variable() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        let state = ocx_config::exec_state::encode(&ocx_config::exec_state::ExecState {
            policy: ocx_config::exec_state::Policy {
                remote: Some(true),
                ..Default::default()
            },
            ..Default::default()
        })
        .value
        .expect("a default-sized state encodes");
        env.set(&ocx_env::__OCX_ENV_STATE, state);
        let apply = |args: &[&str]| {
            let mut options = ContextOptions::try_parse_from(args).expect("args parse");
            options.apply_env().expect("every variable holds a boolean");
            options
        };

        let plain = apply(&["ocx"]);
        assert!(plain.remote, "the parent's --remote reaches the child");
        assert!(!plain.root_flags().remote, "a received value is not a typed flag");

        env.set(&ocx_env::OCX_REMOTE, "0");
        assert!(
            apply(&["ocx"]).remote,
            "neutral: the parent's value outranks the ambient variable"
        );
    }

    /// The header's `credential_helper` narrowing implies offline.
    #[test]
    fn a_received_credential_helper_narrowing_forces_offline() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::__OCX_ENV_STATE, "2;n=credential_helper");
        let mut options = ContextOptions::try_parse_from(["ocx", "--remote"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        assert!(options.offline);
    }

    /// An unparsable closed-grammar value is an error naming the key, not a silent off.
    #[test]
    fn apply_env_refuses_an_unparsable_refusing_variable() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_FROZEN, "not-a-bool");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        let error = options.apply_env().expect_err("OCX_FROZEN refuses an invalid value");
        assert_eq!(error.key, "OCX_FROZEN");

        // Every closed-grammar variable refuses now, not only the hardening switches.
        env.remove(&ocx_env::OCX_FROZEN);
        env.set(&ocx_env::OCX_REMOTE, "maybe");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        let error = options.apply_env().expect_err("OCX_REMOTE refuses an invalid value");
        assert_eq!(error.key, "OCX_REMOTE");
    }

    /// A typed flag is a root flag; the same value arriving through the environment is not.
    #[test]
    fn root_flags_ignore_an_ambient_offline() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_OFFLINE, "1");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        assert!(options.offline, "the environment folds into the switch");
        let RootFlags {
            config,
            remote,
            offline,
            frozen,
            index,
            ..
        } = options.root_flags();
        assert_eq!(
            (config, remote, offline, frozen, index),
            (None, false, false, false, None)
        );

        let mut typed = ContextOptions::try_parse_from(["ocx", "--offline", "--config", "c.toml", "--index", "i"])
            .expect("args parse");
        typed.apply_env().expect("every variable holds a boolean");
        let RootFlags {
            config,
            remote,
            offline,
            frozen,
            index,
            ..
        } = typed.root_flags();
        assert_eq!(config.as_deref(), Some(std::path::Path::new("c.toml")));
        assert_eq!(index.as_deref(), Some(std::path::Path::new("i")));
        assert!(offline && !remote && !frozen);
    }

    /// A second fold must not capture the first fold's ambient values as typed.
    #[test]
    fn root_flags_stay_as_typed_when_the_environment_is_folded_twice() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_OFFLINE, "1");
        env.set(&ocx_env::OCX_FROZEN, "1");
        let mut options = ContextOptions::try_parse_from(["ocx"]).expect("args parse");
        options.apply_env().expect("every variable holds a boolean");
        options.apply_env().expect("every variable holds a boolean");
        let flags = options.root_flags();
        assert!(
            !flags.offline && !flags.frozen,
            "ambient values became root flags: {flags:?}"
        );
    }

    #[test]
    fn build_api_honors_the_flattened_format_group() {
        assert!(!is_json(&["ocx"]), "default is plain");
        assert!(is_json(&["ocx", "--json"]));
        assert!(is_json(&["ocx", "--format", "json"]));
    }

    fn cli(args: &[&str]) -> Result<crate::app::Cli, clap::Error> {
        <crate::app::Cli as Parser>::try_parse_from(args)
    }

    /// The seven global flags mean the same after the subcommand as before it.
    #[test]
    fn seven_root_flags_parse_after_the_subcommand() {
        assert!(cli(&["ocx", "version", "--offline"]).expect("offline").context.offline);
        assert!(cli(&["ocx", "version", "--remote"]).expect("remote").context.remote);
        assert!(cli(&["ocx", "version", "--frozen"]).expect("frozen").context.frozen);
        assert!(cli(&["ocx", "version", "--quiet"]).expect("quiet").context.quiet);
        assert!(cli(&["ocx", "version", "-q"]).expect("-q").context.quiet);
        let json = cli(&["ocx", "version", "--json"]).expect("json");
        assert_eq!(json.context.format.mode(), options::FormatMode::Json);
        let format = cli(&["ocx", "version", "--format", "json"]).expect("format");
        assert_eq!(format.context.format.mode(), options::FormatMode::Json);
        let color = cli(&["ocx", "version", "--color", "always"]).expect("color");
        assert!(matches!(color.context.color, ColorMode::Always));
    }

    /// A global arg copies its short into subcommands, so these stay root-only (ARGS-EVO-05).
    #[test]
    fn root_only_flags_stay_root_only() {
        assert!(cli(&["ocx", "about", "--config", "c.toml"]).is_err());
        assert!(cli(&["ocx", "about", "-l", "debug"]).is_err());
        assert!(cli(&["ocx", "about", "-g"]).is_err());
        assert!(cli(&["ocx", "package", "push", "-c", "x"]).is_err());
    }

    /// Only the line's own reader acts on the option; the tree still has to take it, at the root alone.
    #[test]
    fn use_version_parses_at_the_root_only() {
        assert!(cli(&["ocx", "--use-version", "0.9.1", "version"]).is_ok());
        assert!(cli(&["ocx", "--use-version=none", "version"]).is_ok());
        assert!(cli(&["ocx", "version", "--use-version", "0.9.1"]).is_err());
    }

    /// A global `--json` and `--format` typed on either side of the subcommand both survive parsing,
    /// so the caller's word on which came last decides (clap reconciles one command level only).
    #[test]
    fn last_wins_across_positions() {
        let mut a = cli(&["ocx", "--json", "about", "--format", "plain"])
            .expect("parses")
            .context;
        a.format.note_format_last();
        assert_eq!(a.format.mode(), options::FormatMode::Plain);
        let mut b = cli(&["ocx", "--format", "plain", "about", "--json"])
            .expect("parses")
            .context;
        b.format.note_json_last();
        assert_eq!(b.format.mode(), options::FormatMode::Json);
    }

    /// clap does not reconcile `--frozen` before the subcommand with `--remote` after it.
    #[test]
    fn typed_frozen_with_typed_remote_is_a_usage_error_across_positions() {
        let context = cli(&["ocx", "--frozen", "version", "--remote"])
            .expect("clap parses both")
            .context;
        assert!(context.refuse_frozen_with_remote().is_err());
        let one = cli(&["ocx", "version", "--remote"]).expect("parses").context;
        assert!(one.refuse_frozen_with_remote().is_ok());
    }

    /// An ambient `OCX_REMOTE` is not a typed `--remote`.
    #[test]
    fn ambient_remote_with_typed_frozen_is_not_refused_here() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.set(&ocx_env::OCX_REMOTE, "1");
        let mut context = cli(&["ocx", "--frozen", "version"]).expect("parses").context;
        context.apply_env().expect("env parses");
        assert!(context.refuse_frozen_with_remote().is_ok());
    }
}
