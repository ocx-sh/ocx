// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The tolerant read: the OCX version of a project, taken from files this OCX may not parse.
//!
//! Only the named keys are looked at, so a file written for a later OCX still names its version.
//!
//! Every later OCX has to be readable by the OCX a machine already has, so what this module accepts and
//! what it refuses is a fixed contract. A file whose damage could change the answer is refused.

use std::path::PathBuf;

use ocx_config::terminal::escape_for_terminal;
use ocx_oci::OcxVersionSpec;
use serde::Deserialize;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::LockedSelf;
use crate::activate::ActivateMode;

/// Larger than the strict readers allow, so that a later version can raise theirs.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// What the tolerant read found under one key or table.
#[derive(Debug, Clone, PartialEq)]
pub enum Found<T> {
    /// The key or table is not there.
    Absent,
    /// The key or table is usable.
    Value(T),
    /// No syntax error here, but the content is not usable; counts as drift.
    Malformed,
    /// A damaged file must not silently run another version.
    Damaged(DamagedFile),
}

/// Why a file is too damaged to choose a version from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedFile {
    /// Empty as the read returns it, which sees bytes only; the caller that opened the file sets it.
    pub file: PathBuf,
    /// Line of the damage, counted from 1.
    pub line: usize,
    /// What is wrong, safe to print.
    pub reason: String,
}

/// The text of `use-version` in the bytes of an `ocx.toml`, as written: not safe to print.
pub fn declared_text(ocx_toml: &[u8]) -> Found<String> {
    // Raw, so that it is compared byte for byte; whoever prints it escapes it.
    read(ocx_toml, "use-version", Shape::Key, |value| {
        value.get_ref().as_str().map(str::to_owned)
    })
}

/// The `[self]` table in the bytes of an `ocx.lock`.
pub fn locked_self(ocx_lock: &[u8]) -> Found<LockedSelf> {
    read(ocx_lock, "self", Shape::Table, |value| {
        let DeValue::Table(table) = value.into_inner() else {
            return None;
        };
        // The offsets of the table are never read, only its values.
        let document = toml::de::Deserializer::from(Spanned::new(0..0, table));
        usable_self(toml::Table::deserialize(document).ok()?)
    })
}

/// What `activate` of an `ocx.toml` says, for the prompt hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivateKey {
    /// The key is not there.
    Absent,
    /// A mode this OCX knows.
    Known(ActivateMode),
    /// A value of a later release, or nothing that can be read; named so that a hint can print it.
    Unknown(String),
}

/// The `activate` key in the bytes of an `ocx.toml`.
pub fn activate_key(ocx_toml: &[u8]) -> ActivateKey {
    let found = read(ocx_toml, "activate", Shape::Key, |value| {
        let Some(text) = value.get_ref().as_str() else {
            return Some(ActivateKey::Unknown(format!("of type {}", value.get_ref().type_str())));
        };
        Some(text.parse().map_or_else(
            // Cut short: it is printed in a one-line hint at every prompt.
            |_| {
                let shown: String = text.chars().take(64).collect();
                ActivateKey::Unknown(format!("\"{}\"", escape_for_terminal(&shown)))
            },
            ActivateKey::Known,
        ))
    });
    match found {
        Found::Value(key) => key,
        Found::Absent | Found::Malformed => ActivateKey::Absent,
        // `activate = later` without quotes lands here.
        Found::Damaged(damage) => ActivateKey::Unknown(format!("on damaged line {}", damage.line)),
    }
}

/// `table` as `[self]`, or `None` when one of its three fields cannot be used.
///
/// The fields that pass hold no character a terminal acts on; `other` stays as written.
fn usable_self(mut table: toml::Table) -> Option<LockedSelf> {
    let mut text = |field: &str| match table.remove(field) {
        Some(toml::Value::String(text)) => Some(text),
        _ => None,
    };
    let (declared, version, digest_text) = (text("declared")?, text("version")?, text("digest")?);
    // A later release may add a form: the text is then only compared, never read.
    let spec = declared.parse::<OcxVersionSpec>().ok();
    if declared.is_empty() || escape_for_terminal(&declared) != declared {
        return None;
    }
    let OcxVersionSpec::Digest(digest) = digest_text.parse().ok()? else {
        return None;
    };
    let reported: OcxVersionSpec = version.parse().ok()?;
    // A lock never points to another digest than the one the project names.
    if declared == "none"
        || reported.exact_version().as_deref() != Some(version.as_str())
        || !match spec.as_ref().and_then(OcxVersionSpec::digest) {
            Some(named) => *named == digest,
            None => keeps_its_pin(&declared, &digest_text),
        }
    {
        return None;
    }
    Some(LockedSelf {
        declared,
        version,
        digest,
        other: table,
    })
}

/// Whether a text that was not read as a digest pin may stand for the `locked` digest.
///
/// A pin with a typing error must not start another digest, so a text that looks like a pin has to hold the
/// locked digest and nothing else that looks like one.
fn keeps_its_pin(declared: &str, locked: &str) -> bool {
    if !declared.contains('@') && !names_a_digest(declared) {
        return true;
    }
    declared.split_once(locked).is_some_and(|(before, after)| {
        !after.starts_with(|c: char| c.is_ascii_alphanumeric()) && !names_a_digest(before) && !names_a_digest(after)
    })
}

/// A hash name such as `sha256` or `SHA-256`, or a run of hex digits. A tag may hold a git commit
/// (`0.9.0+sha.5114f85`), which is neither.
fn names_a_digest(text: &str) -> bool {
    const GIT_COMMIT: usize = 40;

    let lower = text.to_ascii_lowercase();
    lower.split("sha").skip(1).any(|after| {
        let bare = after.trim_start_matches(['-', '_']);
        ["256", "384", "512"].iter().any(|bits| {
            // `sha-256ab12` is a tag for a commit that starts with these digits.
            bare.strip_prefix(bits)
                .is_some_and(|rest| bare == after || !rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
        })
    }) || lower
        .split(|c: char| !c.is_ascii_hexdigit())
        .any(|run| run.len() > GIT_COMMIT)
}

/// How the named thing is written, which decides where reading it ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A key above the first table: read up to the end of its value.
    Key,
    /// One `[name]` table: read up to the next header.
    Table,
}

/// Looks up `name` at the root and refuses the file when damage could change what was found.
fn read<T>(
    bytes: &[u8],
    name: &str,
    shape: Shape,
    value_of: impl FnOnce(Spanned<DeValue<'_>>) -> Option<T>,
) -> Found<T> {
    if bytes.len() > MAX_BYTES {
        return damaged(1, "the file is larger than 4 MiB");
    }
    let text = String::from_utf8_lossy(bytes);
    let (root, errors) = DeTable::parse_recoverable(&text);
    let syntax_error = errors
        .iter()
        .map(|error| (error.span().map_or(0, |span| span.start), error.message()))
        .min_by_key(|(at, _)| *at)
        .map(|(at, message)| (line_of(text.as_bytes(), at), message));
    let encoding_error = std::str::from_utf8(bytes)
        .err()
        .map(|error| (line_of(bytes, error.valid_up_to()), "the file is not valid UTF-8"));
    let first_error = syntax_error
        .into_iter()
        .chain(encoding_error)
        .min_by_key(|(line, _)| *line);

    let Some((key, value)) = root.into_inner().remove_entry(name) else {
        return match first_error {
            // A CR alone ends no TOML line, but it must not hide the key either.
            Some((line, reason)) if text.split(['\n', '\r']).any(|row| spells(row, name, shape)) => {
                damaged(line, reason)
            }
            _ => Found::Absent,
        };
    };
    let key_line = line_of(text.as_bytes(), key.span().start);
    let readable_below = match shape {
        Shape::Key => line_of(text.as_bytes(), value.span().end),
        Shape::Table => {
            // Inline, dotted and array forms all start with something else than one `[`.
            let header = text.get(value.span().start..).unwrap_or_default();
            if !header.starts_with('[') || header.starts_with("[[") {
                return damaged(key_line, "it has to be written as one table");
            }
            // The table ends at the next header, so a line added below its last field is part of it.
            let last = line_of(text.as_bytes(), end_of(&value));
            text.lines()
                .zip(1..)
                .find(|(row, line)| *line > last && row.trim_start().starts_with('['))
                .map_or(usize::MAX, |(_, line)| line - 1)
        }
    };
    if let Some((line, reason)) = first_error
        && line <= readable_below
    {
        return damaged(line, reason);
    }
    // The parser keeps one of two entries, so take the found one away and look again.
    let mut rest = text.to_string();
    rest.replace_range(key.span(), "other-entry");
    if let Some((again, other)) = DeTable::parse_recoverable(&rest).0.into_inner().remove_entry(name) {
        // `[name.field]` alone leaves a table behind too, and it is part of the one table.
        let sub_table = shape == Shape::Table
            && matches!(other.get_ref(), DeValue::Table(_))
            && !rest.get(other.span().start..).unwrap_or_default().starts_with('[');
        if !sub_table {
            return damaged(
                line_of(rest.as_bytes(), again.span().start).max(key_line),
                "it is there twice",
            );
        }
    }
    value_of(value).map_or(Found::Malformed, Found::Value)
}

fn damaged<T>(line: usize, reason: &str) -> Found<T> {
    Found::Damaged(DamagedFile {
        file: PathBuf::new(),
        line,
        reason: escape_for_terminal(reason).into_owned(),
    })
}

/// The line of the byte at `offset`, counted from 1.
fn line_of(text: &[u8], offset: usize) -> usize {
    1 + text.iter().take(offset).filter(|byte| **byte == b'\n').count()
}

/// Where the last value inside `value` ends. The parser bounds the nesting, so this cannot run deep.
fn end_of(value: &Spanned<DeValue<'_>>) -> usize {
    let inner = match value.get_ref() {
        DeValue::Table(table) => table.values().map(end_of).max(),
        DeValue::Array(array) => array.iter().map(end_of).max(),
        _ => None,
    };
    inner.unwrap_or(0).max(value.span().end)
}

/// Whether `line` writes the key or the table, however damaged the rest of the file is.
fn spells(line: &str, name: &str, shape: Shape) -> bool {
    let mut line = line.trim_start_matches('\u{feff}').trim_start();
    if shape == Shape::Table {
        line = line.trim_start_matches(|c: char| c == '[' || c.is_whitespace());
    }
    line.strip_prefix(['"', '\''])
        .unwrap_or(line)
        .strip_prefix(name)
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[derive(Debug)]
    enum Answer {
        Absent,
        Value(&'static str),
        Malformed,
        /// The line the message names.
        Damaged(usize),
    }

    enum Read {
        Key,
        Table,
    }

    fn lock(body: &str) -> String {
        format!("[metadata]\nlock_version = 4\n\n[self]\n{body}")
    }

    fn fields(version: &str) -> String {
        format!("declared = \"0.8\"\nversion = \"{version}\"\ndigest = \"{A}\"\n")
    }

    fn check(name: &str, read: &Read, input: &[u8], expected: &Answer) {
        let found = match read {
            Read::Key => match declared_text(input) {
                Found::Absent => Found::Absent,
                Found::Value(text) => Found::Value(text),
                Found::Malformed => Found::Malformed,
                Found::Damaged(damaged) => Found::Damaged(damaged),
            },
            Read::Table => match locked_self(input) {
                Found::Absent => Found::Absent,
                Found::Value(locked) => Found::Value(locked.version),
                Found::Malformed => Found::Malformed,
                Found::Damaged(damaged) => Found::Damaged(damaged),
            },
        };
        match (expected, &found) {
            (Answer::Absent, Found::Absent) | (Answer::Malformed, Found::Malformed) => {}
            (Answer::Value(expected), Found::Value(value)) => assert_eq!(value, expected, "{name}"),
            (Answer::Damaged(line), Found::Damaged(damaged)) => {
                assert_eq!(damaged.line, *line, "{name}: {}", damaged.reason);
                assert!(!damaged.reason.is_empty(), "{name}");
            }
            _ => panic!("{name}: expected {expected:?}, got {found:?}"),
        }
    }

    #[test]
    fn tolerant_read_finds_the_version() {
        let ok = fields("0.8.3");
        let union = format!("{ok}version = \"0.8.4\"\ndigest = \"{B}\"\n");
        let union_last = format!("{ok}digest = \"{B}\"\n");
        let big = format!("{}{}", lock(&ok), "# padding padding padding\n".repeat(50_000));
        assert!(big.len() > 1024 * 1024);
        let rows: Vec<(&str, Read, String, Answer)> = vec![
            // The inputs the rule was chosen on: refused ones first, then the ones that are read.
            (
                "conflict above the key",
                Read::Key,
                "<<<<<<< HEAD\nuse-version = \"0.8\"\n=======\nuse-version = \"0.9\"\n>>>>>>> b\n".into(),
                Answer::Damaged(1),
            ),
            (
                "conflict above the table",
                Read::Table,
                format!(
                    "[metadata]\n<<<<<<< HEAD\nlock_version = 4\n=======\nlock_version = 3\n>>>>>>> b\n\n[self]\n{ok}"
                ),
                Answer::Damaged(2),
            ),
            (
                "conflict inside the table",
                Read::Table,
                lock(&format!(
                    "declared = \"0.8\"\n<<<<<<< HEAD\nversion = \"0.8.3\"\n=======\nversion = \"0.8.4\"\n>>>>>>> b\ndigest = \"{A}\"\n"
                )),
                Answer::Damaged(6),
            ),
            ("union merge", Read::Table, lock(&union), Answer::Damaged(8)),
            (
                "union merge of the last line",
                Read::Table,
                format!("{}\n[[tool]]\nname = \"a\"\n", lock(&union_last)),
                Answer::Damaged(8),
            ),
            (
                "two keys",
                Read::Key,
                "use-version = \"0.8\"\nuse-version = \"0.9\"\n".into(),
                Answer::Damaged(2),
            ),
            (
                "bad value",
                Read::Key,
                "use-version = 0.8.3\n".into(),
                Answer::Damaged(1),
            ),
            (
                "open block",
                Read::Table,
                lock(&format!("{ok}future = [\n\n[[tool]]\nname = \"a\"\n")),
                Answer::Damaged(10),
            ),
            (
                "later error in the project file",
                Read::Key,
                "use-version = \"0.8\"\n\n[tools]\ncmake = @new\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "broken tool entry",
                Read::Table,
                format!("{}\n[[tool]]\nname = @\n", lock(&ok)),
                Answer::Value("0.8.3"),
            ),
            (
                "broken tool header",
                Read::Table,
                format!("{}\n[[tool]\nname = \"a\"\n", lock(&ok)),
                Answer::Value("0.8.3"),
            ),
            (
                "unknown key above",
                Read::Key,
                "future-key = 1\nuse-version = \"0.8\"\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "unknown key below",
                Read::Key,
                "use-version = \"0.8\"\nfuture-key = 1\n[future]\na = 1\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "unknown field in the table",
                Read::Table,
                lock(&format!("{ok}future = 1\n\n[[tool]]\nfuture = 2\n")),
                Answer::Value("0.8.3"),
            ),
            (
                "CRLF project file",
                Read::Key,
                "# c\r\nuse-version = \"0.8\"\r\n[tools]\r\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "CRLF lock",
                Read::Table,
                lock(&ok).replace('\n', "\r\n"),
                Answer::Value("0.8.3"),
            ),
            (
                "byte order mark project file",
                Read::Key,
                "\u{feff}use-version = \"0.8\"\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "byte order mark lock",
                Read::Table,
                format!("\u{feff}[self]\n{ok}"),
                Answer::Value("0.8.3"),
            ),
            (
                "a later lock version and 1 MiB",
                Read::Table,
                big.replace("lock_version = 4", "lock_version = 9"),
                Answer::Value("0.8.3"),
            ),
            // Edges the 19 do not reach.
            (
                "no key",
                Read::Key,
                "[tools]\nuse-version = \"0.8\"\n".into(),
                Answer::Absent,
            ),
            (
                "no table",
                Read::Table,
                "[metadata]\nlock_version = 4\n".into(),
                Answer::Absent,
            ),
            ("empty file", Read::Key, String::new(), Answer::Absent),
            (
                "broken file without the key",
                Read::Key,
                "# use-version\n[tools\n".into(),
                Answer::Absent,
            ),
            (
                "key spelled indented under an open block",
                Read::Key,
                "x = \"\"\"\n  use-version = \"0.8\"\n".into(),
                Answer::Damaged(3),
            ),
            (
                "key spelled in quotes, no equals sign",
                Read::Key,
                "\"use-version\" \"0.8\"\n".into(),
                Answer::Damaged(1),
            ),
            (
                "open array above the key",
                Read::Key,
                "x = [\nuse-version = \"0.8\"\n".into(),
                Answer::Damaged(2),
            ),
            (
                "open multi-line string at the key",
                Read::Key,
                "use-version = \"\"\"\n0.8\n".into(),
                Answer::Damaged(3),
            ),
            (
                "conflict right below the key",
                Read::Key,
                "use-version = \"0.8\"\n<<<<<<< HEAD\na = 1\n=======\na = 2\n>>>>>>> b\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "junk after the value",
                Read::Key,
                "use-version = \"0.8\" junk\n".into(),
                Answer::Damaged(1),
            ),
            (
                "quoted key",
                Read::Key,
                "\"use-version\" = \"0.8\"\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "two keys in two spellings",
                Read::Key,
                "use-version = \"0.8\"\n'use-version' = \"0.9\"\n".into(),
                Answer::Damaged(2),
            ),
            (
                "key and a table of its name",
                Read::Key,
                "use-version = \"0.8\"\n[use-version]\n".into(),
                Answer::Damaged(2),
            ),
            (
                "key that is a number",
                Read::Key,
                "use-version = 8\n".into(),
                Answer::Malformed,
            ),
            (
                "dotted key",
                Read::Key,
                "use-version.tag = \"0.8\"\n".into(),
                Answer::Malformed,
            ),
            (
                "inline key table",
                Read::Key,
                "use-version = { tag = \"0.8\" }\n".into(),
                Answer::Malformed,
            ),
            (
                "value that is no version stays text",
                Read::Key,
                "use-version = \"latest!\"\n".into(),
                Answer::Value("latest!"),
            ),
            (
                "value with an escape sequence",
                Read::Key,
                "use-version = \"\\u001b[2J\"\n".into(),
                Answer::Value("\u{1b}[2J"),
            ),
            (
                "two tables",
                Read::Table,
                lock(&format!("{ok}\n[self]\n{ok}")),
                Answer::Damaged(9),
            ),
            (
                "two tables with tools between",
                Read::Table,
                lock(&format!("{ok}\n[[tool]]\nname = \"a\"\n\n[self]\n")),
                Answer::Damaged(12),
            ),
            (
                "table and then an array of its name",
                Read::Table,
                lock(&format!("{ok}\n[[self]]\n{ok}")),
                Answer::Damaged(9),
            ),
            (
                "inline table",
                Read::Table,
                format!("self = {{ declared = \"0.8\", version = \"0.8.3\", digest = \"{A}\" }}\n"),
                Answer::Damaged(1),
            ),
            (
                "dotted table",
                Read::Table,
                format!("self.declared = \"0.8\"\nself.version = \"0.8.3\"\nself.digest = \"{A}\"\n"),
                Answer::Damaged(1),
            ),
            (
                "array of tables",
                Read::Table,
                format!("[[self]]\n{ok}"),
                Answer::Damaged(1),
            ),
            (
                "only a sub-table",
                Read::Table,
                "[self.x]\na = 1\n".into(),
                Answer::Damaged(1),
            ),
            (
                "self is a string",
                Read::Table,
                "self = \"0.8\"\n".into(),
                Answer::Damaged(1),
            ),
            (
                "sub-table as a later field",
                Read::Table,
                lock(&format!("{ok}\n[self.future]\na = 1\n")),
                Answer::Value("0.8.3"),
            ),
            (
                "broken sub-table",
                Read::Table,
                lock(&format!("{ok}\n[self.future]\na = @\n")),
                Answer::Damaged(10),
            ),
            (
                "quoted header",
                Read::Table,
                format!("[ \"self\" ]\n{ok}"),
                Answer::Value("0.8.3"),
            ),
            ("broken header", Read::Table, format!("[self\n{ok}"), Answer::Damaged(1)),
            (
                "table spelled under an open block",
                Read::Table,
                format!("x = \"\"\"\n  [ 'self' ]\n{ok}"),
                Answer::Damaged(6),
            ),
            (
                "lines ended by CR alone",
                Read::Key,
                "# c\ruse-version = \"0.8\"\r".into(),
                Answer::Damaged(1),
            ),
            (
                "NUL after the key",
                Read::Key,
                "use-version = \"0.8\"\n\0\n".into(),
                Answer::Value("0.8"),
            ),
            (
                "NUL above the key",
                Read::Key,
                "\0\nuse-version = \"0.8\"\n".into(),
                Answer::Damaged(1),
            ),
            (
                "missing field",
                Read::Table,
                lock("declared = \"0.8\"\n"),
                Answer::Malformed,
            ),
            ("empty table", Read::Table, "[self]\n".into(), Answer::Malformed),
            (
                "version that is not exact",
                Read::Table,
                lock(&fields("0.8")),
                Answer::Malformed,
            ),
            (
                "version spelled as a tag",
                Read::Table,
                lock(&fields("0.7.0-canary_20260101")),
                Answer::Malformed,
            ),
            (
                "canary version",
                Read::Table,
                lock(&fields("0.7.0-canary+20260101")),
                Answer::Value("0.7.0-canary+20260101"),
            ),
            (
                "version with an escape sequence",
                Read::Table,
                lock(&fields("0.8.3\\u001b")),
                Answer::Malformed,
            ),
            (
                "declared none",
                Read::Table,
                lock(&ok.replace("\"0.8\"", "\"none\"")),
                Answer::Malformed,
            ),
            (
                "digest of no known form",
                Read::Table,
                lock(&ok.replace(A, "sha256:AAAA")),
                Answer::Malformed,
            ),
            (
                "integer too large",
                Read::Table,
                lock(&format!("{ok}future = 99999999999999999999\n")),
                Answer::Malformed,
            ),
        ];
        assert_eq!(rows.len(), 62);
        for (name, read, input, expected) in &rows {
            check(name, read, input.as_bytes(), expected);
        }
    }

    #[test]
    fn unknown_fields_are_kept_as_written() {
        let text = lock(&format!(
            "{}when = 2026-01-02T03:04:05Z\n\n[self.future]\nlist = [1, \"a\\u001b\"]\n",
            fields("0.8.3")
        ));
        let Found::Value(locked) = locked_self(text.as_bytes()) else {
            panic!("expected a value, got {:?}", locked_self(text.as_bytes()));
        };
        assert_eq!(
            (locked.declared.as_str(), locked.digest.to_string().as_str()),
            ("0.8", A)
        );
        let written = toml::to_string(&locked.other).expect("serialize");
        assert_eq!(
            toml::from_str::<toml::Table>(&written).expect("parse"),
            toml::from_str::<toml::Table>("when = 2026-01-02T03:04:05Z\n[future]\nlist = [1, \"a\\u001b\"]\n")
                .expect("parse"),
        );
    }

    #[test]
    fn self_digest_must_match_the_declared_one() {
        for (declared, usable) in [
            (A.to_string(), true),
            (format!("0.8.3@{A}"), true),
            ("0.8.3".to_string(), true),
            (B.to_string(), false),
            (format!("0.8.3@{B}"), false),
            // Unreadable, but written to pin a digest: only the locked one, spelled as `[self]` has it.
            (format!("0.8.3@{}", A.to_uppercase().replace("SHA256", "sha256")), false),
            (format!("0.8.3@{}", A.replace("sha256", "SHA256")), false),
            (format!("0.8.3@{}", &B[..40]), false),
            ("0.8.3@bbbbbbbbbbbb".to_string(), false),
            (format!("0.8.3@@{B}"), false),
            (B.replace("sha256:", ""), false),
            (B.replace("sha256:", "").to_uppercase(), false),
            (B.replace(':', "-"), false),
            ("sha256_bbbbbbbbbbbb".to_string(), false),
            (format!("0.8.3 SHA-256={}", "bbbb"), false),
            (format!("sha512:{}", "b".repeat(64)), false),
            (format!("0.8.3 @{B}"), false),
            (format!("0.8.3@ {B}"), false),
            (format!("0.8.3@{A}@{B}"), false),
            (format!("{B} {A}"), false),
            (format!("{A} {}", B.replace("sha256:", "")), false),
            (format!("0.8.3@{A}ff"), false),
            (format!("0.8.3 @{A}"), true),
            (format!("0.8.3@@{A}"), true),
            // Tags that hold a commit, not a digest.
            ("0.9.0+sha.5114f85".to_string(), true),
            ("sha-1a2b3c4".to_string(), true),
            ("sha-256ab12".to_string(), true),
            (format!("0.9.0-dev+{}", "5114f85c".repeat(5)), true),
            (format!("0.8.3-sha256.{}", "bbbb"), false),
            (">=1.0".to_string(), true),
            ("0.9 || 1.0".to_string(), true),
            ("stable-2".to_string(), true),
            ("0.9.0-shared".to_string(), true),
            ("0.7.0-canary+20261224155959".to_string(), true),
        ] {
            let text = lock(&fields("0.8.3").replace("\"0.8\"", &format!("\"{declared}\"")));
            let found = locked_self(text.as_bytes());
            match found {
                Found::Value(locked) => assert!(usable && locked.declared == declared, "{declared}"),
                Found::Malformed => assert!(!usable, "{declared}"),
                other => panic!("{declared}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_text_is_the_raw_one() {
        let found = declared_text(b"use-version = \"1.0\\u001b\"\n");
        assert_eq!(found, Found::Value("1.0\u{1b}".to_string()));
    }

    #[test]
    fn activate_mode_reads_a_later_file() {
        let later = b"\xef\xbb\xbfuse-version = \"9\"\r\nfuture = 1\r\nactivate = \"bin\"\r\n[tools]\r\nx = @\r\n";
        assert_eq!(activate_key(later), ActivateKey::Known(ActivateMode::Bin));
        for absent in ["", "[tools]\nactivate = \"bin\"\n"] {
            assert_eq!(activate_key(absent.as_bytes()), ActivateKey::Absent, "{absent:?}");
        }
        for unknown in [
            "activate = \"later-mode\"\n",
            "activate = 1\n",
            "<<<<<<< HEAD\nactivate = \"bin\"\n",
            "activate = \"bin\"\nactivate = \"env\"\n",
        ] {
            let found = activate_key(unknown.as_bytes());
            assert!(matches!(found, ActivateKey::Unknown(_)), "{unknown:?}: {found:?}");
        }
    }

    #[test]
    fn a_file_over_the_limit_or_not_utf8_is_damaged() {
        let mut bytes = b"use-version = \"0.8\"\n#".to_vec();
        bytes.resize(4 * 1024 * 1024, b'x');
        assert_eq!(declared_text(&bytes), Found::Value("0.8".to_string()));
        bytes.push(b'x');
        assert!(matches!(declared_text(&bytes), Found::Damaged(_)));
        assert!(matches!(locked_self(&bytes), Found::Damaged(_)));
        assert!(matches!(activate_key(&bytes), ActivateKey::Unknown(_)));
        check(
            "bad byte above",
            &Read::Key,
            b"# \xff\nuse-version = \"0.8\"\n",
            &Answer::Damaged(1),
        );
        check(
            "bad byte below",
            &Read::Key,
            b"use-version = \"0.8\"\n# \xff\n",
            &Answer::Value("0.8"),
        );
    }

    #[test]
    fn deeply_nested_input_does_not_overflow() {
        for (open, close) in [("[", "]"), ("{a=", "}"), ("a.", "")] {
            for count in [79, 81, 100_000] {
                let value = format!("x = {}1{}\n", open.repeat(count), close.repeat(count));
                let dotted = format!("{}b = 1\n", "a.".repeat(count));
                let header = format!("[self.{}b]\n", "a.".repeat(count));
                for text in [value, dotted, header] {
                    let file = format!("use-version = \"0.8\"\n{text}");
                    let _ = declared_text(file.as_bytes());
                    let _ = locked_self(format!("[self]\n{}{text}", fields("0.8.3")).as_bytes());
                }
            }
        }
    }

    #[test]
    fn mutated_files_never_panic() {
        const PIECES: &[&[u8]] = &[
            b"[",
            b"]",
            b"{",
            b"}",
            b"\"",
            b"'",
            b"\"\"\"",
            b"=",
            b".",
            b",",
            b"#",
            b"\n",
            b"\r",
            b"\0",
            b"\xff",
            b"\xef\xbb\xbf",
            b"self",
            b"[self]\n",
            b"[[self]]\n",
            b"[self.a]\n",
            b"self.a = 1\n",
            b"use-version",
            b"activate = 1\n",
            b"<<<<<<< HEAD\n",
            b"=======\n",
        ];
        let base = format!(
            "use-version = \"0.8\"\nactivate = \"env\"\n{}future = [1, {{ a = 2 }}]\n\n[[tool]]\nname = \"a\"\n",
            lock(&fields("0.8.3"))
        );
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % bound as u64) as usize
        };
        let mut valid = 0;
        for _ in 0..20_000 {
            let mut bytes = base.clone().into_bytes();
            for _ in 0..=next(8) {
                let at = next(bytes.len() + 1);
                let to = (at + next(24)).min(bytes.len());
                match next(3) {
                    0 => drop(bytes.drain(at..to)),
                    1 => {
                        let piece = PIECES[next(PIECES.len())];
                        drop(bytes.splice(at..at, piece.iter().copied()));
                    }
                    _ => {
                        let copy = bytes[at..to].to_vec();
                        let into = next(bytes.len() + 1);
                        drop(bytes.splice(into..into, copy));
                    }
                }
            }
            for damaged in [
                match declared_text(&bytes) {
                    Found::Damaged(damaged) => Some(damaged),
                    _ => None,
                },
                match locked_self(&bytes) {
                    Found::Damaged(damaged) => Some(damaged),
                    _ => None,
                },
            ]
            .into_iter()
            .flatten()
            {
                assert!(damaged.line >= 1 && !damaged.reason.chars().any(char::is_control));
            }
            let _ = activate_key(&bytes);
            // A file that is valid TOML is never refused for its key, and reads as a full parse does.
            if let Some(table) = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| toml::from_str::<toml::Table>(text).ok())
            {
                let expected = match table.get("use-version") {
                    None => Found::Absent,
                    Some(value) => value
                        .as_str()
                        .map_or(Found::Malformed, |text| Found::Value(text.to_owned())),
                };
                assert_eq!(declared_text(&bytes), expected, "{:?}", String::from_utf8_lossy(&bytes));
                valid += 1;
            }
        }
        assert!(valid > 500, "only {valid} mutated files were still valid TOML");
    }

    #[test]
    fn an_activate_value_is_named_on_one_short_line() {
        let named = |toml: &str| match activate_key(toml.as_bytes()) {
            ActivateKey::Unknown(named) => named,
            other => panic!("expected an unknown value, got {other:?}"),
        };
        assert!(!named("activate = \"a\\nb\\u001bc\"\n").contains(['\n', '\u{1b}']));
        assert_eq!(named(&format!("activate = \"{}\"\n", "x".repeat(500))).len(), 66);
        assert_eq!(named("activate = later\n"), "on damaged line 1");
        assert_eq!(activate_key(b"[tools]\n"), ActivateKey::Absent);
    }
}
