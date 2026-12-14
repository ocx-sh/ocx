// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::BTreeMap;
use std::process::ExitCode;

use anyhow::Context as _;
use clap::Parser;
use ocx_oci::client::error::ClientError;
use ocx_oci::tag::InternalTag;
use ocx_package::publisher::Publisher;

use crate::options;

/// Push or update description metadata for a package repository.
///
/// Pushes a README, optional logo, and catalog annotations to the __ocx.desc tag. When updating an
/// existing description, only the provided fields are changed. Omitted fields are preserved from
/// the current description, so a `--title`-only push does not blank the README.
///
/// At least one metadata option, or `--from`, is required. `--from` cannot be combined with the
/// field options. The identifier names the repository; a tag on it is ignored.
#[derive(Parser)]
pub struct PackageDescriptionPush {
    /// Copy the whole description from another package repository; a source with no description or no repository exits 79 and leaves the target untouched.
    ///
    /// Promotes README, logo and catalog annotations verbatim, so a staging
    /// repository's catalog page can be published to production without
    /// re-authoring it. Mutually exclusive with the field flags: this is a copy,
    /// not a merge, and mixing the two would silently pick a winner.
    #[clap(long = "from", value_name = "SOURCE", conflicts_with_all = ["readme", "logo", "title", "description", "keywords"])]
    from: Option<options::Identifier>,

    /// Path to the README markdown file; required on the first push to a repository with no description.
    #[clap(long)]
    readme: Option<std::path::PathBuf>,

    /// Path to an optional logo image (PNG or SVG); bytes that do not match the extension exit 65 and leave the published description untouched.
    ///
    /// The file's bytes must be the format its extension names. A file that is not
    /// a real PNG or SVG fails the command without touching the published
    /// description, so a broken checkout cannot blank a catalog logo.
    #[clap(long)]
    logo: Option<std::path::PathBuf>,

    /// Short title for catalog display (sets org.opencontainers.image.title).
    #[clap(long)]
    title: Option<String>,

    /// One-line summary for catalog display (sets org.opencontainers.image.description).
    #[clap(long)]
    description: Option<String>,

    /// Comma-separated search keywords (sets sh.ocx.keywords).
    #[clap(long)]
    keywords: Option<String>,

    /// The package repository. Tag is ignored; always pushes to __ocx.desc.
    #[arg(value_name = "PACKAGE")]
    identifier: options::Identifier,
}

impl PackageDescriptionPush {
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let identifier = self.identifier.as_target(context.default_registry())?;

        if let Some(source) = &self.from {
            return self.copy_from(context, source, &identifier).await;
        }

        let has_updates = self.readme.is_some()
            || self.logo.is_some()
            || self.title.is_some()
            || self.description.is_some()
            || self.keywords.is_some();

        if !has_updates {
            return Err(anyhow::anyhow!(
                "nothing to update - provide at least one of --readme, --logo, --title, --description, or --keywords, or --from to copy a description from another repository"
            ));
        }

        let publisher = Publisher::new(context.remote_client()?.clone());
        publisher.ensure_auth(&identifier).await?;

        let temp_dir = std::env::temp_dir().join(format!("ocx-describe-{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).map_err(|e| anyhow::anyhow!("failed to create temp dir: {e}"))?;
        let existing = publisher.pull_description(&identifier, &temp_dir).await?;
        let _ = std::fs::remove_dir_all(&temp_dir);

        let (readme, frontmatter) = match &self.readme {
            Some(path) => {
                let data = tokio::fs::read(path)
                    .await
                    .map_err(|e| ocx_util::error::FileError::new(path, e))
                    .with_context(|| format!("failed to read README at {}", path.display()))?;
                let text = std::str::from_utf8(&data).map_err(|e| anyhow::anyhow!("README is not valid UTF-8: {e}"))?;
                let parsed = ocx_package::description::parse_readme(text);
                (parsed.body, parsed.frontmatter)
            }
            None => match &existing {
                Some(desc) => (desc.readme.clone(), ocx_package::description::Frontmatter::default()),
                None => {
                    return Err(anyhow::anyhow!(
                        "no existing description found - --readme is required for the first push"
                    ));
                }
            },
        };

        let logo = match &self.logo {
            Some(path) => Some(ocx_package::description::load_logo(path)?),
            None => existing
                .as_ref()
                .and_then(|d| d.logo.as_ref())
                .map(|l| ocx_package::description::Logo {
                    data: l.data.clone(),
                    media_type: l.media_type,
                }),
        };

        // Later wins: existing, then README frontmatter, then flags.
        let mut annotations = existing.as_ref().map(|d| d.annotations.clone()).unwrap_or_default();
        Self::set_annotation(&mut annotations, ocx_oci::annotations::TITLE, &frontmatter.title);
        Self::set_annotation(
            &mut annotations,
            ocx_oci::annotations::DESCRIPTION,
            &frontmatter.description,
        );
        Self::set_annotation(
            &mut annotations,
            ocx_oci::annotations::KEYWORDS,
            &frontmatter.keywords.map(|k| k.0),
        );
        Self::set_annotation(&mut annotations, ocx_oci::annotations::TITLE, &self.title);
        Self::set_annotation(&mut annotations, ocx_oci::annotations::DESCRIPTION, &self.description);
        Self::set_annotation(&mut annotations, ocx_oci::annotations::KEYWORDS, &self.keywords);

        let desc = ocx_package::description::Description {
            readme,
            logo,
            annotations,
        };

        publisher.push_description(&identifier, &desc).await?;

        log::info!("Pushed description for {}", identifier);
        Ok(ExitCode::SUCCESS)
    }

    /// Replaces `target`'s description wholesale with `source`'s; never merges.
    async fn copy_from(
        &self,
        context: crate::app::Context,
        source: &options::Identifier,
        target: &ocx_oci::OciIdentifier,
    ) -> anyhow::Result<ExitCode> {
        let source = source.with_domain(context.default_registry())?;
        let publisher = Publisher::new(context.remote_client()?.clone());
        publisher.ensure_auth(target).await?;

        let temp_dir = tempfile::tempdir()?;
        let description = publisher
            .pull_source_description(context.default_index(), &source, temp_dir.path())
            .await?
            .ok_or_else(|| no_description_to_copy(&source))?;
        publisher.push_description(target, &description).await?;

        log::info!("Copied description from {source} to {target}");
        Ok(ExitCode::SUCCESS)
    }

    fn set_annotation(annotations: &mut BTreeMap<String, String>, key: &str, value: &Option<String>) {
        if let Some(v) = value {
            annotations.insert(key.to_string(), v.clone());
        }
    }
}

/// The `--from` refusal for a source with no description, typed so it exits 79 rather than 1.
fn no_description_to_copy(source: &ocx_oci::PackageRef) -> anyhow::Error {
    anyhow::Error::new(ClientError::ManifestNotFound(format!(
        "{source}:{}",
        InternalTag::DESCRIPTION_TAG
    )))
    .context(format!("{source} has no description to copy"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "The source has no description" is an expected, actionable outcome, and
    /// the pinned table reserves 1 for a classification fall-through with no
    /// application meaning (EXIT-04). 79 is what a script branches on.
    ///
    /// Positive control below: a bare `anyhow!` carrying the same sentence is
    /// the shape this replaced, and it still classifies to 1 — so a green here
    /// cannot be the walker classifying every error as 79.
    #[test]
    fn an_undescribed_source_exits_not_found() {
        let source: ocx_oci::PackageRef = "dev.example.com/acme/tool:1.4.2".parse().expect("identifier");
        let error = no_description_to_copy(&source);

        assert_eq!(
            crate::exit::classify_error(error.as_ref()),
            ocx_exit::ExitCode::NotFound
        );
        assert_eq!(ocx_exit::ExitCode::NotFound as u8, 79);

        let rendered = format!("{error:#}");
        assert!(
            rendered.contains("has no description to copy"),
            "the user-facing sentence must survive the typed cause: {rendered}"
        );
        assert!(
            rendered.contains(InternalTag::DESCRIPTION_TAG),
            "the message must name the tag that was missing: {rendered}"
        );

        let untyped = anyhow::anyhow!("{source} has no description to copy");
        assert_eq!(
            crate::exit::classify_error(untyped.as_ref()),
            ocx_exit::ExitCode::Failure,
            "control: the prose alone classifies to 1, so the 79 above comes from the cause"
        );
    }
}
