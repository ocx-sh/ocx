// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

mod assemble;
mod blob_store;
mod cas_path;
pub mod error;
mod layer_store;
mod package_store;
mod shim_store;
mod state_store;
mod symlink_store;
mod temp_store;
mod toolchain_store;
mod vendor_hardlinks;
mod vendor_layout;
mod vendor_symlinks;

pub use assemble::{
    AssembleError, AssemblyError, AssemblyStats, RecordedLinks, assemble_from_layer, assemble_from_layers,
    assemble_from_layers_with_layouts, assemble_vendored_layers,
};
pub use blob_store::{BlobDir, BlobStore};
pub use cas_path::{CasTier, DIGEST_FILENAME, DigestFileError, cas_ref_name, read_digest_file, write_digest_file};
pub use layer_store::{LayerDir, LayerStore};
pub use package_store::{PackageDir, PackageDirError, PackageStore, is_verified, record_origin, record_verified};
pub use shim_store::{ShimDir, ShimStore};
pub use state_store::{BinEntryStamp, RenderStamp, RenderStampScope, RenderStampTarget, RenderStampV2, StateStore};
pub use symlink_store::{SymlinkKind, SymlinkStore};
pub use temp_store::{LockedScratch, StaleEntry, TempAcquireResult, TempDir, TempEntry, TempStore};
pub use toolchain_store::{
    DEFAULT_SHELL, TREE_OWN_DEPTH1_NAMES, ToolchainHome, ToolchainPathComponent, ToolchainPathError, ToolchainStore,
};
pub use vendor_hardlinks::HardlinkIndex;
pub use vendor_layout::{
    PackageKey, PackageKeyClash, PathViolation, StagedTree, VendorLayout, VendoredHardlinkGroup, VendoredLinks,
    VendoredSymlink, normalise_written_file,
};
pub use vendor_symlinks::{VendorLinkError, VendorLinkMode, apply_symlink_mode};

/// Root layout of the local OCX data directory; the index lives in `IndexStore`, above this crate.
#[derive(Debug, Clone)]
pub struct FileStructure {
    root: std::path::PathBuf,
    pub blobs: BlobStore,
    pub layers: LayerStore,
    pub packages: PackageStore,
    pub symlinks: SymlinkStore,
    pub state: StateStore,
    pub temp: TempStore,
    /// Deferred tools; walked by `ocx clean`, rooted in the lock pins rather than reachable from a package.
    pub shims: ShimStore,
    /// The global toolchain home; outside the GC tiers — never walked by `ocx clean`.
    pub toolchain: ToolchainStore,
    /// Cross-process lock directory; outside the index home so a redirected or read-only index gathers no lock files.
    pub locks: std::path::PathBuf,
}

impl Default for FileStructure {
    fn default() -> Self {
        Self::new()
    }
}

impl FileStructure {
    /// Creates a `FileStructure` rooted at the default OCX data directory (`~/.ocx`).
    pub fn new() -> Self {
        let root = ocx_config::home::default_ocx_root().expect("Could not determine default OCX root directory.");
        Self::with_root(root)
    }

    /// Creates a `FileStructure` rooted at `root`.
    pub fn with_root(root: std::path::PathBuf) -> Self {
        let locks = root.join("locks");
        Self {
            blobs: BlobStore::new(root.join("blobs")),
            layers: LayerStore::new(root.join("layers")),
            packages: PackageStore::new(root.join("packages")),
            symlinks: SymlinkStore::new(root.join("symlinks")),
            state: StateStore::new(root.join("state")),
            temp: TempStore::new(root.join("temp")),
            shims: ShimStore::new(root.join("shims"), shim_store::SHIM_BIN_DIRNAME),
            toolchain: ToolchainStore::new(root.join("toolchain")),
            locks,
            root,
        }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Deferred trees written under generation `generation`: `<root>/deferred/<G>/…/l/`.
    pub fn deferred(&self, generation: &crate::launcher_generation::LauncherGeneration) -> ShimStore {
        ShimStore::new(
            self.deferred_root().join(generation.as_str()),
            shim_store::DEFERRED_LAUNCHER_DIRNAME,
        )
    }

    /// Parent of every generation's deferred trees; what a sweep of superseded generations walks.
    pub fn deferred_root(&self) -> PathBuf {
        self.root.join("deferred")
    }

    /// Machine-local patch-descriptor discovery state for `identifier`; never follows `--index` redirection.
    pub fn patch_descriptor_path(&self, identifier: &ocx_oci::PackageRef) -> PathBuf {
        self.root
            .join("state")
            .join("patch-descriptors")
            .join(slugify(identifier.registry()))
            .join(repository_path(identifier.repository()))
            .with_added_extension("json")
    }

    /// Machine-local companion pins for `identifier`'s repository; never follows `--index` redirection.
    ///
    /// Kept out of the local index: a companion was never named, so writing it there would move a package-tier pin.
    pub fn patch_companion_path(&self, identifier: &ocx_oci::PackageRef) -> PathBuf {
        self.root
            .join("state")
            .join("patch-companions")
            .join(slugify(identifier.registry()))
            .join(repository_path(identifier.repository()))
            .with_added_extension("json")
    }

    /// Root of every rule-set pin: `state/patch-rule-sets/pins/`; the walk `ocx clean` roots its blobs from.
    pub fn patch_rule_set_pins_root(&self) -> PathBuf {
        self.root.join("state").join("patch-rule-sets").join("pins")
    }

    /// Directory of the pre-parsed rule-set forms (`<algorithm>-<hex>.bin` per admitted manifest digest).
    ///
    /// Derived state: anything in it can be deleted and is rebuilt from the blob on the next read.
    pub fn patch_rule_set_parsed_root(&self) -> PathBuf {
        self.root.join("state").join("patch-rule-sets").join("parsed")
    }

    /// Directory holding the pin files of `repository`'s rule sets.
    ///
    /// Built from the parsed identifier's registry and repository only, so a tag or digest on `repository` never
    /// moves it; never follows `--index` redirection.
    pub fn patch_rule_set_pins(&self, repository: &ocx_oci::PackageRef) -> PathBuf {
        self.patch_rule_set_pins_root()
            .join(slugify(repository.registry()))
            .join(repository_path(repository.repository()))
    }

    /// The directory the installed `ocx` itself resolves from.
    ///
    /// Derived from [`ocx_oci::ocx_cli_identifier`], never a literal, or `__OCX_TESTING_SELF_IMAGE` stops moving it under test.
    pub fn ocx_install_bin_path(&self) -> PathBuf {
        self.symlinks
            .current(&ocx_oci::ocx_cli_identifier())
            .join("content")
            .join("bin")
    }
}

use std::path::PathBuf;

use ocx_util::prelude::StringExt;

/// Converts an OCI identifier component into a filesystem-safe path segment.
///
/// Lossy: a caller validating a source name must compare on this form, or its verdict applies to a different subtree.
pub fn slugify(value: &str) -> String {
    value.to_relaxed_slug()
}

/// Converts an OCI repository name into a relative path with OS-native separators.
///
/// Split per segment: `PathBuf::join("a/b")` would leave mixed separators on Windows.
pub fn repository_path(repository: &str) -> PathBuf {
    repository.split('/').collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn repository_path_single_segment() {
        assert_eq!(repository_path("cmake"), Path::new("cmake"));
    }

    #[test]
    fn repository_path_two_segments() {
        let expected = Path::new("org").join("cmake");
        assert_eq!(repository_path("org/cmake"), expected);
    }

    #[test]
    fn repository_path_three_segments() {
        let expected = Path::new("a").join("b").join("c");
        assert_eq!(repository_path("a/b/c"), expected);
    }

    // ── the global toolchain store ───────────────────────────────────────────

    /// The global store is built once from the composite root, so no
    /// caller ever re-derives the tree location by a literal join.
    #[test]
    fn the_global_toolchain_store_is_rooted_at_toolchain_under_the_composite_root() {
        let root = std::path::PathBuf::from("/ocx");
        let structure = FileStructure::with_root(root.clone());
        assert_eq!(
            structure.toolchain.root(),
            root.join("toolchain"),
            "the store must be built from the composite root, never re-derived"
        );
    }

    /// The store `FileStructure` owns and the home it wraps are one
    /// grammar: every accessor reachable through the field answers exactly what
    /// the wrapped home answers.
    #[test]
    fn the_composite_roots_toolchain_field_answers_through_its_one_home() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        assert_eq!(structure.toolchain.bin(), structure.toolchain.home().bin());
        assert_eq!(
            structure.toolchain.shell_bin(DEFAULT_SHELL),
            structure.toolchain.home().shell_bin(DEFAULT_SHELL)
        );
        assert_eq!(structure.toolchain.gitignore(), structure.toolchain.home().gitignore());
        assert_eq!(
            structure.toolchain.bin(),
            structure.root().join("toolchain").join("active").join("bin"),
            "C-078 — the PATH-facing trampoline directory is `<root>/toolchain/active/bin`"
        );
        assert_eq!(
            structure.toolchain.shell_bin(DEFAULT_SHELL),
            structure
                .root()
                .join("toolchain")
                .join("shells")
                .join("default")
                .join("bin"),
            "C-078 — the renderer writes the physical `<root>/toolchain/shells/default/bin`"
        );
    }

    /// The rendered tree is a **sibling** of the
    /// GC-walked stores: never inside one, and never containing one. That
    /// disjointness is what keeps `ocx clean`'s walk from ever reaching it, so
    /// a stale tree is litter re-rendered by the next `ocx pull` rather than
    /// collected content.
    #[test]
    fn the_toolchain_tree_sits_outside_every_gc_walked_store() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let toolchain = structure.toolchain.root().to_path_buf();

        for walked in [
            structure.packages.root(),
            structure.layers.root(),
            structure.blobs.root(),
            structure.shims.root(),
        ] {
            assert!(
                !toolchain.starts_with(walked),
                "the toolchain tree must not live inside the GC-walked {walked:?}"
            );
            assert!(
                !walked.starts_with(&toolchain),
                "a GC-walked store must not live inside the toolchain tree ({walked:?})"
            );
        }
    }

    #[test]
    fn deferred_trees_live_under_the_generation_with_an_l_marker() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let generation = crate::launcher_generation::LauncherGeneration::from_hex("0123456789abcdef").unwrap();

        assert_eq!(structure.deferred_root(), Path::new("/ocx/deferred"));
        let deferred = structure.deferred(&generation);
        assert_eq!(deferred.root(), Path::new("/ocx/deferred/0123456789abcdef"));
        assert!(
            !deferred.root().starts_with(structure.shims.root()),
            "a deferred tree never lands under shims/, which an older ocx owns"
        );
    }

    // ── rule-set pin paths ───────────────────────────────────────────────────

    #[test]
    fn pin_paths_built_from_parsed_identifier() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let repository = ocx_oci::PackageRef::new_registry("ocx/patches/org", "registry.corp:5000");

        let dir = structure.patch_rule_set_pins(&repository);

        let expected = Path::new("/ocx")
            .join("state")
            .join("patch-rule-sets")
            .join("pins")
            .join(slugify("registry.corp:5000"))
            .join("ocx")
            .join("patches")
            .join("org");
        assert_eq!(dir, expected);
        assert!(dir.starts_with(structure.patch_rule_set_pins_root()));
        assert_eq!(
            structure.patch_rule_set_pins_root(),
            Path::new("/ocx").join("state").join("patch-rule-sets").join("pins")
        );
    }

    #[test]
    fn pin_directory_ignores_the_tag_and_digest_of_the_identifier() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let bare = ocx_oci::PackageRef::new_registry("ocx/patches/org", "registry.corp");
        let tagged = bare.clone_with_tag("1");
        let pinned = bare.clone_with_digest(ocx_oci::Digest::Sha256("a".repeat(64)));

        assert_eq!(
            structure.patch_rule_set_pins(&bare),
            structure.patch_rule_set_pins(&tagged)
        );
        assert_eq!(
            structure.patch_rule_set_pins(&bare),
            structure.patch_rule_set_pins(&pinned)
        );
    }

    /// ADR § 12.2 / § 15.8: a state path is built from a parsed `Digest` and a parsed identifier, never from a raw
    /// string read out of `current.toml`, a document or a pin.
    #[test]
    fn state_paths_built_from_parsed_digest_and_identifier_only() {
        use ocx_config::chain_state::ChainPaths;

        // A string that names a path never becomes a digest or an identifier, so no path can be built from it.
        for hostile in [
            "sha256:../../../etc/passwd",
            "sha256:/etc/passwd",
            "../sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "md5:d41d8cd98f00b204e9800998ecf8427e",
        ] {
            assert!(ocx_oci::Digest::try_from(hostile).is_err(), "{hostile}");
        }
        for hostile in ["registry.corp/../../etc/passwd:1", "registry.corp/a/../b:1", "../x:1"] {
            assert!(ocx_oci::PackageRef::parse(hostile).is_err(), "{hostile}");
        }

        // A parsed digest builds exactly `documents/<algorithm>-<hex>.toml` under the chain root.
        let hex = "ab".repeat(32);
        let digest = ocx_oci::Digest::try_from(format!("sha256:{hex}").as_str()).unwrap();
        let chain = ChainPaths::for_home(Path::new("/ocx"));
        assert_eq!(
            chain.document(&digest),
            Path::new("/ocx")
                .join("state")
                .join("config-chain")
                .join("documents")
                .join(format!("sha256-{hex}.toml"))
        );

        // The hex is folded to lowercase at the parse, so one digest has one file name.
        let upper = ocx_oci::Digest::try_from(format!("sha256:{}", hex.to_uppercase()).as_str()).unwrap();
        assert_eq!(chain.document(&upper), chain.document(&digest));

        // A parsed identifier builds a pin directory under the pins root, whatever its tag.
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let repository = ocx_oci::PackageRef::parse("registry.corp:5000/ocx/patches/org:1").unwrap();
        let dir = structure.patch_rule_set_pins(&repository);
        assert!(dir.starts_with(structure.patch_rule_set_pins_root()));
        assert!(!dir.components().any(|part| part == std::path::Component::ParentDir));

        // The pointer is the raw string source: a path in a digest field makes it unusable, and nothing is read.
        let home = tempfile::tempdir().unwrap();
        let paths = ChainPaths::for_home(home.path());
        let state = ocx_config::chain_state::ChainState {
            format: ocx_config::chain_state::ChainState::FORMAT,
            written_by: "0.7.0".into(),
            resolved_at: "2026-12-04T10:00:00Z".into(),
            seed: "registry.corp/ocx/config:1".into(),
            seed_digest: None,
            root: "registry.corp/ocx/config:1".into(),
            root_version: None,
            moved: true,
            seed_config_digest: Some(digest.clone()),
            config_layers: Vec::new(),
        };
        ocx_config::chain_state::write_pointer(&paths, &state).unwrap();
        let written = std::fs::read_to_string(paths.pointer()).unwrap();
        let named = format!("sha256:{hex}");
        assert!(written.contains(&named));
        assert_eq!(ocx_config::chain_state::read_pointer(&paths).unwrap(), Some(state));

        std::fs::write(paths.pointer(), written.replace(&named, "sha256:../../../outside")).unwrap();
        assert_eq!(
            ocx_config::chain_state::read_pointer(&paths),
            Err(ocx_config::chain_state::ChainUnusable::PointerTorn)
        );
    }

    #[test]
    fn pin_tree_is_disjoint_from_descriptor_and_companion_state() {
        let structure = FileStructure::with_root(std::path::PathBuf::from("/ocx"));
        let repository = ocx_oci::PackageRef::new_registry("ocx/patches/org", "registry.corp");

        let pins = structure.patch_rule_set_pins(&repository);
        assert!(
            !pins.starts_with(
                structure
                    .patch_descriptor_path(&repository)
                    .parent()
                    .unwrap()
                    .parent()
                    .unwrap()
            )
        );
        assert!(
            !structure
                .patch_companion_path(&repository)
                .starts_with(structure.patch_rule_set_pins_root())
        );
    }
}
