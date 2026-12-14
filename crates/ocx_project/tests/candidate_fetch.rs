// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The candidate fetch of `resolve_lock` classifies a registry failure by cause.
//!
//! The fake answers the digest request and fails the manifest request with a
//! scripted error, which is the only way to reach the candidate fan-out.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use ocx_exit::{ClassifyErrorKind as _, ClassifyExitCode as _, ExitCode};
use ocx_index::{Index, IndexImpl, IndexOperation};
use ocx_oci::client::error::ClientError;
use ocx_oci::{Digest, Manifest, PackageRef, PinnedPackageRef};
use ocx_project::{Error, ProjectConfig, ProjectErrorKind, resolve::ResolveLockOptions, resolve::resolve_lock};

type Failure = Arc<dyn Fn() -> ClientError + Send + Sync>;

#[derive(Clone)]
struct FailingManifest {
    failure: Failure,
    digest_calls: Arc<AtomicUsize>,
    manifest_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl IndexImpl for FailingManifest {
    async fn list_repositories(&self, _: &str) -> ocx_index::error::Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn list_tags(&self, _: &PackageRef) -> ocx_index::error::Result<Option<Vec<String>>> {
        Ok(None)
    }
    async fn fetch_manifest(
        &self,
        _: &PackageRef,
        _: IndexOperation,
    ) -> ocx_index::error::Result<Option<(Digest, Manifest)>> {
        self.manifest_calls.fetch_add(1, Ordering::SeqCst);
        Err((self.failure)().into())
    }
    async fn fetch_manifest_digest(
        &self,
        _: &PackageRef,
        _: IndexOperation,
    ) -> ocx_index::error::Result<Option<Digest>> {
        self.digest_calls.fetch_add(1, Ordering::SeqCst);
        Ok(Some(Digest::Sha256("a".repeat(64))))
    }
    async fn fetch_blob(&self, _: &PinnedPackageRef) -> ocx_index::error::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn box_clone(&self) -> Box<dyn IndexImpl> {
        Box::new(self.clone())
    }
}

/// Run `resolve_lock` over a fake whose manifest request fails with `failure`; returns the error and the call counts.
async fn candidate_failure(failure: impl Fn() -> ClientError + Send + Sync + 'static) -> (Error, usize, usize) {
    let config = ProjectConfig::from_toml_str("[tools]\ncmake = \"registry.test/cmake:3.28\"\n").expect("valid config");
    let fake = FailingManifest {
        failure: Arc::new(failure),
        digest_calls: Arc::default(),
        manifest_calls: Arc::default(),
    };
    let (digests, manifests) = (fake.digest_calls.clone(), fake.manifest_calls.clone());
    let options = ResolveLockOptions {
        per_tool_timeout: Duration::from_secs(2),
        retry_attempts: 2,
        initial_backoff: Duration::from_millis(1),
    };
    let err = resolve_lock(&config, &Index::from_impl(fake), &[], options)
        .await
        .expect_err("a failing candidate fetch must surface as an error");
    (err, digests.load(Ordering::SeqCst), manifests.load(Ordering::SeqCst))
}

fn io(msg: &str) -> Box<dyn std::error::Error + Send + Sync> {
    Box::new(std::io::Error::other(msg.to_owned()))
}

/// The exit code and `error.detail` slug the project error classifies to.
fn verdict(err: &Error) -> (Option<ExitCode>, &'static str) {
    let Error::Project(pe) = err else {
        panic!("not a project error: {err:?}")
    };
    (pe.kind.classify(), pe.kind.kind_detail().fallback_entry().slug)
}

/// The digest request succeeded once and the manifest request was asked once, with no retry.
fn assert_one_call_each(digests: usize, manifests: usize) {
    assert_eq!((digests, manifests), (1, 1), "digest and manifest calls, no retry");
}

#[tokio::test]
async fn resolve_lock_candidate_proxy_refusal_is_a_proxy_auth_failure() {
    let (err, d, m) = candidate_failure(|| ClientError::ProxyAuthRefused(io("407"))).await;
    assert!(
        matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::ProxyAuthFailure { .. })),
        "got {err:?}"
    );
    assert_eq!(
        verdict(&err),
        (Some(ExitCode::AuthError), "registry_proxy_auth_failed"),
        "got {err:?}"
    );
    assert_one_call_each(d, m);
}

#[tokio::test]
async fn resolve_lock_candidate_auth_failure_is_an_auth_failure() {
    let (err, d, m) = candidate_failure(|| ClientError::Authentication(io("401"))).await;
    assert!(
        matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::AuthFailure { .. })),
        "got {err:?}"
    );
    assert_eq!(
        verdict(&err),
        (Some(ExitCode::AuthError), "registry_auth_failed"),
        "got {err:?}"
    );
    assert_one_call_each(d, m);
}

#[tokio::test]
async fn resolve_lock_candidate_transient_fault_stays_registry_unreachable() {
    let (err, d, m) = candidate_failure(|| ClientError::RegistryTransient(io("503"))).await;
    assert!(
        matches!(&err, Error::Project(pe) if matches!(&pe.kind,
            ProjectErrorKind::RegistryUnreachable { source, .. }
                if matches!(source.downcast_ref::<ClientError>(), Some(ClientError::RegistryTransient(_))))),
        "got {err:?}"
    );
    assert_one_call_each(d, m);
}

#[tokio::test]
async fn resolve_lock_candidate_other_fault_stays_registry_unreachable() {
    let (err, d, m) = candidate_failure(|| ClientError::InvalidManifest("bad".to_owned())).await;
    assert!(
        matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::RegistryUnreachable { .. })),
        "got {err:?}"
    );
    assert_one_call_each(d, m);
}

/// A missing manifest after the digest request succeeded is a race, not a missing tag, so it exits 69 and never 79.
#[tokio::test]
async fn resolve_lock_candidate_not_found_stays_registry_unreachable() {
    let (err, d, m) = candidate_failure(|| ClientError::ManifestNotFound("gone".to_owned())).await;
    assert!(
        matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::RegistryUnreachable { .. })),
        "got {err:?}"
    );
    assert_eq!(
        verdict(&err),
        (Some(ExitCode::Unavailable), "registry_unreachable"),
        "got {err:?}"
    );
    assert_one_call_each(d, m);
}
