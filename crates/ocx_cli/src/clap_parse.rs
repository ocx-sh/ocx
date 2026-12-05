// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Clap parse boundary: every clap failure mapped to an [`ExitCode`].
//!
//! Named `clap_parse`, not `clap`: a crate-root `clap` module makes every `use clap::…` ambiguous.

use clap_builder::error::ErrorKind as ClapErrorKind;
use clap_builder::{ArgMatches, Command};

use ocx_exit::ExitCode;

/// Parse `argv` (program name first). Help and version print and exit the process; any other
/// clap error prints to stderr and returns `Err(ExitCode::UsageError)`, which the caller must not
/// log again — clap's message is the complete diagnostic.
pub fn parse(cmd: Command, argv: &[std::ffi::OsString], color: bool) -> Result<ArgMatches, ExitCode> {
    match cmd.try_get_matches_from(argv) {
        Ok(matches) => Ok(matches),
        Err(err) => {
            if matches!(
                err.kind(),
                ClapErrorKind::DisplayHelp
                    | ClapErrorKind::DisplayVersion
                    | ClapErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) {
                err.exit();
            }
            eprint!("{}", render_usage_error(&err, color));
            Err(ExitCode::UsageError)
        }
    }
}

/// clap's refusal as terminal text. It echoes what the user typed, so every control and invisible
/// format character is escaped; with `color`, clap's own SGR colour sequences survive.
pub fn render_usage_error(err: &clap_builder::Error, color: bool) -> String {
    let rendered = err.render();
    let text = if color {
        rendered.ansi().to_string()
    } else {
        rendered.to_string()
    };
    escape_keeping_sgr(&text)
}

fn escape_keeping_sgr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '\u{1b}'
            && let Some(len) = sgr_len(rest)
        {
            out.push_str(&rest[..len]);
            rest = &rest[len..];
            continue;
        }
        if c != '\n' && ocx_util::string_ext::is_terminal_hazard(c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Byte length of the `ESC [ digits/; m` sequence opening `s`, if it is one.
fn sgr_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix("\u{1b}[")?;
    let params = body.bytes().take_while(|b| b.is_ascii_digit() || *b == b';').count();
    (body.as_bytes().get(params) == Some(&b'm')).then_some(2 + params + 1)
}

#[cfg(test)]
mod tests {
    use clap_builder::{Arg, Command};

    use super::*;

    fn refusal(value: &str) -> clap_builder::Error {
        Command::new("t")
            .arg(Arg::new("format").long("format").value_parser(["json", "plain"]))
            .try_get_matches_from(["t", "--format", value])
            .expect_err("invalid value")
    }

    #[test]
    fn a_usage_error_escapes_bidi_and_zero_width_in_the_echoed_value() {
        let out = render_usage_error(&refusal("js\u{202e}on\u{200b}"), false);
        assert!(out.contains("js\\u{202e}on\\u{200b}"), "{out:?}");
        assert!(!out.contains('\u{202e}') && !out.contains('\u{200b}'), "{out:?}");
    }

    #[test]
    fn colour_keeps_clap_sgr_but_not_a_typed_escape_sequence() {
        let out = render_usage_error(&refusal("x\u{1b}[2J"), true);
        assert!(
            out.contains("\u{1b}[") && out.contains('m'),
            "clap colour kept: {out:?}"
        );
        assert!(out.contains("\\u{1b}[2J"), "typed sequence escaped: {out:?}");
    }
}
