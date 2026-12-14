// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The one path rule of a config file, driven through the public loader.
//!
//! A leading `~` component expands to the home directory, a value that is still relative resolves
//! against the directory of the file that declares it, and `~user` is refused. Cases that need a
//! seam the public entries do not offer (a missing home, a managed payload) sit in the unit-test
//! module of `loader.rs`.

mod config_path_rule {
    use std::path::{Path, PathBuf};

    use ocx_config::Config;
    use ocx_config::error::Error;
    use ocx_config::loader::ConfigLoader;
    use ocx_exit::{ClassifyExitCode as _, ExitCode};
    use tempfile::TempDir;

    fn home() -> PathBuf {
        ocx_env::home_dir().expect("this host resolves a home directory")
    }

    /// A config file with `body` in its own temporary directory.
    fn write(body: &str) -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, body).unwrap();
        (dir, path)
    }

    async fn load(body: &str) -> (TempDir, PathBuf, Result<Config, Error>) {
        let (dir, path) = write(body);
        let result = ConfigLoader::load_and_merge(std::slice::from_ref(&path)).await;
        (dir, path, result)
    }

    /// The five keys the rule reaches, written with `value`, and the reader of each result.
    type Reader = fn(&Config) -> PathBuf;

    fn keys() -> Vec<(&'static str, &'static str, Reader)> {
        vec![
            ("blobs.cache_dir", "[blobs]\ncache_dir = {value}\n", |config| {
                config.blobs.as_ref().unwrap().cache_dir.clone().unwrap()
            }),
            ("blobs.dirs", "[blobs]\ndirs = [{value}]\n", |config| {
                config.blobs.as_ref().unwrap().dirs.as_ref().unwrap()[0].clone()
            }),
            ("records.dir", "[records]\ndir = {value}\n", |config| {
                config.records.as_ref().unwrap().dir.clone().unwrap()
            }),
            ("extra_ca_certs", "extra_ca_certs = {value}\n", |config| {
                config.extra_ca_certs.clone().unwrap()
            }),
            ("shell.profiles", "[shell]\nprofiles = [{value}]\n", |config| {
                config.shell.as_ref().unwrap().profiles.as_ref().unwrap()[0].clone()
            }),
            (
                "sigstore.\"fulcio.test\".trusted_root",
                "[sigstore.\"fulcio.test\"]\ntrusted_root = {value}\n",
                |config| {
                    config
                        .sigstore
                        .as_ref()
                        .unwrap()
                        .values()
                        .next()
                        .unwrap()
                        .trusted_root
                        .clone()
                        .unwrap()
                },
            ),
            (
                "trust.policy.signers.key",
                "[[trust.policy]]\nscope = \"ocx.test/*\"\nsigners = [{ kind = \"key\", key = {value} }]\n",
                |config| {
                    let ocx_trust::SignerSpec::Key(matcher) = &config.trust_policies()[0].signers[0] else {
                        panic!("a key signer");
                    };
                    PathBuf::from(matcher.key.clone().unwrap())
                },
            ),
        ]
    }

    /// The keys whose relative value was already anchored before the rule reached `[shell] profiles`.
    fn anchored_keys() -> Vec<(&'static str, &'static str, Reader)> {
        keys()
            .into_iter()
            .filter(|(key, ..)| *key != "shell.profiles")
            .collect()
    }

    fn quoted(value: &str) -> String {
        toml::Value::from(value).to_string()
    }

    fn body(template: &str, value: &str) -> String {
        template.replace("{value}", &quoted(value))
    }

    #[tokio::test]
    async fn a_leading_tilde_in_blobs_cache_dir_expands_to_the_home_directory() {
        let (_dir, _path, result) = load(&body("[blobs]\ncache_dir = {value}\n", "~/blobs")).await;
        let config = result.expect("loads");
        assert_eq!(config.blobs.unwrap().cache_dir, Some(home().join("blobs")));
    }

    #[tokio::test]
    async fn a_leading_tilde_expands_to_the_home_directory_in_every_path_key() {
        for (key, template, read) in keys() {
            let (_dir, _path, result) = load(&body(template, "~/ocx-x/value")).await;
            let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(read(&config), home().join("ocx-x/value"), "{key}");
        }
    }

    #[tokio::test]
    async fn a_bare_tilde_names_the_home_directory_itself() {
        let (_dir, _path, result) = load(&body("[blobs]\ncache_dir = {value}\n", "~")).await;
        assert_eq!(result.expect("loads").blobs.unwrap().cache_dir, Some(home()));
    }

    #[tokio::test]
    async fn a_tilde_user_path_is_a_configuration_error_that_names_key_and_file() {
        for (key, template, _read) in keys() {
            let (_dir, path, result) = load(&body(template, "~alice/value")).await;
            let error = result.expect_err(key);
            assert_eq!(error.classify(), Some(ExitCode::ConfigError), "{key}: {error}");
            let message = error.to_string();
            assert!(message.contains(key), "{key}: the message names the key: {message}");
            assert!(
                message.contains(&path.display().to_string()),
                "{key}: the message names the file: {message}"
            );
        }
    }

    #[tokio::test]
    async fn a_relative_path_still_resolves_against_the_declaring_file() {
        for (key, template, read) in anchored_keys() {
            let (dir, _path, result) = load(&body(template, "sub/value")).await;
            let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(read(&config), dir.path().join("sub/value"), "{key}");
        }
    }

    #[tokio::test]
    async fn a_relative_profiles_entry_resolves_against_the_declaring_file() {
        let (dir, _path, result) = load(&body("[shell]\nprofiles = [{value}]\n", "sub/profile")).await;
        let profiles = result.expect("loads").shell.unwrap().profiles.unwrap();
        assert_eq!(profiles, vec![dir.path().join("sub/profile")]);
    }

    #[tokio::test]
    async fn a_tilde_in_a_later_component_of_a_profiles_entry_is_a_literal_name() {
        let (dir, _path, result) = load(&body("[shell]\nprofiles = [{value}]\n", "sub/~/profile")).await;
        let profiles = result.expect("loads").shell.unwrap().profiles.unwrap();
        assert_eq!(profiles, vec![dir.path().join("sub/~/profile")]);
    }

    #[tokio::test]
    async fn an_absolute_path_is_left_alone() {
        // The driveless value is rooted but not absolute on Windows, where a join would move it onto the
        // declaring directory's drive; on Unix it is the same as the absolute one.
        let values = [
            std::env::temp_dir().join("ocx-absolute-value"),
            PathBuf::from(if cfg!(windows) {
                r"\ocx-rooted-value"
            } else {
                "/ocx-rooted-value"
            }),
        ];
        for absolute in values {
            for (key, template, read) in keys() {
                let (_dir, _path, result) = load(&body(template, absolute.to_str().unwrap())).await;
                let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
                assert_eq!(read(&config), absolute, "{key}: {}", absolute.display());
            }
        }
    }

    /// The three keys that also accept the `file://` spelling.
    fn file_reference_keys() -> Vec<(&'static str, &'static str, Reader)> {
        keys()
            .into_iter()
            .filter(|(key, ..)| {
                ["extra_ca_certs", "trust.policy.signers.key"].contains(key) || key.ends_with(".trusted_root")
            })
            .collect()
    }

    #[tokio::test]
    async fn a_file_url_with_a_tilde_names_the_home_path() {
        for (key, template, read) in file_reference_keys() {
            let (_dir, _path, result) = load(&body(template, "file://~/ca.pem")).await;
            let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(read(&config), home().join("ca.pem"), "{key}");
        }
    }

    #[tokio::test]
    async fn a_file_url_with_a_relative_path_names_a_path_beside_the_declaring_file() {
        for (key, template, read) in file_reference_keys() {
            let (dir, _path, result) = load(&body(template, "file://ca.pem")).await;
            let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(read(&config), dir.path().join("ca.pem"), "{key}");
        }
    }

    /// `--config c.toml` declares against the working directory, and a symlink stays unresolved.
    ///
    /// Unix only: the relative spelling climbs out of the working directory to reach the temporary one,
    /// which needs both on one root. The seam test in `loader.rs` covers every platform.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_relative_config_path_declares_its_paths_against_the_absolute_directory() {
        let cwd = std::env::current_dir().unwrap();
        let (dir, path) = write("toolchain_dir = \"tc\"\n[blobs]\ncache_dir = \"blobs\"\n");
        let climb: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
        let relative = climb.join(path.strip_prefix("/").unwrap());
        assert!(relative.is_relative());

        let config = ConfigLoader::load_and_merge(&[relative]).await.expect("loads");
        for declared in [
            config.toolchain_dir().unwrap(),
            config.blobs.as_ref().unwrap().cache_dir.as_ref().unwrap(),
        ] {
            assert!(declared.is_absolute(), "{}", declared.display());
            assert!(declared.starts_with(&cwd), "{}", declared.display());
        }
        let lexical = |path: &Path| ocx_util::fs::path::lexical_normalize(path);
        assert_eq!(lexical(config.toolchain_dir().unwrap()), dir.path().join("tc"));
    }

    #[tokio::test]
    async fn a_tilde_in_a_later_component_is_a_literal_name() {
        for (key, template, read) in anchored_keys() {
            let (dir, _path, result) = load(&body(template, "sub/~/value")).await;
            let config = result.unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(read(&config), dir.path().join("sub/~/value"), "{key}");
        }
    }

    #[tokio::test]
    async fn a_name_that_merely_starts_with_a_tilde_after_an_anchor_is_not_a_tilde_user() {
        let (dir, _path, result) = load(&body("[blobs]\ncache_dir = {value}\n", "./~alice")).await;
        let cache_dir = result.expect("loads").blobs.unwrap().cache_dir.unwrap();
        assert!(cache_dir.starts_with(dir.path()), "{}", cache_dir.display());
        assert!(Path::new(&cache_dir).ends_with("~alice"));
    }

    #[tokio::test]
    async fn a_relative_toolchain_dir_in_a_config_file_resolves_against_that_files_directory() {
        let (dir, _path, result) = load(&body("toolchain_dir = {value}\n", "tc")).await;
        let config = result.expect("loads");
        assert_eq!(config.toolchain_dir(), Some(dir.path().join("tc").as_path()));
    }

    #[tokio::test]
    async fn a_tilde_toolchain_dir_in_a_config_file_expands_before_the_checks() {
        let (_dir, _path, result) = load(&body("toolchain_dir = {value}\n", "~/tc")).await;
        let config = result.expect("loads");
        assert_eq!(config.toolchain_dir(), Some(home().join("tc").as_path()));
    }

    #[tokio::test]
    async fn an_empty_toolchain_dir_is_not_joined_onto_the_directory_so_it_still_reads_as_absent() {
        let (_dir, _path, result) = load("toolchain_dir = \"\"\n").await;
        let config = result.expect("loads");
        assert_eq!(config.toolchain_dir(), None, "an empty value merges as no value");
    }

    #[tokio::test]
    async fn a_tilde_user_toolchain_dir_is_a_configuration_error_that_names_key_and_file() {
        let (_dir, path, result) = load(&body("toolchain_dir = {value}\n", "~alice/tc")).await;
        let error = result.expect_err("~user never expands");
        assert_eq!(error.classify(), Some(ExitCode::ConfigError), "{error}");
        let message = error.to_string();
        assert!(message.contains("toolchain_dir"), "names the key: {message}");
        assert!(
            message.contains(&path.display().to_string()),
            "names the file: {message}"
        );
    }
}
