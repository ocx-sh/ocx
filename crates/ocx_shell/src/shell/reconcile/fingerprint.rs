// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The watch-set fingerprint compared against [`SessionCache::fp`](ocx_config::exec_state::SessionCache::fp) to decide whether the environment is stale.

use std::path::{Path, PathBuf};

/// Fold the watch set into the session cache's `fp`, the **only** definition of what makes an environment stale.
///
/// Blocking: one `stat` per member.
pub fn fingerprint(
    watch_paths: &[PathBuf],
    project_dir: Option<&Path>,
    // Raw `OCX_CONSENT_*` values, or a grant exported in another terminal never expires the cached `inert` verdict.
    consent_paths: Option<&str>,
    consent_namespaces: Option<&str>,
    use_version: Option<&str>,
) -> String {
    use sha2::Digest as _;

    let mut hasher = sha2::Sha256::new();
    fold(&mut hasher, "ocx", env!("CARGO_PKG_VERSION").as_bytes());
    fold_optional(
        &mut hasher,
        "dir",
        project_dir.map(|dir| dir.as_os_str().as_encoded_bytes()),
    );

    for path in watch_paths {
        fold(&mut hasher, "path", path.as_os_str().as_encoded_bytes());
        // `metadata`, not `symlink_metadata`, to agree with the shell-side newer-than test.
        match std::fs::metadata(path) {
            Ok(meta) => {
                fold(&mut hasher, "present", &[1]);
                fold(&mut hasher, "size", &meta.len().to_le_bytes());
                fold(&mut hasher, "mtime", &mtime_bytes(&meta));
            }
            // Folded, not skipped, so a tier file that appears reads as a change. A dangling link folds apart,
            // or one replacing an absent member leaves the gate's "exists" term in place.
            Err(_) => fold(&mut hasher, "present", &[if path.is_symlink() { 2 } else { 0 }]),
        }
    }

    fold_optional(&mut hasher, "consent_paths", consent_paths.map(str::as_bytes));
    fold_optional(&mut hasher, "consent_namespaces", consent_namespaces.map(str::as_bytes));
    fold_optional(&mut hasher, "use_version", use_version.map(str::as_bytes));

    hex::encode(hasher.finalize())
}

/// [`GRANT_SIGNALS`](ocx_config::shell::GRANT_SIGNALS) as declarations, in its order; a test holds the two equal.
static GRANT_SIGNAL_VARS: [&ocx_env::EnvVar; 3] = [
    &ocx_env::OCX_CONSENT_PATHS,
    &ocx_env::OCX_CONSENT_NAMESPACES,
    &ocx_env::OCX_USE_VERSION,
];

/// [`fingerprint`] (blocking) over this process's [`GRANT_SIGNALS`](ocx_config::shell::GRANT_SIGNALS) environment.
///
/// The one reader for `ocx self activate --reconcile` and `ocx shell state`, so both compute the same value.
#[must_use]
pub fn current_fingerprint(watch_paths: &[PathBuf], project_dir: Option<&Path>) -> String {
    // Verbatim: an empty grant folds differently from an unset one.
    let [consent_paths, consent_namespaces, use_version] =
        GRANT_SIGNAL_VARS.map(|var| var.get_raw().and_then(|value| value.into_string().ok()));
    fingerprint(
        watch_paths,
        project_dir,
        consent_paths.as_deref(),
        consent_namespaces.as_deref(),
        use_version.as_deref(),
    )
}

/// The watch set with each member's presence sampled **once**.
///
/// The membership digest and the baked gate both read presence from this one snapshot; sampling twice lets a
/// file that vanishes between the samples bake a gate that disagrees with the digest recorded beside it.
///
/// Presence is `None` for a link with no target: shells and .NET disagree on whether it exists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchSet {
    members: Vec<(PathBuf, Option<bool>)>,
}

impl WatchSet {
    /// Stat every member once. Blocking: call it from `spawn_blocking` on the async runtime.
    #[must_use]
    pub fn sample(paths: Vec<PathBuf>) -> Self {
        let members = paths
            .into_iter()
            .map(|path| {
                let present = path.exists();
                let presence = (present || !path.is_symlink()).then_some(present);
                (path, presence)
            })
            .collect();
        Self { members }
    }

    /// A snapshot with presence given rather than stat'd, for paths a filesystem cannot hold (macOS rejects
    /// non-UTF-8 names).
    #[cfg(test)]
    pub(crate) fn with_presence(members: Vec<(PathBuf, Option<bool>)>) -> Self {
        Self { members }
    }

    /// The member paths, in order, for the content fold.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.members.iter().map(|(path, _)| path.as_path())
    }

    /// Each member with the presence recorded at sampling.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, Option<bool>)> {
        self.members.iter().map(|(path, presence)| (path.as_path(), *presence))
    }
}

/// The **membership** digest of the ordered watch-path list, recorded in [`SessionCache::ws`](ocx_config::exec_state::SessionCache::ws).
///
/// It moves when the list does or when a member's presence does (the gate bakes a term from it), which is
/// when the gate baked into the hook body is out of date. Content is not folded.
#[must_use]
pub fn watch_set_fingerprint(watch: &WatchSet) -> String {
    use sha2::Digest as _;

    let mut hasher = sha2::Sha256::new();
    for (path, presence) in watch.iter() {
        fold(&mut hasher, "path", path.as_os_str().as_encoded_bytes());
        fold(&mut hasher, "present", &[presence.map_or(2, u8::from)]);
    }
    hex::encode(hasher.finalize())[..16].to_owned()
}

/// The watch set's member paths, in the order [`fingerprint`] folds them and the hook body carries them.
///
/// **Candidates, not survivors**: an absent path is a member, since one appearing is the change to notice.
pub fn watch_paths(
    file_structure: &ocx_store::file_structure::FileStructure,
    project_config: Option<&Path>,
    project_key: Option<&str>,
    recorded_tiers: Option<&[PathBuf]>,
) -> Vec<PathBuf> {
    watch_paths_in(
        file_structure,
        project_config,
        project_key,
        recorded_tiers,
        ocx_config::exec_state::received::policy(),
    )
}

/// [`watch_paths`] with the received policy named: `OCX_NO_CONFIG` at its env tier decides which
/// tiers the loader read, so it decides which the set derives.
fn watch_paths_in(
    file_structure: &ocx_store::file_structure::FileStructure,
    project_config: Option<&Path>,
    project_key: Option<&str>,
    recorded_tiers: Option<&[PathBuf]>,
    received: Option<&ocx_config::exec_state::Policy>,
) -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(10);

    // The resolved config, never `<dir>/ocx.toml`: `OCX_PROJECT` may name another file, and `[env]` edits go unseen.
    if let Some(config) = project_config {
        paths.push(config.to_path_buf());
        if let Some(dir) = config.parent() {
            paths.push(dir.join("ocx.lock"));
        }
    }

    let home = file_structure.root();
    paths.push(home.join("ocx.toml"));
    paths.push(home.join("ocx.lock"));
    paths.push(file_structure.state.managed_config().snapshot_file());
    // A patch record change moves this stamp; without it an open shell keeps the old patch-supplied env.
    paths.push(file_structure.state.patch_state_stamp());
    // Without it a tool installed from another terminal stays missing here until a `cd`.
    paths.push(file_structure.state.packages_stamp());

    // `CARGO_PKG_VERSION` stays put when `self update` swaps a `-dev` binary, so watch the binary itself.
    paths.push(file_structure.ocx_install_bin_path());

    // The recorded tiers win: they include the `--config` overlay a per-prompt process cannot see.
    match recorded_tiers {
        Some(recorded) => paths.extend(recorded.iter().cloned()),
        None => {
            // Unconditional, as in the loader: `OCX_NO_CONFIG` does not prune the system tier's locked sections.
            paths.push(ocx_config::loader::ConfigLoader::system_path());
            let no_config = ocx_config::exec_state::received::relaxing_bool(
                &ocx_env::OCX_NO_CONFIG,
                received.and_then(|policy| policy.no_config),
            );
            if !no_config {
                paths.extend(ocx_config::loader::ConfigLoader::user_path());
                paths.extend(ocx_config::loader::ConfigLoader::home_path());
            }
            // The loader's own split, so the watch set is the set it reads: a non-UTF-8 value or an
            // over-long list loads nothing (the run is refused), so it watches nothing either.
            paths.extend(ocx_config::loader::ConfigLoader::config_list_entries(None).unwrap_or_default());
        }
    }

    // Without the consent stamp, a grant written in another terminal never expires the cached `inert` verdict.
    if let Some(key) = project_key {
        paths.push(file_structure.state.consent_stamp_file(key));
    }

    // A project's OCX version that `ocx pull` just installed: its record is new here, and its tools can be reported.
    if project_config.is_some() {
        paths.push(file_structure.state.ocx_version_records_dir());
    }

    paths
}

/// Absorb one named member, length-prefixed so two member lists never concatenate to the same bytes.
fn fold(hasher: &mut sha2::Sha256, tag: &str, bytes: &[u8]) {
    use sha2::Digest as _;
    hasher.update(tag.as_bytes());
    hasher.update([0u8]);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

/// [`fold`] with an explicit presence byte, so unset and set-but-empty differ.
fn fold_optional(hasher: &mut sha2::Sha256, tag: &str, bytes: Option<&[u8]>) {
    match bytes {
        Some(bytes) => {
            fold(hasher, tag, &[1]);
            fold(hasher, tag, bytes);
        }
        None => fold(hasher, tag, &[0]),
    }
}

/// The full mtime, never seconds-truncated, or a same-second, same-size edit is invisible.
fn mtime_bytes(meta: &std::fs::Metadata) -> Vec<u8> {
    let Ok(modified) = meta.modified() else {
        return Vec::new();
    };
    let (sign, delta) = match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(delta) => (1u8, delta),
        Err(before_epoch) => (0u8, before_epoch.duration()),
    };
    let mut bytes = Vec::with_capacity(13);
    bytes.push(sign);
    bytes.extend_from_slice(&delta.as_secs().to_le_bytes());
    bytes.extend_from_slice(&delta.subsec_nanos().to_le_bytes());
    bytes
}

#[cfg(test)]
mod fingerprint_tests {
    use std::path::PathBuf;

    use super::*;

    /// Every member of the watch set, folded once, with no consent channel set.
    fn fold(paths: &[PathBuf], project_dir: Option<&Path>) -> String {
        fingerprint(paths, project_dir, None, None, None)
    }

    fn write(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write fixture");
        path
    }

    /// A-14 — force an mtime collision explicitly. `std::fs::FileTimes` is the
    /// stdlib seam for this, so the forced-collision fixtures need no
    /// dev-dependency of their own.
    fn set_mtime(path: &Path, time: std::time::SystemTime) {
        let file = std::fs::File::options()
            .write(true)
            .open(path)
            .expect("open the fixture for set_times");
        file.set_times(std::fs::FileTimes::new().set_modified(time))
            .expect("set the fixture mtime");
    }

    fn unix_time(seconds: u64, nanos: u32) -> std::time::SystemTime {
        std::time::UNIX_EPOCH + std::time::Duration::new(seconds, nanos)
    }

    /// The fold reads [`GRANT_SIGNAL_VARS`] and the hook guard watches `GRANT_SIGNALS`; a grant one
    /// list names and the other does not is a stale `inert` verdict nothing expires.
    #[test]
    fn grant_signal_vars_declare_exactly_the_grant_signals() {
        assert_eq!(GRANT_SIGNAL_VARS.map(|var| var.name), ocx_config::shell::GRANT_SIGNALS);
    }

    /// An empty grant and an unset one fold to different fingerprints, as they did before the
    /// registry: the read is verbatim.
    #[test]
    fn current_fingerprint_folds_an_empty_grant_apart_from_an_unset_one() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_CONSENT_NAMESPACES);
        env.remove(&ocx_env::OCX_CONSENT_PATHS);
        let unset = current_fingerprint(&[], None);
        env.set(&ocx_env::OCX_CONSENT_PATHS, "");
        assert_ne!(current_fingerprint(&[], None), unset);
    }

    /// C-019 — the fold is deterministic: the same watch set folds to the same
    /// string, so an unchanged environment never reports itself stale.
    #[test]
    fn fingerprint_is_stable_for_an_unchanged_watch_set_c019() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let toml = write(dir.path(), "ocx.toml", "[tools]\n");
        let paths = vec![toml];

        assert_eq!(
            fold(&paths, Some(dir.path())),
            fold(&paths, Some(dir.path())),
            "an unchanged watch set must fold to the same fingerprint"
        );
    }

    /// C-019 member 8 — **presence** is folded, not only content: a tier file
    /// that did not exist becomes a change the moment it is created.
    #[test]
    fn fingerprint_changes_when_an_absent_member_appears_c019() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let absent = dir.path().join("config.toml");
        let paths = vec![absent.clone()];

        let before = fold(&paths, None);
        std::fs::write(&absent, "[shell]\n").expect("create the tier file");

        assert_ne!(
            before,
            fold(&paths, None),
            "creating a recorded config tier must change the fingerprint (C-019 member 8)"
        );
    }

    /// C-019 — size is folded, so an edit that keeps the mtime still moves the
    /// fingerprint when the length changes.
    #[test]
    fn fingerprint_changes_when_a_member_changes_size_c019() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let lock = write(dir.path(), "ocx.lock", "version = 3\n");
        let recorded = std::fs::metadata(&lock).expect("metadata").modified().expect("mtime");
        let paths = vec![lock.clone()];
        let before = fold(&paths, None);

        std::fs::write(&lock, "version = 3\n# a longer body\n").expect("rewrite");
        // A-14 — force the mtime collision explicitly rather than racing the
        // clock, so the assertion observes the *size* member and not the
        // filesystem's timestamp granularity.
        set_mtime(&lock, recorded);

        assert_ne!(before, fold(&paths, None), "a size change must move the fingerprint");
    }

    /// A-14 — the ceiling, stated as a test rather than discovered in the
    /// field: an unchanged `(mtime, size)` pair is invisible. Forced, never
    /// raced — the mtime is explicitly set back to the recorded value.
    /// EC-FS-001 — the same-second ceiling is an unchanged (mtime, size) pair, per A-14.
    #[test]
    fn fingerprint_ceiling_is_an_unchanged_mtime_size_pair_a14() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let lock = write(dir.path(), "ocx.lock", "aaaa");
        let recorded = std::fs::metadata(&lock).expect("metadata").modified().expect("mtime");
        let paths = vec![lock.clone()];
        let before = fold(&paths, None);

        std::fs::write(&lock, "bbbb").expect("rewrite, same length");
        set_mtime(&lock, recorded);

        assert_eq!(
            before,
            fold(&paths, None),
            "the named ceiling is that an unchanged (mtime, size) pair is invisible (A-14)"
        );
    }

    /// A-14 — the fold compares the **full** `SystemTime`, never a
    /// seconds-truncated value. Two mtimes inside the same second must produce
    /// different fingerprints.
    ///
    /// Skipped, with the probe asserted, on a filesystem that stores whole
    /// seconds. A-14 names FAT/exFAT (2 s) and NFS (1 s) as widening the ceiling
    /// and Windows as a first-class host for them, so asserting sub-second
    /// precision there would be a portability red about the *filesystem*, not
    /// about the fold. The probe is the skip's evidence: it reads the stored
    /// value back rather than assuming the write took.
    #[test]
    fn fingerprint_folds_subsecond_mtime_precision_a14() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let lock = write(dir.path(), "ocx.lock", "aaaa");
        let paths = vec![lock.clone()];

        set_mtime(&lock, unix_time(1_700_000_000, 0));
        let whole_second = fold(&paths, None);
        set_mtime(&lock, unix_time(1_700_000_000, 500_000_000));
        let stored = std::fs::metadata(&lock)
            .expect("metadata")
            .modified()
            .expect("mtime")
            .duration_since(std::time::UNIX_EPOCH)
            .expect("post-epoch");
        if stored.subsec_nanos() == 0 {
            // The filesystem discarded the sub-second half; there is nothing
            // for the fold to distinguish and the ceiling is the storage's.
            return;
        }

        assert_ne!(
            whole_second,
            fold(&paths, None),
            "a sub-second mtime difference must move the fingerprint — a seconds-truncated \
             fold would report these two as identical (A-14)"
        );
    }

    /// A-13 — the raw `OCX_CONSENT_PATHS` value folds in, so a grant exported
    /// from another terminal expires the cached `inert` verdict at the next
    /// prompt instead of waiting for a shell restart.
    #[test]
    fn fingerprint_folds_the_raw_consent_paths_value_a13() {
        let unset = fingerprint(&[], None, None, None, None);
        let granted = fingerprint(&[], None, Some("/work/proj"), None, None);

        assert_ne!(
            unset, granted,
            "OCX_CONSENT_PATHS must fold into fp (A-13) — without it the negative-consent \
             cache is unexpirable"
        );
    }

    /// Without the value in the fold, a version set in an open shell composes nothing new.
    #[test]
    fn a_changed_use_version_changes_the_fingerprint() {
        let unset = fingerprint(&[], None, None, None, None);
        let chosen = fingerprint(&[], None, None, None, Some("0.9.1"));
        assert_ne!(unset, chosen);
        assert_ne!(chosen, fingerprint(&[], None, None, None, Some("0.9.2")));
    }

    /// An installed OCX version appears as its record: a project's prompt watches for one, another does not.
    #[test]
    fn the_version_records_are_watched_in_a_project_only() {
        let home = tempfile::tempdir().expect("tempdir");
        let file_structure = ocx_store::file_structure::FileStructure::with_root(home.path().to_path_buf());
        let records = file_structure.state.ocx_version_records_dir();
        let project = home.path().join("app/ocx.toml");
        assert!(watch_paths(&file_structure, Some(&project), Some("key"), None).contains(&records));
        assert!(!watch_paths(&file_structure, None, None, None).contains(&records));
    }

    /// A-13 — same for `OCX_CONSENT_NAMESPACES`, and set-but-empty is a third
    /// state distinct from unset.
    #[test]
    fn fingerprint_folds_the_raw_consent_namespaces_value_a13() {
        let unset = fingerprint(&[], None, None, None, None);
        let empty = fingerprint(&[], None, None, Some(""), None);
        let granted = fingerprint(&[], None, None, Some("ocx.sh/acme"), None);

        assert_ne!(unset, empty, "set-but-empty must not fold as unset");
        assert_ne!(empty, granted, "the namespace value itself must fold");
    }

    /// C-019 member 7 — which project the CWD walk resolved is part of the
    /// fingerprint, so `cd`-ing between two projects is a change even when
    /// every watched file is untouched.
    /// EC-CFG-013 — the resolved project directory is folded into the fingerprint, so a scope switch moves it.
    #[test]
    fn fingerprint_folds_the_resolved_project_directory_c019() {
        let first = fingerprint(&[], Some(Path::new("/work/one")), None, None, None);
        let second = fingerprint(&[], Some(Path::new("/work/two")), None, None, None);
        let none = fingerprint(&[], None, None, None, None);

        assert_ne!(first, second, "a different project directory must fold differently");
        assert_ne!(first, none, "no project at all is its own state");
    }

    /// C-019 — the watch set is ordered: the fold is over the recorded list, so
    /// two different lists never collide by concatenation.
    #[test]
    fn fingerprint_distinguishes_member_order_c019() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let one = write(dir.path(), "a", "x");
        let two = write(dir.path(), "b", "y");

        assert_ne!(
            fold(&[one.clone(), two.clone()], None),
            fold(&[two, one], None),
            "the fold must be length-prefixed per member, not a plain concatenation"
        );
    }
}

#[cfg(test)]
mod watch_set_fingerprint_tests {
    use super::*;

    /// The membership digest must move when the **list** moves, which is the
    /// only signal that says the shell's baked gate is out of date (#347).
    #[test]
    fn a_changed_membership_changes_the_digest() {
        let before = sampled(&["/w/ocx.toml", "/w/ocx.lock"]);
        let after = sampled(&["/w/ocx.toml", "/w/ocx.lock", "/w/sub/ocx.toml"]);

        assert_ne!(
            watch_set_fingerprint(&before),
            watch_set_fingerprint(&after),
            "a member entering the set must be visible to the gate comparison"
        );
        // Built again from scratch rather than cloned: the digest has to depend
        // on the paths, not on the identity of the slice it was handed.
        let same_members = sampled(&["/w/ocx.toml", "/w/ocx.lock"]);
        assert_eq!(
            watch_set_fingerprint(&before),
            watch_set_fingerprint(&same_members),
            "the same list must fold to the same digest, or the gate is redefined every prompt"
        );
    }

    /// Order is part of the membership: the emitted gate carries the terms in
    /// this order, so two lists that differ only in order are two different
    /// gates and the comparison has to say so.
    #[test]
    fn order_is_part_of_the_membership() {
        let one = sampled(&["/w/a", "/w/b"]);
        let other = sampled(&["/w/b", "/w/a"]);

        assert_ne!(watch_set_fingerprint(&one), watch_set_fingerprint(&other));
    }

    /// A member that appears or vanishes changes the digest: the gate bakes a presence term per existing member.
    #[test]
    fn a_member_appearing_or_vanishing_changes_the_digest() {
        let directory = tempfile::tempdir().expect("a temp dir");
        let member = directory.path().join("ocx.lock");

        let absent = watch_set_fingerprint(&WatchSet::sample(vec![member.clone()]));
        std::fs::write(&member, b"x").expect("write");
        let present = watch_set_fingerprint(&WatchSet::sample(vec![member.clone()]));
        std::fs::remove_file(&member).expect("remove");

        assert_ne!(absent, present, "appearing must move the digest");
        assert_eq!(
            absent,
            watch_set_fingerprint(&WatchSet::sample(vec![member])),
            "vanishing must move it back"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_digests_apart_from_an_absent_member() {
        let directory = tempfile::tempdir().expect("a temp dir");
        let member = directory.path().join("ocx.lock");
        let watch = [member.clone()];
        let digests = || {
            (
                watch_set_fingerprint(&WatchSet::sample(watch.to_vec())),
                fingerprint(&watch, None, None, None, None),
            )
        };
        let absent = digests();
        std::os::unix::fs::symlink(directory.path().join("gone"), &member).expect("symlink");
        let dangling = digests();

        assert_ne!(absent.0, dangling.0, "or the gate is not redefined");
        assert_ne!(absent.1, dangling.1, "or a cached verdict skips the redefinition");
    }

    /// It folds **names only**. A member whose content moves is
    /// [`fingerprint`]'s business; conflating the two would redefine the gate on
    /// every `ocx.lock` edit, which is a fresh hook body emitted into the shell
    /// on most prompts.
    #[test]
    fn the_files_themselves_are_not_folded() {
        let directory = tempfile::tempdir().expect("a temp dir");
        let member = directory.path().join("ocx.lock");
        std::fs::write(&member, b"one").expect("write");
        let watch = [member.clone()];

        let before = watch_set_fingerprint(&WatchSet::sample(watch.to_vec()));
        std::fs::write(&member, b"a different length entirely").expect("rewrite");
        let after = watch_set_fingerprint(&WatchSet::sample(watch.to_vec()));

        assert_eq!(before, after, "content is `fingerprint`'s job, never this one");
        // …and the pairing that proves the sentence above is not vacuous: the
        // content fold *does* see the same edit.
        assert_ne!(
            fingerprint(&watch, None, None, None, None),
            {
                std::fs::write(&member, b"changed again, at a third length").expect("rewrite");
                fingerprint(&watch, None, None, None, None)
            },
            "the content fold must react to what this one ignores"
        );
    }

    /// A path that does not exist is a member, exactly as in [`watch_paths`] —
    /// no `stat` is reached at all, which is why this is free on the hot path.
    #[test]
    fn an_absent_member_still_folds() {
        let absent = sampled(&["/definitely/not/here/ocx.toml"]);
        assert_eq!(watch_set_fingerprint(&absent).len(), 16);
        assert_ne!(
            watch_set_fingerprint(&absent),
            watch_set_fingerprint(&WatchSet::default())
        );
    }

    /// Presence is read once, at sampling: a member that vanishes afterwards still folds as it was seen, so
    /// the digest and a gate baked from the same snapshot cannot disagree.
    #[test]
    fn presence_is_the_snapshot_not_the_disk() {
        let directory = tempfile::tempdir().expect("a temp dir");
        let member = directory.path().join("ocx.lock");
        std::fs::write(&member, b"x").expect("write");
        let snapshot = WatchSet::sample(vec![member.clone()]);
        let seen = watch_set_fingerprint(&snapshot);

        std::fs::remove_file(&member).expect("remove");

        assert_eq!(
            seen,
            watch_set_fingerprint(&snapshot),
            "the digest must come from the sampled presence, not a second stat"
        );
        assert_ne!(
            seen,
            watch_set_fingerprint(&WatchSet::sample(vec![member])),
            "a fresh sample after the removal must differ, or the pairing above proves nothing"
        );
    }

    fn sampled(paths: &[&str]) -> WatchSet {
        WatchSet::sample(paths.iter().map(PathBuf::from).collect())
    }
}

#[cfg(test)]
mod watch_path_tests {
    use super::*;
    use ocx_store::file_structure::FileStructure;

    /// C-019 — the project tier contributes **both** the project file and
    /// `ocx.lock`: `[env]` applies on its own authority independently of the
    /// lock, so watching locks alone would miss an `[env]`-only edit.
    #[test]
    fn watch_paths_carry_both_project_files_c019() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let project = Path::new("/work/proj");

        let paths = watch_paths(&file_structure, Some(&project.join("ocx.toml")), None, None);

        assert!(
            paths.contains(&project.join("ocx.toml")),
            "project ocx.toml is member 1"
        );
        assert!(
            paths.contains(&project.join("ocx.lock")),
            "project ocx.lock is member 2"
        );
    }

    /// C-019 members 3-5 — the global tier's pair and the managed-config
    /// snapshot are members whether or not a project resolved.
    #[test]
    fn watch_paths_carry_the_global_tier_without_a_project_c019() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));

        let paths = watch_paths(&file_structure, None, None, None);

        assert!(paths.contains(&PathBuf::from("/tmp/ocx_home/ocx.toml")));
        assert!(paths.contains(&PathBuf::from("/tmp/ocx_home/ocx.lock")));
        assert!(paths.contains(&file_structure.state.managed_config().snapshot_file()));
    }

    /// A-13 / A-33 — a **recorded** tier list is used verbatim, so the
    /// `--config` overlay a per-prompt process cannot re-derive still reaches
    /// the watch set. Without this the cached `inert` verdict is unexpirable
    /// for a grant made through that channel.
    ///
    /// Red state: drop the `Some(recorded)` arm so `watch_paths` always
    /// re-derives, and the explicit tier disappears from the watch set.
    #[test]
    fn watch_paths_use_the_recorded_tier_list_verbatim_a13() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let explicit = PathBuf::from("/etc/fleet/consent.toml");
        let recorded = vec![PathBuf::from("/etc/ocx/config.toml"), explicit.clone()];

        let with = watch_paths(&file_structure, None, None, Some(&recorded));
        let derived = watch_paths(&file_structure, None, None, None);

        assert!(
            with.contains(&explicit),
            "a recorded --config tier must reach the watch set (A-13, A-33); got: {with:?}"
        );
        assert!(
            !derived.contains(&explicit),
            "re-derivation structurally cannot see --config - that is why the list is recorded"
        );
    }

    #[test]
    fn fingerprint_watches_every_ocx_config_entry() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        let first = dir.path().join("a.toml");
        let second = dir.path().join("b.toml");
        std::fs::write(&first, "a").expect("write fixture");
        std::fs::write(&second, "b").expect("write fixture");
        let list = std::env::join_paths([&first, &second]).expect("paths without the separator");
        env.set(&ocx_env::OCX_CONFIG, list.to_str().expect("utf-8 tempdir"));
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));

        let paths = watch_paths(&file_structure, None, None, None);

        assert!(paths.contains(&first) && paths.contains(&second), "got: {paths:?}");
        let before = fingerprint(&paths, None, None, None, None);
        std::fs::write(&second, "b edited, longer").expect("edit the second entry");
        assert_ne!(
            before,
            fingerprint(&paths, None, None, None, None),
            "editing the second entry must expire a cached verdict"
        );
    }

    #[test]
    fn fingerprint_splits_ocx_config_with_the_loaders_rules() {
        let env = ocx_env::overrides::lock();
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let too_long =
            std::env::join_paths((0..=ocx_config::loader::MAX_CONFIG_LIST_ENTRIES).map(|i| format!("/x/{i}.toml")))
                .expect("paths without the separator");
        env.set(&ocx_env::OCX_CONFIG, too_long.to_str().expect("utf-8"));

        let paths = watch_paths(&file_structure, None, None, None);

        assert!(
            !paths.iter().any(|path| path.starts_with("/x")),
            "an over-long list is refused by the loader, so none of it is watched; got: {paths:?}"
        );
    }

    /// The re-derive fallback under `OCX_NO_CONFIG=1` watches the system tier
    /// and nothing below it — the same narrowing the loader records.
    ///
    /// Both halves, because either alone is half a proof: the system tier must
    /// be present (it still loads, for its locked sections) *and* the user /
    /// `$OCX_HOME` tiers must be absent (the flag genuinely prunes those). A
    /// fallback that dropped all three would leave an `inert` verdict
    /// unexpirable by an operator lock added at SYSTEM scope.
    ///
    /// Red state: put `system_path()` back inside the `if`, and the first
    /// assertion fails.
    #[test]
    fn watch_paths_under_no_config_re_derive_the_system_tier_and_nothing_below_it() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::OCX_NO_CONFIG, "1");
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));

        let paths = watch_paths(&file_structure, None, None, None);

        assert!(
            paths.contains(&ocx_config::loader::ConfigLoader::system_path()),
            "the system tier still loads under OCX_NO_CONFIG, so it stays watched; got: {paths:?}"
        );
        for pruned in ocx_config::loader::ConfigLoader::user_path()
            .into_iter()
            .chain(ocx_config::loader::ConfigLoader::home_path())
        {
            assert!(
                !paths.contains(&pruned),
                "OCX_NO_CONFIG prunes {} from the load, so watching it would be watching a file \
                 this invocation never read",
                pruned.display()
            );
        }
    }

    /// EC-SCOPE-010 — members 1-2 are the **resolved** project file and the
    /// lock beside it, never a hardcoded `<dir>/ocx.toml`.
    ///
    /// `OCX_PROJECT=/work/proj/custom.toml` is the explicit tier of
    /// `ConfigLoader::project_path`, and it is the only project override that
    /// reaches a per-prompt process — which is spawned with no `--project`. A
    /// set that names `ocx.toml` there watches a file that usually does not
    /// exist and never the one that decides, so an `[env]` edit to the real
    /// project file moves nothing the fingerprint folds.
    ///
    /// Both directions, so the negative is not vacuous: the resolved file must
    /// be present *and* the hardcoded spelling absent.
    ///
    /// Red state: put `dir.join("ocx.toml")` back and the first assertion
    /// fails.
    #[test]
    fn watch_paths_follow_a_received_no_config_when_the_variable_is_unset() {
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_NO_CONFIG);
        env.remove(&ocx_env::OCX_CONFIG);
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let received = ocx_config::exec_state::Policy {
            no_config: Some(true),
            ..Default::default()
        };
        let hermetic = watch_paths_in(&file_structure, None, None, None, Some(&received));
        let open = watch_paths_in(&file_structure, None, None, None, None);
        let pruned: Vec<PathBuf> = ocx_config::loader::ConfigLoader::user_path()
            .into_iter()
            .chain(ocx_config::loader::ConfigLoader::home_path())
            .collect();
        assert!(!pruned.is_empty(), "the control needs a tier that no_config prunes");
        for path in pruned {
            assert!(
                open.contains(&path),
                "control: {} is watched without no_config",
                path.display()
            );
            assert!(
                !hermetic.contains(&path),
                "a received no_config prunes {} from the load, so from the watch set",
                path.display()
            );
        }
    }

    /// EC-SCOPE-010: the watch set names the resolved project file, so an `OCX_PROJECT` with another filename reconciles on edit.
    #[test]
    fn watch_paths_name_the_resolved_project_file_not_a_hardcoded_ocx_toml() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let config = Path::new("/work/proj/custom.toml");

        let paths = watch_paths(&file_structure, Some(config), None, None);

        assert!(
            paths.contains(&config.to_path_buf()),
            "the file the loader resolved is member 1, whatever it is named; got: {paths:?}"
        );
        assert!(
            !paths.contains(&PathBuf::from("/work/proj/ocx.toml")),
            "a hardcoded ocx.toml watches a file this project does not have; got: {paths:?}"
        );
        assert!(
            paths.contains(&PathBuf::from("/work/proj/ocx.lock")),
            "the lock keeps its own name beside the project file; got: {paths:?}"
        );
    }

    /// A-13 member 9 — the consent stamp joins the watch set, which is what
    /// makes the cached `inert` verdict expirable by a grant written from
    /// another terminal.
    #[test]
    fn watch_paths_carry_the_consent_stamp_a13() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));

        let without = watch_paths(&file_structure, None, None, None);
        let with = watch_paths(
            &file_structure,
            Some(Path::new("/work/proj/ocx.toml")),
            Some("a1b2c3d4e5f60718"),
            None,
        );

        let stamp = file_structure.state.consent_stamp_file("a1b2c3d4e5f60718");
        assert!(with.contains(&stamp), "the consent stamp is a watch-set member (A-13)");
        assert!(!without.contains(&stamp), "no project key, no stamp member");
    }

    #[test]
    fn watch_paths_carry_the_install_stamps_after_the_managed_snapshot() {
        let file_structure = FileStructure::with_root(PathBuf::from("/tmp/ocx_home_nonexistent"));

        let paths = watch_paths(&file_structure, None, None, None);

        let snapshot = file_structure.state.managed_config().snapshot_file();
        let stamp = file_structure.state.patch_state_stamp();
        let snapshot_at = paths.iter().position(|p| *p == snapshot).expect("snapshot is a member");
        assert!(!stamp.exists(), "the stamp is absent, yet still a member");
        assert_eq!(paths.get(snapshot_at + 1), Some(&stamp));
        assert_eq!(paths.get(snapshot_at + 2), Some(&file_structure.state.packages_stamp()));
    }
}
