// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The little of a command line that is read before an OCX version is chosen.
//!
//! An installed OCX reads command lines of later versions with these rules, so they never change.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::PathBuf;

use ocx_oci::{OcxVersionSpec, OcxVersionSpecError};

/// The root options that take their value from the next token, of every release and `--use-version`.
/// A row is never removed, also when the option is, and the command tree never feeds it.
const VALUE_OPTIONS: [&str; 10] = [
    "--config",
    "--project",
    "--format",
    "--jobs",
    "--index",
    "--blob-dir",
    "--cache-dir",
    "--log-level",
    "--color",
    "--use-version",
];

/// The short letters of those rows: `-c` and `-l`.
const VALUE_LETTERS: &[u8] = b"cl";

/// The switches this build knows. They only fill [`PreRead::known_root_options`].
const KNOWN_SWITCHES: [&str; 5] = ["--global", "--remote", "--offline", "--frozen", "--quiet"];
const KNOWN_SWITCH_LETTERS: &[u8] = b"gq";

/// The value of `--use-version`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallChoice {
    /// `none`: the installed OCX.
    Installed,
    /// A version, with the text as it was typed.
    Version(OcxVersionSpec, String),
}

/// What the argument list says before any full parse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreRead {
    pub use_version: Option<CallChoice>,
    /// The first `--project` value.
    pub project: Option<PathBuf>,
    pub global: bool,
    pub command_word: Option<OsString>,
    /// Root options this OCX knows, for the context of a download only.
    pub known_root_options: Vec<OsString>,
    /// `--offline` anywhere before `--`.
    pub offline: bool,
    /// `--frozen` anywhere before `--`.
    pub frozen: bool,
}

/// A `--use-version` that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, ocx_exit::Classify)]
pub enum PreReadError {
    #[error("--use-version needs a value: a version tag, a digest, both joined with @, or none")]
    #[exit(
        UsageError,
        slug = "invalid_command_line",
        summary = "The command line names an unknown flag or nested subcommand, or a missing or malformed argument"
    )]
    MissingValue,

    #[error("--use-version has an empty value; name a version tag, a digest, both joined with @, or none")]
    #[exit(
        UsageError,
        slug = "invalid_command_line",
        summary = "The command line names an unknown flag or nested subcommand, or a missing or malformed argument"
    )]
    EmptyValue,

    #[error("--use-version is given twice; write it once")]
    #[exit(
        UsageError,
        slug = "invalid_command_line",
        summary = "The command line names an unknown flag or nested subcommand, or a missing or malformed argument"
    )]
    Repeated,

    /// The value is none of the version forms.
    #[error(transparent)]
    #[exit(delegate)]
    Grammar(#[from] OcxVersionSpecError),
}

/// Reads `argv`, the arguments after the program name, up to the command word.
///
/// # Errors
///
/// [`PreReadError`] when `--use-version` has no value, a bad one, or stands twice.
pub fn pre_read(argv: &[OsString]) -> Result<PreRead, PreReadError> {
    let (options, word) = root_options(argv);
    let ahead_of_dashes = || argv.iter().take_while(|token| *token != "--");
    let mut read = PreRead {
        command_word: word.map(|at| argv[at].clone()),
        offline: ahead_of_dashes().any(|token| token == "--offline"),
        frozen: ahead_of_dashes().any(|token| token == "--frozen"),
        ..PreRead::default()
    };
    for option in options {
        read.global |= option.global;
        if option.known {
            read.known_root_options.extend_from_slice(&argv[option.span.clone()]);
        }
        match option.name {
            b"--use-version" => {
                if read.use_version.is_some() {
                    return Err(PreReadError::Repeated);
                }
                read.use_version = Some(call_choice(option.value.as_deref())?);
            }
            b"--project" if read.project.is_none() => {
                read.project = option.value.map(|value| PathBuf::from(value.into_owned()));
            }
            _ => {}
        }
    }
    Ok(read)
}

/// `argv` without `--use-version` and its value ahead of the command word; nothing else changes.
pub fn without_use_version(argv: &[OsString]) -> Vec<OsString> {
    let removed: Vec<Range<usize>> = root_options(argv)
        .0
        .into_iter()
        .filter(|option| option.name == b"--use-version")
        .map(|option| option.span)
        .collect();
    argv.iter()
        .enumerate()
        .filter(|(at, _)| !removed.iter().any(|span| span.contains(at)))
        .map(|(_, token)| token.clone())
        .collect()
}

/// One option token ahead of the command word, with the next token when that is its value.
struct RootOption<'a> {
    span: Range<usize>,
    /// `--name` without `=value`; empty for short letters.
    name: &'a [u8],
    value: Option<Cow<'a, OsStr>>,
    global: bool,
    /// This build can parse the tokens of [`Self::span`].
    known: bool,
}

/// The options ahead of the command word and the index of that word. Both functions above read
/// through this, so they cannot place the word differently.
fn root_options(argv: &[OsString]) -> (Vec<RootOption<'_>>, Option<usize>) {
    let mut options = Vec::new();
    let mut at = 0;
    while let Some(token) = argv.get(at) {
        let bytes = token.as_encoded_bytes();
        // The next token as a value, unless it starts with `-` and is longer than that.
        let next = || {
            argv.get(at + 1).filter(|next| {
                let next = next.as_encoded_bytes();
                next.len() < 2 || next[0] != b'-'
            })
        };
        let mut taken = 0;
        let mut take = || {
            next().map(|value| {
                taken = 1;
                Cow::Borrowed(value.as_os_str())
            })
        };
        let (name, value, global, known) = if bytes == b"--" {
            break;
        } else if bytes.starts_with(b"--") {
            match bytes.iter().position(|byte| *byte == b'=') {
                Some(equals) => {
                    let name = &bytes[..equals];
                    let known = VALUE_OPTIONS.iter().any(|option| option.as_bytes() == name);
                    // Only the value of a table option is used, and its name is ASCII.
                    let value = known.then(|| Cow::Owned(tail(token, equals + 1)));
                    (name, value, false, known)
                }
                None if VALUE_OPTIONS.iter().any(|option| option.as_bytes() == bytes) => {
                    let value = take();
                    let known = value.is_some();
                    (bytes, value, false, known)
                }
                None => {
                    let known = KNOWN_SWITCHES.iter().any(|switch| switch.as_bytes() == bytes);
                    (bytes, None, bytes == b"--global", known)
                }
            }
        } else if bytes.len() > 1 && bytes[0] == b'-' {
            let letters = &bytes[1..];
            let valued = letters.iter().position(|letter| VALUE_LETTERS.contains(letter));
            let switches = &letters[..valued.unwrap_or(letters.len())];
            // A letter that takes a value takes the rest of the token, else the next token.
            let complete = valued.is_none_or(|valued| valued + 1 < letters.len() || take().is_some());
            let known = complete && switches.iter().all(|letter| KNOWN_SWITCH_LETTERS.contains(letter));
            (&bytes[..0], None, switches.contains(&b'g'), known)
        } else {
            return (options, Some(at));
        };
        options.push(RootOption {
            span: at..at + 1 + taken,
            name,
            value,
            global,
            known: known && name != b"--use-version",
        });
        at += 1 + taken;
    }
    (options, None)
}

/// `token` from byte `at` on, where everything ahead of `at` is ASCII.
#[cfg(unix)]
fn tail(token: &OsStr, at: usize) -> OsString {
    use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
    OsString::from_vec(token.as_bytes()[at..].to_vec())
}

/// `token` from byte `at` on, where everything ahead of `at` is ASCII.
#[cfg(windows)]
fn tail(token: &OsStr, at: usize) -> OsString {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    // One ASCII byte is one UTF-16 unit, so the offset is the same in both.
    OsString::from_wide(&token.encode_wide().skip(at).collect::<Vec<_>>())
}

fn call_choice(value: Option<&OsStr>) -> Result<CallChoice, PreReadError> {
    let value = value.ok_or(PreReadError::MissingValue)?;
    if value.is_empty() {
        return Err(PreReadError::EmptyValue);
    }
    let Some(text) = value.to_str() else {
        return Err(PreReadError::Grammar(OcxVersionSpecError {
            input: value.to_string_lossy().into_owned(),
            reason: "not valid UTF-8".to_owned(),
        }));
    };
    if text == "none" {
        return Ok(CallChoice::Installed);
    }
    Ok(CallChoice::Version(text.parse()?, text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(tokens: &[&str]) -> Vec<OsString> {
        tokens.iter().map(OsString::from).collect()
    }

    fn version(text: &str) -> Option<CallChoice> {
        Some(CallChoice::Version(
            text.parse().expect("the example is a version"),
            text.to_owned(),
        ))
    }

    fn not_utf8(prefix: &str) -> OsString {
        #[cfg(unix)]
        let tail = {
            use std::os::unix::ffi::OsStringExt as _;
            OsString::from_vec(vec![0xff, b'x'])
        };
        #[cfg(windows)]
        let tail = {
            use std::os::windows::ffi::OsStringExt as _;
            OsString::from_wide(&[0xd800, u16::from(b'x')])
        };
        let mut token = OsString::from(prefix);
        token.push(tail);
        token
    }

    #[test]
    fn example_lines_read_as_stated() {
        // Arguments, version from the flag, project, global tier, command word.
        type Example = (
            &'static [&'static str],
            Option<&'static str>,
            Option<&'static str>,
            bool,
            Option<&'static str>,
        );
        let examples: &[Example] = &[
            (&["pull"], None, None, false, Some("pull")),
            (
                &["--use-version", "0.9.1", "pull"],
                Some("0.9.1"),
                None,
                false,
                Some("pull"),
            ),
            (
                &["--use-version=0.9.1", "--new-switch", "pull"],
                Some("0.9.1"),
                None,
                false,
                Some("pull"),
            ),
            (
                &["--new-flag=x", "--use-version", "0.9.1", "pull"],
                Some("0.9.1"),
                None,
                false,
                Some("pull"),
            ),
            (
                &["--new-flag", "x", "--use-version", "0.9.1", "pull"],
                None,
                None,
                false,
                Some("x"),
            ),
            (&["-gq", "pull"], None, None, true, Some("pull")),
            (&["-qc", "FILE", "pull"], None, None, false, Some("pull")),
            (&["-c=FILE", "pull"], None, None, false, Some("pull")),
            (&["--project", "-", "pull"], None, Some("-"), false, Some("pull")),
            (&["--project", "--offline", "pull"], None, None, false, Some("pull")),
            (&["update", "-g", "ci"], None, None, false, Some("update")),
            (
                &["exec", "--", "tool", "--use-version", "1"],
                None,
                None,
                false,
                Some("exec"),
            ),
            (&["--", "version"], None, None, false, None),
            (&["--global", "self", "update"], None, None, true, Some("self")),
            (
                &["--project=a", "--project", "b", "pull"],
                None,
                Some("a"),
                false,
                Some("pull"),
            ),
            (&["--global=x", "-cg", "-lg", "pull"], None, None, false, Some("pull")),
            (&["-", "--use-version", "1"], None, None, false, Some("-")),
            (&["", "--global"], None, None, false, Some("")),
        ];
        for &(arguments, flag, project, global, word) in examples {
            let read = pre_read(&line(arguments)).expect("no example has a broken --use-version");
            assert_eq!(read.use_version, flag.and_then(version), "{arguments:?}");
            assert_eq!(read.project, project.map(PathBuf::from), "{arguments:?}");
            assert_eq!(read.global, global, "{arguments:?}");
            assert_eq!(read.command_word, word.map(OsString::from), "{arguments:?}");
        }
        assert_eq!(
            pre_read(&line(&["--use-version", "none", "pull"])).map(|read| read.use_version),
            Ok(Some(CallChoice::Installed))
        );
    }

    #[test]
    fn only_a_broken_use_version_is_refused() {
        let cases: &[(&[&str], PreReadError)] = &[
            (&["--use-version"], PreReadError::MissingValue),
            (&["--use-version", "--offline", "pull"], PreReadError::MissingValue),
            (&["--use-version", "--", "1"], PreReadError::MissingValue),
            (&["--use-version=", "pull"], PreReadError::EmptyValue),
            (&["--use-version", "", "pull"], PreReadError::EmptyValue),
            (
                &["--use-version", "1", "--use-version=1", "pull"],
                PreReadError::Repeated,
            ),
        ];
        for (arguments, expected) in cases {
            assert_eq!(pre_read(&line(arguments)).as_ref(), Err(expected), "{arguments:?}");
        }
        for arguments in [
            line(&["--use-version", "latest!", "pull"]),
            vec![not_utf8("--use-version="), "pull".into()],
        ] {
            assert!(
                matches!(pre_read(&arguments), Err(PreReadError::Grammar(_))),
                "{arguments:?}"
            );
        }
    }

    #[test]
    fn download_context_gets_the_known_options_and_the_switches() {
        let read = pre_read(&line(&[
            "-qc",
            "FILE",
            "--new-flag=x",
            "--index=dir",
            "--use-version",
            "1",
            "-X",
            "--remote",
            "--jobs",
            "--log-level",
            "debug",
            "pull",
            "--frozen",
            "--",
            "--offline",
        ]))
        .expect("a readable line");
        assert_eq!(
            read.known_root_options,
            line(&["-qc", "FILE", "--index=dir", "--remote", "--log-level", "debug"])
        );
        assert!(read.frozen, "--frozen ahead of -- counts wherever it stands");
        assert!(!read.offline, "--offline after -- belongs to the tool");
    }

    #[test]
    fn a_project_path_that_is_not_utf8_is_kept() {
        let read = pre_read(&[not_utf8("--project="), "pull".into()]).expect("a readable line");
        assert_eq!(read.project, Some(PathBuf::from(not_utf8(""))));
    }

    /// The one line whose reading changes by the removal: an option that found no value in front of
    /// `--use-version` takes what follows. Every version refuses the line as it was typed.
    #[test]
    fn removal_puts_a_bare_option_next_to_the_following_token() {
        let typed = line(&["--project", "--use-version", "1", "pull"]);
        assert_eq!(pre_read(&typed).map(|read| read.project), Ok(None));
        assert_eq!(without_use_version(&typed), line(&["--project", "pull"]));
    }

    /// xorshift64*, so a failure repeats from its seed.
    struct Generator(u64);

    impl Generator {
        fn below(&mut self, bound: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % bound
        }

        fn pick(&mut self, tokens: &[OsString]) -> OsString {
            tokens[self.below(tokens.len())].clone()
        }
    }

    /// A line assembled from pieces whose meaning is fixed when they are drawn, so what stays and
    /// what is read is stated here and not worked out from the tokens again.
    #[derive(Debug, Default)]
    struct Drawn {
        typed: Vec<OsString>,
        kept: Vec<OsString>,
        flags: usize,
        broken_flag: bool,
        project: Option<OsString>,
        global: bool,
        word: Option<OsString>,
        /// An option without its value stands in front of a removed `--use-version`, with a token
        /// after it that the removal puts next to the option.
        joined: bool,
    }

    impl Drawn {
        fn keep(&mut self, tokens: &[OsString]) {
            self.typed.extend_from_slice(tokens);
            self.kept.extend_from_slice(tokens);
        }

        fn draw(generator: &mut Generator) -> Self {
            let values = [
                OsString::from("1"),
                "0.8.3".into(),
                "none".into(),
                "use-version".into(),
                "a b\n\"c'".into(),
                "-".into(),
                "".into(),
                not_utf8(""),
            ];
            let switches = [
                OsString::from("--new-switch"),
                "--new-flag=x".into(),
                "--use-versions".into(),
                "--global=x".into(),
                "-X".into(),
                "-q=x".into(),
                "--offline".into(),
                not_utf8("--"),
                not_utf8("-"),
            ];
            let valued = ["--config", "-c", "-qc", "-Xl", "--index", "--format", "--project"];
            let mut drawn = Self::default();
            // The option that still waits for a value, and whether a removal followed it.
            let mut bare = false;
            let mut removed_after_bare = false;
            for _ in 0..generator.below(6) {
                match generator.below(8) {
                    0 => {
                        let value = generator.pick(&values);
                        let flag = OsString::from("--use-version");
                        // `none` and the numbers are versions; every other value here is not.
                        drawn.broken_flag |= !["1", "0.8.3", "none", "use-version"].iter().any(|good| value == *good);
                        if generator.below(2) == 0 {
                            drawn.typed.extend([flag, value]);
                        } else {
                            let mut joined = flag;
                            joined.push("=");
                            joined.push(value);
                            drawn.typed.push(joined);
                        }
                        drawn.flags += 1;
                        removed_after_bare |= bare;
                    }
                    1 => {
                        // No value: whatever follows ahead of the word starts with `-`.
                        drawn.typed.push("--use-version".into());
                        drawn.flags += 1;
                        drawn.broken_flag = true;
                        // Then a switch, so no later word becomes its value.
                        drawn.keep(&["--new-switch".into()]);
                        (bare, removed_after_bare) = (false, false);
                    }
                    2 => {
                        let option = valued[generator.below(valued.len())];
                        let value = generator.pick(&values);
                        drawn.keep(&[option.into(), value.clone()]);
                        if option == "--project" {
                            drawn.project.get_or_insert(value);
                        }
                        (bare, removed_after_bare) = (false, false);
                    }
                    3 => {
                        let value = generator.pick(&values);
                        let mut joined = OsString::from("--project=");
                        joined.push(&value);
                        drawn.keep(&[joined]);
                        drawn.project.get_or_insert(value);
                        (bare, removed_after_bare) = (false, false);
                    }
                    4 => {
                        drawn.keep(&[["--global", "-g", "-qg", "-Xgq"][generator.below(4)].into()]);
                        drawn.global = true;
                        (bare, removed_after_bare) = (false, false);
                    }
                    5 => {
                        drawn.keep(&[valued[generator.below(valued.len())].into()]);
                        // A following switch starts with `-`, so the option stays without a value.
                        (bare, removed_after_bare) = (true, false);
                    }
                    _ => {
                        drawn.keep(&[generator.pick(&switches)]);
                        (bare, removed_after_bare) = (false, false);
                    }
                }
            }
            let words = [
                OsString::from("pull"),
                "x".into(),
                "-".into(),
                "".into(),
                "self".into(),
                not_utf8(""),
            ];
            let end = generator.below(8);
            if end == 0 {
                return drawn;
            }
            if end == 1 {
                drawn.keep(&["--".into()]);
            } else if !bare || removed_after_bare {
                let word = generator.pick(&words);
                drawn.joined = removed_after_bare;
                drawn.word = Some(word.clone());
                drawn.keep(&[word]);
            }
            // Behind the word or `--` nothing is read and nothing is removed.
            let tail = [
                OsString::from("--use-version"),
                "--use-version=1".into(),
                "1".into(),
                "--".into(),
                "--global".into(),
                "--project=z".into(),
                not_utf8(""),
            ];
            if drawn.word.is_some() || end == 1 {
                for _ in 0..generator.below(4) {
                    let token = generator.pick(&tail);
                    drawn.keep(&[token]);
                }
            }
            drawn
        }
    }

    #[test]
    fn generated_lines_lose_only_use_version() {
        const SEED: u64 = 0x6f63_785f_6172_6773;
        let mut generator = Generator(SEED);
        let (mut read, mut removed, mut joined) = (0, 0, 0);
        for number in 0..20_000 {
            let drawn = Drawn::draw(&mut generator);
            let context = format!("seed {SEED:#x}, line {number}: {:?}", drawn.typed);
            let stripped = without_use_version(&drawn.typed);
            assert_eq!(stripped, drawn.kept, "{context}");
            removed += usize::from(drawn.flags > 0);

            let result = pre_read(&drawn.typed);
            assert_eq!(result.is_err(), drawn.broken_flag || drawn.flags > 1, "{context}");
            if let Ok(typed) = result {
                read += 1;
                assert_eq!(typed.project, drawn.project.clone().map(PathBuf::from), "{context}");
                assert_eq!(typed.global, drawn.global, "{context}");
                assert_eq!(typed.command_word, drawn.word, "{context}");
                assert_eq!(typed.use_version.is_some(), drawn.flags == 1, "{context}");
            }

            // Both functions place the command word alike, except where the removal itself moves it.
            if drawn.joined {
                joined += 1;
                continue;
            }
            let after = pre_read(&stripped).expect("no --use-version is left ahead of the word");
            assert_eq!(after.use_version, None, "{context}");
            assert_eq!(after.project, drawn.project.map(PathBuf::from), "{context}");
            assert_eq!(after.global, drawn.global, "{context}");
            assert_eq!(after.command_word, drawn.word, "{context}");
        }
        // The counts keep the generator honest: a line kind it stops drawing checks nothing.
        assert!(
            read > 5_000 && removed > 5_000 && joined > 0 && joined < 2_000,
            "seed {SEED:#x}: {read} read, {removed} with the flag, {joined} joined"
        );
    }

    /// The tokens the agreement test draws every list from; `x` is an alias of `exec`.
    const ALPHABET: [&str; 14] = [
        "pull",
        "x",
        "-",
        "--",
        "--project",
        "--project=x",
        "--use-version",
        "--use-version=1",
        "--global",
        "-gq",
        "-qc",
        "--format",
        "json",
        "--new-flag",
    ];

    /// `--use-version` stands directly behind an option that still waits for its value.
    fn follows_a_bare_option(arguments: &[OsString]) -> bool {
        arguments.windows(2).any(|pair| {
            (pair[1] == "--use-version" || pair[1] == "--use-version=1")
                && ["--project", "-qc", "--format", "--use-version"]
                    .iter()
                    .any(|option| pair[0] == *option)
        })
    }

    /// What one thread of the agreement test counted.
    #[derive(Default)]
    struct Agreement {
        accepted: usize,
        versioned: usize,
        refused_as_typed: usize,
        plugins_behind_dashes: usize,
    }

    /// Reads every list of up to four tokens behind `first` with both, and requires the same answer
    /// wherever the command tree accepts it.
    fn agreement_behind(first: &[&str]) -> Agreement {
        // As OCX calls it: the tree only ever sees a list without `--use-version` ahead of the word.
        let mut tree = crate::app::command();
        // The parser names a command by its own name, also when an alias was typed.
        let names = crate::app::command();
        let canonical = |word: &OsStr| {
            names
                .find_subcommand(word)
                .map_or(word.to_os_string(), |command| command.get_name().into())
        };
        // The same tree for the list as typed, which needs the option declared.
        let mut typed_tree = crate::app::command();
        let declared = typed_tree
            .get_arguments()
            .find(|argument| argument.get_long() == Some("use-version"))
            .map(|argument| argument.get_id().clone());
        let flag = declared.unwrap_or_else(|| {
            typed_tree = std::mem::take(&mut typed_tree)
                .arg(clap::Arg::new("use-version-typed").long("use-version").num_args(1));
            "use-version-typed".into()
        });

        let program = OsString::from("ocx");
        let mut counted = Agreement::default();
        let lengths = if first.is_empty() { 0..=0 } else { 0..=4u32 };
        for length in lengths {
            for mut number in 0..ALPHABET.len().pow(length) {
                let mut arguments: Vec<OsString> = first.iter().map(OsString::from).collect();
                for _ in 0..length {
                    arguments.push(ALPHABET[number % ALPHABET.len()].into());
                    number /= ALPHABET.len();
                }
                // A broken `--use-version` ends the call before any parser.
                let Ok(read) = pre_read(&arguments) else {
                    continue;
                };
                let stripped = without_use_version(&arguments);
                let Ok(matches) = tree.try_get_matches_from_mut(std::iter::once(&program).chain(&stripped)) else {
                    continue;
                };
                let typed = typed_tree.try_get_matches_from_mut(std::iter::once(&program).chain(&arguments));
                if follows_a_bare_option(&arguments) && typed.is_err() {
                    // Refused as typed, so there is no reading of the typed line to agree with.
                    counted.refused_as_typed += 1;
                    continue;
                }
                let typed = typed.unwrap_or_else(|error| panic!("{arguments:?} is refused as typed: {error}"));
                counted.accepted += 1;

                let version = typed
                    .get_raw(flag.as_str())
                    .and_then(|mut values| values.next().map(OsStr::to_os_string));
                let read_version = read.use_version.map(|choice| match choice {
                    CallChoice::Installed => OsString::from("none"),
                    CallChoice::Version(_, text) => text.into(),
                });
                counted.versioned += usize::from(read_version.is_some());
                assert_eq!(read_version, version, "{arguments:?}");
                assert_eq!(read.global, matches.get_flag("global"), "{arguments:?}");
                assert_eq!(
                    read.project.as_ref(),
                    matches.get_one::<PathBuf>("project"),
                    "{arguments:?}"
                );
                match matches.subcommand() {
                    // Behind `--` the parser only ever finds a plugin, never a command of its own,
                    // so there is no command word there to read.
                    Some((_, plugin)) if read.command_word.is_none() => {
                        assert!(arguments.iter().any(|token| token == "--"), "{arguments:?}");
                        assert!(plugin.try_get_raw("").is_ok(), "a built-in command: {arguments:?}");
                        counted.plugins_behind_dashes += 1;
                    }
                    subcommand => assert_eq!(
                        read.command_word.as_deref().map(canonical),
                        subcommand.map(|(name, _)| OsString::from(name)),
                        "{arguments:?}"
                    ),
                }
            }
        }
        counted
    }

    /// Every list up to five tokens that the command tree accepts, read by both.
    #[test]
    fn pre_read_agrees_with_clap() {
        let total = std::thread::scope(|scope| {
            let parts: Vec<_> = std::iter::once(None)
                .chain(ALPHABET.iter().map(Some))
                .map(|first| scope.spawn(move || agreement_behind(first.map_or(&[], std::slice::from_ref))))
                .collect();
            parts.into_iter().fold(Agreement::default(), |total, part| {
                let part = part.join().expect("a disagreement is printed by its thread");
                Agreement {
                    accepted: total.accepted + part.accepted,
                    versioned: total.versioned + part.versioned,
                    refused_as_typed: total.refused_as_typed + part.refused_as_typed,
                    plugins_behind_dashes: total.plugins_behind_dashes + part.plugins_behind_dashes,
                }
            })
        });
        // Pinned, so a tree that suddenly refuses or an enumeration that stops drawing shows.
        assert_eq!(
            (
                total.accepted,
                total.versioned,
                total.refused_as_typed,
                total.plugins_behind_dashes
            ),
            (189_288, 18_775, 1_025, 57_778)
        );
    }

    /// The root options of `tree` that the frozen reading would get wrong.
    fn misread_root_options(tree: &clap::Command) -> Vec<String> {
        tree.get_arguments()
            .filter(|argument| {
                let longs: Vec<String> = argument
                    .get_long_and_visible_aliases()
                    .into_iter()
                    .flatten()
                    .chain(argument.get_aliases().into_iter().flatten())
                    .map(|long| format!("--{long}"))
                    .collect();
                let shorts = argument.get_short_and_visible_aliases().unwrap_or_default();
                let in_table = |long: &String| VALUE_OPTIONS.contains(&long.as_str());
                let takes_value_letter =
                    |short: &char| VALUE_LETTERS.iter().any(|letter| char::from(*letter) == *short);
                if argument.get_action().takes_values() {
                    // A table option may keep the next token; a new one has to carry its value.
                    let carried = argument.is_require_equals_set() && shorts.is_empty();
                    let listed =
                        !longs.is_empty() && longs.iter().all(in_table) && shorts.iter().all(takes_value_letter);
                    !(carried || listed)
                } else {
                    longs.iter().any(in_table) || shorts.iter().any(takes_value_letter)
                }
            })
            .map(|argument| argument.get_id().to_string())
            .collect()
    }

    #[test]
    fn new_root_values_need_an_equals_sign() {
        let tree = crate::app::command();
        assert!(tree.get_arguments().count() > 10, "read no root options");
        assert_eq!(misread_root_options(&tree), Vec::<String>::new());

        let dummy = || clap::Arg::new("dummy").long("dummy").value_name("VALUE");
        for (argument, expected) in [
            (dummy(), 1),
            (dummy().require_equals(true), 0),
            (dummy().require_equals(true).short('d'), 1),
            // A switch on a letter that takes a value would swallow the next token.
            (clap::Arg::new("dummy").short('l').action(clap::ArgAction::SetTrue), 1),
        ] {
            let tree = clap::Command::new("ocx").arg(argument);
            assert_eq!(misread_root_options(&tree).len(), expected, "{tree:?}");
        }
    }
}
