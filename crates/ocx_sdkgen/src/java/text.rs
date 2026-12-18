// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Text helpers shared by the Java emitters: the file header, Javadoc comments, string literals and nullable types.
//!
//! Every function is pure and total. The output is ASCII, so a contract description can never end a comment early,
//! start a block tag or inject a Unicode escape that `javac` reads before it lexes.

use super::HEADER;

/// `body` behind the three header lines; a template body already had its two licence lines removed.
pub(crate) fn with_header(body: &str) -> String {
    format!("{HEADER}{body}")
}

/// The Javadoc comment for the first paragraph of `text`, whitespace collapsed and wrapped so that every row,
/// `indent` and the ` * ` lead included, is at most 100 columns wide. An empty `text` gives an empty comment.
pub(crate) fn javadoc(indent: &str, text: &str) -> String {
    const WIDTH: usize = 100;
    let lead = format!("{indent} * ");
    let room = WIDTH.saturating_sub(lead.len()).max(1);
    let mut rows: Vec<String> = Vec::new();
    for word in render_inert(&first_paragraph(text)).split_whitespace() {
        match rows.last_mut() {
            Some(row) if row.len() + 1 + word.len() <= room => {
                row.push(' ');
                row.push_str(word);
            }
            _ => rows.push(word.to_owned()),
        }
    }
    let mut doc = format!("{indent}/**\n");
    for row in &rows {
        doc.push_str(&lead);
        doc.push_str(row);
        doc.push('\n');
    }
    doc.push_str(indent);
    doc.push_str(" */\n");
    doc
}

/// The lines of `text` up to the first blank one, leading blank lines skipped.
fn first_paragraph(text: &str) -> String {
    text.lines()
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` with every character that could end the comment, open a tag, form a Unicode escape or leave ASCII
/// written as an entity, and each backtick span as `<code>`. One pass, so an entity is never escaped again; the
/// result equals escaping `\`, `&`, `<`, `>`, `*/` and `@` in that order, each over the original text.
fn render_inert(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let (plain, after) = rest.split_at(open);
        out.push_str(&escape_html(plain));
        match after[1..].find('`').filter(|close| *close > 0) {
            Some(close) => {
                out.push_str("<code>");
                out.push_str(&escape_html(&after[1..=close]));
                out.push_str("</code>");
                rest = &after[close + 2..];
            }
            None => {
                out.push('`');
                rest = &after[1..];
            }
        }
    }
    out.push_str(&escape_html(rest));
    out
}

/// The entity form of each hazardous character of `text`.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("&#92;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '@' => out.push_str("&#64;"),
            '*' if chars.peek() == Some(&'/') => {
                chars.next();
                out.push_str("*&#47;");
            }
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if c.is_whitespace() => out.push(' '),
            c => out.push_str(&format!("&#x{:x};", u32::from(c))),
        }
    }
    out
}

/// `value` as a quoted Java string literal. A code point below U+0080 is never written as `\u`, which `javac`
/// reads before it lexes, so `\u0022` would end the literal.
pub(crate) fn string_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c.is_ascii_control() => out.push_str(&format!("\\{:03o}", u32::from(c))),
            c if c.is_ascii() => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04X}"));
                }
            }
        }
    }
    out.push('"');
    out
}

/// `ty` with `@Nullable` on its simple name when `nullable` holds: a type-use annotation on a qualified name sits
/// after the last dot of the part before any type argument, and `@Nullable java.util.List` does not compile.
pub(crate) fn nullable_type(ty: &str, nullable: bool) -> String {
    if !nullable {
        return ty.to_owned();
    }
    let name_end = ty.find('<').unwrap_or(ty.len());
    let name_start = ty[..name_end].rfind('.').map_or(0, |dot| dot + 1);
    format!("{}@Nullable {}", &ty[..name_start], &ty[name_start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javadoc_text_renders_inert() {
        let doc = javadoc(
            "    ",
            "Reads \\u000a here, then */ and @param and <b>bold</b> with `a<b` code, caf\u{e9} \u{1f600} & more.\n\nSecond paragraph.",
        );
        assert!(doc.starts_with("    /**\n") && doc.ends_with("\n     */\n"), "{doc}");
        let body = &doc[..doc.len() - "     */\n".len()];
        assert!(!body.contains("*/"), "{body}");
        assert!(!body.contains('\\') && !body.contains('@'), "{body}");
        assert!(!body.contains("Second"), "{body}");
        assert!(doc.is_ascii());
        for expected in [
            "&#92;u000a",
            "*&#47;",
            "&#64;param",
            "&lt;b&gt;bold&lt;/b&gt;",
            "<code>a&lt;b</code>",
            "caf&#xe9;",
            "&#x1f600;",
            "&amp; more",
        ] {
            assert!(doc.replace("\n     * ", " ").contains(expected), "{expected} in {doc}");
        }
        let without_code = doc.replace("<code>", "").replace("</code>", "");
        assert!(!without_code.contains(['<', '>']), "{doc}");
        for line in doc.lines() {
            assert!(line.len() <= 100, "{line}");
            assert_eq!(line, line.trim_end(), "{line:?}");
        }
        let long = javadoc("        ", &"word ".repeat(60));
        assert!(long.lines().count() > 3);
        assert!(long.lines().all(|line| line.len() <= 100), "{long}");
        assert_eq!(javadoc("", "  \n"), "/**\n */\n");
    }

    #[test]
    fn java_string_literals_never_escape_ascii_with_u() {
        for code in 0u8..=127 {
            let literal = string_literal(&char::from(code).to_string());
            assert!(literal.is_ascii() && !literal.contains("\\u"), "{code}: {literal}");
            assert!(literal.len() >= 3 && literal.starts_with('"') && literal.ends_with('"'));
        }
        assert_eq!(string_literal("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(string_literal("\u{8}\t\n\u{c}\r"), r#""\b\t\n\f\r""#);
        assert_eq!(string_literal("\u{0}\u{1f}\u{7f}"), r#""\000\037\177""#);
        assert_eq!(string_literal("\u{e9}"), r#""\u00E9""#);
        assert_eq!(string_literal("\u{1f600}"), r#""\uD83D\uDE00""#);
        assert_eq!(string_literal(""), r#""""#);
    }

    #[test]
    fn java_nullable_types_place_the_annotation_before_the_simple_name() {
        assert_eq!(nullable_type("String", true), "@Nullable String");
        assert_eq!(
            nullable_type("java.util.List<String>", true),
            "java.util.@Nullable List<String>"
        );
        assert_eq!(
            nullable_type("sh.ocx.sdk.json.JsonValue", true),
            "sh.ocx.sdk.json.@Nullable JsonValue"
        );
        assert_eq!(
            nullable_type("java.util.Map<java.lang.String, sh.ocx.sdk.types.X>", true),
            "java.util.@Nullable Map<java.lang.String, sh.ocx.sdk.types.X>"
        );
        assert_eq!(nullable_type("java.util.List<String>", false), "java.util.List<String>");
    }
}
