// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Flags that also bind a dotted config key, as `(flag, config key, commands)` rows.

/// Matched by long name on the commands the row lists, each as its space-joined path (`patch test`); no commands
/// means every command that declares the flag. A name another command reuses for something else lists its own.
/// A user-chosen key segment is written `{name}`, as `cli.json` writes `{REGISTRY}` in a variable name; the website
/// reference headings write `<name>`.
pub static CONFIG_KEYS: &[(&str, &str, &[&str])] = &[
    ("--blob-dir", "blobs.dirs", &[]),
    ("--cache-dir", "cache.dir", &[]),
    ("--records-dir", "records.dir", &[]),
    ("--records-name", "records.name", &[]),
    ("--max-age", "cache.max_age", &["cache prune"]),
    ("--max-size", "cache.max_size", &["cache prune"]),
    ("--hook", "shell.hook", &[]),
    ("--no-hook", "shell.hook", &[]),
    ("--completion", "shell.completions", &[]),
    ("--no-completion", "shell.completions", &[]),
    ("--no-modify-path", "shell.modify_path", &[]),
    ("--profile", "shell.profiles", &[]),
    ("--no-profile", "shell.profiles", &[]),
    ("--managed-config", "managed.source", &[]),
    // `index sign --registry` names the registry an index serves, so it stays out.
    ("--registry", "patches.registry", &["patch push", "patch test"]),
    ("--rekor-upload", "sigstore.{name}.rekor_upload", &[]),
    ("--no-rekor-upload", "sigstore.{name}.rekor_upload", &[]),
    ("--rekor-url", "sigstore.{name}.rekor_url", &[]),
    ("--sigstore-trusted-root", "sigstore.{name}.trusted_root", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_flag_is_spelled_long_and_listed_once() {
        for (index, (flag, key, _)) in CONFIG_KEYS.iter().enumerate() {
            assert!(flag.starts_with("--"), "{flag}");
            assert!(key.contains('.'), "{key} is not a dotted key");
            assert!(
                CONFIG_KEYS[..index].iter().all(|(seen, _, _)| seen != flag),
                "{flag} twice"
            );
        }
    }
}
