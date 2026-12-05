// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Rendering of config-file text into a terminal warning.

use std::borrow::Cow;

/// `raw` with every control and invisible format character written as `\u{..}`.
///
/// A registry key or host comes from a file a lower tier or a remote payload controls; raw, an escape
/// sequence in it would be executed by the terminal that shows the warning, or a bidi override would
/// reorder the text around it.
pub fn escape_for_terminal(raw: &str) -> Cow<'_, str> {
    if !raw.chars().any(ocx_util::string_ext::is_terminal_hazard) {
        return Cow::Borrowed(raw);
    }
    Cow::Owned(
        raw.chars()
            .flat_map(|c| {
                let escaped = ocx_util::string_ext::is_terminal_hazard(c).then(|| c.escape_unicode());
                escaped
                    .into_iter()
                    .flatten()
                    .chain((!ocx_util::string_ext::is_terminal_hazard(c)).then_some(c))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_letter_mark_is_escaped() {
        // The old config set skipped U+061C.
        assert_eq!(escape_for_terminal("a\u{061C}b"), "a\\u{61c}b");
    }

    #[test]
    fn plain_text_is_borrowed_and_controls_are_escaped() {
        assert!(matches!(escape_for_terminal("ghcr.io:5000"), Cow::Borrowed(_)));
        assert_eq!(escape_for_terminal("a\u{1b}[2Jb"), "a\\u{1b}[2Jb");
        assert_eq!(escape_for_terminal("a\u{202E}b\u{200B}"), "a\\u{202e}b\\u{200b}");
    }

    #[test]
    fn every_control_and_invisible_format_character_is_escaped() {
        for c in [
            '\0',
            '\u{7}',
            '\r',
            '\n',
            '\t',
            '\u{1b}',
            '\u{7f}',
            '\u{85}',
            '\u{9b}',
            '\u{ad}',
            '\u{61c}',
            '\u{200b}',
            '\u{200d}',
            '\u{200e}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2066}',
            '\u{2069}',
            '\u{feff}',
            '\u{e0041}',
        ] {
            let input = format!("a{c}b");
            let escaped = escape_for_terminal(&input);
            assert_eq!(escaped, format!("a{}b", c.escape_unicode()), "{c:?}");
        }
        assert_eq!(
            escape_for_terminal("caf\u{e9} \u{4e2d} \u{1f600}"),
            "caf\u{e9} \u{4e2d} \u{1f600}"
        );
    }
}
