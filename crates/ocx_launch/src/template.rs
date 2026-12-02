// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `${…}` template core shared by package metadata and the launcher: the closed key set, the `$${` escape and
//! path rendering. Error hints and dependency-name validation stay with `ocx_package`.

use std::borrow::Cow;
use std::fmt;

/// A key's modifier: the native path, or `:posix` (forward slashes on Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    /// `:native`, the default.
    Native,
    /// `:posix`.
    Posix,
}

/// One key of the closed key set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// `${installPath}`.
    InstallPath,
    /// `${self.installPath}`.
    SelfInstallPath,
    /// `${deps.NAME.installPath}`.
    Dep(&'a str),
    /// `${self.env.KEY}`.
    SelfEnv(&'a str),
}

/// One piece of a scanned value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment<'a> {
    /// Literal text, the `$${` escape already resolved to `${`.
    Text(Cow<'a, str>),
    /// A key with its modifier, if one was written.
    Key(Key<'a>, Option<Modifier>),
}

/// Why a value does not scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanError {
    /// A `${` with no closing `}`.
    Unterminated {
        /// Byte offset of the `${`.
        offset: usize,
    },
    /// A token outside the closed key set.
    UnknownKey {
        /// The token text between `${` and `}`.
        token: String,
    },
    /// A modifier other than `native` or `posix`.
    UnknownModifier {
        /// The modifier text after `:`.
        modifier: String,
    },
    /// An empty or ill-formed token, such as `${}` or `${deps..installPath}`.
    Malformed {
        /// The token text between `${` and `}`.
        token: String,
    },
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unterminated { offset } => write!(f, "unterminated `${{` at byte {offset}"),
            Self::UnknownKey { token } => write!(f, "unknown key `${{{token}}}`"),
            Self::UnknownModifier { modifier } => write!(f, "unknown modifier `:{modifier}`"),
            Self::Malformed { token } => write!(f, "malformed token `${{{token}}}`"),
        }
    }
}

impl std::error::Error for ScanError {}

/// Splits `value` into text and keys.
///
/// # Errors
///
/// The [`ScanError`] of the first token that does not scan.
pub fn scan(value: &str) -> Result<Vec<Segment<'_>>, ScanError> {
    let mut segments = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while let Some(found) = value[at..].find('$') {
        let dollar = at + found;
        let rest = &value[dollar..];
        if rest.starts_with("$${") {
            push_text(&mut segments, &value[start..dollar]);
            segments.push(Segment::Text(Cow::Borrowed("${")));
            at = dollar + 3;
            start = at;
        } else if rest.starts_with("${") {
            let close = rest.find('}').ok_or(ScanError::Unterminated { offset: dollar })?;
            push_text(&mut segments, &value[start..dollar]);
            segments.push(parse_token(&rest[2..close])?);
            at = dollar + close + 1;
            start = at;
        } else {
            at = dollar + 1;
        }
    }
    push_text(&mut segments, &value[start..]);
    Ok(segments)
}

fn push_text<'a>(segments: &mut Vec<Segment<'a>>, text: &'a str) {
    if !text.is_empty() {
        segments.push(Segment::Text(Cow::Borrowed(text)));
    }
}

/// Parses the text between `${` and `}`: a key and an optional `:modifier`.
fn parse_token(token: &str) -> Result<Segment<'_>, ScanError> {
    let malformed = || ScanError::Malformed {
        token: token.to_owned(),
    };
    let (body, modifier) = match token.split_once(':') {
        Some((body, "native")) => (body, Some(Modifier::Native)),
        Some((body, "posix")) => (body, Some(Modifier::Posix)),
        Some((_, other)) => {
            return Err(ScanError::UnknownModifier {
                modifier: other.to_owned(),
            });
        }
        None => (token, None),
    };
    if body.is_empty() {
        return Err(malformed());
    }
    let key = match body {
        "installPath" => Key::InstallPath,
        "self.installPath" => Key::SelfInstallPath,
        _ => {
            if let Some(name) = body.strip_prefix("deps.").and_then(|b| b.strip_suffix(".installPath")) {
                if name.is_empty() {
                    return Err(malformed());
                }
                Key::Dep(name)
            } else if let Some(name) = body.strip_prefix("self.env.") {
                if name.is_empty() {
                    return Err(malformed());
                }
                Key::SelfEnv(name)
            } else {
                return Err(ScanError::UnknownKey {
                    token: token.to_owned(),
                });
            }
        }
    };
    Ok(Segment::Key(key, modifier))
}

/// Renders a substituted path: native, or with every `\` mapped to `/` under `:posix` on Windows.
#[must_use]
pub fn render_path(path: &str, modifier: Option<Modifier>, windows: bool) -> Cow<'_, str> {
    if windows && modifier == Some(Modifier::Posix) && path.contains('\\') {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    }
}
