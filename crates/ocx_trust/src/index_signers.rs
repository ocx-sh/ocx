// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The signers a client trusts for a registry's index catalog without being told, in the `publishers` vocabulary.

/// The one signer the built-in `ocx.sh` list holds: the workflow that renders and deploys the index.
struct BuiltInIndexSigner {
    identity: &'static str,
    issuer: &'static str,
    /// Fulcio certificate claims, as `(claim name, expected value)`.
    claims: &'static [(&'static str, &'static str)],
}

/// The registry the built-in signer list applies to.
pub const OCX_SH_REGISTRY: &str = "ocx.sh";

/// The built-in `ocx.sh` signer. It names no Sigstore instance, so the public one verifies it.
const OCX_SH_INDEX_SIGNER: BuiltInIndexSigner = BuiltInIndexSigner {
    identity: "https://github.com/ocx-sh/index/.github/workflows/render-deploy.yml@refs/heads/main",
    issuer: "https://token.actions.githubusercontent.com",
    claims: &[
        ("source_repository_identifier", "1297393033"),
        ("source_repository_owner_identifier", "263156444"),
    ],
};

/// The built-in signer list of `registry`, as the JSON array [`crate::parse_publishers`] reads, or `None` when
/// the registry has no built-in list.
pub fn built_in_index_publishers(registry: &str) -> Option<serde_json::Value> {
    if registry != OCX_SH_REGISTRY {
        return None;
    }
    let claims: serde_json::Map<String, serde_json::Value> = OCX_SH_INDEX_SIGNER
        .claims
        .iter()
        .map(|(name, value)| ((*name).to_owned(), serde_json::Value::String((*value).to_owned())))
        .collect();
    Some(serde_json::json!([{
        "kind": "keyless",
        "identity": OCX_SH_INDEX_SIGNER.identity,
        "oidc_issuer": OCX_SH_INDEX_SIGNER.issuer,
        "claims": claims,
    }]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PolicyBackend, PublisherEntry, SigstoreAuthority, parse_publishers};

    #[test]
    fn built_in_signer_pins_the_render_deploy_workflow() {
        assert_eq!(
            OCX_SH_INDEX_SIGNER.identity,
            "https://github.com/ocx-sh/index/.github/workflows/render-deploy.yml@refs/heads/main"
        );
        assert_eq!(
            OCX_SH_INDEX_SIGNER.issuer,
            "https://token.actions.githubusercontent.com"
        );
        assert_eq!(
            OCX_SH_INDEX_SIGNER.claims,
            &[
                ("source_repository_identifier", "1297393033"),
                ("source_repository_owner_identifier", "263156444"),
            ]
        );
    }

    /// The constant compiles to exactly one keyless entry on the public instance, carrying both claims.
    #[test]
    fn built_in_signer_compiles_to_one_public_keyless_entry_with_both_claims() {
        let list = built_in_index_publishers(OCX_SH_REGISTRY).expect("ocx.sh has a list");
        let policy = parse_publishers(&list).compile().expect("the list compiles");
        let [PolicyBackend::Keyless(keyless)] = policy.backends.as_slice() else {
            panic!("one keyless entry expected");
        };
        assert_eq!(keyless.instance, SigstoreAuthority::public());
        assert_eq!(keyless.claims.len(), 2);
    }

    #[test]
    fn built_in_index_publishers_exist_for_ocx_sh_only() {
        let list = built_in_index_publishers("ocx.sh").expect("ocx.sh has a list");
        let set = parse_publishers(&list);
        assert!(matches!(set.entries.as_slice(), [PublisherEntry::Usable(_)]));
        assert!(built_in_index_publishers("example.com").is_none());
    }
}
