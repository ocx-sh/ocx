// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Sidecar listing the symlink entries of an extracted layer, written instead of creating the links.
//!
//! Windows turns a link into a junction that loses its relative text, so the extractor records the
//! text and a later step resolves it when a package is assembled.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

use super::case_collision::refine;
use super::error::{Error, Result};

/// File name of the sidecar, written beside the extraction root.
pub const SYMLINKS_FILENAME: &str = "symlinks.json";

/// Byte ceiling for reading a sidecar back.
const MAX_SIDECAR_BYTES: u64 = 16 << 20;

/// One recorded link: both fields `/`-separated UTF-8, `path` relative to the extraction root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedLink {
    pub path: String,
    pub target: String,
}

/// Refuses a recorded path Windows cannot hold as written, or that reads back as another path.
///
/// A part may not be empty, `.` or `..`, hold `\` or `:` (an alternate data stream would write onto an inode the
/// layer store shares), or end in `.` or a space (Win32 strips them, so `a.` aliases `a` past duplicate checks).
/// Link targets are not checked here; the resolver owns them.
///
/// # Errors
///
/// [`Error::EntryEscape`] naming `path`.
pub fn validate_recorded_path(path: &str) -> Result<()> {
    let hostile = path.split('/').any(|part| {
        part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) || part.ends_with(['.', ' '])
    });
    if hostile {
        return Err(Error::EntryEscape(PathBuf::from(path)));
    }
    Ok(())
}

/// Known sidecar format versions; `serde_repr` rejects unknown ones.
#[derive(Debug, Clone, Copy, Serialize_repr, Deserialize_repr, PartialEq)]
#[repr(u8)]
enum Version {
    V1 = 1,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: Version,
    links: Vec<RecordedLink>,
}

/// Reads the links recorded in `sidecar`; an absent file is an empty list.
///
/// Blocking: call from `spawn_blocking` in async code.
///
/// # Errors
///
/// [`Error::Io`] when the file is unreadable, over the byte ceiling, or not a version 1 document.
pub fn read(sidecar: &Path) -> Result<Vec<RecordedLink>> {
    let bytes = match crate::fs::read_bounded(sidecar, MAX_SIDECAR_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.is_not_found() => return Ok(Vec::new()),
        Err(error) => {
            return Err(Error::Io {
                path: sidecar.to_path_buf(),
                source: error.into_io_error(),
            });
        }
    };
    let document: Document = serde_json::from_slice(&bytes).map_err(|e| Error::Io {
        path: sidecar.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, e),
    })?;
    Ok(document.links)
}

/// Collects the links of one extraction and writes the sidecar when it ends.
pub(super) struct Recorder {
    root: PathBuf,
    sidecar: PathBuf,
    links: BTreeMap<String, String>,
    // Recorded spelling by its fold: case-folded on Windows, where `A` and `a` are one directory.
    folded: HashMap<String, String>,
}

impl Recorder {
    /// Starts a recording under `root`, removing a sidecar a failed earlier attempt left behind.
    pub(super) fn start(root: &Path, sidecar: &Path) -> Result<Self> {
        match std::fs::remove_file(sidecar) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(Error::Io {
                    path: sidecar.to_path_buf(),
                    source: error,
                });
            }
        }
        Ok(Self {
            root: root.to_path_buf(),
            sidecar: sidecar.to_path_buf(),
            links: BTreeMap::new(),
            folded: HashMap::new(),
        })
    }

    /// Refuses an entry at `dst` that is a recorded link or lies below one.
    ///
    /// A recorded link is not on disk, so the physical symlink checks cannot see it: `a -> .` then
    /// `a/evil` would otherwise land `evil` where the link later resolves.
    pub(super) fn guard(&self, dst: &Path) -> Result<()> {
        let relative = self.relative(dst)?;
        let text = slash_joined(relative);
        let mut prefix = String::new();
        for part in text.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            match self.folded.get(&fold(&prefix)) {
                Some(recorded) if *recorded != prefix => {
                    return Err(Error::CaseCollision {
                        first: recorded.into(),
                        second: prefix.into(),
                    });
                }
                Some(_) => return Err(Error::EntryEscape(PathBuf::from(text))),
                None => {}
            }
        }
        Ok(())
    }

    /// Records the link at `dst` with its raw `target` text instead of creating it.
    pub(super) fn record(&mut self, dst: &Path, target: &Path) -> Result<()> {
        let relative = self.relative(dst)?;
        let text = slash_joined(relative);
        let (Some(_), Some(target_text)) = (relative.to_str(), target.to_str()) else {
            return Err(Error::UnsupportedFormat(format!(
                "symlink '{text}' has a name or target that is not valid UTF-8"
            )));
        };
        validate_recorded_path(&text)?;
        // A link over an existing entry would be shadowed by it at resolve time.
        if std::fs::symlink_metadata(dst).is_ok() {
            return Err(refine(&self.root, relative, Error::EntryEscape(PathBuf::from(text))));
        }
        self.guard(dst)?;
        self.folded.insert(fold(&text), text.clone());
        self.links.insert(text, target_text.to_owned());
        Ok(())
    }

    /// Writes the sidecar, sorted by path; no link recorded means no file.
    pub(super) fn finish(self) -> Result<()> {
        if self.links.is_empty() {
            return Ok(());
        }
        let document = Document {
            version: Version::V1,
            links: self
                .links
                .into_iter()
                .map(|(path, target)| RecordedLink { path, target })
                .collect(),
        };
        let bytes = serde_json::to_vec(&document).map_err(|e| Error::Io {
            path: self.sidecar.clone(),
            source: std::io::Error::other(e),
        })?;
        // A plain write is enough: the layer directory is still the temp one, published by one rename.
        std::fs::write(&self.sidecar, bytes).map_err(|e| Error::Io {
            path: self.sidecar,
            source: e,
        })
    }

    fn relative<'a>(&self, dst: &'a Path) -> Result<&'a Path> {
        dst.strip_prefix(&self.root)
            .map_err(|_| Error::EntryEscape(dst.to_path_buf()))
    }
}

fn slash_joined(relative: &Path) -> String {
    relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn fold(path: &str) -> String {
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_round_trips_a_written_document() {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join(SYMLINKS_FILENAME);
        let mut recorder = Recorder::start(dir.path(), &sidecar).unwrap();
        recorder.record(&dir.path().join("b/link"), Path::new("../a")).unwrap();
        recorder.record(&dir.path().join("a"), Path::new("b")).unwrap();
        recorder.finish().unwrap();

        let links = read(&sidecar).unwrap();
        assert_eq!(
            links,
            vec![
                RecordedLink {
                    path: "a".into(),
                    target: "b".into()
                },
                RecordedLink {
                    path: "b/link".into(),
                    target: "../a".into()
                },
            ]
        );
    }

    #[test]
    fn read_of_an_absent_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join(SYMLINKS_FILENAME)).unwrap().is_empty());
    }

    #[test]
    fn read_rejects_an_unknown_version() {
        let dir = tempfile::tempdir().unwrap();
        let sidecar = dir.path().join(SYMLINKS_FILENAME);
        std::fs::write(&sidecar, br#"{"version":2,"links":[]}"#).unwrap();
        assert!(matches!(read(&sidecar), Err(Error::Io { .. })));
    }

    #[test]
    fn guard_refuses_a_recorded_link_and_its_descendants_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::start(dir.path(), &dir.path().join(SYMLINKS_FILENAME)).unwrap();
        recorder.record(&dir.path().join("a"), Path::new(".")).unwrap();
        assert!(recorder.guard(&dir.path().join("a")).is_err());
        assert!(recorder.guard(&dir.path().join("a/evil")).is_err());
        recorder.guard(&dir.path().join("ab")).unwrap();
        recorder.guard(&dir.path().join("b/a")).unwrap();
    }

    #[test]
    fn validator_refuses_names_windows_cannot_hold_and_accepts_inner_dots() {
        for hostile in [
            "a\\b", "a:b", "a:", "a.", "a ", "d/a.", "d/a /b", "", "a//b", "./a", "a/../b", "..",
        ] {
            assert!(
                matches!(validate_recorded_path(hostile), Err(Error::EntryEscape(_))),
                "{hostile:?} must be refused"
            );
        }
        for fine in ["libfoo.so.1", "lib/libfoo.so.1", ".hidden", "a b/c", "a-b_c"] {
            validate_recorded_path(fine).unwrap_or_else(|e| panic!("{fine:?} must pass: {e}"));
        }
    }

    #[test]
    fn record_refuses_hostile_names_and_accepts_an_inner_dot() {
        let dir = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::start(dir.path(), &dir.path().join(SYMLINKS_FILENAME)).unwrap();
        // On Windows `\` separates components, so `a\b` is the valid path `a/b` there.
        let backslash: &[&str] = if cfg!(windows) { &[] } else { &["a\\b"] };
        for hostile in ["a:b", "a.", "a "].iter().chain(backslash) {
            let result = recorder.record(&dir.path().join(hostile), Path::new("x"));
            assert!(
                matches!(result, Err(Error::EntryEscape(_))),
                "{hostile:?} must be refused"
            );
        }
        recorder
            .record(&dir.path().join("libfoo.so.1"), Path::new("x"))
            .unwrap();
    }

    #[test]
    fn record_refuses_a_duplicate_and_an_existing_entry() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("file"), b"x").unwrap();
        let mut recorder = Recorder::start(dir.path(), &dir.path().join(SYMLINKS_FILENAME)).unwrap();
        recorder.record(&dir.path().join("a"), Path::new(".")).unwrap();
        assert!(recorder.record(&dir.path().join("a"), Path::new("x")).is_err());
        assert!(recorder.record(&dir.path().join("file"), Path::new("x")).is_err());
    }
}
