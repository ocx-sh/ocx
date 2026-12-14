// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Report type for `ocx index sign`.

use ocx_console::{Cell, DataInterface};
use ocx_util::fs::path::AbsolutePath;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// What `ocx index sign` wrote.
#[derive(Serialize, schemars::JsonSchema)]
pub struct IndexSignReport {
    /// The catalog file that was rewritten with its new `expires_at`.
    pub catalog_path: AbsolutePath,
    /// The detached signature file beside it.
    pub signature_path: AbsolutePath,
    /// Digest of the catalog bytes the signature covers.
    pub catalog_digest: ocx_oci::Digest,
    /// When the catalog stops being trusted.
    pub expires_at: ocx_util::time::Timestamp,
    /// Signing mechanism used: `"keyless-fulcio"`, or the key backend's own slug under a key.
    pub signer: String,
    /// Certificate SAN (identity) embedded in the Fulcio cert. Absent under a key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_identity: Option<String>,
    /// Certificate OIDC issuer URL embedded in the Fulcio cert. Absent under a key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_oidc_issuer: Option<String>,
    /// Which key model produced this signature.
    pub key_backend: ocx_trust::key_ref::KeyBackendKind,
    /// The signing key's cosign hint, in key mode only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key_hint: Option<String>,
    /// The Rekor transparency log index; absent when no upload happened.
    #[serde(rename = "transparency_log_index")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tlog_index: Option<u64>,
}

impl Printable for IndexSignReport {
    const SCHEMA_VERSION: u32 = 1;
    const ROOT: &'static str = "IndexSignReport";

    fn print_plain(&self, printer: &DataInterface) {
        // `print_table` takes column-major rows: one vector per column.
        let path = |path: &AbsolutePath| Cell::from(sanitize_for_terminal(&path.as_path().display().to_string()));
        printer.print_table(
            &["Item".into(), "Value".into()],
            &[
                vec![Cell::from("catalog"), Cell::from("signature"), Cell::from("expires")],
                vec![
                    path(&self.catalog_path),
                    path(&self.signature_path),
                    Cell::from(self.expires_at.to_string()),
                ],
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_index_is_named_transparency_log_index() {
        let report = IndexSignReport {
            catalog_path: AbsolutePath::new(std::env::temp_dir()).expect("absolute temp dir"),
            signature_path: AbsolutePath::new(std::env::temp_dir()).expect("absolute temp dir"),
            catalog_digest: ocx_oci::Digest::Sha256("a".repeat(64)),
            expires_at: "2030-01-01T00:00:00Z".parse().expect("timestamp"),
            signer: "keyless-fulcio".into(),
            certificate_identity: None,
            certificate_oidc_issuer: None,
            key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
            public_key_hint: None,
            tlog_index: Some(7),
        };
        let json = serde_json::to_value(report).expect("serialize");
        assert_eq!(json["transparency_log_index"], 7);
        assert!(json.get("tlog_index").is_none(), "the old key is gone: {json}");
    }
}
