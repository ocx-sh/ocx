// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Contract table for the `${...}` template core shared by package metadata and the launcher.

use std::borrow::Cow;

use ocx_launch::template::{Key, Modifier, ScanError, Segment, render_path, scan};

/// Scans and merges adjacent text segments, so a test does not depend on where the scanner splits text.
fn scan_merged(value: &str) -> Vec<Segment<'_>> {
    let mut merged: Vec<Segment<'_>> = Vec::new();
    for segment in scan(value).expect("value scans") {
        match (merged.last_mut(), segment) {
            (Some(Segment::Text(previous)), Segment::Text(next)) => previous.to_mut().push_str(&next),
            (_, segment) => merged.push(segment),
        }
    }
    merged
}

fn text(value: &str) -> Segment<'_> {
    Segment::Text(Cow::Borrowed(value))
}

/// The pipeline both the launcher and the home run: scan once, substitute, never scan the result again.
fn render(value: &str, install_path: &str, windows: bool) -> String {
    scan(value)
        .expect("value scans")
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => text.into_owned(),
            Segment::Key(_, modifier) => render_path(install_path, modifier, windows).into_owned(),
        })
        .collect()
}

// ── keys ────────────────────────────────────────────────────────────────

#[test]
fn install_path_key_scans() {
    assert_eq!(
        scan_merged("${installPath}/bin"),
        vec![Segment::Key(Key::InstallPath, None), text("/bin")]
    );
}

#[test]
fn self_install_path_key_scans() {
    assert_eq!(
        scan_merged("${self.installPath}"),
        vec![Segment::Key(Key::SelfInstallPath, None)]
    );
}

#[test]
fn dependency_install_path_key_names_the_dependency() {
    assert_eq!(
        scan_merged("a/${deps.zlib.installPath}/b"),
        vec![text("a/"), Segment::Key(Key::Dep("zlib"), None), text("/b")]
    );
}

#[test]
fn self_env_key_names_the_variable() {
    assert_eq!(
        scan_merged("${self.env.HOME_DIR}"),
        vec![Segment::Key(Key::SelfEnv("HOME_DIR"), None)]
    );
}

#[test]
fn value_without_keys_is_one_text_segment() {
    assert_eq!(scan_merged("plain/text"), vec![text("plain/text")]);
}

#[test]
fn two_keys_in_one_value_keep_their_order() {
    assert_eq!(
        scan_merged("${installPath}:${deps.a.installPath}"),
        vec![
            Segment::Key(Key::InstallPath, None),
            text(":"),
            Segment::Key(Key::Dep("a"), None),
        ]
    );
}

// ── modifiers ───────────────────────────────────────────────────────────

#[test]
fn native_modifier_scans() {
    assert_eq!(
        scan_merged("${installPath:native}"),
        vec![Segment::Key(Key::InstallPath, Some(Modifier::Native))]
    );
}

#[test]
fn posix_modifier_scans_on_every_key() {
    assert_eq!(
        scan_merged("${self.installPath:posix}${deps.x.installPath:posix}${self.env.K:posix}"),
        vec![
            Segment::Key(Key::SelfInstallPath, Some(Modifier::Posix)),
            Segment::Key(Key::Dep("x"), Some(Modifier::Posix)),
            Segment::Key(Key::SelfEnv("K"), Some(Modifier::Posix)),
        ]
    );
}

#[test]
fn unknown_modifier_is_an_error() {
    assert_eq!(
        scan("${installPath:wat}"),
        Err(ScanError::UnknownModifier {
            modifier: "wat".to_owned()
        })
    );
}

#[test]
fn render_path_native_keeps_the_path_on_both_hosts() {
    let path = r"C:\pkg\content";
    assert_eq!(render_path(path, Some(Modifier::Native), true), path);
    assert_eq!(render_path(path, Some(Modifier::Native), false), path);
}

#[test]
fn render_path_without_modifier_is_native() {
    let path = r"C:\pkg\content";
    assert_eq!(render_path(path, None, true), path);
    assert_eq!(render_path(path, None, false), path);
}

#[test]
fn render_path_posix_on_windows_maps_every_backslash() {
    assert_eq!(
        render_path(r"C:\pkg\content\bin", Some(Modifier::Posix), true),
        "C:/pkg/content/bin"
    );
}

#[test]
fn render_path_posix_on_unix_keeps_the_path() {
    assert_eq!(
        render_path("/opt/pkg/content", Some(Modifier::Posix), false),
        "/opt/pkg/content"
    );
}

// ── escape ──────────────────────────────────────────────────────────────

#[test]
fn doubled_dollar_yields_a_literal_open_brace() {
    assert_eq!(scan_merged("$${installPath}"), vec![text("${installPath}")]);
}

#[test]
fn escape_and_key_mix_in_one_value() {
    assert_eq!(
        scan_merged("$${a}${installPath}"),
        vec![text("${a}"), Segment::Key(Key::InstallPath, None)]
    );
}

#[test]
fn lone_dollar_is_text() {
    assert_eq!(scan_merged("cost $5"), vec![text("cost $5")]);
}

// ── refusals ────────────────────────────────────────────────────────────

#[test]
fn unknown_key_is_an_error() {
    assert_eq!(
        scan("${bogus}"),
        Err(ScanError::UnknownKey {
            token: "bogus".to_owned()
        })
    );
}

#[test]
fn unknown_self_member_is_an_error() {
    assert!(scan("${self.bogus}").is_err());
}

#[test]
fn unterminated_open_is_an_error_at_its_offset() {
    assert_eq!(scan("ab${installPath"), Err(ScanError::Unterminated { offset: 2 }));
}

#[test]
fn empty_token_is_an_error() {
    assert!(scan("${}").is_err());
}

#[test]
fn dependency_key_with_empty_name_is_an_error() {
    assert!(scan("${deps..installPath}").is_err());
}

// ── single pass ─────────────────────────────────────────────────────────

#[test]
fn substituted_path_holding_an_open_brace_is_not_expanded_again() {
    assert_eq!(
        render("${installPath}/bin", "/opt/${installPath}", false),
        "/opt/${installPath}/bin"
    );
}

#[test]
fn substituted_path_holding_an_escape_is_not_unescaped() {
    assert_eq!(render("${installPath}", "/opt/$${x}", false), "/opt/$${x}");
}

#[test]
fn posix_flip_touches_only_the_substituted_path() {
    // The author's own backslash stays; only the substituted path is flipped.
    assert_eq!(render(r"${installPath:posix}\keep", r"C:\pkg", true), r"C:/pkg\keep");
}

#[test]
fn render_path_posix_leaves_braces_in_the_path_alone() {
    assert_eq!(
        render_path(r"C:\a\${x}\$${y}", Some(Modifier::Posix), true),
        r"C:/a/${x}/$${y}"
    );
}
