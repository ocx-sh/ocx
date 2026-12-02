// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! A satellite links only ecosystem crates; building a verify context and starting a run must need nothing else.

use ocx_oci::PackageRef;
use ocx_oci::client::{Client, ClientBuilder};
use ocx_oci::resolve_target::ResolvedSubject;
use ocx_oci::ssrf::{DialPolicy, ProxyRules};
use ocx_sign::sign::SigningStatePaths;
use ocx_sign::verify::{
    Transparency, TrustRoot, VerificationMode, VerifyContentMode, VerifyContext, VerifyErrorKind, VerifyPipeline,
};
use ocx_trust::{CompiledPolicy, parse_publishers};
use url::Url;

async fn verify_one_subject(
    client: &Client,
    package: &PackageRef,
    policies: &[CompiledPolicy],
    content: VerifyContentMode,
) -> bool {
    let rules = ProxyRules::from_system();
    let trust_root = TrustRoot::from_material(Vec::new(), Default::default(), Default::default());
    let rekor_url = Url::parse("https://rekor.sigstore.dev").expect("literal url");
    let context = VerifyContext {
        identifier: package,
        platform: None,
        policies,
        no_cache: false,
        dial: DialPolicy {
            insecure_hosts: &[],
            trusted_hosts: &[],
            rules: &rules,
        },
        resolve: Box::new(|_, _| Box::pin(async { Err::<ResolvedSubject, _>(VerifyErrorKind::NoSignaturesFound) })),
        trust_root: &trust_root,
        rekor_url: &rekor_url,
        state: SigningStatePaths::new("/nonexistent"),
        offline: true,
        content,
        verification: VerificationMode::Demand,
        signature_format: None,
        allow_unlogged_signature: false,
        report_all: false,
        transparency: Transparency::Verify,
    };
    VerifyPipeline::run(client, context).await.is_ok()
}

#[tokio::test]
async fn external_consumer_reaches_the_verify_pipeline() {
    let publishers = parse_publishers(&serde_json::json!([]));
    let _ = publishers.compile();
    let package = PackageRef::parse("example.com/pkg:1").expect("valid reference");
    let client = ClientBuilder::new().build();
    // The resolver refuses, so the run ends without touching a registry.
    assert!(!verify_one_subject(&client, &package, &[], VerifyContentMode::Signature).await);
}
