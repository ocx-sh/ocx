// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The value of an OCX version, as `ocx self setup VERSION` takes it.
//!
//! An [`OcxVersionSpec`] is an identifier suffix applied to a base
//! [`PackageRef`], which supplies the registry and repository.
//!
//! ```text
//! VERSION = tag | digest | tag "@" digest
//! tag     = <identifier tag chars, same charset as OCI tag>
//! digest  = "sha256:" <64 hex chars> | "sha384:" <96 hex chars> | "sha512:" <128 hex chars>
//! ```

use std::fmt;
use std::str::FromStr;

use crate::{Digest, PackageRef};

/// A value that is none of the accepted version forms.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, ocx_exit::Classify)]
#[error("invalid version spec {}: {reason}", shown(input))]
#[exit(
    UsageError,
    slug = "invalid_version_spec",
    summary = "The version argument is not a tag, a digest, or a tag pinned to a digest"
)]
pub struct OcxVersionSpecError {
    /// The raw input string that was rejected.
    pub input: String,
    /// Human-readable description of why the input was rejected.
    pub reason: String,
}

/// The longest valid text is a tag of 128 characters with a sha512 digest; more says nothing new.
const SHOWN_CHARACTERS: usize = 300;

/// `text` in quotes for a message. A project file can hold any amount of text, so a long one is cut.
fn shown(text: &str) -> String {
    match text.char_indices().nth(SHOWN_CHARACTERS) {
        Some((end, _)) => format!("{:?}… ({} bytes)", &text[..end], text.len()),
        None => format!("{text:?}"),
    }
}

/// An identifier suffix that names one version of `ocx.sh/ocx/cli`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcxVersionSpec {
    /// Tag only (`1.2.3`) — resolved against the registry or local index.
    Tag(String),
    /// Digest only (`sha256:<hex>`, bare) — installs the exact content, no
    /// tag resolution.
    Digest(Digest),
    /// Tag plus digest. `ocx self setup` resolves the tag and refuses another digest (exit 65); a choice of
    /// the version that runs takes the digest, and the tag is a label.
    TagAndDigest { tag: String, digest: Digest },
}

impl OcxVersionSpec {
    /// Apply this spec's tag and/or digest to a base identifier.
    pub fn apply(&self, base: PackageRef) -> PackageRef {
        // Tag first: `clone_with_tag` drops any digest, so the reverse order erases it.
        match self {
            Self::Tag(tag) => base.clone_with_tag(tag.as_str()),
            Self::Digest(digest) => base.clone_with_digest(digest.clone()),
            Self::TagAndDigest { tag, digest } => base.clone_with_tag(tag.as_str()).clone_with_digest(digest.clone()),
        }
    }

    /// Returns `true` when this spec carries an explicit digest component.
    pub fn is_pinned_digest(&self) -> bool {
        matches!(self, Self::Digest(_) | Self::TagAndDigest { .. })
    }

    /// Returns the tag component, if any.
    pub fn tag(&self) -> Option<&str> {
        match self {
            Self::Tag(tag) | Self::TagAndDigest { tag, .. } => Some(tag),
            Self::Digest(_) => None,
        }
    }

    /// Returns the digest component, if any.
    pub fn digest(&self) -> Option<&Digest> {
        match self {
            Self::Digest(digest) | Self::TagAndDigest { digest, .. } => Some(digest),
            Self::Tag(_) => None,
        }
    }

    /// The version that the tag names exactly, in the form `ocx version` reports it.
    ///
    /// `None` without a tag, and for a tag that does not start with three numbers (`0.8`, `latest`).
    pub fn exact_version(&self) -> Option<String> {
        let tag = self.tag()?;
        let core = tag.split(['-', '_']).next()?;
        let numbers = core.split('.').collect::<Vec<_>>();
        let is_number = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        // A tag cannot hold `+`, so `_` is how build metadata is stored.
        (numbers.len() == 3 && numbers.iter().all(is_number)).then(|| tag.replace('_', "+"))
    }
}

impl FromStr for OcxVersionSpec {
    type Err = OcxVersionSpecError;

    /// Parse a version spec string: `"1.2.3"` (tag), `"sha256:<64hex>"` (digest,
    /// bare, no `@`) or `"1.2.3@sha256:<64hex>"` (both).
    ///
    /// Rejects the empty string, a second, leading or trailing `@`, and a malformed digest.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = |reason: &str| OcxVersionSpecError {
            input: s.to_string(),
            reason: reason.to_string(),
        };

        if s.is_empty() {
            return Err(invalid("empty version spec"));
        }

        match s.split_once('@') {
            Some((tag_part, digest_part)) => {
                if digest_part.contains('@') {
                    return Err(invalid("version spec may contain at most one '@'"));
                }
                if tag_part.is_empty() {
                    return Err(invalid(
                        "'@' separates tag from digest; write a digest-only pin bare (`sha256:<hex>`, no '@')",
                    ));
                }
                Ok(Self::TagAndDigest {
                    tag: validate_tag(tag_part).map_err(|reason| invalid(&reason))?,
                    digest: parse_digest(digest_part).map_err(|reason| invalid(&reason))?,
                })
            }
            // A `:` means digest (tags cannot hold one); a bad digest never falls back to a tag.
            None => {
                if s.contains(':') {
                    Ok(Self::Digest(parse_digest(s).map_err(|reason| invalid(&reason))?))
                } else {
                    Ok(Self::Tag(validate_tag(s).map_err(|reason| invalid(&reason))?))
                }
            }
        }
    }
}

/// Parses and validates a digest string (`sha256:<64hex>` style).
fn parse_digest(digest_str: &str) -> Result<Digest, String> {
    // `Digest::try_from` accepts uppercase hex, which would let a pin name a case-variant digest.
    if digest_str.chars().any(|c| c.is_ascii_uppercase()) {
        return Err("invalid digest: hex must be lowercase (`sha256:<64hex>` style)".to_string());
    }
    Digest::try_from(digest_str)
        .map_err(|_| "invalid digest: expected `sha256:<64hex>`, `sha384:<96hex>`, or `sha512:<128hex>`".to_string())
}

/// Validates a tag against the OCI tag charset, normalizing `+` to `_` like [`PackageRef`].
fn validate_tag(tag: &str) -> Result<String, String> {
    let normalized = tag.replace('+', "_");
    if normalized.len() > 128 {
        return Err(format!("tag too long: {} chars (max 128)", normalized.len()));
    }
    let mut chars = normalized.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() || first == '_' => {}
        _ => return Err(format!("invalid tag {}: must start with [a-zA-Z0-9_]", shown(tag))),
    }
    for ch in chars {
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-') {
            return Err(format!(
                "invalid tag {}: character {ch:?} not in [a-zA-Z0-9._-]",
                shown(tag)
            ));
        }
    }
    Ok(normalized)
}

impl fmt::Display for OcxVersionSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tag(tag) => f.write_str(tag),
            Self::Digest(digest) => write!(f, "{digest}"),
            Self::TagAndDigest { tag, digest } => write!(f, "{tag}@{digest}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocx_cli_identifier;

    // ── Helper: valid 64-char lowercase hex ─────────────────────────────────

    fn hex64() -> String {
        "a".repeat(64)
    }

    fn hex96() -> String {
        "b".repeat(96)
    }

    fn hex128() -> String {
        "c".repeat(128)
    }

    #[test]
    fn a_long_text_is_cut_in_the_message() {
        for long in [
            "x".repeat(1 << 20),
            "é".repeat(1 << 19),
            format!("0.9@{}", "x".repeat(1 << 20)),
        ] {
            let message = long.parse::<OcxVersionSpec>().expect_err("no version").to_string();
            assert!(message.len() < 2000, "{} bytes", message.len());
            assert!(message.contains(&format!("({} bytes)", long.len())), "{message}");
        }
        let short = "0.9!".parse::<OcxVersionSpec>().expect_err("no version").to_string();
        assert!(
            short.starts_with("invalid version spec \"0.9!\": invalid tag \"0.9!\""),
            "{short}"
        );
    }

    /// Every form prints back as it parses, `+` is the same tag as `_`, and only a tag
    /// that starts with three numbers names a version exactly.
    #[test]
    fn version_spec_round_trip() {
        let digest = format!("sha256:{}", hex64());
        let tagged = format!("0.8.3@{digest}");
        for (input, exact) in [
            ("0.8.3", Some("0.8.3")),
            ("0.7.0-canary_20260101", Some("0.7.0-canary+20260101")),
            (digest.as_str(), None),
            (tagged.as_str(), Some("0.8.3")),
            ("0.8", None),
            ("0.8.x", None),
            ("latest", None),
            ("none", None),
        ] {
            let spec: OcxVersionSpec = input.parse().expect(input);
            assert_eq!(spec.to_string(), input);
            assert_eq!(spec.exact_version().as_deref(), exact, "{input}");
        }
        let plus: OcxVersionSpec = "0.7.0-canary+20260101".parse().expect("`+` must parse");
        let underscore: OcxVersionSpec = "0.7.0-canary_20260101".parse().expect("`_` must parse");
        assert_eq!(plus, underscore);
    }

    // ── from_str: valid forms ────────────────────────────────────────────────

    /// `"1.2.3"` carries a tag and no digest.
    #[test]
    fn from_str_tag_only() {
        let spec: OcxVersionSpec = "1.2.3".parse().expect("tag-only spec must parse");
        // is_pinned_digest false: no digest component
        assert!(!spec.is_pinned_digest(), "tag-only spec must not be pinned-digest");
        // Round-trip via Display must show the tag
        let rendered = spec.to_string();
        assert!(
            rendered.contains("1.2.3"),
            "Display must include the tag; got: {rendered}"
        );
    }

    /// Bare `"sha256:<64hex>"` parses to `OcxVersionSpec::Digest(...)`.
    #[test]
    fn from_str_digest_only_sha256() {
        let input = format!("sha256:{}", hex64());
        let spec: OcxVersionSpec = input.parse().expect("digest-only spec must parse");
        assert!(spec.is_pinned_digest(), "digest-only spec must be pinned-digest");
        let rendered = spec.to_string();
        assert!(
            rendered.contains("sha256:"),
            "Display must include 'sha256:'; got: {rendered}"
        );
    }

    /// Bare `"sha384:<96hex>"` parses correctly (SHA-384 algorithm).
    #[test]
    fn from_str_digest_only_sha384() {
        let input = format!("sha384:{}", hex96());
        let spec: OcxVersionSpec = input.parse().expect("sha384 digest-only spec must parse");
        assert!(spec.is_pinned_digest());
        let rendered = spec.to_string();
        assert!(
            rendered.contains("sha384:"),
            "Display must include 'sha384:'; got: {rendered}"
        );
    }

    /// Bare `"sha512:<128hex>"` parses correctly (SHA-512 algorithm).
    #[test]
    fn from_str_digest_only_sha512() {
        let input = format!("sha512:{}", hex128());
        let spec: OcxVersionSpec = input.parse().expect("sha512 digest-only spec must parse");
        assert!(spec.is_pinned_digest());
    }

    /// `"1.2.3@sha256:<64hex>"` parses to both tag and digest set.
    #[test]
    fn from_str_tag_and_digest() {
        let input = format!("1.2.3@sha256:{}", hex64());
        let spec: OcxVersionSpec = input.parse().expect("tag@digest spec must parse");
        assert!(spec.is_pinned_digest(), "tag+digest spec must be pinned-digest");
        let rendered = spec.to_string();
        assert!(
            rendered.contains("1.2.3"),
            "Display must include the tag; got: {rendered}"
        );
        assert!(
            rendered.contains("sha256:"),
            "Display must include 'sha256:'; got: {rendered}"
        );
    }

    // ── from_str: invalid forms ─────────────

    /// Empty string is refused.
    #[test]
    fn from_str_empty_string_is_error() {
        let err = "".parse::<OcxVersionSpec>().expect_err("empty string must be rejected");
        assert!(!err.reason.is_empty(), "empty string must name a reason; got: {err:?}");
    }

    /// Trailing `@` (e.g. `"1.2.3@"`) is refused.
    #[test]
    fn from_str_trailing_at_is_error() {
        let err = "1.2.3@"
            .parse::<OcxVersionSpec>()
            .expect_err("trailing @ must be rejected");
        assert!(!err.reason.is_empty(), "trailing @ must name a reason; got: {err:?}");
    }

    /// Bare `@` with no tag and no valid digest is refused.
    #[test]
    fn from_str_bare_at_is_error() {
        let err = "@".parse::<OcxVersionSpec>().expect_err("bare @ must be rejected");
        assert!(!err.reason.is_empty(), "bare @ must name a reason; got: {err:?}");
    }

    /// Leading `@` (`"@sha256:<hex>"`) is refused.
    ///
    /// Digest-only pins are written bare; `@` exists only as the `tag@digest`
    /// separator. The error message points at the bare form.
    #[test]
    fn from_str_leading_at_digest_is_error() {
        let input = format!("@sha256:{}", hex64());
        let err = input
            .parse::<OcxVersionSpec>()
            .expect_err("leading @ before digest must be rejected");
        assert!(!err.reason.is_empty(), "leading @ must name a reason; got: {err:?}");
        assert!(
            err.to_string().contains("bare"),
            "error must hint at the bare digest form; got: {err}"
        );
    }

    /// Round-trip: bare digest parse → Display → reparse is structurally equal.
    #[test]
    fn digest_only_round_trips_through_display() {
        let input = format!("sha256:{}", hex64());
        let spec: OcxVersionSpec = input.parse().unwrap();
        assert_eq!(spec.to_string(), input, "Display must round-trip the bare form");
        let reparsed: OcxVersionSpec = spec.to_string().parse().unwrap();
        assert_eq!(spec, reparsed);
    }

    /// Double `@` (`"a@b@c"`) is refused.
    #[test]
    fn from_str_double_at_is_error() {
        let input = format!("1.2.3@sha256:{}@extra", hex64());
        let err = input.parse::<OcxVersionSpec>().expect_err("double @ must be rejected");
        assert!(!err.reason.is_empty(), "double @ must name a reason; got: {err:?}");
    }

    /// Short hex (< 64 chars for sha256) is refused.
    #[test]
    fn from_str_short_hex_is_error() {
        let err = "sha256:abc123"
            .parse::<OcxVersionSpec>()
            .expect_err("short hex must be rejected");
        assert!(!err.reason.is_empty(), "short hex must name a reason; got: {err:?}");
    }

    /// Uppercase hex is refused.
    ///
    /// OCI digest hex must be lowercase; uppercase is rejected by `Digest::try_from`.
    #[test]
    fn from_str_uppercase_hex_is_error() {
        let input = format!("sha256:{}", "A".repeat(64));
        let err = input
            .parse::<OcxVersionSpec>()
            .expect_err("uppercase hex must be rejected");
        assert!(!err.reason.is_empty(), "uppercase hex must name a reason; got: {err:?}");
    }

    /// Unknown algorithm (`@sha999:...`) is refused.
    #[test]
    fn from_str_unknown_algorithm_is_error() {
        let input = format!("sha999:{}", hex64());
        let err = input
            .parse::<OcxVersionSpec>()
            .expect_err("unknown algorithm must be rejected");
        assert!(
            !err.reason.is_empty(),
            "unknown algorithm must name a reason; got: {err:?}"
        );
    }

    /// Whitespace input is refused.
    #[test]
    fn from_str_whitespace_is_error() {
        let err = "  "
            .parse::<OcxVersionSpec>()
            .expect_err("whitespace input must be rejected");
        assert!(!err.reason.is_empty(), "whitespace must name a reason; got: {err:?}");
    }

    // ── apply: composition order invariant ──────────────────────────────────

    /// Tag-only spec → identifier carries the new tag; no digest.
    #[test]
    fn apply_tag_only_sets_tag_and_no_digest() {
        let spec: OcxVersionSpec = "0.9.2".parse().expect("tag-only spec must parse");
        let base = ocx_cli_identifier();
        let result = spec.apply(base);
        assert_eq!(result.tag(), Some("0.9.2"), "apply must set the specified tag");
        assert!(result.digest().is_none(), "tag-only apply must not carry a digest");
    }

    /// Digest-only spec → identifier carries the digest; base tag preserved.
    ///
    /// When only a digest is specified (no tag), `apply` must not call `clone_with_tag`
    /// (which would drop the base identifier's tag). The base `ocx_cli_identifier()` has
    /// no tag, so this asserts the digest was attached.
    #[test]
    fn apply_digest_only_sets_digest() {
        let hex = hex64();
        let input = format!("sha256:{hex}");
        let spec: OcxVersionSpec = input.parse().expect("digest-only spec must parse");
        let base = ocx_cli_identifier();
        let result = spec.apply(base);
        let digest = result.digest().expect("digest-only apply must set digest on result");
        assert!(
            digest.to_string().contains(&hex),
            "applied digest must match the spec hex"
        );
    }

    /// `clone_with_tag` is called BEFORE `clone_with_digest`.
    ///
    /// `clone_with_tag` drops any prior digest. If digest were applied first and tag
    /// second, the digest would be silently erased. This test verifies the output
    /// carries BOTH tag and digest after applying a `tag@digest` spec.
    #[test]
    fn apply_tag_and_digest_preserves_both_order_invariant() {
        let hex = hex64();
        let input = format!("0.9.2@sha256:{hex}");
        let spec: OcxVersionSpec = input.parse().expect("tag@digest spec must parse");
        let base = ocx_cli_identifier();
        let result = spec.apply(base);

        // Both tag and digest must be present — proves tag-first-then-digest order.
        assert_eq!(result.tag(), Some("0.9.2"), "apply must carry the new tag");
        let digest = result
            .digest()
            .expect("apply must carry the digest after tag-first application");
        assert!(
            digest.to_string().contains(&hex),
            "apply must carry the correct digest; got: {digest}"
        );
    }

    // ── validate_tag: length guard ───────────────────────────────────────────

    /// A tag longer than 128 chars (after `+`→`_` normalization) must be rejected.
    ///
    /// OCI tag limit is 128 chars (post-normalization). `validate_tag` checks
    /// `normalized.len() > 128`, so a 129-char string (valid charset) fails.
    #[test]
    fn from_str_tag_too_long_is_error() {
        // 129 chars of valid tag characters (after normalization) → reject.
        let long_tag = "a".repeat(129);
        let err = long_tag
            .parse::<OcxVersionSpec>()
            .expect_err("tag longer than 128 chars must be rejected");
        assert!(!err.reason.is_empty(), "tag too long must name a reason; got: {err:?}");
    }

    // ── validate_tag: mid-string illegal character ────────────────────────────

    /// A tag with an illegal character in the middle (`!`, space, …) must be rejected.
    ///
    /// The existing whitespace test covers first-char rejection only (` 1.2.3` fails
    /// the `[a-zA-Z0-9_]` first-char check). This test exercises the inner loop that
    /// rejects illegal characters mid-string.
    #[test]
    fn from_str_tag_mid_illegal_char_is_error() {
        // `!` is not in `[a-zA-Z0-9._-]` — rejected by the inner-loop guard.
        let err = "1.2.3!"
            .parse::<OcxVersionSpec>()
            .expect_err("tag with mid-string '!' must be rejected");
        assert!(
            !err.reason.is_empty(),
            "mid-string illegal char must name a reason; got: {err:?}"
        );
    }

    /// A tag with an embedded space mid-string is also rejected by the inner loop.
    #[test]
    fn from_str_tag_mid_space_is_error() {
        // "1.2.3 4" — first char `1` passes, but space in middle is caught by inner loop.
        let err = "1.2.3 4"
            .parse::<OcxVersionSpec>()
            .expect_err("tag with embedded space must be rejected");
        assert!(
            !err.reason.is_empty(),
            "tag with embedded space must name a reason; got: {err:?}"
        );
    }

    // ── validate_tag: `+` → `_` normalization round-trip ─────────────────────

    /// `"1.2.3+build"` normalizes to `"1.2.3_build"` and round-trips through `Display`.
    ///
    /// The spec stores the normalized form (`_`), not the raw input (`+`).
    /// Both `tag()` and `Display` must reflect the normalized value.
    #[test]
    fn from_str_plus_normalized_to_underscore() {
        let spec: OcxVersionSpec = "1.2.3+build".parse().expect("tag with '+' must parse (normalization)");
        let tag = spec.tag().expect("parsed spec must have a tag component");
        assert_eq!(
            tag, "1.2.3_build",
            "tag() must return the normalized form ('_' not '+')"
        );
        let rendered = spec.to_string();
        assert_eq!(
            rendered, "1.2.3_build",
            "Display must round-trip to the normalized form; got: {rendered}"
        );
    }

    // ── is_pinned_digest ─────────────────────────────────────────────────────

    /// `is_pinned_digest()` returns `true` iff the spec has a digest component.
    #[test]
    fn is_pinned_digest_true_when_digest_present() {
        let spec: OcxVersionSpec = format!("sha256:{}", hex64()).parse().unwrap();
        assert!(spec.is_pinned_digest());
    }

    #[test]
    fn is_pinned_digest_false_when_tag_only() {
        let spec: OcxVersionSpec = "1.0.0".parse().unwrap();
        assert!(!spec.is_pinned_digest());
    }

    #[test]
    fn is_pinned_digest_true_for_tag_and_digest() {
        let spec: OcxVersionSpec = format!("1.0.0@sha256:{}", hex64()).parse().unwrap();
        assert!(spec.is_pinned_digest());
    }

    // ── Display: round-trip contract ─────────────────────────────────────────

    /// Display must render tag-only as just the tag string (no `@` suffix).
    #[test]
    fn display_tag_only_renders_tag() {
        let spec: OcxVersionSpec = "0.9.2".parse().unwrap();
        let rendered = spec.to_string();
        // Must contain the tag; must NOT contain `@` (no digest to append).
        assert!(
            rendered.contains("0.9.2"),
            "Display of tag-only must include tag; got: {rendered}"
        );
        assert!(
            !rendered.contains('@'),
            "Display of tag-only must not contain '@'; got: {rendered}"
        );
    }

    /// Display must render digest-only as bare `sha256:<hex>` (no `@`).
    #[test]
    fn display_digest_only_renders_bare_digest() {
        let hex = hex64();
        let spec: OcxVersionSpec = format!("sha256:{hex}").parse().unwrap();
        let rendered = spec.to_string();
        assert!(
            rendered.contains("sha256:"),
            "Display of digest-only must include algorithm prefix; got: {rendered}"
        );
        assert!(
            rendered.contains(&hex),
            "Display of digest-only must include the hex; got: {rendered}"
        );
        assert!(
            !rendered.contains('@'),
            "Display of digest-only must be bare (no '@'); got: {rendered}"
        );
    }

    /// Display of `tag@digest` must include both and use `@` as separator.
    #[test]
    fn display_tag_and_digest_renders_both() {
        let hex = hex64();
        let spec: OcxVersionSpec = format!("0.9.2@sha256:{hex}").parse().unwrap();
        let rendered = spec.to_string();
        assert!(
            rendered.contains("0.9.2"),
            "Display of tag@digest must include tag; got: {rendered}"
        );
        assert!(
            rendered.contains('@'),
            "Display of tag@digest must include '@'; got: {rendered}"
        );
        assert!(
            rendered.contains("sha256:"),
            "Display of tag@digest must include algo prefix; got: {rendered}"
        );
    }
}
