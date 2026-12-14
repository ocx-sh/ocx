// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Constants and helpers shared by `config`, `hash`, `lock`, `mutate` and the env tiers.

use std::fmt;
use std::path::Path;
use std::str::FromStr;

use ocx_util::fs::BoundedReadError;

use crate::error::{Error, ProjectError, ProjectErrorKind};

/// Reserved name of the implicit default group (top-level `[tools]`).
pub const DEFAULT_GROUP: &str = "default";

/// Reserved `-g` keyword expanding to every group; never a declarable group.
pub const ALL_GROUP: &str = "all";

/// Size cap on `ocx.toml` / `ocx.lock`, so a pathological input is a
/// structured error rather than an OOM.
pub const FILE_SIZE_LIMIT_BYTES: u64 = 64 * 1024;

/// Reads `path` under [`FILE_SIZE_LIMIT_BYTES`] as UTF-8 bytes. A file over the cap is
/// [`ProjectErrorKind::FileTooLarge`] with its real size; a non-regular file or an
/// unreadable one is `Io`.
pub(crate) async fn read_capped(path: &Path) -> Result<Vec<u8>, Error> {
    let kind = match ocx_util::fs::read_bounded_async(path, FILE_SIZE_LIMIT_BYTES).await {
        Ok(bytes) => return Ok(bytes),
        Err(BoundedReadError::TooLarge { cap, .. }) => {
            // `read_bounded` does not report the size; the refusal proves `cap + 1`.
            let size = tokio::fs::metadata(path)
                .await
                .map(|metadata| metadata.len())
                .unwrap_or(cap + 1);
            ProjectErrorKind::FileTooLarge { size, limit: cap }
        }
        Err(other) => ProjectErrorKind::Io(other.into_io_error()),
    };
    Err(Error::from(ProjectError::new(path.to_path_buf(), kind)))
}

/// Reads the `var` tier as `T`, case-insensitively; empty or unrecognised (the CLI refuses the latter at startup) is
/// absent, so the ladder continues.
pub(crate) fn enum_from_env<T>(var: &'static ocx_env::EnvVar) -> Option<T>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    let value = var.get()?;
    match value.to_ascii_lowercase().parse::<T>() {
        Ok(parsed) => Some(parsed),
        Err(error) => {
            log::warn!("Environment variable '{}' ignored: {error}", var.name);
            None
        }
    }
}
