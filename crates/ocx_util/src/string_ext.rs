// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::sync::LazyLock;

use regex::Regex;

pub trait StringExt {
    /// Strict slug: only `[a-zA-Z0-9]` are kept, everything else becomes `_`.
    fn to_slug(&self) -> String;

    /// Relaxed slug: keeps `[a-zA-Z0-9._-]`, replaces the rest with `_`.
    fn to_relaxed_slug(&self) -> String;
}

/// True when `text` is exactly `len` ASCII hex digits of either case.
pub fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit())
}

static SLUG_TRANSFORM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9]").expect("Invalid slug regex!"));

static RELAXED_SLUG_TRANSFORM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9._-]").expect("Invalid relaxed slug regex!"));

impl<T: AsRef<str>> StringExt for T {
    fn to_slug(&self) -> String {
        SLUG_TRANSFORM.replace_all(self.as_ref(), "_").to_string()
    }

    fn to_relaxed_slug(&self) -> String {
        RELAXED_SLUG_TRANSFORM.replace_all(self.as_ref(), "_").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_helpers_require_exact_length_and_case() {
        assert!(is_hex("0aF9", 4));
        assert!(!is_hex("0aF9", 3));
        assert!(!is_hex("0aG9", 4));
    }

    #[test]
    fn to_slug_replaces_non_alphanumeric() {
        assert_eq!("hello_world", "hello world".to_slug());
        assert_eq!("foo_bar_baz", "foo-bar.baz".to_slug());
    }

    #[test]
    fn to_relaxed_slug_preserves_dots_and_hyphens() {
        assert_eq!("ghcr.io", "ghcr.io".to_relaxed_slug());
        assert_eq!("my-package", "my-package".to_relaxed_slug());
        assert_eq!("3.28.1", "3.28.1".to_relaxed_slug());
    }

    #[test]
    fn to_relaxed_slug_replaces_colons() {
        assert_eq!("localhost_5000", "localhost:5000".to_relaxed_slug());
    }

    #[test]
    fn to_relaxed_slug_replaces_spaces_and_special_chars() {
        assert_eq!("hello_world", "hello world".to_relaxed_slug());
        assert_eq!("a_b_c", "a@b/c".to_relaxed_slug());
    }
}
