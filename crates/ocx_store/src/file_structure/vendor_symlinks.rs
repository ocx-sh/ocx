// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Applies a link mode to the symbolic links of one vendored package, inside its staged content directory.
//!
//! Every link, in every mode, must resolve physically, hop by hop, inside the package's own content directory.
//! A link that dangles, escapes it (to `l/`, `manifest.json`, another package, outside `DIR`), loops or runs through
//! more than [`MAX_HOPS`] links is refused: the caller reports it as `vendor_path_unrepresentable`.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use ocx_util::error::FileError;

use super::vendor_layout::VendoredSymlink;
use crate::hardlink::LinkMode;

/// Link hops one resolution may take, the bound of a symlink loop.
const MAX_HOPS: usize = 40;

/// How the symbolic links of a vendored package are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorLinkMode {
    /// The link stays a link.
    Keep,
    /// The link becomes what it resolves to; a directory link becomes a directory copy.
    Copy,
    /// The link is removed.
    Skip,
}

/// Why the symbolic links of a vendored package cannot be written.
#[derive(Debug, thiserror::Error)]
pub enum VendorLinkError {
    /// A link breaks the containment or copy rules; `path` is relative to the vendored root.
    #[error("symbolic link '{path}' cannot be vendored: {reason}")]
    Refused { path: String, reason: String },
    #[error(transparent)]
    File(#[from] FileError),
}

fn refused(path: &str, reason: impl Into<String>) -> VendorLinkError {
    VendorLinkError::Refused {
        path: path.to_string(),
        reason: reason.into(),
    }
}

/// Applies `mode` to every symbolic link under `content_dir` and returns them, sorted by path, whatever the mode.
///
/// `relative_content` is `content_dir` relative to the vendored root (`p/<HEX16>/c`); each row's `path` starts with it.
/// Writes happen inside `content_dir` only. Blocking; call it off the async runtime.
///
/// # Errors
///
/// [`VendorLinkError::Refused`] for a link that dangles, escapes `content_dir`, loops, or whose copy exceeds the
/// package's own entry count or byte size; [`VendorLinkError::File`] for an I/O failure.
pub fn apply_symlink_mode(
    content_dir: &Path,
    relative_content: &str,
    mode: VendorLinkMode,
) -> Result<Vec<VendoredSymlink>, VendorLinkError> {
    let root = dunce::canonicalize(content_dir).map_err(|e| FileError::new(content_dir, e))?;
    let mut scan = Scan::default();
    scan_tree(&root, &mut scan)?;
    scan.links.sort();

    let mut rows = Vec::with_capacity(scan.links.len());
    for link in &scan.links {
        let relative = relative_text(&root, link);
        let path = format!("{relative_content}/{relative}");
        let text = std::fs::read_link(link).map_err(|e| FileError::new(link, e))?;
        let target = text
            .to_str()
            .ok_or_else(|| refused(&path, "the link text is not UTF-8"))?
            .replace('\\', "/");
        resolve_inside(&root, link, disk_probe).map_err(|reason| refused(&path, reason.into_text(link)))?;
        rows.push(VendoredSymlink { path, target });
    }

    match mode {
        VendorLinkMode::Keep => {}
        VendorLinkMode::Skip => {
            for link in &scan.links {
                std::fs::remove_file(link).map_err(|e| FileError::new(link, e))?;
            }
        }
        VendorLinkMode::Copy => {
            // One budget for every link of the package: 8 times its own entries and bytes, each on its own,
            // so links covering most of a small package copy while N links to one directory cannot run away.
            let mut budget = Budget {
                entries: scan.entries.saturating_mul(COPY_LIMIT_FACTOR),
                bytes: scan.bytes.saturating_mul(COPY_LIMIT_FACTOR as u64),
            };
            for (link, row) in scan.links.iter().zip(&rows) {
                copy_link(&root, link, &row.path, &mut budget)?;
            }
        }
    }
    Ok(rows)
}

/// The symbolic links still in `content_dir`, none followed.
pub(super) fn links_in(content_dir: &Path) -> Result<Vec<PathBuf>, FileError> {
    let mut scan = Scan::default();
    scan_tree(content_dir, &mut scan)?;
    Ok(scan.links)
}

/// `path` below `root`, `/`-separated.
fn relative_text(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Default)]
struct Scan {
    links: Vec<PathBuf>,
    entries: usize,
    bytes: u64,
}

/// Collects every link under `dir` without following any, and totals the tree's entries and file bytes.
fn scan_tree(dir: &Path, scan: &mut Scan) -> Result<(), FileError> {
    for entry in std::fs::read_dir(dir).map_err(|e| FileError::new(dir, e))? {
        let entry = entry.map_err(|e| FileError::new(dir, e))?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path).map_err(|e| FileError::new(&path, e))?;
        scan.entries += 1;
        if ocx_util::fs::symlink::is_link(&path) {
            scan.links.push(path);
        } else if meta.is_dir() {
            scan_tree(&path, scan)?;
        } else {
            scan.bytes += meta.len();
        }
    }
    Ok(())
}

/// Why a resolution failed.
pub(super) enum Unresolved {
    Dangles,
    Escapes,
    Loops,
    Io(FileError),
}

impl Unresolved {
    pub(super) fn into_text(self, link: &Path) -> String {
        match self {
            Self::Dangles => "it does not resolve to anything".to_string(),
            Self::Escapes => "it resolves outside the package's content directory".to_string(),
            Self::Loops => format!("it passes more than {MAX_HOPS} links"),
            Self::Io(e) => format!("'{}' cannot be read: {e}", link.display()),
        }
    }
}

impl From<Unresolved> for VendorLinkError {
    fn from(value: Unresolved) -> Self {
        match value {
            Unresolved::Io(e) => Self::File(e),
            other => Self::Refused {
                path: String::new(),
                reason: other.into_text(Path::new("")),
            },
        }
    }
}

/// What a path holds, as a link lookup reports it.
pub(super) enum Probe {
    Missing,
    Plain,
    /// A link, with its raw text.
    Link(PathBuf),
}

/// The link lookup of the disk: `symlink_metadata`, then `read_link` for a link.
pub(super) fn disk_probe(path: &Path) -> Result<Probe, FileError> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(Probe::Missing);
        }
        Err(e) => return Err(FileError::new(path, e)),
    };
    if meta.file_type().is_symlink() {
        let text = std::fs::read_link(path).map_err(|e| FileError::new(path, e))?;
        Ok(Probe::Link(text))
    } else {
        Ok(Probe::Plain)
    }
}

/// Resolves `path` (physical, below `root`) one component at a time, following every link `probe` reports, and
/// returns the physical path it ends on. No step may leave `root`.
pub(super) fn resolve_inside(
    root: &Path,
    path: &Path,
    probe: impl Fn(&Path) -> Result<Probe, FileError>,
) -> Result<PathBuf, Unresolved> {
    let relative = path.strip_prefix(root).map_err(|_| Unresolved::Escapes)?;
    let mut current = root.to_path_buf();
    let mut hops = 0usize;
    // Owned steps, so link text can be spliced in front of what remains.
    let mut pending: VecDeque<Step> = relative.components().map(Step::from_component).collect();
    while let Some(step) = pending.pop_front() {
        match step {
            Step::Current => {}
            Step::Parent => {
                if current == root {
                    return Err(Unresolved::Escapes);
                }
                current.pop();
            }
            Step::Name(name) => {
                let candidate = current.join(&name);
                match probe(&candidate).map_err(Unresolved::Io)? {
                    Probe::Missing => return Err(Unresolved::Dangles),
                    Probe::Link(text) => {
                        hops += 1;
                        if hops > MAX_HOPS {
                            return Err(Unresolved::Loops);
                        }
                        let steps = if text.is_absolute() {
                            // An absolute link is allowed only when it names a place inside `root` already.
                            let inside = text.strip_prefix(root).map_err(|_| Unresolved::Escapes)?;
                            current = root.to_path_buf();
                            inside.components().map(Step::from_component).collect::<Vec<_>>()
                        } else {
                            text.components().map(Step::from_component).collect::<Vec<_>>()
                        };
                        for step in steps.into_iter().rev() {
                            pending.push_front(step);
                        }
                    }
                    Probe::Plain => current = candidate,
                }
            }
            Step::Refused => return Err(Unresolved::Escapes),
        }
    }
    Ok(current)
}

/// One component of a path being walked, owned so link text can be spliced in front of the rest.
enum Step {
    Current,
    Parent,
    Name(std::ffi::OsString),
    /// A prefix or root component: a relative path never holds one.
    Refused,
}

impl Step {
    fn from_component(component: Component<'_>) -> Self {
        match component {
            Component::CurDir => Self::Current,
            Component::ParentDir => Self::Parent,
            Component::Normal(name) => Self::Name(name.to_os_string()),
            Component::RootDir | Component::Prefix(_) => Self::Refused,
        }
    }
}

/// How many times the package content's own entry count and byte total the copies of its links may reach.
pub(super) const COPY_LIMIT_FACTOR: usize = 8;

const COPY_LIMIT_TEXT: &str =
    "the copies of the package's links exceed 8 times the package's own size; use --symlink-mode keep or skip";

/// The entries and bytes still available to every link copy of one package, starting at 8 times its own totals.
pub(super) struct Budget {
    pub(super) entries: usize,
    pub(super) bytes: u64,
}

/// Replaces the link at `link` with what it resolves to, spending from `budget`.
fn copy_link(root: &Path, link: &Path, row_path: &str, budget: &mut Budget) -> Result<(), VendorLinkError> {
    let resolved = resolve_inside(root, link, disk_probe).map_err(|e| refused(row_path, e.into_text(link)))?;
    // A directory link to one of its own ancestors would contain its own copy.
    if link.starts_with(&resolved) {
        return Err(refused(row_path, "it points at a directory that contains it"));
    }
    std::fs::remove_file(link).map_err(|e| FileError::new(link, e))?;
    let mut copy = Copy {
        root,
        row_path,
        link_mode: LinkMode::Copy,
        limit_text: COPY_LIMIT_TEXT,
        stack: BTreeSet::new(),
        left: budget,
    };
    copy.node(&resolved, link)
}

/// A tree copy that places each file through `link_mode`.
pub(super) struct Copy<'a> {
    pub(super) root: &'a Path,
    pub(super) row_path: &'a str,
    pub(super) link_mode: LinkMode,
    /// The refusal text for a copy that outgrows its budget; it names a remedy only the caller knows.
    pub(super) limit_text: &'a str,
    /// The directories being copied, outermost first; meeting one again is a cycle.
    pub(super) stack: BTreeSet<PathBuf>,
    pub(super) left: &'a mut Budget,
}

impl Copy<'_> {
    pub(super) fn node(&mut self, source: &Path, dest: &Path) -> Result<(), VendorLinkError> {
        let meta = std::fs::symlink_metadata(source).map_err(|e| FileError::new(source, e))?;
        if self.left.entries == 0 {
            return Err(refused(self.row_path, self.limit_text));
        }
        self.left.entries -= 1;
        if meta.file_type().is_symlink() {
            let resolved = resolve_inside(self.root, source, disk_probe)
                .map_err(|e| refused(self.row_path, e.into_text(source)))?;
            return self.node(&resolved, dest);
        }
        if meta.is_dir() {
            if !self.stack.insert(source.to_path_buf()) {
                return Err(refused(self.row_path, "it leads into a directory cycle"));
            }
            std::fs::create_dir(dest).map_err(|e| FileError::new(dest, e))?;
            let mut children = Vec::new();
            for entry in std::fs::read_dir(source).map_err(|e| FileError::new(source, e))? {
                children.push(entry.map_err(|e| FileError::new(source, e))?.file_name());
            }
            children.sort();
            for name in children {
                self.node(&source.join(&name), &dest.join(&name))?;
            }
            self.stack.remove(source);
            return Ok(());
        }
        if meta.len() > self.left.bytes {
            return Err(refused(self.row_path, self.limit_text));
        }
        self.left.bytes -= meta.len();
        // The tree's bytes were charged to the budget above.
        self.link_mode.place_or_copy(source, dest, |_| true)?;
        Ok(())
    }
}

#[cfg(test)]
mod resolver_tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A link lookup over an in-memory map: `Some(text)` is a link, `None` a plain node, absent is missing.
    fn virtual_probe(nodes: &BTreeMap<PathBuf, Option<&'static str>>) -> impl Fn(&Path) -> Result<Probe, FileError> {
        move |path| {
            Ok(match nodes.get(path) {
                None => Probe::Missing,
                Some(None) => Probe::Plain,
                Some(Some(text)) => Probe::Link(PathBuf::from(text)),
            })
        }
    }

    fn nodes(entries: &[(&'static str, Option<&'static str>)]) -> BTreeMap<PathBuf, Option<&'static str>> {
        entries
            .iter()
            .map(|(path, text)| (PathBuf::from(path), *text))
            .collect()
    }

    fn resolve(entries: &[(&'static str, Option<&'static str>)], path: &str) -> Result<PathBuf, Unresolved> {
        resolve_inside(Path::new("pkg"), Path::new(path), virtual_probe(&nodes(entries)))
    }

    #[test]
    fn a_virtual_link_chain_resolves_to_its_plain_end() {
        let entries = [
            ("pkg/a", Some("b")),
            ("pkg/b", Some("sub/c")),
            ("pkg/sub", None),
            ("pkg/sub/c", None),
        ];
        match resolve(&entries, "pkg/a") {
            Ok(end) => assert_eq!(end, Path::new("pkg").join("sub").join("c")),
            Err(_) => panic!("a chain of virtual links must resolve"),
        }
    }

    #[test]
    fn a_virtual_link_to_nothing_dangles() {
        assert!(matches!(
            resolve(&[("pkg/a", Some("missing"))], "pkg/a"),
            Err(Unresolved::Dangles)
        ));
    }

    #[test]
    fn a_virtual_link_above_the_root_escapes() {
        assert!(matches!(
            resolve(&[("pkg/up", Some("../x"))], "pkg/up"),
            Err(Unresolved::Escapes)
        ));
    }

    #[test]
    fn a_virtual_link_to_itself_loops() {
        assert!(matches!(
            resolve(&[("pkg/l", Some("l"))], "pkg/l"),
            Err(Unresolved::Loops)
        ));
    }

    #[test]
    fn an_absolute_virtual_link_outside_the_root_escapes() {
        assert!(matches!(
            resolve(&[("pkg/abs", Some("/etc/passwd"))], "pkg/abs"),
            Err(Unresolved::Escapes)
        ));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const REL: &str = "p/0123456789abcdef/c";

    /// `<tmp>/p/0123456789abcdef/c` with the canonical tmp root, beside `l/` and a sibling package.
    fn package() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let content = root.join(REL);
        std::fs::create_dir_all(&content).unwrap();
        std::fs::create_dir_all(root.join("l")).unwrap();
        std::fs::create_dir_all(root.join("p/ffffffffffffffff/c")).unwrap();
        std::fs::write(root.join("manifest.json"), b"{}").unwrap();
        (tmp, content)
    }

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn refusal(result: Result<Vec<VendoredSymlink>, VendorLinkError>) -> String {
        match result {
            Err(VendorLinkError::Refused { path, reason }) => format!("{path}: {reason}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let (tmp, content) = package();
        // Large enough that both links' copies (9 bytes) fit the package's shared budget.
        write(&content.join("bin/tool"), &[1u8; 16]);
        write(&content.join("lib/libx.so.1"), b"lib");
        symlink("libx.so.1", content.join("lib/libx.so")).unwrap();
        symlink("lib", content.join("lib64")).unwrap();
        (tmp, content)
    }

    #[test]
    fn keep_leaves_the_links_and_lists_them_sorted() {
        let (_tmp, content) = fixture();
        let rows = apply_symlink_mode(&content, REL, VendorLinkMode::Keep).unwrap();
        assert_eq!(
            rows,
            [
                VendoredSymlink {
                    path: format!("{REL}/lib/libx.so"),
                    target: "libx.so.1".into()
                },
                VendoredSymlink {
                    path: format!("{REL}/lib64"),
                    target: "lib".into()
                },
            ]
        );
        assert!(content.join("lib64").is_symlink());
        assert!(content.join("lib/libx.so").is_symlink());
    }

    #[test]
    fn skip_removes_the_links_and_still_lists_them() {
        let (_tmp, content) = fixture();
        let rows = apply_symlink_mode(&content, REL, VendorLinkMode::Skip).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(!content.join("lib64").exists() && content.join("lib64").symlink_metadata().is_err());
        assert!(content.join("lib/libx.so").symlink_metadata().is_err());
        assert!(content.join("lib/libx.so.1").is_file());
    }

    #[test]
    fn copy_writes_a_file_for_a_file_link_and_a_tree_for_a_directory_link() {
        let (_tmp, content) = fixture();
        let rows = apply_symlink_mode(&content, REL, VendorLinkMode::Copy).unwrap();
        assert_eq!(rows.len(), 2);
        let file = content.join("lib/libx.so");
        assert!(!file.is_symlink() && file.is_file());
        assert_eq!(std::fs::read(&file).unwrap(), b"lib");
        let dir = content.join("lib64");
        assert!(!dir.is_symlink() && dir.is_dir());
        assert_eq!(std::fs::read(dir.join("libx.so.1")).unwrap(), b"lib");
        assert_eq!(std::fs::read(dir.join("libx.so")).unwrap(), b"lib");
        assert!(!dir.join("libx.so").is_symlink());
    }

    #[test]
    fn a_dangling_link_is_refused_in_every_mode() {
        for mode in [VendorLinkMode::Keep, VendorLinkMode::Copy, VendorLinkMode::Skip] {
            let (_tmp, content) = package();
            symlink("missing", content.join("gone")).unwrap();
            let message = refusal(apply_symlink_mode(&content, REL, mode));
            assert!(message.starts_with(&format!("{REL}/gone: ")), "{mode:?}: {message}");
            assert!(message.contains("does not resolve"), "{message}");
        }
    }

    #[test]
    fn a_link_to_a_forbidden_place_is_refused_in_every_mode() {
        let targets = [
            "../../../l",
            "../../../manifest.json",
            "../../ffffffffffffffff/c",
            "../../../..",
            "/etc/passwd",
        ];
        for target in targets {
            for mode in [VendorLinkMode::Keep, VendorLinkMode::Copy, VendorLinkMode::Skip] {
                let (_tmp, content) = package();
                symlink(target, content.join("out")).unwrap();
                let message = refusal(apply_symlink_mode(&content, REL, mode));
                assert!(message.contains("outside"), "{target} {mode:?}: {message}");
            }
        }
    }

    /// Each hop alone stays inside the package, the chain's end does not.
    #[test]
    fn an_escape_through_a_chain_of_links_is_refused() {
        let (_tmp, content) = package();
        std::fs::create_dir_all(content.join("a/b")).unwrap();
        symlink("../..", content.join("a/b/up")).unwrap();
        symlink("a/b/up/../../l", content.join("first")).unwrap();
        symlink("first", content.join("second")).unwrap();
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Keep));
        assert!(message.contains("outside"), "{message}");
    }

    #[test]
    fn a_dotdot_after_a_link_is_resolved_physically() {
        let (_tmp, content) = package();
        write(&content.join("real/dir/file"), b"x");
        write(&content.join("other"), b"o");
        symlink("real/dir", content.join("hop")).unwrap();
        // `hop/..` is `real`, not the package root, so `other` is not found there.
        symlink("hop/../other", content.join("lexical")).unwrap();
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Keep));
        assert!(message.contains("does not resolve"), "{message}");
    }

    #[test]
    fn a_link_that_loops_is_refused() {
        let (_tmp, content) = package();
        symlink("loop", content.join("loop")).unwrap();
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Keep));
        assert!(message.contains("more than"), "{message}");
    }

    #[test]
    fn a_directory_cycle_is_kept_or_skipped_but_not_copied() {
        for (mode, refused) in [
            (VendorLinkMode::Keep, false),
            (VendorLinkMode::Skip, false),
            (VendorLinkMode::Copy, true),
        ] {
            let (_tmp, content) = package();
            write(&content.join("d/file"), b"x");
            symlink("..", content.join("d/up")).unwrap();
            let result = apply_symlink_mode(&content, REL, mode);
            assert_eq!(result.is_err(), refused, "{mode:?}");
            if refused {
                assert!(refusal(result).contains("contains it"));
            }
        }
    }

    #[test]
    fn a_cycle_between_two_directory_links_is_not_copied() {
        let (_tmp, content) = package();
        write(&content.join("b/file"), b"x");
        symlink("b", content.join("a")).unwrap();
        symlink("..", content.join("b/back")).unwrap();
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Copy));
        assert!(
            // Whichever bound meets the loop first refuses it: the cycle check or the entry ceiling.
            ["cycle", "contains it", "exceed 8 times"]
                .iter()
                .any(|text| message.contains(text)),
            "{message}"
        );
    }

    #[test]
    fn a_copy_larger_than_the_package_is_refused() {
        let (_tmp, content) = package();
        write(&content.join("d/big"), &[7u8; 100]);
        for n in 0..9 {
            symlink("d", content.join(format!("alias{n}"))).unwrap();
        }
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Copy));
        assert!(
            message.contains("exceed 8 times the package's own size; use --symlink-mode keep or skip"),
            "{message}"
        );
    }

    #[test]
    fn one_link_to_a_directory_fits_the_package_budget() {
        let (_tmp, content) = package();
        write(&content.join("d/big"), &[7u8; 100]);
        symlink("d", content.join("a")).unwrap();
        apply_symlink_mode(&content, REL, VendorLinkMode::Copy).unwrap();
        assert_eq!(std::fs::read(content.join("a/big")).unwrap().len(), 100);
    }

    #[test]
    fn nine_links_to_one_directory_share_one_budget() {
        let (_tmp, content) = package();
        write(&content.join("d/big"), &[7u8; 100]);
        for n in 0..9 {
            symlink("d", content.join(format!("a{n}"))).unwrap();
        }
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Copy));
        assert!(
            message.contains("exceed 8 times the package's own size; use --symlink-mode keep or skip"),
            "{message}"
        );
    }

    #[test]
    fn a_versioned_library_layout_copies_whole() {
        let (_tmp, content) = package();
        write(&content.join("1.2.3/lib/libfoo.so.1.2.3"), &[5u8; 1000]);
        symlink("libfoo.so.1.2.3", content.join("1.2.3/lib/libfoo.so.1")).unwrap();
        symlink("libfoo.so.1", content.join("1.2.3/lib/libfoo.so")).unwrap();
        symlink("1.2.3", content.join("current")).unwrap();
        symlink("current/lib", content.join("lib64")).unwrap();
        apply_symlink_mode(&content, REL, VendorLinkMode::Copy).unwrap();
        for path in [
            "1.2.3/lib/libfoo.so",
            "1.2.3/lib/libfoo.so.1",
            "current/lib/libfoo.so",
            "lib64/libfoo.so",
        ] {
            let file = content.join(path);
            assert!(!file.is_symlink() && file.is_file(), "{path}");
            assert_eq!(std::fs::read(&file).unwrap().len(), 1000, "{path}");
        }
    }

    #[test]
    fn eight_links_to_the_directory_holding_the_bytes_copy_and_nine_are_refused() {
        for (links, copies) in [(8, true), (9, false)] {
            let (_tmp, content) = package();
            write(&content.join("d/big"), &[7u8; 100]);
            for n in 0..links {
                symlink("d", content.join(format!("a{n}"))).unwrap();
            }
            let result = apply_symlink_mode(&content, REL, VendorLinkMode::Copy);
            if copies {
                result.unwrap();
                assert_eq!(std::fs::read(content.join("a7/big")).unwrap().len(), 100);
            } else {
                assert!(
                    refusal(result).contains("exceed 8 times the package's own size; use --symlink-mode keep or skip")
                );
            }
        }
    }

    #[test]
    fn nine_links_to_a_directory_of_empty_files_are_refused_on_entries() {
        let (_tmp, content) = package();
        for n in 0..1000 {
            write(&content.join(format!("d/f{n}")), b"");
        }
        for n in 0..9 {
            symlink("d", content.join(format!("a{n}"))).unwrap();
        }
        let message = refusal(apply_symlink_mode(&content, REL, VendorLinkMode::Copy));
        assert!(
            message.contains("exceed 8 times the package's own size; use --symlink-mode keep or skip"),
            "{message}"
        );
    }

    #[test]
    fn a_copy_leaves_nothing_outside_the_content_directory() {
        let (tmp, content) = fixture();
        let before = |dir: &Path| std::fs::read_dir(dir).unwrap().count();
        let root = tmp.path().to_path_buf();
        let counts = (before(&root), before(&root.join("l")), before(&root.join("p")));
        apply_symlink_mode(&content, REL, VendorLinkMode::Copy).unwrap();
        assert_eq!(
            counts,
            (before(&root), before(&root.join("l")), before(&root.join("p")))
        );
        assert_eq!(std::fs::read(root.join("manifest.json")).unwrap(), b"{}");
    }

    /// The refusal names the factor the budget multiplies by.
    #[test]
    fn the_copy_limit_text_names_the_factor() {
        assert!(COPY_LIMIT_TEXT.contains(&format!(" exceed {COPY_LIMIT_FACTOR} times ")));
    }
}
