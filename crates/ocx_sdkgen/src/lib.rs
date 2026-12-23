// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The machine-interface contract as data: the representation subset every published document must stay inside,
//! the lint that holds `reports`, `errors` and `cli.json` to it, the differ that compares them with the last
//! release, and the generator that turns them into SDK sources.
//!
//! Operates on the documents as JSON only; it links no `ocx_*` crate.

use std::path::Path;

use serde_json::Value;
use shape::GeneratedFile;

/// An id enum whose variant name is its published id: `ALL`, `id()`, `title()`, ordering by id and a `Deserialize`
/// that refuses an id outside the set, so an unknown id in a TOML table fails at parse.
macro_rules! id_enum {
    ($(#[$meta:meta])* $name:ident, $noun:literal, { $($variant:ident $title:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $(#[doc = $title] $variant,)+
        }

        impl $name {
            /// Every id, in declaration order.
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            /// The published id, the variant name.
            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }

            /// The one-line title.
            pub const fn title(self) -> &'static str {
                match self {
                    $(Self::$variant => $title,)+
                }
            }

            /// The id's variant, `None` outside the set.
            pub fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|item| item.id() == id)
            }
        }

        // Ordered by id, the order findings were sorted in while they held the id string.
        impl PartialOrd for $name {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for $name {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                self.id().cmp(other.id())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.id())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let id = String::deserialize(deserializer)?;
                Self::from_id(&id).ok_or_else(|| serde::de::Error::custom(format!("unknown {} `{id}`", $noun)))
            }
        }
    };
}

pub mod command_traits;
pub mod compat;
pub mod ir;
pub mod java;
pub mod lint;
pub mod python;
pub mod rust;
pub mod shape;
pub mod subset;
pub mod versions;

/// The three gated documents, parsed: what the differ compares and the generator reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Documents {
    /// `reports.json`, the `--format json` report contract.
    pub reports: Value,
    /// `errors.json`, the error document with the exit-code and slug registries.
    pub errors: Value,
    /// `cli.json`, the command grammar with its output modes, env manifest and retired names.
    pub cli: Value,
    /// `vendor-manifest.json`; `None` while the baseline predates it, which the gate reads as all additions.
    pub vendor_manifest: Option<Value>,
}

impl Documents {
    /// Parses the three documents from their JSON text.
    ///
    /// # Errors
    ///
    /// A document that is not JSON.
    pub fn parse(reports: &str, errors: &str, cli: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            reports: serde_json::from_str(reports)?,
            errors: serde_json::from_str(errors)?,
            cli: serde_json::from_str(cli)?,
            vendor_manifest: None,
        })
    }

    /// Reads `reports.json`, `errors.json` and `cli.json` from `directory`, and `vendor-manifest.json` when it is there.
    ///
    /// # Errors
    ///
    /// A file that cannot be read or is not JSON; the message names it.
    pub fn read_dir(directory: &Path) -> Result<Self, ReadError> {
        let read = |name: &str| -> Result<Value, ReadError> {
            let path = directory.join(name);
            let text = std::fs::read_to_string(&path).map_err(|source| ReadError::Io {
                path: path.clone(),
                source,
            })?;
            serde_json::from_str(&text).map_err(|source| ReadError::Json { path, source })
        };
        Ok(Self {
            reports: read("reports.json")?,
            errors: read("errors.json")?,
            cli: read("cli.json")?,
            vendor_manifest: directory
                .join("vendor-manifest.json")
                .exists()
                .then(|| read("vendor-manifest.json"))
                .transpose()?,
        })
    }
}

/// Why a document directory cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("cannot read {path}: {source}", path = path.display())]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not JSON: {source}", path = path.display())]
    Json {
        path: std::path::PathBuf,
        source: serde_json::Error,
    },
}

/// The language of a generated SDK, or the contract itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Lang {
    /// Rust SDK sources
    Rust,
    /// Python SDK sources
    Python,
    /// Java SDK sources
    Java,
    /// The contract itself: `reports.json`, `errors.json` and `cli.json` (the layout of `cli.json` is experimental)
    Json,
}

/// Why an SDK could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error(transparent)]
    Ir(#[from] ir::IrError),
    #[error(transparent)]
    Names(#[from] python::NameError),
    /// The Java backend refused the contract: a name collision, an exceeded budget or a missing template type.
    #[error("cannot generate the SDK: {reason}")]
    Backend { reason: String },
    #[error("cannot write {path}: {source}", path = path.display())]
    Write {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

/// Writes the SDK for `documents` into `out`, creating it; a file the generator no longer emits is left alone.
///
/// # Errors
///
/// Documents outside the representation subset, or a directory or file that cannot be written.
pub fn generate_sdk(lang: Lang, documents: &Documents, out: &Path) -> Result<(), GenerateError> {
    let ir = ir::load(documents)?;
    let files = match lang {
        Lang::Rust => rust::generate(&ir),
        Lang::Python => {
            python::check(&ir)?;
            python::generate(&ir)
        }
        Lang::Java => java::generate(&ir).map_err(|reason| GenerateError::Backend { reason })?,
        Lang::Json => contract_files(documents),
    };
    write_files(out, &files)
}

/// The three documents under the names [`Documents::read_dir`] reads, in the bytes the schema generator commits.
fn contract_files(documents: &Documents) -> Vec<GeneratedFile> {
    [
        ("reports.json", &documents.reports),
        ("errors.json", &documents.errors),
        ("cli.json", &documents.cli),
    ]
    .map(|(name, document)| GeneratedFile {
        path: name.into(),
        contents: format!("{document:#}\n"),
    })
    .into()
}

/// Writes every file under `out`, creating `out` and each file's parent directory; a file not in `files` is left alone.
fn write_files(out: &Path, files: &[GeneratedFile]) -> Result<(), GenerateError> {
    let failed = |path: &Path, source| GenerateError::Write {
        path: path.to_owned(),
        source,
    };
    std::fs::create_dir_all(out).map_err(|source| failed(out, source))?;
    for file in files {
        let path = out.join(&file.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| failed(parent, source))?;
        }
        std::fs::write(&path, &file.contents).map_err(|source| failed(&path, source))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Every file under `directory`, as `/`-joined paths relative to it, so Windows and Unix agree.
    fn names(directory: &Path) -> BTreeSet<String> {
        fn walk(root: &Path, directory: &Path, found: &mut BTreeSet<String>) {
            for entry in std::fs::read_dir(directory).expect("a readable directory") {
                let path = entry.expect("a readable entry").path();
                if path.is_dir() {
                    walk(root, &path, found);
                } else {
                    let relative = path.strip_prefix(root).expect("below the root");
                    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
                    found.insert(parts.join("/"));
                }
            }
        }
        let mut found = BTreeSet::new();
        walk(directory, directory, &mut found);
        found
    }

    fn assert_written_is_golden(lang: Lang, golden: &str) {
        let out = tempfile::tempdir().expect("temp dir");
        generate_sdk(lang, &ir::tests::documents(), out.path()).expect("the goldens generate");
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(golden);
        let written = names(out.path());
        assert!(!written.is_empty(), "nothing was written");
        assert_eq!(written, names(&golden));
        for name in &written {
            assert!(
                std::fs::read(out.path().join(name)).expect("written")
                    == std::fs::read(golden.join(name)).expect("golden"),
                "{name} differs from the committed golden"
            );
        }
    }

    #[test]
    fn the_rust_sdk_written_to_disk_is_the_committed_golden() {
        assert_written_is_golden(Lang::Rust, "rust");
    }

    #[test]
    fn the_python_sdk_written_to_disk_is_the_committed_golden() {
        assert_written_is_golden(Lang::Python, "python");
    }

    #[test]
    fn the_java_sdk_written_to_disk_is_the_committed_golden() {
        assert_written_is_golden(Lang::Java, "java");
    }

    #[test]
    fn the_json_output_is_the_committed_contract_and_reads_back() {
        let out = tempfile::tempdir().expect("temp dir");
        generate_sdk(Lang::Json, &ir::tests::documents(), out.path()).expect("the contract is written");
        assert_eq!(
            names(out.path()),
            ["cli.json", "errors.json", "reports.json"].map(str::to_owned).into()
        );
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ocx_schema/tests/golden");
        for name in names(out.path()) {
            assert!(
                std::fs::read(out.path().join(&name)).expect("written")
                    == std::fs::read(golden.join(&name)).expect("golden"),
                "{name} differs from the committed document"
            );
        }
        assert_eq!(
            Documents::read_dir(out.path()).expect("--contract reads the output"),
            ir::tests::documents()
        );
    }

    #[test]
    fn write_files_creates_nested_directories() {
        let out = tempfile::tempdir().expect("temp dir");
        let file = GeneratedFile {
            path: "a/b/c.txt".into(),
            contents: "nested".to_owned(),
        };
        write_files(out.path(), &[file]).expect("a nested file is written");
        assert_eq!(
            std::fs::read_to_string(out.path().join("a/b/c.txt")).expect("read back"),
            "nested"
        );
    }

    #[test]
    fn names_lists_nested_files_recursively() {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(root.path().join("a/b")).expect("directories");
        std::fs::write(root.path().join("top.txt"), "").expect("file");
        std::fs::write(root.path().join("a/mid.txt"), "").expect("file");
        std::fs::write(root.path().join("a/b/deep.txt"), "").expect("file");
        let expected: BTreeSet<String> = ["top.txt", "a/mid.txt", "a/b/deep.txt"].map(str::to_owned).into();
        assert_eq!(names(root.path()), expected);
    }

    #[test]
    fn a_java_backend_error_is_a_failed_run_with_the_reason() {
        let failed = GenerateError::Backend {
            reason: "two files differ only by case".to_owned(),
        };
        assert_eq!(
            failed.to_string(),
            "cannot generate the SDK: two files differ only by case"
        );
    }

    #[test]
    fn the_java_backend_writes_the_whole_sdk_to_disk() {
        let out = tempfile::tempdir().expect("temp dir");
        generate_sdk(Lang::Java, &ir::tests::documents(), out.path()).expect("the Java backend runs");
        let written = names(out.path());
        let choice_types = shape::choice_types(&ir::load(&ir::tests::documents()).expect("the IR loads")).len();
        assert_eq!(written.len(), 415 + choice_types);
        assert_eq!(choice_types, 16);
        assert!(written.contains("sh/ocx/sdk/LazyModeChoice.java"));
        assert!(written.contains("sh/ocx/sdk/Ocx.java"));
        assert!(written.contains("sh/ocx/sdk/json/Json.java"));
        assert!(written.contains("sh/ocx/sdk/types/Model.java"));
    }

    #[test]
    fn an_output_path_that_cannot_be_a_directory_names_itself_in_the_error() {
        for lang in [Lang::Rust, Lang::Python, Lang::Java, Lang::Json] {
            let out = tempfile::NamedTempFile::new().expect("temp file");
            let failed = generate_sdk(lang, &ir::tests::documents(), out.path()).expect_err("a file is no directory");
            assert!(
                matches!(&failed, GenerateError::Write { path, .. } if path == out.path()),
                "{lang:?}: {failed:?}"
            );
        }
    }
}
