// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::{Deserialize, Serialize};

use super::metadata::Metadata;
use ocx_oci::client::error::ClientError;
use ocx_oci::manifest_builder::ManifestBuilder;

/// A package's metadata for one platform, independent of where it is published or stored.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Info {
    pub metadata: Metadata,
    pub platform: ocx_oci::Platform,
}

impl Info {
    /// The package-owned half of an OCX package manifest (artifact type and
    /// metadata config blob); callers append the layers.
    ///
    /// # Errors
    ///
    /// [`ClientError::Serialization`] if the metadata cannot be serialized.
    pub fn manifest_builder(&self) -> Result<ManifestBuilder, ClientError> {
        use ocx_oci::{media_type::MEDIA_TYPE_PACKAGE_METADATA_V1, media_type::MEDIA_TYPE_PACKAGE_V1};

        ManifestBuilder::new()
            .artifact_type(MEDIA_TYPE_PACKAGE_V1)
            .config_serialized(MEDIA_TYPE_PACKAGE_METADATA_V1, &self.metadata)
    }

    /// [`manifest_builder`](Self::manifest_builder) with `annotations` on the manifest; an empty
    /// map writes none, so its bytes match the unannotated builder's.
    ///
    /// # Errors
    ///
    /// [`ClientError::Serialization`] if the metadata cannot be serialized.
    pub fn manifest_builder_annotated(
        &self,
        annotations: &std::collections::BTreeMap<String, String>,
    ) -> Result<ManifestBuilder, ClientError> {
        let builder = self.manifest_builder()?;
        Ok(if annotations.is_empty() {
            builder
        } else {
            builder.annotations(annotations.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::{
        bundle::Bundle, bundle::Version, dependency::Dependencies, entrypoint::Entrypoints, env::Env,
    };
    use ocx_oci::{media_type::MEDIA_TYPE_PACKAGE_METADATA_V1, media_type::MEDIA_TYPE_PACKAGE_V1};

    fn fixture_info() -> Info {
        Info {
            metadata: Metadata::Bundle(Bundle {
                binaries: None,
                version: Version::V1,
                strip_components: None,
                env: Env::default(),
                dependencies: Dependencies::default(),
                entrypoints: Entrypoints::default(),
                integrations: Default::default(),
            }),
            platform: "linux/amd64".parse().expect("platform parses"),
        }
    }

    fn fixture_layer_descriptor() -> ocx_oci::Descriptor {
        let digest = "sha256:".to_string() + &"ab".repeat(32);
        ocx_oci::Descriptor {
            media_type: ocx_oci::media_type::MEDIA_TYPE_TAR_GZ.to_string(),
            digest,
            size: 1024,
            urls: None,
            artifact_type: None,
            annotations: None,
        }
    }

    /// A5 (BC2 · W8/F2 — byte+digest golden): the DEFAULT (no per-layer layout)
    /// publish path must reproduce a frozen manifest byte-for-byte, digest
    /// included. Both descriptor-build sites — `client.rs::push_multi_layer_manifest`
    /// and `pull_local::stage_layers` — route through [`Info::manifest_builder`]
    /// (the shared builder chain that
    /// `manifest_builder_matches_explicit_builder_chain` asserts equal to
    /// the explicit chain), so freezing this helper's output freezes both. Also
    /// asserts every layer descriptor carries no annotations — the fast
    /// structural guard on top of the golden.
    #[test]
    fn default_publish_manifest_matches_byte_digest_golden() {
        // Captured 2026-07-02 from the current default publish path. The Part-2
        // stub keeps default → annotations None, so these bytes are identical to
        // pre-change; a `LayerLayoutSpec::default()` layer must reproduce them
        // exactly. Freezing them catches any future regression that changes the
        // default manifest serialization / field order / descriptor construction.
        const GOLDEN_MANIFEST_JSON: &str = r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{"mediaType":"application/vnd.sh.ocx.package.v1+json","digest":"sha256:186be378707a65d521086e7ae2e1e8aa328d8d583cb655d981bc0335fa0708f4","size":29},"layers":[{"mediaType":"application/vnd.oci.image.layer.v1.tar+gzip","digest":"sha256:abababababababababababababababababababababababababababababababab","size":1024}],"artifactType":"application/vnd.sh.ocx.package.v1"}"#;
        const GOLDEN_MANIFEST_DIGEST: &str = "sha256:514d43fd877fcf6790844f6d5d82f29ee9d3868e26a35a525f155c0b64f8ba15";

        let info = fixture_info();
        let layer = fixture_layer_descriptor();
        assert!(
            layer.annotations.is_none(),
            "the default-path layer descriptor carries no annotations"
        );

        let built = info
            .manifest_builder()
            .expect("config serializes")
            .layers(vec![layer])
            .build()
            .expect("default publish manifest builds");

        assert_eq!(
            String::from_utf8(built.manifest_bytes.clone()).expect("manifest bytes are UTF-8"),
            GOLDEN_MANIFEST_JSON,
            "default publish manifest bytes drifted from the frozen golden (BC2 regression)"
        );
        assert_eq!(
            built.manifest_digest.to_string(),
            GOLDEN_MANIFEST_DIGEST,
            "default publish manifest digest drifted from the frozen golden (BC2 regression)"
        );
        for descriptor in &built.manifest.layers {
            assert!(
                descriptor.annotations.is_none(),
                "every layer descriptor on the default path must have annotations: None (BC2)"
            );
        }
    }

    #[test]
    fn annotated_builder_writes_annotations_and_empty_map_matches_golden_bytes() {
        let info = fixture_info();
        let layer = fixture_layer_descriptor();
        let plain = info
            .manifest_builder()
            .unwrap()
            .layers(vec![layer.clone()])
            .build()
            .unwrap();
        let empty = info
            .manifest_builder_annotated(&Default::default())
            .unwrap()
            .layers(vec![layer.clone()])
            .build()
            .unwrap();
        assert_eq!(plain.manifest_bytes, empty.manifest_bytes);

        let map = [("org.opencontainers.image.version".to_string(), "1.0.0".to_string())].into();
        let annotated = info
            .manifest_builder_annotated(&map)
            .unwrap()
            .layers(vec![layer])
            .build()
            .unwrap();
        assert_eq!(annotated.manifest.annotations.as_ref(), Some(&map));
        assert_ne!(annotated.manifest_digest.to_string(), plain.manifest_digest.to_string());
    }

    #[test]
    fn manifest_builder_matches_explicit_builder_chain() {
        // Canary: if someone changes `Info::manifest_builder`'s call sequence
        // (drops an annotation, flips a media type, reorders), this fails. The
        // explicit chain mirrors what `Publisher::push_package` and
        // `pull_local::pull_local` would each have inlined before unification.
        let info = fixture_info();
        let layer = fixture_layer_descriptor();

        let helper = info
            .manifest_builder()
            .expect("config serializes")
            .layers(vec![layer.clone()])
            .build()
            .expect("helper builds");
        let explicit = ManifestBuilder::new()
            .artifact_type(MEDIA_TYPE_PACKAGE_V1)
            .config_serialized(MEDIA_TYPE_PACKAGE_METADATA_V1, &info.metadata)
            .expect("config serializes")
            .layers(vec![layer])
            .build()
            .expect("explicit builds");

        assert_eq!(helper.manifest_bytes, explicit.manifest_bytes);
        assert_eq!(helper.manifest_digest.to_string(), explicit.manifest_digest.to_string());
        assert_eq!(helper.config_bytes, explicit.config_bytes);
        assert_eq!(helper.config_digest.to_string(), explicit.config_digest.to_string());
    }
}
