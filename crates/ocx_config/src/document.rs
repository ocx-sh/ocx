// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The second-generation config document header and the version gate it is held to.
//!
//! The loader asks an injected [`RequiresGate`] about every stored document, because the version
//! comparison needs `ocx_script::VersionSpec`, a crate `ocx_config` must not depend on.

use crate::Config;

/// The `requires` table of a document header, read by a raw pre-pass so a key this binary
/// does not know is still seen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Requires {
    /// The `ocx` version requirement text, as written.
    pub ocx: Option<String>,
    /// Every other key under `requires`, in document order. Any entry makes the gate refuse.
    pub unknown_keys: Vec<String>,
}

/// Why a [`RequiresGate`] refused a document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GateRefusal {
    /// The running binary does not satisfy `requires.ocx`.
    #[error("requires ocx {requirement}, this is ocx {running}")]
    Unmet { requirement: String, running: String },
    /// `requires` names a key this binary does not know; an older binary never applies it.
    #[error("requires names the unknown key `{key}`")]
    UnknownKey { key: String },
    /// `requires.ocx` is not a valid version requirement.
    #[error("requires.ocx `{requirement}` is not a valid version requirement")]
    InvalidRequirement { requirement: String },
    /// The running version does not parse, so no requirement can be checked (fail closed).
    #[error("the running ocx version `{running}` cannot be compared")]
    UnparseableRunningVersion { running: String },
}

/// Decides whether the running binary may apply a document.
pub trait RequiresGate {
    /// `Ok` when the running binary satisfies `requires`; unknown keys always refuse.
    fn check(&self, requires: &Requires) -> Result<(), GateRefusal>;
}

/// A parsed `config.v2` document: the frozen header keys, then today's typed [`Config`].
#[derive(Debug, Clone)]
pub struct ConfigDocument {
    pub header: DocumentHeader,
    pub config: Config,
    /// The document's table as written, before the chain strips: a caller that must see a key the typed parse drops
    /// reads it here instead of parsing the bytes again. Kept for [`DocumentOrigin::Chain`] only; empty otherwise,
    /// which is why it is crate-private: no outside reader can tell an empty table from a missing one.
    pub(crate) raw: toml::Table,
}

/// The keys read by a raw pre-pass, so a document this binary only half understands still shows them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentHeader {
    pub requires: Option<Requires>,
    /// Bases in order; one entry per repository.
    pub extends: Vec<String>,
    /// `[[successor]]` sources in order, at most eight kept.
    pub successors: Vec<String>,
}

/// Where a document's bytes came from; decides whether the header keys apply at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentOrigin {
    /// A layer of a stored or fetched `config.v2` chain.
    Chain,
    /// A legacy package payload: header keys are ignored silently.
    LegacyPayload,
    /// A local `config.toml` tier: header keys are ignored silently.
    LocalTier,
}

/// Why a document is refused before it reaches the gate or the merge.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
#[non_exhaustive]
#[exit(
    DataError,
    slug = "config_document_invalid",
    summary = "A config document is not valid TOML or breaks the document rules; fix the document and retry"
)]
pub enum ConfigDocumentError {
    /// The bytes are not UTF-8.
    #[error("config document is not UTF-8")]
    NotUtf8,

    /// The bytes are UTF-8 but not a TOML table.
    #[error("config document is not valid TOML")]
    Parse(#[source] Box<crate::error::ParseFailure>),

    /// A header key has the wrong type (`requires` not a table, `extends` not an array of strings, ...).
    #[error("config document key `{key}` must be {expected}")]
    HeaderType { key: &'static str, expected: &'static str },

    /// One `extends` list names one repository twice.
    #[error("config document extends the repository `{repository}` more than once")]
    DuplicateExtends { repository: String },

    /// The document exceeds the 64 KiB cap (ADR § 13.2).
    #[error("config document is {size} bytes, over the {max} byte cap")]
    TooLarge { size: usize, max: usize },

    /// A `config.v2` document carries a version 1 `[patches]` key (`registry`, `path`, `required`).
    #[error("config document sets the version 1 patch key `patches.{key}`")]
    LegacyPatchKey { key: &'static str },
}

/// Largest accepted config document (ADR § 13.2).
pub const MAX_DOCUMENT_BYTES: usize = 64 * 1024;
/// Successor entries a reader keeps (ADR § 7.2.2).
pub const MAX_SUCCESSORS: usize = 8;

/// Parses `bytes` into a table once, under the size and UTF-8 guards; the pieces below read from it.
///
/// # Errors
///
/// [`ConfigDocumentError`] for oversized, non-UTF-8 or non-TOML bytes.
pub fn read_table(bytes: &[u8]) -> Result<toml::Table, ConfigDocumentError> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(ConfigDocumentError::TooLarge {
            size: bytes.len(),
            max: MAX_DOCUMENT_BYTES,
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ConfigDocumentError::NotUtf8)?;
    text.parse::<toml::Table>()
        .map_err(|e| ConfigDocumentError::Parse(Box::new(crate::error::ParseFailure::new(&e, text))))
}

/// Reads the frozen header keys without the typed parse, so a document the typed parse refuses
/// still shows its `requires` to the gate. Non-chain origins ignore the keys silently.
///
/// # Errors
///
/// [`ConfigDocumentError`] for oversized, non-UTF-8 or non-TOML bytes and for mistyped header keys.
pub fn read_header(bytes: &[u8], origin: DocumentOrigin) -> Result<DocumentHeader, ConfigDocumentError> {
    header_of(&read_table(bytes)?, origin)
}

/// [`read_header`] over a table [`read_table`] already parsed.
///
/// # Errors
///
/// [`ConfigDocumentError`] for mistyped header keys.
pub fn header_of(table: &toml::Table, origin: DocumentOrigin) -> Result<DocumentHeader, ConfigDocumentError> {
    if origin != DocumentOrigin::Chain {
        return Ok(DocumentHeader::default());
    }
    let mut header = DocumentHeader::default();

    if let Some(value) = table.get("requires") {
        let requires = value.as_table().ok_or(ConfigDocumentError::HeaderType {
            key: "requires",
            expected: "a table",
        })?;
        let ocx = match requires.get("ocx") {
            None => None,
            Some(toml::Value::String(text)) => Some(text.clone()),
            Some(_) => {
                return Err(ConfigDocumentError::HeaderType {
                    key: "requires.ocx",
                    expected: "a string",
                });
            }
        };
        let unknown_keys = requires.keys().filter(|key| *key != "ocx").cloned().collect();
        header.requires = Some(Requires { ocx, unknown_keys });
    }

    if let Some(value) = table.get("extends") {
        let wrong = || ConfigDocumentError::HeaderType {
            key: "extends",
            expected: "an array of reference strings",
        };
        let mut seen = std::collections::HashSet::new();
        for entry in value.as_array().ok_or_else(wrong)? {
            let reference = entry.as_str().ok_or_else(wrong)?;
            let repository = ocx_oci::OciIdentifier::parse_target(reference, "")
                .map(|id| match id.registry() {
                    "" => id.repository().to_owned(),
                    registry => format!("{registry}/{}", id.repository()),
                })
                .map_err(|_| wrong())?;
            if !seen.insert(repository.clone()) {
                return Err(ConfigDocumentError::DuplicateExtends { repository });
            }
            header.extends.push(reference.to_owned());
        }
    }

    if let Some(value) = table.get("successor") {
        let wrong = || ConfigDocumentError::HeaderType {
            key: "successor",
            expected: "an array of tables",
        };
        let entries = value.as_array().ok_or_else(wrong)?;
        if entries.len() > MAX_SUCCESSORS {
            ocx_util::diagnostic_warn!(
                "config document names {} successors; only the first {MAX_SUCCESSORS} are read",
                entries.len()
            );
        }
        for entry in entries.iter().take(MAX_SUCCESSORS) {
            let source = entry
                .as_table()
                .ok_or_else(wrong)?
                .get("source")
                .and_then(toml::Value::as_str);
            // An entry without a usable `source` is an unknown shape; entries are forward-compatible.
            if let Some(source) = source {
                header.successors.push(source.to_owned());
            }
        }
    }
    Ok(header)
}

/// Raw pre-pass for the frozen keys, then the typed [`Config`] parse with today's guards.
///
/// A chain document has `[managed]` stripped with a warning, `[update]` stripped silently and the
/// version 1 `patches.{registry,path,required}` keys ignored (ADR § 7.2.2).
///
/// # Errors
///
/// [`ConfigDocumentError`] for oversized, non-UTF-8 or non-TOML bytes and for header keys of the wrong type.
pub fn parse_config_document(bytes: &[u8], origin: DocumentOrigin) -> Result<ConfigDocument, ConfigDocumentError> {
    document_of(read_table(bytes)?, origin)
}

/// [`parse_config_document`] over a table [`read_table`] already parsed.
///
/// # Errors
///
/// [`ConfigDocumentError`] for header keys of the wrong type.
pub fn document_of(raw: toml::Table, origin: DocumentOrigin) -> Result<ConfigDocument, ConfigDocumentError> {
    let header = header_of(&raw, origin)?;
    let (mut table, raw) = if origin == DocumentOrigin::Chain {
        (raw.clone(), raw)
    } else {
        (raw, toml::Table::new())
    };
    if origin == DocumentOrigin::Chain {
        if table.remove("managed").is_some() {
            ocx_util::diagnostic_warn!("config document contained a [managed] section; ignored");
        }
        table.remove("update");
        if let Some(patches) = table.get_mut("patches").and_then(toml::Value::as_table_mut) {
            for key in ["registry", "path", "required"] {
                if patches.remove(key).is_some() {
                    log::debug!("config document set the version 1 key `patches.{key}`; ignored");
                }
            }
        }
    }
    let config = toml::Value::Table(table).try_into::<Config>().map_err(|e| {
        // The table has no source text left to point into, so no position is kept.
        ConfigDocumentError::Parse(Box::new(crate::error::ParseFailure::new(&e, "")))
    })?;
    Ok(ConfigDocument { header, config, raw })
}

#[cfg(test)]
mod tests {
    use ocx_exit::{ClassifyErrorKind, ClassifyExitCode, ExitCode};

    use super::*;

    fn valid_fixture() -> String {
        let path = ocx_test_support::data::data_dir().join("patch_config_v2/config/valid.toml");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    #[test]
    fn a_non_chain_document_keeps_no_raw_table() {
        let text = b"[registries.\"r\"]\nsignatures = \"required\"\n";
        for origin in [DocumentOrigin::LocalTier, DocumentOrigin::LegacyPayload] {
            let document = parse_config_document(text, origin).unwrap();
            assert!(document.raw.is_empty(), "{origin:?} must not pay for a raw copy");
            assert!(
                document.config.registries.is_some(),
                "{origin:?} still parses the config"
            );
        }
    }

    #[test]
    fn a_chain_document_keeps_the_table_as_written() {
        let document = parse_config_document(b"[managed]\nx = 1\n[update]\ny = 2\n", DocumentOrigin::Chain).unwrap();
        assert!(document.raw.contains_key("managed") && document.raw.contains_key("update"));
    }

    #[test]
    fn config_document_example_parses_as_toml_value() {
        let text = valid_fixture();
        let value: toml::Value = toml::from_str(&text).expect("ADR § 7.2.1 example is TOML");
        let table = value.as_table().expect("a table");
        for key in [
            "requires",
            "extends",
            "successor",
            "facts",
            "patches",
            "registries",
            "trust",
            "mirrors",
        ] {
            assert!(table.contains_key(key), "example lacks `{key}`");
        }
    }

    #[test]
    fn config_document_example_parses_as_typed_config() {
        let config: Config = toml::from_str(&valid_fixture()).expect("the typed parse ignores header keys");
        let patches = config.patches.expect("[patches]");
        assert_eq!(patches.sources, ["registry.corp/ocx/patches/payments:1"]);
        let facts = config.facts.expect("[facts]");
        assert_eq!(facts.0.get("site").map(String::as_str), Some("ber"));
    }

    #[test]
    fn config_document_error_is_config_document_invalid() {
        let error = ConfigDocumentError::NotUtf8;
        assert_eq!(error.classify(), Some(ExitCode::DataError));
        let ocx_exit::Detail::Fixed(entry) = error.kind_detail() else {
            panic!("must name its own slug");
        };
        assert_eq!(entry.slug, "config_document_invalid");
    }

    fn refused(name: &str) -> Vec<u8> {
        let path = ocx_test_support::data::data_dir()
            .join("patch_config_v2/config/refused")
            .join(name);
        std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
    }

    fn chain(bytes: &[u8]) -> Result<ConfigDocument, ConfigDocumentError> {
        parse_config_document(bytes, DocumentOrigin::Chain)
    }

    #[test]
    fn valid_fixture_header_is_read() {
        let doc = chain(valid_fixture().as_bytes()).unwrap();
        let requires = doc.header.requires.unwrap();
        assert_eq!(requires.ocx.as_deref(), Some(">=0.7.0"));
        assert!(requires.unknown_keys.is_empty());
        assert_eq!(doc.header.extends.len(), 2);
        assert_eq!(doc.header.successors, ["registry.corp/ocx/config-v3/leaf-ber:1"]);
        assert!(doc.config.facts.is_some());
    }

    #[test]
    fn header_prepass_reads_requires_when_rest_fails_typed_parse() {
        let text = b"requires = { ocx = \">=9\" }\nmirrors = 3\n";
        assert!(matches!(chain(text), Err(ConfigDocumentError::Parse(_))));
        let header = read_header(text, DocumentOrigin::Chain).unwrap();
        assert_eq!(header.requires.unwrap().ocx.as_deref(), Some(">=9"));
    }

    #[test]
    fn requires_unknown_key_fails_gate() {
        let doc = chain(&refused("requires_unknown_key.toml")).unwrap();
        assert_eq!(doc.header.requires.unwrap().unknown_keys, ["registry"]);
    }

    #[test]
    fn requires_absent_passes() {
        let doc = chain(b"[facts]\nsite = \"ber\"\n").unwrap();
        assert_eq!(doc.header, DocumentHeader::default());
    }

    #[test]
    fn requires_non_table_refused() {
        assert!(matches!(
            chain(&refused("requires_not_table.toml")),
            Err(ConfigDocumentError::HeaderType { key: "requires", .. })
        ));
    }

    #[test]
    fn extends_non_array_refused() {
        assert!(matches!(
            chain(&refused("extends_not_array.toml")),
            Err(ConfigDocumentError::HeaderType { key: "extends", .. })
        ));
    }

    #[test]
    fn extends_duplicate_registryless_repository_names_no_leading_slash() {
        let bytes = b"extends = [\"a/b:1\", \"a/b:2\"]\n";
        let Err(ConfigDocumentError::DuplicateExtends { repository }) = chain(bytes) else {
            panic!("expected DuplicateExtends");
        };
        assert_eq!(repository, "a/b");
    }

    #[test]
    fn extends_duplicate_repository_refused() {
        let Err(ConfigDocumentError::DuplicateExtends { repository }) =
            chain(&refused("extends_repository_twice.toml"))
        else {
            panic!("expected DuplicateExtends");
        };
        assert_eq!(repository, "registry.corp/ocx/config-v2/org");
    }

    #[test]
    fn legacy_payload_ignores_extends_requires_facts_sources_silently() {
        // Even malformed header keys are ignored: a legacy payload never reads them.
        for bytes in [
            valid_fixture().into_bytes(),
            refused("extends_not_array.toml"),
            refused("requires_not_table.toml"),
            refused("extends_repository_twice.toml"),
        ] {
            let doc = parse_config_document(&bytes, DocumentOrigin::LegacyPayload);
            if let Ok(doc) = doc {
                assert_eq!(doc.header, DocumentHeader::default());
            }
        }
        let doc = parse_config_document(valid_fixture().as_bytes(), DocumentOrigin::LegacyPayload).unwrap();
        assert_eq!(doc.header, DocumentHeader::default());
        // `[facts]` and `patches.sources` are ordinary typed keys and still parse.
        assert!(doc.config.facts.is_some());
        assert_eq!(doc.config.patches.unwrap().sources.len(), 1);
    }

    #[test]
    fn local_config_header_keys_ignored_silently_and_listed_by_config_test() {
        // Listing is `ocx config test`'s job; here the local tier yields an empty header.
        let doc = parse_config_document(&refused("extends_repository_twice.toml"), DocumentOrigin::LocalTier).unwrap();
        assert_eq!(doc.header, DocumentHeader::default());
    }

    #[test]
    fn config_v2_legacy_patches_keys_ignored_at_load() {
        let doc = chain(&refused("v1_patches_keys.toml")).unwrap();
        let patches = doc.config.patches.unwrap();
        assert!(patches.registry.is_none() && patches.path.is_none() && patches.required.is_none());
    }

    #[test]
    fn managed_and_update_sections_stripped_per_document() {
        let text = b"[managed]\nsource = \"registry.corp/x/y:1\"\n[update]\nbinary = \"auto\"\n";
        let doc = chain(text).unwrap();
        assert!(doc.config.managed.is_none());
        assert!(doc.config.update.is_none());
    }

    #[test]
    fn successor_more_than_eight_truncated_with_warning_on_read() {
        let doc = chain(&refused("successor_more_than_eight.toml")).unwrap();
        assert_eq!(doc.header.successors.len(), MAX_SUCCESSORS);
        assert_eq!(doc.header.successors[0], "registry.corp/ocx/config-v3/leaf-0:1");
    }

    #[test]
    fn config_document_over_64_kib_refused() {
        let mut big = b"# ".to_vec();
        big.resize(MAX_DOCUMENT_BYTES + 1, b'x');
        assert!(matches!(chain(&big), Err(ConfigDocumentError::TooLarge { .. })));
        let mut ok = b"# ".to_vec();
        ok.resize(MAX_DOCUMENT_BYTES, b'x');
        assert!(chain(&ok).is_ok());
    }

    #[test]
    fn not_utf8_and_not_toml_refused() {
        assert!(matches!(
            chain(&refused("not_utf8.toml")),
            Err(ConfigDocumentError::NotUtf8)
        ));
        assert!(matches!(
            chain(&refused("not_toml.toml")),
            Err(ConfigDocumentError::Parse(_))
        ));
    }
}
