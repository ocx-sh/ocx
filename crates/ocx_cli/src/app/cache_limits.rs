// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The limits of the cache for this invocation, and why a prune may not run.

use std::path::PathBuf;
use std::time::Duration;

use ocx_config::retention::{NonZeroLimit, RetentionConfig};
use ocx_config::update::{Rejected, Setting};
use ocx_console::UserInterface;
use ocx_oci::blob_lookup::CacheLocation;
use ocx_oci::blob_lookup::prune::{self, Mode, PruneError};
use ocx_package_manager::PackageManager;
use ocx_util::retention::RetentionPolicy;
use ocx_util::value_format::{DURATION_PAGE, DurationValue, PRUNE_INTERVAL_PAGE, PruneInterval, SIZE_PAGE, SizeValue};

use crate::api::data::sanitize_for_terminal;
use crate::app::Context;
use crate::options::RetentionArgs;

/// A `[cache]` key whose value cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidLimit {
    pub key: &'static str,
    pub rejected: Rejected,
}

impl std::fmt::Display for InvalidLimit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(origin) = &self.rejected.origin {
            write!(formatter, "{}: ", origin.display())?;
        }
        write!(formatter, "[cache] {} = {} ", self.key, self.rejected.value)?;
        let (expected, example, _) = expected(self.key);
        // Zero parses, and is refused only because it would let a prune remove everything.
        let text = self.rejected.value.trim_matches(['"', '\'']);
        let zero = match self.key {
            "max_age" => text
                .parse::<DurationValue>()
                .is_ok_and(|age| age.above_zero().is_none()),
            "max_size" => text.parse::<SizeValue>().is_ok_and(|size| size.above_zero().is_none()),
            _ => false,
        };
        if zero {
            formatter.write_str("must be more than zero")
        } else {
            write!(formatter, "is not {expected}, write for example \"{example}\"")
        }
    }
}

/// What a `[cache]` key takes, an example of it, and the page that describes the format.
fn expected(key: &str) -> (&'static str, &'static str, &'static str) {
    match key {
        "max_age" => ("a duration", "30 days", DURATION_PAGE),
        "max_size" => ("a size", "20 GB", SIZE_PAGE),
        _ => ("\"always\", \"never\" or a duration", "1 day", PRUNE_INTERVAL_PAGE),
    }
}

/// Why this command line has no cache to prune, or no limits to prune it by.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum CacheLimitsError {
    #[error("no cache directory is set")]
    #[exit(
        ConfigError,
        slug = "cache_not_configured",
        summary = "No cache directory is set; set [cache] dir, OCX_CACHE_DIR or --cache-dir"
    )]
    NotConfigured,

    #[error("{0}")]
    #[exit(
        ConfigError,
        slug = "cache_limit_invalid",
        summary = "A [cache] limit in a config file cannot be used"
    )]
    InvalidLimit(InvalidLimit),
}

/// The limits of this run: a flag wins over its config key, even over one that is invalid.
///
/// # Errors
///
/// [`InvalidLimit`] for a config value that no flag replaces.
pub fn policy(flags: &RetentionArgs, config: &RetentionConfig) -> Result<RetentionPolicy, InvalidLimit> {
    let max_age = limit("max_age", flags.max_age, &config.max_age)?;
    let max_size = limit("max_size", flags.max_size, &config.max_size)?;
    Ok(RetentionPolicy {
        max_age: max_age.map(|age| age.get()),
        max_size: max_size.map(|size| size.get()),
    })
}

/// How often an install prunes; one day when unset. Only the prune after an install reads it.
///
/// # Errors
///
/// [`InvalidLimit`] for a config value that cannot be used.
pub fn prune_interval(config: &RetentionConfig) -> Result<PruneInterval, InvalidLimit> {
    let day = PruneInterval::Every(Duration::from_secs(24 * 60 * 60).into());
    Ok(limit("prune_interval", None, &config.prune_interval)?.unwrap_or(day))
}

fn limit<T: Clone>(
    key: &'static str,
    flag: Option<T>,
    configured: &Option<Setting<T>>,
) -> Result<Option<T>, InvalidLimit> {
    match flag {
        Some(value) => Ok(Some(value)),
        None => configured
            .clone()
            .transpose()
            .map_err(|rejected| InvalidLimit { key, rejected }),
    }
}

/// What `ocx cache prune` may work on: the first of no directory, `[cache] read_only` (not for a dry run) and
/// an invalid limit refuses. Everything else is checked by the prune itself.
///
/// # Errors
///
/// [`CacheLimitsError`] or [`PruneError::ReadOnly`].
pub fn admit<'a>(
    location: Option<&'a CacheLocation>,
    mode: Mode,
    flags: &RetentionArgs,
    config: &RetentionConfig,
) -> anyhow::Result<(&'a CacheLocation, RetentionPolicy)> {
    let location = location.ok_or(CacheLimitsError::NotConfigured)?;
    if mode == Mode::Remove && location.read_only {
        let dir: PathBuf = location.dir.clone();
        return Err(PruneError::ReadOnly { dir }.into());
    }
    let policy = policy(flags, config).map_err(CacheLimitsError::InvalidLimit)?;
    Ok((location, policy))
}

/// What the prune after an install needs, taken from the context before a command consumes it.
pub struct AfterInstall {
    manager: PackageManager,
    location: Option<CacheLocation>,
    retention: RetentionConfig,
    ui: UserInterface,
}

impl AfterInstall {
    pub fn of(context: &Context) -> Self {
        Self {
            manager: context.manager().clone(),
            location: context.cache_location().cloned(),
            retention: context.retention().clone(),
            ui: *context.ui(),
        }
    }

    /// Prunes if this run installed something since the last call; prints at most one warning, never fails.
    pub async fn prune(&self) {
        let installed = self.manager.take_installed();
        if let Some(warning) = prune_warning(installed, self.location.as_ref(), &self.retention).await {
            self.ui.warn(sanitize_for_terminal(&warning));
        }
    }
}

/// The warning of the prune after an install, or of a limit that keeps it from running.
async fn prune_warning(
    installed: bool,
    location: Option<&CacheLocation>,
    retention: &RetentionConfig,
) -> Option<String> {
    let location = location.filter(|location| installed && !location.read_only)?;
    let limits =
        policy(&RetentionArgs::default(), retention).and_then(|policy| Ok((policy, prune_interval(retention)?)));
    match limits {
        Ok((policy, interval)) => prune::prune_after_install(location, &policy, interval)
            .await
            .map(|warning| warning.to_string()),
        Err(invalid) => Some(format!(
            "{} is not pruned: {invalid}; see {}",
            location.dir.display(),
            expected(invalid.key).2
        )),
    }
}

/// The `help:` text of a refusal, printed on its own line below the error. Holds a path: escape it.
pub fn help_line(error: &(dyn std::error::Error + 'static)) -> Option<String> {
    std::iter::successors(Some(error), |cause| cause.source()).find_map(|cause| {
        match cause.downcast_ref() {
            Some(CacheLimitsError::NotConfigured) => {
                return Some("set [cache] dir in config.toml, OCX_CACHE_DIR or --cache-dir".to_owned());
            }
            Some(CacheLimitsError::InvalidLimit(invalid)) => return Some(expected(invalid.key).2.to_owned()),
            None => {}
        }
        cause.downcast_ref::<PruneError>()?.help()
    })
}

#[cfg(test)]
mod tests {
    use ocx_exit::ExitCode;

    use super::*;

    fn invalid<T>(value: &str) -> Option<Setting<T>> {
        Some(Err(Rejected {
            value: value.to_owned(),
            origin: Some(PathBuf::from("/etc/ocx/config.toml")),
        }))
    }

    fn broken() -> RetentionConfig {
        RetentionConfig {
            max_age: invalid("\"3 dayz\""),
            ..RetentionConfig::default()
        }
    }

    fn location(read_only: bool) -> CacheLocation {
        CacheLocation {
            dir: PathBuf::from("/nowhere/cache"),
            home: PathBuf::from("/nowhere/home"),
            blob_dirs: Vec::new(),
            read_only,
        }
    }

    fn refusal(location: Option<&CacheLocation>, mode: Mode, config: &RetentionConfig) -> (ExitCode, &'static str) {
        let error = admit(location, mode, &RetentionArgs::default(), config).expect_err("refused");
        let (code, slug) = crate::exit::classify_decision(error.as_ref());
        (code, slug.expect("a slug"))
    }

    #[test]
    fn an_invalid_limit_says_what_a_right_value_looks_like() {
        let limit = |key, value: &str| InvalidLimit {
            key,
            rejected: Rejected {
                value: value.to_owned(),
                origin: None,
            },
        };
        assert_eq!(
            limit("max_age", "\"3 dayz\"").to_string(),
            "[cache] max_age = \"3 dayz\" is not a duration, write for example \"30 days\""
        );
        for (key, zero) in [("max_age", "\"0s\""), ("max_size", "0")] {
            assert_eq!(
                limit(key, zero).to_string(),
                format!("[cache] {key} = {zero} must be more than zero")
            );
        }
        let error = anyhow::Error::from(CacheLimitsError::InvalidLimit(limit("max_size", "true")));
        assert_eq!(help_line(error.as_ref()).as_deref(), Some(SIZE_PAGE));
    }

    #[test]
    fn no_directory_comes_before_an_invalid_limit() {
        assert_eq!(
            refusal(None, Mode::Remove, &broken()),
            (ExitCode::ConfigError, "cache_not_configured")
        );
    }

    #[test]
    fn read_only_comes_before_an_invalid_limit_except_on_a_dry_run() {
        let read_only = location(true);
        assert_eq!(
            refusal(Some(&read_only), Mode::Remove, &broken()),
            (ExitCode::PolicyBlocked, "cache_read_only")
        );
        assert_eq!(
            refusal(Some(&read_only), Mode::DryRun, &broken()),
            (ExitCode::ConfigError, "cache_limit_invalid")
        );
    }

    #[test]
    fn an_invalid_limit_comes_before_what_the_prune_checks() {
        // The directory does not exist, which the prune itself would answer with success.
        assert_eq!(
            refusal(Some(&location(false)), Mode::Remove, &broken()),
            (ExitCode::ConfigError, "cache_limit_invalid")
        );
    }

    #[test]
    fn a_flag_wins_also_over_an_invalid_key() {
        let flags = RetentionArgs {
            max_age: Some(Duration::from_secs(5).into()),
            max_size: None,
        };
        let config = RetentionConfig {
            max_size: Some(Ok(7.into())),
            prune_interval: invalid("true"),
            ..broken()
        };
        let policy = policy(&flags, &config).expect("the flag replaces the invalid key");
        assert_eq!(policy.max_age, Some(Duration::from_secs(5)));
        assert_eq!(policy.max_size, Some(7));
    }

    #[test]
    fn an_invalid_limit_names_file_key_and_value() {
        let error = policy(&RetentionArgs::default(), &broken()).expect_err("invalid");
        assert_eq!(
            error.to_string(),
            "/etc/ocx/config.toml: [cache] max_age = \"3 dayz\" is not a duration, write for example \"30 days\""
        );
    }

    #[test]
    fn the_interval_defaults_to_a_day_and_reports_an_invalid_value() {
        let day = PruneInterval::Every(Duration::from_secs(86_400).into());
        assert_eq!(prune_interval(&RetentionConfig::default()), Ok(day));
        let config = RetentionConfig {
            prune_interval: invalid("true"),
            ..RetentionConfig::default()
        };
        assert_eq!(prune_interval(&config).expect_err("invalid").key, "prune_interval");
    }

    #[tokio::test]
    async fn an_invalid_limit_warns_only_where_a_prune_was_due() {
        let writable = location(false);
        let warning = prune_warning(true, Some(&writable), &broken())
            .await
            .expect("one warning");
        assert_eq!(
            warning,
            format!(
                "/nowhere/cache is not pruned: /etc/ocx/config.toml: [cache] max_age = \"3 dayz\" is not a duration, write for example \"30 days\"; see {DURATION_PAGE}"
            )
        );
        // A valid size limit does not let a prune run beside an invalid age.
        let config = RetentionConfig {
            max_size: Some(Ok(7.into())),
            ..broken()
        };
        assert!(prune_warning(true, Some(&writable), &config).await.is_some());
        let interval = RetentionConfig {
            prune_interval: invalid("true"),
            ..RetentionConfig::default()
        };
        let warning = prune_warning(true, Some(&writable), &interval)
            .await
            .expect("one warning");
        assert!(warning.contains("[cache] prune_interval = true"), "{warning}");

        let read_only = location(true);
        for (installed, location) in [(false, Some(&writable)), (true, None), (true, Some(&read_only))] {
            assert_eq!(prune_warning(installed, location, &broken()).await, None);
        }
    }

    #[tokio::test]
    async fn a_cache_without_its_mark_file_says_which_file_to_create() {
        let root = tempfile::tempdir().expect("a directory");
        let cache = CacheLocation {
            dir: root.path().join("cache"),
            home: root.path().join("home"),
            ..location(false)
        };
        std::fs::create_dir_all(cache.dir.join("blobs")).expect("blobs/");
        let help = format!(
            "if it is only a cache, create an empty file {}",
            cache.dir.join("ocx-cache.json").display()
        );

        let refused = prune::prune(&cache, &RetentionPolicy::default(), Mode::DryRun)
            .await
            .expect_err("refused");
        let error = anyhow::Error::from(refused).context("while pruning");
        assert_eq!(help_line(error.as_ref()), Some(help.clone()));

        let limits = RetentionConfig {
            max_size: Some(Ok(7.into())),
            ..RetentionConfig::default()
        };
        let warning = prune_warning(true, Some(&cache), &limits).await.expect("one warning");
        assert!(warning.ends_with(&format!("; {help}")), "{warning}");
    }

    #[test]
    fn a_missing_cache_directory_has_help() {
        let error = anyhow::Error::from(CacheLimitsError::NotConfigured);
        assert_eq!(
            help_line(error.as_ref()).as_deref(),
            Some("set [cache] dir in config.toml, OCX_CACHE_DIR or --cache-dir")
        );
    }
}
