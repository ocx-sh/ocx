// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx remove <BINDINGS>...` — drop one or more bindings from
//! `ocx.toml` and rewrite `ocx.lock` for the affected groups.

use std::process::ExitCode;

use clap::Parser;
use ocx_package_manager::tasks::use_version::Lookup;
use ocx_project::{ResolveLockOptions, remove_binding_in_memory, resolve_lock, resolve_lock_touched};

use crate::api::data::lock::LockReport;
use crate::app::project_context::{load_project_for_mutate, locked_self, purge_unpinned, record_activation_consent};
use crate::options;

/// Remove one or more package bindings from `ocx.toml`.
///
/// Each argument reduces to a binding name (`ocx.sh/nodejs/node:24` matches
/// `node`; an explicitly named binding only by its name), searched in
/// `[tools]` and every group, or only in `--group <name>`. Matches are removed,
/// `ocx.lock` keeps every survivor's pin exactly. Any argument matching
/// nothing fails the whole command with `ocx.toml` untouched. Exits 65 when
/// `ocx.toml` drifted from `ocx.lock`
/// (run `ocx lock`), 78 when a survivor's legacy entry can no longer be
/// migrated exactly (run `ocx update`).
#[derive(Parser, Clone)]
pub struct Remove {
    /// Bindings to remove (binding name or fully-qualified
    /// identifier, e.g. `node` or `ocx.sh/nodejs/node:24`).
    #[arg(required = true, num_args = 1.., value_name = "BINDINGS")]
    pub identifiers: Vec<String>,

    /// Target a specific group. Use `default` to target the implicit
    /// `[tools]` table, or a named group (e.g. `ci`) to target
    /// `[group.ci]`. Without this flag, all groups are searched; if the
    /// binding appears in more than one group an error is returned.
    #[arg(long = "group", short = 'g', value_name = "GROUP")]
    pub group: Option<String>,

    #[clap(flatten)]
    pub purge: options::Purge,
}

impl Remove {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let guard = load_project_for_mutate(&context).await?;

        let mut remove_keys: Vec<String> = Vec::with_capacity(self.identifiers.len());

        for raw in &self.identifiers {
            let binding_key = if raw.contains('/') {
                match ocx_oci::PackageRef::parse_with_default_registry(raw, context.default_registry()) {
                    Ok(id) => ocx_project::binding_key(&id),
                    Err(_) => raw.rsplit('/').next().unwrap_or(raw).to_owned(),
                }
            } else {
                raw.split_once(':')
                    .map(|(k, _)| k.to_owned())
                    .unwrap_or_else(|| raw.clone())
            };

            remove_keys.push(binding_key);
        }

        // Any unmatched key aborts here, before a disk write, so nothing is removed unless all match.
        let config_path = guard.config_path().to_path_buf();
        let group = self.group.clone();
        let staged = guard.stage(move |cfg| {
            for key in &remove_keys {
                remove_binding_in_memory(cfg, &config_path, key, group.as_deref())?;
            }
            Ok(())
        })?;

        // Empty touched set: survivors keep their pins verbatim, and drift fails 65/78 instead of re-resolving.
        let previous = guard.previous_lock().cloned();
        let mut new_lock = match &previous {
            Some(prev) => {
                resolve_lock_touched(
                    staged.config(), // candidate — removed binding already absent
                    guard.config(),  // pre-mutation snapshot — freshness anchor
                    prev,
                    context.default_index(),
                    &[], // EMPTY touched set — resolve nothing
                    ResolveLockOptions::default(),
                )
                .await?
            }
            None => {
                resolve_lock(
                    staged.config(),
                    context.default_index(),
                    &[],
                    ResolveLockOptions::default(),
                )
                .await?
            }
        };

        new_lock.locked_self = locked_self(
            &context,
            guard.config_path(),
            staged.config(),
            previous.as_ref(),
            Lookup::Ordinary,
            false,
        )
        .await?;

        // A render failure never rolls the commit back, so `ocx.lock` can land with a stale trampoline.
        let scope = context.toolchain_render_scope(guard.config_path()).await?;
        let host = ocx_oci::Platform::host_or_any();
        let commit = context
            .manager()
            .commit_and_render(
                guard,
                staged,
                new_lock.clone(),
                ocx_package_manager::ToolchainRender {
                    scope: &scope,
                    toolchain_root: context.toolchain_root(),
                    platform: &host,
                },
            )
            .await?
            .commit;

        // Stamped after the commit, or consent records the source set being replaced.
        record_activation_consent(&commit.config_path, &new_lock, &commit.lock_digests, None).await;

        if self.purge.enabled() {
            purge_unpinned(&context, previous.as_ref(), &new_lock).await;
        }

        let report = LockReport::new(&new_lock, &host);
        context.api().report(&report)?;

        Ok(ExitCode::SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A single positional still parses (back-compat with the pre-plural form).
    #[test]
    fn parse_single_identifier() {
        let remove = Remove::try_parse_from(["remove", "tool"]).unwrap();
        assert_eq!(remove.identifiers, vec!["tool".to_string()]);
    }

    /// Multiple positionals are all captured, in order.
    #[test]
    fn parse_multiple_identifiers() {
        let remove = Remove::try_parse_from(["remove", "a", "b", "c"]).unwrap();
        assert_eq!(
            remove.identifiers,
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    /// `num_args=1..` rejects zero positionals.
    #[test]
    fn parse_zero_identifiers_is_error() {
        assert!(
            Remove::try_parse_from(["remove"]).is_err(),
            "remove with no identifier must fail"
        );
    }
}
