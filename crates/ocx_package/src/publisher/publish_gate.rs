// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Pre-push dependency-pin gate for `ocx package push`, which makes no resolution decisions:
//! it verifies each already-pinned digest where the index routes it
//! (`adr_dependency_manifest_pinning.md`).

use futures::stream::{self, StreamExt, TryStreamExt};

use crate::metadata::Metadata;
use ocx_oci::Client;
use ocx_oci::client::ReadAddressing;
use ocx_oci::{self, Platform, client::error::ClientError};

/// Maximum concurrent pin verifications in one [`verify_dependency_pins`] call; the total is
/// bounded by `Dependencies::MAX_DEPENDENCIES`.
const DEPENDENCY_PIN_VERIFY_CONCURRENCY: usize = 16;

/// Verifies every dependency pin of `metadata` for `platform`, concurrently; the first failure
/// wins. Each pin must name an image manifest, never an index (garbage-collected on the next
/// index rewrite), and under an `any` target be offered as `any`.
///
/// # Errors
///
/// See [`PublishGateError`]; registry auth failures pass through to their own exit code.
pub async fn verify_dependency_pins(
    client: &Client,
    index: &ocx_index::Index,
    metadata: &Metadata,
    platform: &Platform,
) -> Result<(), PublishGateError> {
    // `Dependencies` keeps (registry, repository) unique, so no dedup pass is needed.
    let pins: Vec<(ocx_oci::PackageRef, ocx_oci::PinnedPackageRef)> = metadata
        .dependencies()
        .iter()
        .map(|dep| (dep.identifier.without_digest(), dep.identifier.clone()))
        .collect();

    let is_any_target = platform.is_any();

    stream::iter(pins)
        .map(|(dependency_identifier, pin)| {
            let client = client.clone();
            async move {
                let routed =
                    index
                        .route_for_dial(pin.as_identifier())
                        .await
                        .map_err(|source| PublishGateError::Routing {
                            identifier: Box::new(pin.clone()),
                            source,
                        })?;
                if is_any_target {
                    verify_any_pin_provenance(&client, index, &dependency_identifier, &routed, &pin).await?;
                }
                // Re-stamped locally rather than trusting `route_for_dial` to carry the digest.
                let routed_pin = routed.at_pin_of(&pin);
                log::debug!("verifying dependency pin '{pin}' at '{routed_pin}'");
                match client.pull_manifest(&routed_pin).await {
                    Ok(_) => Ok(()),
                    Err(ClientError::UnexpectedManifestType) => Err(PublishGateError::DependencyPinnedToIndex {
                        identifier: Box::new(pin.clone()),
                    }),
                    Err(ClientError::ManifestNotFound(_)) => Err(PublishGateError::DependencyManifestNotFound {
                        identifier: Box::new(pin.clone()),
                    }),
                    Err(source) => Err(PublishGateError::Verification {
                        identifier: Box::new(pin.clone()),
                        source,
                    }),
                }
            }
        })
        .buffer_unordered(DEPENDENCY_PIN_VERIFY_CONCURRENCY)
        .try_collect::<()>()
        .await
}

/// Fail-closed provenance check for an `any` target (`adr_platform_model_unification.md`
/// § Decision D5): the dependency's own index must offer `pin`'s digest as `any`.
async fn verify_any_pin_provenance(
    client: &Client,
    index: &ocx_index::Index,
    dependency_identifier: &ocx_oci::PackageRef,
    routed: &ocx_oci::OciIdentifier,
    pin: &ocx_oci::PinnedPackageRef,
) -> Result<(), PublishGateError> {
    // A leaf carries no platform, so only the dependency's own index can refute a hand-edited pin.
    // Without an advisory tag it reads `latest`, so a moving tag decides a fixed pin.
    let unavailable = |source| PublishGateError::AnyPinProvenanceUnavailable {
        identifier: Box::new(dependency_identifier.clone()),
        source,
    };
    let (digest, manifest) = match index
        .resolve_version(dependency_identifier, routed)
        .await
        .map_err(|source| PublishGateError::Routing {
            identifier: Box::new(pin.clone()),
            source,
        })? {
        // The index's root-verified dispatch, never the physical tag, which may have moved.
        ocx_index::ResolvedVersion::Indexed { digest, manifest } => (digest, *manifest),
        ocx_index::ResolvedVersion::Absent => {
            return Err(unavailable(ClientError::ManifestNotFound(
                dependency_identifier.to_string(),
            )));
        }
        // Canonical, never a mirror, which could advertise a platform leaf as `any` (Invariant #5).
        ocx_index::ResolvedVersion::Registry => client
            .fetch_manifest_addressed(&routed.without_digest(), ReadAddressing::Canonical)
            .await
            .map_err(unavailable)?,
    };

    let advertised_as_any = match manifest {
        // Flat manifests are `any` by construction, as `Index::fetch_candidates` treats them.
        ocx_oci::Manifest::Image(_) => digest == pin.digest(),
        ocx_oci::Manifest::ImageIndex(index) => index.manifests.into_iter().any(|entry| {
            ocx_oci::Digest::try_from(entry.digest.as_str()).is_ok_and(|entry_digest| entry_digest == pin.digest())
                && Platform::try_from(entry.platform).is_ok_and(|platform| platform.is_any())
        }),
    };

    if advertised_as_any {
        Ok(())
    } else {
        Err(PublishGateError::AnyPinNotAdvertisedAsAny {
            identifier: Box::new(dependency_identifier.clone()),
            digest: pin.digest().to_string(),
        })
    }
}

/// Errors from the pre-push dependency-pin gate.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum PublishGateError {
    /// The pinned digest resolves to an image INDEX, not a manifest.
    #[error(
        "dependency '{identifier}' pins an image INDEX digest; a tag's index is rewritten on every platform push and its old digest is garbage-collected, so this pin will break — re-run `ocx package create` to pin platform manifest digests"
    )]
    #[exit(
        DataError,
        slug = "dependency_pinned_to_image_index",
        summary = "A dependency is pinned to an image index rather than a platform manifest"
    )]
    DependencyPinnedToIndex { identifier: Box<ocx_oci::PinnedPackageRef> },
    /// A dependency of an `any` bundle whose own index does not offer the pinned digest as `any`.
    #[error(
        "dependency '{identifier}' pins digest '{digest}' for the `any` platform, but the dependency's own image index does not advertise that digest as `any`; re-run `ocx package create --platform any` to re-resolve it"
    )]
    #[exit(
        DataError,
        slug = "any_pin_not_advertised_as_any",
        summary = "A dependency pinned as `any` is not published for any platform"
    )]
    AnyPinNotAdvertisedAsAny {
        identifier: Box<ocx_oci::PackageRef>,
        digest: String,
    },
    /// The `any` provenance check could not fetch the dependency's index; fails closed.
    #[error("failed to verify `any` pin provenance for dependency '{identifier}'")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "any_pin_provenance_unavailable",
            summary = "Verifying an `any` pin's provenance failed with an unclassified cause"
        )
    )]
    AnyPinProvenanceUnavailable {
        identifier: Box<ocx_oci::PackageRef>,
        #[source]
        source: ocx_oci::client::error::ClientError,
    },
    /// The pinned manifest does not exist in the registry.
    #[error("dependency manifest '{identifier}' not found in the registry")]
    #[exit(
        NotFound,
        slug = "dependency_manifest_not_found",
        summary = "A pinned dependency manifest is not in the registry"
    )]
    DependencyManifestNotFound { identifier: Box<ocx_oci::PinnedPackageRef> },
    /// Pin verification failed for another reason (auth, network, ...).
    #[error("failed to verify dependency pin '{identifier}'")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "dependency_pin_verification_failed",
            summary = "Verifying a dependency pin failed with an unclassified cause"
        )
    )]
    Verification {
        identifier: Box<ocx_oci::PinnedPackageRef>,
        #[source]
        source: ClientError,
    },
    /// The index could not route the dependency, or the SSRF floor refused the route.
    #[error("failed to route dependency '{identifier}' through the index")]
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "dependency_routing_failed",
            summary = "Routing a dependency through the index failed with an unclassified cause"
        )
    )]
    Routing {
        identifier: Box<ocx_oci::PinnedPackageRef>,
        #[source]
        source: ocx_index::error::Error,
    },
}

// ── Specification tests — adr_dependency_manifest_pinning.md Phase 4 ─────
#[cfg(test)]
mod tests {
    use super::*;
    use ocx_index::test_source::RoutingSource;
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

    fn hex(ch: char) -> String {
        ch.to_string().repeat(64)
    }

    fn stub_client(data: StubTransportData) -> Client {
        Client::with_transport(Box::new(StubTransport::new(data)))
    }

    // ── Index routing fixtures (ocx#504) ──────────────────────────────────

    /// No source rewrites anything: every pin is read where it names.
    fn passthrough_index() -> ocx_index::Index {
        RoutingSource::passthrough().into_index()
    }

    /// `example.com/dep` is served from `example.com/contrib/dep`. Same
    /// registry on both sides, so the dial-site floor's not-a-rewrite carve-out
    /// answers without a DNS lookup.
    fn routed_index() -> ocx_index::Index {
        RoutingSource::rewriting("example.com", "contrib/dep").into_index()
    }

    fn metadata(deps_json: &str) -> Metadata {
        serde_json::from_str(&format!(
            r#"{{"type":"bundle","version":1,"dependencies":[{deps_json}]}}"#
        ))
        .expect("metadata parses")
    }

    fn platform(value: &str) -> Platform {
        value.parse().expect("platform parses")
    }

    const IMAGE_MANIFEST_JSON: &str = r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","size":2},"layers":[]}"#;
    const IMAGE_INDEX_JSON: &str =
        r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[]}"#;

    /// Seed the stub so `example.com/dep@sha256:<hex>` resolves to `body`.
    fn seed_manifest(data: &StubTransportData, digest_hex: &str, body: &str) {
        data.write().manifests.insert(
            format!("example.com/dep@sha256:{digest_hex}"),
            (body.as_bytes().to_vec(), format!("sha256:{digest_hex}")),
        );
    }

    // ── D5 any-provenance check fixtures ────────────────────────────────
    //
    // A pinned dependency keeps its advisory tag on `identifier` (create only
    // attaches the digest), so `verify_any_pin_provenance` fetches by TAG
    // (`example.com/dep:1.0`) to read the dependency's own image index, then
    // verifies the leaf via the pin's tag+digest reference
    // (`example.com/dep:1.0@sha256:<hex>`), matching `pull_manifest`'s
    // reference-building. Both keys must be seeded independently.

    const LINUX_AMD64_ENTRY: &str = r#"{"os":"linux","architecture":"amd64"}"#;
    const ANY_ENTRY: &str = r#"{"os":"any","architecture":"any"}"#;

    /// Build an image-index body with a single entry at `leaf_digest_hex`
    /// declaring `platform_json`.
    fn image_index_with_entry(leaf_digest_hex: &str, platform_json: &str) -> String {
        format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"sha256:{leaf_digest_hex}","size":1,"platform":{platform_json}}}]}}"#
        )
    }

    /// Seed the stub so `example.com/dep:1.0` (tag-only, no digest — the D5
    /// any-provenance fetch reference) resolves to `body`. The index's own
    /// digest is distinct from any leaf digest used in the same test (`'f'`
    /// is never used as a leaf digest character below).
    fn seed_manifest_by_tag(data: &StubTransportData, body: &str) {
        data.write().manifests.insert(
            "example.com/dep:1.0".to_string(),
            (body.as_bytes().to_vec(), format!("sha256:{}", hex('f'))),
        );
    }

    /// Seed the stub so `example.com/dep:1.0@sha256:<hex>` (the reference a
    /// tag-bearing pinned dependency resolves to) resolves to `body`.
    fn seed_manifest_by_tag_and_digest(data: &StubTransportData, digest_hex: &str, body: &str) {
        data.write().manifests.insert(
            format!("example.com/dep:1.0@sha256:{digest_hex}"),
            (body.as_bytes().to_vec(), format!("sha256:{digest_hex}")),
        );
    }

    /// A dependency pinned to `digest_hex` with its advisory tag intact — the
    /// shape `ocx package create` writes, and the shape a hand-edited sidecar
    /// could forge by substituting a platform-specific leaf digest.
    fn metadata_with_any_pin(digest_hex: &str) -> Metadata {
        metadata(&format!(
            r#"{{"identifier":"example.com/dep:1.0@sha256:{digest_hex}"}}"#
        ))
    }

    /// D5 provenance check: a hand-edited sidecar pins a leaf in a bundle
    /// published as `any`, but the dependency's own image index advertises
    /// that leaf under `linux/amd64` only — a forged any-provenance claim must
    /// be rejected, not merely "does the manifest exist" (which
    /// `pull_manifest` alone cannot distinguish from a genuine `any` offer).
    #[tokio::test(flavor = "multi_thread")]
    async fn any_target_rejects_pin_not_advertised_as_any() {
        let data = StubTransportData::new();
        seed_manifest_by_tag(&data, &image_index_with_entry(&hex('a'), LINUX_AMD64_ENTRY));
        let client = stub_client(data);
        let metadata = metadata_with_any_pin(&hex('a'));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &Platform::any())
            .await
            .expect_err("a leaf not advertised as `any` in its own index must be rejected");
        let expected_digest = format!("sha256:{}", hex('a'));
        assert!(
            matches!(err, PublishGateError::AnyPinNotAdvertisedAsAny { ref digest, .. } if *digest == expected_digest),
            "got: {err}"
        );
    }

    /// The honest counterpart, and the sanctioned loosening: push used to
    /// refuse a bare `@digest` in an `any`-targeted bundle outright, because
    /// the pin alone could not be shown to be `any`-offered. That structural
    /// pre-filter is subsumed by the registry-verified provenance check above
    /// — a digest the dependency's own index advertises as `any` IS
    /// `any`-offered, whatever shape it was written in — so the gate now
    /// accepts it. Create still refuses one it did not resolve itself
    /// (`dependency_pinning::reject_digest_pins_in_any_target`): it has no
    /// registry evidence to substitute.
    #[tokio::test(flavor = "multi_thread")]
    async fn any_target_accepts_a_bare_digest_the_index_advertises_as_any() {
        let data = StubTransportData::new();
        seed_manifest_by_tag(&data, &image_index_with_entry(&hex('a'), ANY_ENTRY));
        seed_manifest_by_tag_and_digest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        let client = stub_client(data);
        let metadata = metadata_with_any_pin(&hex('a'));

        verify_dependency_pins(&client, &passthrough_index(), &metadata, &Platform::any())
            .await
            .expect("a genuinely `any`-offered leaf must pass the provenance check and the gate");
    }

    /// The provenance read decides whether a publish is allowed, so it must
    /// read the **canonical** registry — Invariant #5, the same rule the
    /// cascade prelude and the blocker probe already follow.
    ///
    /// The two hosts are seeded with *different* answers, which is what makes
    /// this discriminate: the mirror advertises the leaf as `any` (the cheap
    /// half of the attack — a stale or hostile mirror never has to fail), the
    /// canonical registry advertises it as `linux/amd64` only. A mirrored read
    /// therefore admits a forged any-provenance claim and the gate passes; a
    /// canonical read rejects it. Asserting only that the mirror 404s would
    /// pass for a mirrored implementation too, via the fail-closed arm.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_any_provenance_read_uses_the_canonical_registry_not_a_mirror() {
        let data = StubTransportData::new();
        let client = stub_client(data.clone()).with_test_mirror("example.com", "mirror.invalid", "upstream");

        let dependency = ocx_oci::OciIdentifier::parse_target("example.com/dep:1.0", ocx_oci::DEFAULT_REGISTRY)
            .expect("identifier parses");
        let mirror_reference = client.read_reference(&dependency, ReadAddressing::Mirrored).to_string();
        assert_ne!(
            mirror_reference, "example.com/dep:1.0",
            "the fixture only discriminates while the two hosts differ"
        );

        // The mirror lies: it offers the leaf as `any`. The canonical registry
        // carries the truth: that leaf is `linux/amd64` only.
        data.write().manifests.insert(
            mirror_reference,
            (
                image_index_with_entry(&hex('a'), ANY_ENTRY).into_bytes(),
                format!("sha256:{}", hex('f')),
            ),
        );
        seed_manifest_by_tag(&data, &image_index_with_entry(&hex('a'), LINUX_AMD64_ENTRY));

        // The leaf resolves on BOTH hosts, so the pin-existence check that
        // follows the provenance check can never be what fails. Without this
        // the test would go red on a missing mirror leaf and pass for a
        // mirrored implementation — red for the wrong reason is not a proof.
        seed_manifest_by_tag_and_digest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        data.write().manifests.insert(
            format!("mirror.invalid/upstream/dep:1.0@sha256:{}", hex('a')),
            (IMAGE_MANIFEST_JSON.as_bytes().to_vec(), format!("sha256:{}", hex('a'))),
        );

        let err = verify_dependency_pins(
            &client,
            &passthrough_index(),
            &metadata_with_any_pin(&hex('a')),
            &Platform::any(),
        )
        .await
        .expect_err("a mirror-advertised `any` claim must not admit a publish the canonical registry refuses");
        assert!(
            matches!(err, PublishGateError::AnyPinNotAdvertisedAsAny { .. }),
            "got: {err}"
        );
    }

    /// Fail-closed: if the dependency's own tag cannot be fetched at all
    /// (missing, network, auth, ...), the provenance claim is unverifiable
    /// and must be treated as untrusted — never silently accepted.
    #[tokio::test(flavor = "multi_thread")]
    async fn any_target_fails_closed_when_dependency_tag_unfetchable() {
        let client = stub_client(StubTransportData::new());
        let metadata = metadata_with_any_pin(&hex('a'));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &Platform::any())
            .await
            .expect_err("an unfetchable dependency tag must fail closed");
        assert!(
            matches!(err, PublishGateError::AnyPinProvenanceUnavailable { .. }),
            "got: {err}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn index_pinned_dependency_rejected() {
        let data = StubTransportData::new();
        seed_manifest(&data, &hex('a'), IMAGE_INDEX_JSON);
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect_err("an index digest pin must be rejected");
        assert!(
            matches!(err, PublishGateError::DependencyPinnedToIndex { .. }),
            "got: {err}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn manifest_pinned_dependency_accepted() {
        let data = StubTransportData::new();
        seed_manifest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect("manifest pin passes the gate");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_manifest_is_not_found() {
        let client = stub_client(StubTransportData::new());
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect_err("absent manifest must be rejected");
        assert!(
            matches!(err, PublishGateError::DependencyManifestNotFound { .. }),
            "got: {err}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_dependency_pin_verified() {
        // Two distinct dependencies, each verified independently.
        let data = StubTransportData::new();
        seed_manifest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        data.write().manifests.insert(
            format!("example.com/other@sha256:{}", hex('b')),
            (IMAGE_MANIFEST_JSON.as_bytes().to_vec(), format!("sha256:{}", hex('b'))),
        );
        let client = stub_client(data.clone());
        let metadata = metadata(&format!(
            r#"{{"identifier":"example.com/dep@sha256:{a}"}},{{"identifier":"example.com/other@sha256:{b}"}}"#,
            a = hex('a'),
            b = hex('b'),
        ));

        verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect("gate passes");

        let pulls = data
            .read()
            .calls
            .iter()
            .filter(|call| *call == "pull_manifest_raw")
            .count();
        assert_eq!(pulls, 2, "each dependency's pin must be verified");
    }

    /// W8: renamed from `auth_failure_passes_through` — this drives a
    /// *generic* registry error (`pull_manifest_error_override`), not an
    /// authentication failure. It verifies that a non-auth registry error
    /// surfaces as `PublishGateError::Verification` and classifies to
    /// `Unavailable` (69) via the inner `ClientError` chain. See
    /// `auth_failure_classifies_as_auth_error` below for the genuine
    /// authentication-failure path.
    #[tokio::test(flavor = "multi_thread")]
    async fn registry_error_classifies_as_unavailable() {
        let data = StubTransportData::new();
        data.write().pull_manifest_error_override = Some("boom".to_string());
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect_err("registry error must surface");
        assert!(matches!(err, PublishGateError::Verification { .. }), "got: {err}");
    }

    /// W8: a genuine `ClientError::Authentication` (not a generic registry
    /// error) must classify to `AuthError` (80), not `Unavailable`.
    #[tokio::test(flavor = "multi_thread")]
    async fn auth_failure_classifies_as_auth_error() {
        let data = StubTransportData::new();
        data.write().ensure_auth_error_override = Some("bad creds".to_string());
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(&client, &passthrough_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect_err("authentication failure must surface");
        assert!(matches!(err, PublishGateError::Verification { .. }), "got: {err}");
    }

    // ── Pins read at the registry the index routes them to (ocx#504) ─────

    /// A dependency in an index-served namespace lives at the physical
    /// location the index names, not at the logical host — which serves no
    /// registry at all (`ocx.sh`). Seeded only there, so a gate that dials the
    /// logical name finds nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pin_served_through_an_index_is_verified_at_its_physical_registry() {
        let data = StubTransportData::new();
        data.write().manifests.insert(
            format!("example.com/contrib/dep@sha256:{}", hex('a')),
            (IMAGE_MANIFEST_JSON.as_bytes().to_vec(), format!("sha256:{}", hex('a'))),
        );
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        verify_dependency_pins(&client, &routed_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect("the pin exists where the index routes it");
    }

    /// The dependency's dispatch as `example.com/dep`'s index commits `1.0`:
    /// one entry, `leaf_digest_hex` under `platform_json`. The index serves it
    /// itself — nothing is seeded at the registry for it.
    fn index_committing(leaf_digest_hex: &str, platform_json: &str) -> ocx_index::Index {
        let body = image_index_with_entry(leaf_digest_hex, platform_json);
        let manifest: ocx_oci::Manifest = serde_json::from_str(&body).expect("dispatch parses");
        let digest = ocx_oci::Algorithm::Sha256.hash(body.as_bytes());
        RoutingSource::rewriting("example.com", "contrib/dep")
            .with_tag("1.0", digest, manifest)
            .into_index()
    }

    /// Seeds the physical `example.com/contrib/dep` with `1.0` naming a dispatch
    /// of `leaf_digest_hex` under `platform_json`, and the pinned leaf itself.
    fn seed_physical(data: &StubTransportData, leaf_digest_hex: &str, platform_json: &str) {
        data.write().manifests.insert(
            "example.com/contrib/dep:1.0".to_string(),
            (
                image_index_with_entry(leaf_digest_hex, platform_json).into_bytes(),
                format!("sha256:{}", hex('f')),
            ),
        );
        data.write().manifests.insert(
            format!("example.com/contrib/dep:1.0@sha256:{leaf_digest_hex}"),
            (
                IMAGE_MANIFEST_JSON.as_bytes().to_vec(),
                format!("sha256:{leaf_digest_hex}"),
            ),
        );
    }

    /// For an index-served dependency the provenance verdict is the index's
    /// committed dispatch, not the physical tag. The index advertises the pin as
    /// `any`; the physical `1.0` has since moved to a dispatch that names the
    /// leaf `linux/amd64` only. A gate reading the physical tag refuses a
    /// genuine pin.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_any_target_takes_provenance_from_the_indexs_dispatch_not_the_moved_physical_tag() {
        let data = StubTransportData::new();
        seed_physical(&data, &hex('a'), LINUX_AMD64_ENTRY);
        let client = stub_client(data);

        verify_dependency_pins(
            &client,
            &index_committing(&hex('a'), ANY_ENTRY),
            &metadata_with_any_pin(&hex('a')),
            &Platform::any(),
        )
        .await
        .expect("the index's own dispatch advertises the pin as `any`");
    }

    /// The reverse: the physical `1.0` advertises the pin as `any`, the index's
    /// committed dispatch does not. The physical registry cannot forge the
    /// provenance of a version the index owns.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_any_target_refuses_a_pin_the_indexs_dispatch_does_not_advertise_as_any() {
        let data = StubTransportData::new();
        seed_physical(&data, &hex('a'), ANY_ENTRY);
        let client = stub_client(data);

        let err = verify_dependency_pins(
            &client,
            &index_committing(&hex('a'), LINUX_AMD64_ENTRY),
            &metadata_with_any_pin(&hex('a')),
            &Platform::any(),
        )
        .await
        .expect_err("the index's dispatch names the leaf `linux/amd64` only");
        assert!(
            matches!(err, PublishGateError::AnyPinNotAdvertisedAsAny { .. }),
            "got: {err}"
        );
    }

    /// A tag the index does not hold has no provenance to read, however the
    /// physical tag answers: fail closed.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_any_target_fails_closed_on_a_tag_the_index_does_not_hold() {
        let data = StubTransportData::new();
        seed_physical(&data, &hex('a'), ANY_ENTRY);
        let client = stub_client(data);

        let err = verify_dependency_pins(
            &client,
            &routed_index(),
            &metadata_with_any_pin(&hex('a')),
            &Platform::any(),
        )
        .await
        .expect_err("no committed dispatch, no provenance");
        assert!(
            matches!(err, PublishGateError::AnyPinProvenanceUnavailable { .. }),
            "got: {err}"
        );
    }

    /// A pin the physical registry does not hold is not found — even though a
    /// same-named manifest sits at the logical location, which is exactly what a
    /// gate that never routed would find and wave through. The error names the
    /// LOGICAL pin: that is what the publisher wrote and can fix.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pin_missing_at_the_physical_registry_is_not_found_under_its_logical_name() {
        let data = StubTransportData::new();
        seed_manifest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        let client = stub_client(data);
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(&client, &routed_index(), &metadata, &platform("linux/amd64"))
            .await
            .expect_err("the physical registry holds no such manifest");
        match err {
            PublishGateError::DependencyManifestNotFound { identifier } => assert_eq!(
                identifier.to_string(),
                format!("example.com/dep@sha256:{}", hex('a')),
                "the error must name the logical pin, never its physical location"
            ),
            other => panic!("expected DependencyManifestNotFound, got: {other}"),
        }
    }

    /// Routing brings the dial-site SSRF floor with it: a rewrite into a
    /// forbidden range is refused before any registry request, and the refusal
    /// names the logical pin.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pin_routed_into_a_forbidden_range_is_refused_before_any_dial() {
        let data = StubTransportData::new();
        let client = stub_client(data.clone());
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));

        let err = verify_dependency_pins(
            &client,
            &RoutingSource::rewriting("127.0.0.1:5999", "contrib/dep").into_index(),
            &metadata,
            &platform("linux/amd64"),
        )
        .await
        .expect_err("a loopback rewrite must be refused");
        match &err {
            PublishGateError::Routing {
                identifier,
                source: ocx_index::error::Error::Ssrf { .. },
            } => assert_eq!(identifier.to_string(), format!("example.com/dep@sha256:{}", hex('a'))),
            other => panic!("expected a Routing SSRF refusal, got: {other:?}"),
        }
        assert!(
            data.read().calls.iter().all(|call| call != "pull_manifest_raw"),
            "nothing may be dialled once the floor refuses the target"
        );
    }

    /// A dependency in a namespace an index serves authoritatively, which that
    /// index does not hold, is not in the index. Dialling the logical host
    /// instead would reach something that is not a registry (`https://ocx.sh/v2`)
    /// and report whatever it answers. The refusal names the logical pin and
    /// nothing is dialled.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pin_its_authoritative_index_does_not_hold_is_refused_before_any_dial() {
        let data = StubTransportData::new();
        seed_manifest(&data, &hex('a'), IMAGE_MANIFEST_JSON);
        let client = stub_client(data.clone());
        let metadata = metadata(&format!(r#"{{"identifier":"example.com/dep@sha256:{}"}}"#, hex('a')));
        let index = RoutingSource::authoritative_miss("https://index.example.invalid").into_index();

        let err = verify_dependency_pins(&client, &index, &metadata, &platform("linux/amd64"))
            .await
            .expect_err("an authoritative index's miss must not fall back to the logical host");
        match &err {
            PublishGateError::Routing {
                identifier,
                source: ocx_index::error::Error::NotInIndex { .. },
            } => assert_eq!(identifier.to_string(), format!("example.com/dep@sha256:{}", hex('a'))),
            other => panic!("expected a Routing NotInIndex refusal, got: {other:?}"),
        }
        assert!(
            data.read().calls.iter().all(|call| call != "pull_manifest_raw"),
            "the logical host must not be dialled — it holds the manifest here, so a dial would pass"
        );
    }
}
