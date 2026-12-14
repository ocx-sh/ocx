// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::ColorMode;
use ocx_console::progress::ProgressManager;

use super::{EventFormat, LogLevel, ProgressLogWriter};

/// Cargo-style lines up to `info`; above it, the compact format with timestamp and level.
fn event_format(
    filter: &tracing_subscriber::EnvFilter,
) -> EventFormat<tracing_subscriber::fmt::format::Format<tracing_subscriber::fmt::format::Compact>> {
    let detailed = tracing_subscriber::fmt::format()
        .compact()
        .with_file(false)
        .with_target(false);
    EventFormat::new(filter.max_level_hint(), detailed)
}

/// Tracing subscriber configuration for this binary.
///
/// **With progress indicators** (auto-detected via stderr TTY):
/// ```ignore
/// LogSettings::default()
///     .with_console_level(log_level)
///     .init_with_progress(&progress)?;
/// ```
///
/// **Plain** (no progress bars):
/// ```ignore
/// LogSettings::default().with_console_level(log_level).init()?;
/// ```
#[derive(Default, Debug, Clone)]
pub struct LogSettings {
    filter: Vec<String>,
    console_filter: Vec<String>,
    console_level: Option<LogLevel>,
    stderr_color: Option<bool>,
}

impl LogSettings {
    pub fn with_console_level(mut self, level: Option<LogLevel>) -> Self {
        self.console_level = level;
        self
    }

    pub fn with_filter(mut self, directive: String) -> Self {
        self.filter.push(directive);
        self
    }

    pub fn with_console_filter(mut self, directive: String) -> Self {
        self.console_filter.push(directive);
        self
    }

    pub fn with_stderr_color(mut self, enabled: bool) -> Self {
        self.stderr_color = Some(enabled);
        self
    }

    /// Installs a plain fmt subscriber on stderr.
    ///
    /// # Errors
    /// [`ocx_env::InvalidEnv`] when the filter env var is invalid; a level-only subscriber is installed
    /// first, so the failure still reaches stderr. A subscriber already installed is kept, not an error.
    pub fn init(self) -> Result<(), ocx_env::InvalidEnv> {
        use tracing_subscriber::{layer::SubscriberExt, prelude::*, util::SubscriberInitExt};

        let ansi = self.stderr_color.unwrap_or_else(|| ColorMode::Auto.config().stderr);
        let filter = self.env_filter_or_fallback()?;
        let fmt_layer = tracing_subscriber::fmt::layer()
            .with_ansi(ansi)
            .event_format(event_format(&filter))
            .with_writer(std::io::stderr)
            .with_filter(filter);

        // Fails only when a global subscriber or `log` logger is already installed, which happens
        // when a second `Context` is built in one process (libtest threads); the first one stays.
        let _ = tracing_subscriber::registry().with(fmt_layer).try_init();
        Ok(())
    }

    /// Installs a fmt subscriber writing through `progress`, so log lines never tear an active bar.
    ///
    /// # Errors
    /// As [`Self::init`].
    pub fn init_with_progress(self, progress: &ProgressManager) -> Result<(), ocx_env::InvalidEnv> {
        use tracing_subscriber::{layer::SubscriberExt, prelude::*, util::SubscriberInitExt};

        let ansi = self.stderr_color.unwrap_or_else(|| ColorMode::Auto.config().stderr);
        let filter = self.env_filter_or_fallback()?;
        let fmt_layer = tracing_subscriber::fmt::layer()
            .with_ansi(ansi)
            .event_format(event_format(&filter))
            .with_writer(ProgressLogWriter(progress.writer()))
            .with_filter(filter);

        // Fails only when a global subscriber or `log` logger is already installed, which happens
        // when a second `Context` is built in one process (libtest threads); the first one stays.
        let _ = tracing_subscriber::registry().with(fmt_layer).try_init();
        Ok(())
    }

    /// The env filter, or on an invalid one a level-only subscriber is installed and the error returned:
    /// `app::finish` logs the failure, and with no subscriber it would reach no sink.
    fn env_filter_or_fallback(&self) -> Result<tracing_subscriber::filter::EnvFilter, ocx_env::InvalidEnv> {
        use tracing_subscriber::{layer::SubscriberExt, prelude::*, util::SubscriberInitExt};

        self.build_env_filter(std::iter::empty()).inspect_err(|_| {
            let level = tracing_subscriber::filter::LevelFilter::from(self.console_level.unwrap_or(LogLevel::Info));
            let filter = tracing_subscriber::EnvFilter::new(level.to_string());
            let ansi = self.stderr_color.unwrap_or_else(|| ColorMode::Auto.config().stderr);
            let fmt_layer = tracing_subscriber::fmt::layer()
                .with_ansi(ansi)
                .event_format(event_format(&filter))
                .with_writer(std::io::stderr)
                .with_filter(filter);
            let _ = tracing_subscriber::registry().with(fmt_layer).try_init();
        })
    }

    /// Refuses an invalid filter directive in the log environment before any command runs.
    ///
    /// # Errors
    /// [`ocx_env::InvalidEnv`] naming the variable that supplied it.
    pub fn check_env(&self) -> Result<(), ocx_env::InvalidEnv> {
        self.build_env_filter(std::iter::empty()).map(drop)
    }

    /// Builds an `EnvFilter` from `OCX_LOG_CONSOLE` → `OCX_LOG_LEVEL` → `RUST_LOG` → the default level.
    ///
    /// # Errors
    /// [`ocx_env::InvalidEnv`] naming the resolved env var when it holds an invalid filter directive.
    pub fn build_env_filter<'a>(
        &'a self,
        extra_filter: impl Iterator<Item = &'a String>,
    ) -> Result<tracing_subscriber::filter::EnvFilter, ocx_env::InvalidEnv> {
        let builder = tracing_subscriber::EnvFilter::builder();
        // Set and UTF-8, empty included. Read here, never by the builder: only `ocx_env` honours a retired spelling.
        let read = |var: &'static ocx_env::EnvVar| var.get_raw().and_then(|value| value.into_string().ok());
        // The variable that supplied the directives, named in the error; the parser's text can quote the value.
        let (source, directives) = read(&ocx_env::OCX_LOG_CONSOLE)
            .map(|v| (&ocx_env::OCX_LOG_CONSOLE, v))
            .or_else(|| read(&ocx_env::OCX_LOG_LEVEL).map(|v| (&ocx_env::OCX_LOG_LEVEL, v)))
            .or_else(|| ocx_env::RUST_LOG.get().map(|v| (&ocx_env::RUST_LOG, v)))
            .unwrap_or((&ocx_env::RUST_LOG, String::new()));
        let invalid = || ocx_env::InvalidEnv {
            key: source.name.to_string(),
        };

        let builder = {
            if self.filter.is_empty() {
                let log_level = self.console_level.map(tracing_subscriber::filter::LevelFilter::from);
                builder.with_default_directive(
                    log_level
                        .unwrap_or(tracing_subscriber::filter::LevelFilter::INFO)
                        .into(),
                )
            } else {
                builder
            }
        };

        let filter = if let Some(console_level) = self.console_level {
            let console_level: tracing_subscriber::filter::LevelFilter = console_level.into();
            builder.parse(console_level.to_string()).map_err(|_| invalid())?
        } else {
            builder.parse(directives).map_err(|_| invalid())?
        };

        Ok(self
            .filter
            .iter()
            .chain(extra_filter)
            .fold(filter, |filter, directive| {
                let directive = match directive.parse() {
                    Ok(directive) => directive,
                    Err(error) => {
                        log::error!("failed to parse log filter directive: {error}");
                        return filter;
                    }
                };
                filter.add_directive(directive)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invalid_key(set: &[(&'static ocx_env::EnvVar, &str)]) -> (String, String) {
        let lock = ocx_env::overrides::lock();
        lock.remove(&ocx_env::OCX_LOG_CONSOLE);
        lock.remove(&ocx_env::OCX_LOG_LEVEL);
        lock.remove(&ocx_env::RUST_LOG);
        for (var, value) in set {
            lock.set(var, *value);
        }
        let err = LogSettings::default()
            .build_env_filter(std::iter::empty())
            .expect_err("invalid directive");
        let boxed = Box::<dyn std::error::Error + Send + Sync>::from(err);
        let invalid = boxed.downcast_ref::<ocx_env::InvalidEnv>().expect("InvalidEnv");
        (invalid.key.clone(), boxed.to_string())
    }

    #[test]
    fn an_invalid_directive_in_the_log_env_is_an_invalid_env_naming_the_key() {
        let (key, text) = invalid_key(&[(&ocx_env::OCX_LOG_LEVEL, "[[bad")]);
        assert_eq!(key, "OCX_LOG_LEVEL");
        assert!(!text.contains("[[bad"), "{text}");

        let (key, _) = invalid_key(&[(&ocx_env::RUST_LOG, "[[bad")]);
        assert_eq!(key, "RUST_LOG");

        let (key, _) = invalid_key(&[(&ocx_env::OCX_LOG_CONSOLE, "[[bad"), (&ocx_env::OCX_LOG_LEVEL, "debug")]);
        assert_eq!(key, "OCX_LOG_CONSOLE");
    }

    #[test]
    fn check_env_ignores_an_empty_variable_and_lets_the_flag_outrank_a_bad_one() {
        let lock = ocx_env::overrides::lock();
        lock.remove(&ocx_env::OCX_LOG_CONSOLE);
        lock.remove(&ocx_env::RUST_LOG);

        lock.set(&ocx_env::OCX_LOG_LEVEL, "");
        LogSettings::default()
            .check_env()
            .expect("an empty variable is ignored");

        lock.set(&ocx_env::OCX_LOG_LEVEL, "[[bad");
        LogSettings::default()
            .with_console_level(Some(LogLevel::Debug))
            .check_env()
            .expect("an explicit --log-level is never read against the variable");
        LogSettings::default()
            .check_env()
            .expect_err("without the flag the bad variable is refused");
    }
}
