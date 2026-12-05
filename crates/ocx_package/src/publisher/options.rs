// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Per-push options for [`Publisher`](super::Publisher).

use std::collections::BTreeMap;

/// Whether a push stamps the well-known annotations on the platform manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ManifestAnnotations {
    /// Write [`default_manifest_annotations`].
    #[default]
    Default,
    /// Write none (`--no-default-annotations`).
    Off,
}

/// Options that shape the manifests a push writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublishOptions {
    pub manifest_annotations: ManifestAnnotations,
    /// `--annotation` pairs, written on every platform manifest as well as the index.
    pub extra_manifest_annotations: BTreeMap<String, String>,
}

impl PublishOptions {
    /// The annotations this push writes on every platform manifest: the defaults for
    /// `primary_tag` unless switched off, then `--annotation` pairs, which win a clash.
    pub(crate) fn platform_manifest_annotations(&self, primary_tag: &str) -> BTreeMap<String, String> {
        let mut annotations = match self.manifest_annotations {
            ManifestAnnotations::Default => default_manifest_annotations(primary_tag),
            ManifestAnnotations::Off => BTreeMap::new(),
        };
        annotations.extend(self.extra_manifest_annotations.clone());
        annotations
    }
}

/// The annotations a push writes on a platform manifest by default for `primary_tag`:
/// `org.opencontainers.image.version` from the tag's version with the variant stripped,
/// nothing for a tag that is no version.
pub fn default_manifest_annotations(primary_tag: &str) -> BTreeMap<String, String> {
    crate::version::Version::parse(primary_tag)
        .map(|version| {
            BTreeMap::from([(
                ocx_oci::annotations::VERSION.to_string(),
                version.without_variant().to_string(),
            )])
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_options_default_is_default_annotations() {
        let options = PublishOptions::default();
        assert_eq!(options.manifest_annotations, ManifestAnnotations::Default);
        assert!(options.extra_manifest_annotations.is_empty());
    }

    #[test]
    fn default_manifest_annotations_examples() {
        let version = |tag: &str| {
            default_manifest_annotations(tag)
                .get(ocx_oci::annotations::VERSION)
                .cloned()
        };
        assert_eq!(version("1.2.3_4").as_deref(), Some("1.2.3_4"));
        assert_eq!(version("debug-1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(version("1.2.3").as_deref(), Some("1.2.3"));
        assert_eq!(version("1.2.3_20260514120000").as_deref(), Some("1.2.3_20260514120000"));
        assert_eq!(version("pgo.lto-3.12.5_b1").as_deref(), Some("3.12.5_b1"));
        assert!(default_manifest_annotations("nightly").is_empty());
        assert!(default_manifest_annotations("latest").is_empty());
        assert!(default_manifest_annotations("debug").is_empty());
    }

    #[test]
    fn platform_annotations_honour_off_and_extras() {
        let mut options = PublishOptions::default();
        options.extra_manifest_annotations.insert("k".into(), "v".into());
        let on = options.platform_manifest_annotations("1.0.0");
        assert_eq!(on.len(), 2);
        assert_eq!(on["k"], "v");

        options.manifest_annotations = ManifestAnnotations::Off;
        let off = options.platform_manifest_annotations("1.0.0");
        assert_eq!(off, BTreeMap::from([("k".to_string(), "v".to_string())]));

        options
            .extra_manifest_annotations
            .insert(ocx_oci::annotations::VERSION.into(), "9".into());
        options.manifest_annotations = ManifestAnnotations::Default;
        assert_eq!(
            options.platform_manifest_annotations("1.0.0")[ocx_oci::annotations::VERSION],
            "9"
        );
    }
}
