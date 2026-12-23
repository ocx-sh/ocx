// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_index::IndexOperation;
use ocx_package::version::{self, Version};
use ocx_package_manager::error::{Error, PackageError, PackageErrorKind};

use crate::error::UsageError;
use crate::{api, options};

/// List tags available for a package.
///
/// Identifiers carrying a digest (`@sha256:...`) are rejected for tag and
/// variant listing — a digest narrows nothing there; use
/// `ocx package description pull <pkg>@<digest>` for a single artifact. With `--platforms`
/// a digest is accepted and resolves to that one artifact's platform set.
///
/// An identifier the index does not know exits 79 (`not_found`). A tag-only identifier filters
/// the list and exits 0 with an empty list when nothing matches.
#[derive(Parser)]
pub struct IndexList {
    /// Shows which platforms are available for each package.
    /// Uses the tag from the identifier, or `latest` if none specified.
    #[arg(long, conflicts_with = "variants")]
    platforms: bool,

    /// Lists unique variant names found in the tags.
    #[arg(long, conflicts_with = "platforms")]
    variants: bool,

    /// Package identifiers to list the available versions for.
    #[arg(required = true, num_args = 1.., value_name = "PACKAGES")]
    packages: Vec<options::Identifier>,

    #[clap(flatten)]
    verify: options::CatalogVerify,
}

type ResolvedTags = Vec<(String, ocx_oci::PackageRef, Vec<String>)>;

/// One package's lookup: an infrastructure failure, a package the index does not know, or its tags.
type Outcome = anyhow::Result<Result<(String, ocx_oci::PackageRef, Vec<String>), PackageError>>;

/// Folds the per-package lookups, in request order, into the command's result.
///
/// A failure other than "does not exist" decides the run, whatever its position: it is the cause a
/// caller must act on (a registry that is down hides which packages exist). Only when every failure
/// is a missing package does the run report them all at once.
fn settle(outcomes: Vec<Outcome>) -> anyhow::Result<ResolvedTags> {
    let mut resolved = Vec::new();
    let mut missing = Vec::new();
    for outcome in outcomes {
        match outcome? {
            Ok(found) => resolved.push(found),
            Err(not_found) => missing.push(not_found),
        }
    }
    if missing.is_empty() {
        Ok(resolved)
    } else {
        Err(Error::ResolveFailed(missing).into())
    }
}

impl IndexList {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifiers = options::Identifier::transform_all(&self.packages, context.default_registry())?;
        for (raw, identifier) in self.packages.iter().zip(&identifiers) {
            if identifier.digest().is_some() && !self.platforms {
                return Err(UsageError::new(format!(
                    "`ocx index list` lists tags and does not accept digest-pinned identifiers. \
                     Use `ocx package description pull {raw}` for a single artifact, or drop the @digest suffix.",
                    raw = raw.raw(),
                ))
                .into());
            }
        }

        let index = context.default_index_for_run(self.verify.explicit(), self.platforms);
        let resolved = self.resolve_tags(&index, identifiers).await?;

        if self.variants {
            Self::report_variants(&context, resolved)?;
        } else if self.platforms {
            Self::report_platforms(&context, &index, resolved).await?;
        } else {
            Self::report_tags(&context, resolved)?;
        }

        Ok(ExitCode::SUCCESS)
    }

    async fn resolve_tags(
        &self,
        index: &ocx_index::Index,
        identifiers: Vec<ocx_oci::PackageRef>,
    ) -> anyhow::Result<ResolvedTags> {
        let futures = self.packages.iter().zip(identifiers).map(|(package, identifier)| {
            async move {
                // Skipped for a digest under `--platforms`, or it warns "not found" for a lookup that
                // was never a tag lookup.
                let tags = if identifier.digest().is_some() && self.platforms {
                    Vec::new()
                } else {
                    let Some(mut tags) = index.list_tags(&identifier).await? else {
                        return Ok(Err(PackageError::new(identifier, PackageErrorKind::NotFound)));
                    };
                    if let Some(requested_tag) = identifier.tag() {
                        tags.retain(|t| t == requested_tag);
                    }
                    tags
                };
                anyhow::Ok(Ok((package.raw().to_string(), identifier, tags)))
            }
        });

        settle(futures::future::join_all(futures).await)
    }

    fn report_tags(context: &crate::app::Context, resolved: ResolvedTags) -> anyhow::Result<()> {
        let tags_report = resolved
            .into_iter()
            .map(|(raw, identifier, tags)| (raw, identifier, tags.into_iter()))
            .collect::<Vec<_>>();
        context.api().report(&api::data::tag::Tags::from_tags(tags_report))
    }

    fn report_variants(context: &crate::app::Context, resolved: ResolvedTags) -> anyhow::Result<()> {
        let variants_report = resolved
            .into_iter()
            .map(|(raw, identifier, tags)| {
                // Shared with the `variants` field `ocx package announce` records, so the two never disagree.
                let mut names = version::variant_names(tags.iter().map(String::as_str));
                // The empty string is this display's placeholder for the default variant, never the wire's.
                if tags
                    .iter()
                    .filter_map(|tag| Version::parse(tag))
                    .any(|v| v.variant().is_none())
                {
                    names.insert(0, String::new());
                }
                (raw, identifier, names)
            })
            .collect::<Vec<_>>();
        context
            .api()
            .report(&api::data::tag::Tags::from_variants(variants_report))
    }

    /// Fetch platforms for a single tag per package (the requested tag, or `latest`).
    async fn report_platforms(
        context: &crate::app::Context,
        index: &ocx_index::Index,
        resolved: ResolvedTags,
    ) -> anyhow::Result<()> {
        let mut platforms_report = Vec::new();
        for (package, identifier, tags) in resolved {
            // A digest pin bypasses tag filtering and the yank check.
            let target = if identifier.digest().is_some() {
                identifier.clone()
            } else {
                let tag = identifier
                    .tag()
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "latest".to_string());
                if !tags.contains(&tag) {
                    log::warn!("Tag '{}' not found for '{}' - skipping.", tag, package);
                    platforms_report.push((package, identifier, Vec::new()));
                    continue;
                }
                identifier.clone_with_tag(&tag)
            };

            let platforms = match index.fetch_manifest(&target, IndexOperation::Query).await? {
                Some((_, manifest)) => ocx_oci::Platform::from_manifest(&manifest),
                None => {
                    log::warn!("Manifest not found for '{}' - skipping.", target);
                    Vec::new()
                }
            };
            platforms_report.push((package, identifier, platforms));
        }
        context
            .api()
            .report(&api::data::tag::Tags::from_platforms(platforms_report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing(name: &str) -> Outcome {
        let identifier = ocx_oci::PackageRef::parse_with_default_registry(name, "ocx.sh").unwrap();
        Ok(Err(PackageError::new(identifier, PackageErrorKind::NotFound)))
    }

    fn found(name: &str) -> Outcome {
        let identifier = ocx_oci::PackageRef::parse_with_default_registry(name, "ocx.sh").unwrap();
        Ok(Ok((name.to_owned(), identifier, vec!["1.0.0".to_owned()])))
    }

    fn broken(reason: &str) -> Outcome {
        Err(anyhow::anyhow!("{reason}"))
    }

    fn missing_names(error: &anyhow::Error) -> usize {
        match error.downcast_ref::<Error>() {
            Some(Error::ResolveFailed(failures)) => failures.len(),
            other => panic!("expected the missing-package batch, got {other:?} / {error}"),
        }
    }

    #[test]
    fn every_package_found_resolves_in_request_order() {
        let resolved = settle(vec![found("a/one"), found("a/two")]).unwrap();
        assert_eq!(
            resolved.iter().map(|(raw, ..)| raw.as_str()).collect::<Vec<_>>(),
            ["a/one", "a/two"]
        );
    }

    #[test]
    fn only_missing_packages_are_reported_together_in_request_order() {
        let error = settle(vec![missing("a/one"), found("a/two"), missing("a/three")]).unwrap_err();
        assert_eq!(missing_names(&error), 2);
    }

    #[test]
    fn another_failure_after_a_missing_package_wins() {
        let error = settle(vec![missing("a/one"), broken("registry down"), missing("a/three")]).unwrap_err();
        assert_eq!(error.to_string(), "registry down");
    }

    #[test]
    fn another_failure_before_a_missing_package_wins() {
        let error = settle(vec![broken("registry down"), missing("a/one")]).unwrap_err();
        assert_eq!(error.to_string(), "registry down");
    }

    #[test]
    fn the_first_of_several_other_failures_wins() {
        let error = settle(vec![missing("a/one"), broken("first"), broken("second")]).unwrap_err();
        assert_eq!(error.to_string(), "first");
    }
}
