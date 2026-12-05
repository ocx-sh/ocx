// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! What one command did to packages, collected for the caller that reports it.
//!
//! The manager appends one entry per package set up (never per waiter) and the caller drains the
//! log once when the command is over. A manager without a log appends nothing.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ocx_oci::{PinnedPackageRef, Platform};
use ocx_util::singleflight::SharedError;

/// What happened to a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Installed with a candidate link.
    Installed,
    /// Pulled into the store.
    Pulled,
    /// Removed.
    Removed,
}

/// How the operation ended.
#[derive(Debug, Clone)]
pub enum ActivityOutcome {
    /// The operation completed.
    Success,
    /// A singleflight leader's setup failed after the package resolved. Carries the leader's error,
    /// whose `source()` is the typed error the exit-code classifier knows.
    Failure(SharedError),
}

/// A package's part in the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Named by the command.
    Root,
    /// Pulled in by a root.
    Dependency,
    /// Pulled as a patch companion of a root.
    Companion,
}

impl Role {
    /// The strongest of several roles one digest held in a run wins its record.
    fn precedence(self) -> u8 {
        match self {
            Self::Root => 2,
            Self::Dependency => 1,
            Self::Companion => 0,
        }
    }
}

/// One package's part in a command.
#[derive(Debug, Clone)]
pub struct PackageActivity {
    /// The package at its digest.
    pub pinned: PinnedPackageRef,
    /// The platform it was set up for, when known.
    pub platform: Option<Platform>,
    /// What happened.
    pub action: Action,
    /// Whether it worked. The fields below are meaningful for [`ActivityOutcome::Success`] only.
    pub outcome: ActivityOutcome,
    /// Root, dependency or companion.
    pub role: Role,
    /// The package was already in the store.
    pub store_hit: bool,
    /// Descriptor sizes of the layers this package fetched as layer leader that were not in the layer
    /// store; `0` when it fetched none, and for a store hit.
    pub download_size: u64,
    /// Wall time of `PackageManager::resolve`; `None` when the setup ran no resolve.
    pub resolve: Option<Duration>,
    /// Wall time of the whole layer phase (fetch, unpack, and waiting on layers other packages lead),
    /// set only when this package fetched at least one layer itself.
    pub download: Option<Duration>,
    /// Wall time from layer assembly through the move into the store, excluding dependency setup; set
    /// when the package was not a store hit.
    pub extract: Option<Duration>,
}

#[derive(Default)]
struct State {
    entries: Vec<PackageActivity>,
    roots: HashSet<PinnedPackageRef>,
}

/// The entries of one command, shared by every clone of the manager that carries it.
///
/// The lock is held only to push or take, never across an `.await`.
#[derive(Clone, Default)]
pub struct ActivityLog {
    state: Arc<Mutex<State>>,
}

impl ActivityLog {
    /// An empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one entry.
    pub fn record(&self, entry: PackageActivity) {
        self.lock().entries.push(entry);
    }

    /// Appends the failure of a setup whose package had already resolved, so it has a verified identity.
    ///
    /// Call from the singleflight leader only. A failure before resolve has no pinned digest and is
    /// never recorded, since the registry never confirmed the name.
    pub fn record_failure(&self, pinned: &PinnedPackageRef, role: Role, action: Action, error: SharedError) {
        self.record(PackageActivity {
            pinned: pinned.clone(),
            platform: None,
            action,
            outcome: ActivityOutcome::Failure(error),
            role,
            store_hit: false,
            download_size: 0,
            resolve: None,
            download: None,
            extract: None,
        });
    }

    /// Registers a root's pinned identity as soon as it resolves, apart from the setup entries, so a
    /// root that waits on its own dependency path or fails still drains with role `Root`.
    pub fn record_roots(&self, roots: impl IntoIterator<Item = PinnedPackageRef>) {
        self.lock().roots.extend(roots);
    }

    /// Takes every entry and empties the log, one record per `registry/repository@digest`.
    ///
    /// The role is `Root` when the digest is among the recorded roots, else the
    /// strongest its entries say (`Root`, `Dependency`, `Companion`); `Installed` wins over `Pulled`.
    /// The performance fields come from the entry that fetched (the first with `store_hit` false, else
    /// the first recorded), so an entry that only marks an action must carry `store_hit: true`.
    /// The tag qualifier is the root entry's, else the smallest. A `Removed` entry and a failure are
    /// each their own record, so an install and a removal, or a failure and a success, of one digest
    /// stay two records; of several failures the smallest error message wins. The result is ordered by
    /// identifier string, removals after the other record of the same digest: arrival order is a race.
    pub fn drain(&self) -> Vec<PackageActivity> {
        let State { entries, roots } = std::mem::take(&mut *self.lock());
        let roots: HashSet<PinnedPackageRef> = roots.iter().map(PinnedPackageRef::strip_advisory).collect();

        let mut groups: HashMap<(PinnedPackageRef, bool, bool), Vec<PackageActivity>> = HashMap::new();
        for entry in entries {
            let failed = matches!(entry.outcome, ActivityOutcome::Failure(_));
            let key = (entry.pinned.strip_advisory(), entry.action == Action::Removed, failed);
            groups.entry(key).or_default().push(entry);
        }

        let mut merged: Vec<((String, bool, bool), PackageActivity)> = groups
            .into_iter()
            .filter_map(|((identity, removed, failed), group)| {
                let named_as_root = roots.contains(&identity);
                Some(((identity.to_string(), removed, failed), merge(&group, named_as_root)?))
            })
            .collect();
        merged.sort_by(|a, b| a.0.cmp(&b.0));
        merged.into_iter().map(|(_, record)| record).collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One record from every entry for one package; `None` only for an empty group.
fn merge(group: &[PackageActivity], named_as_root: bool) -> Option<PackageActivity> {
    let mut record = group
        .iter()
        .min_by_key(|e| match &e.outcome {
            // Arrival order is a race: pick the same failure whichever leader finished first.
            ActivityOutcome::Failure(error) => (e.store_hit, error.to_string()),
            ActivityOutcome::Success => (e.store_hit, String::new()),
        })?
        .clone();
    // The advisory tag is arrival-order noise: pin it to the root entry's, else the smallest.
    let tagged = |root_only: bool| {
        group
            .iter()
            .filter(|e| e.pinned.tag().is_some() && (!root_only || e.role == Role::Root))
            .min_by(|a, b| a.pinned.tag().cmp(&b.pinned.tag()))
    };
    if let Some(chosen) = tagged(true).or_else(|| tagged(false)) {
        record.pinned = chosen.pinned.clone();
    }
    if group.iter().any(|e| e.action == Action::Installed) {
        record.action = Action::Installed;
    }
    record.role = if named_as_root {
        Role::Root
    } else {
        group
            .iter()
            .map(|e| e.role)
            .max_by_key(|role| role.precedence())
            .unwrap_or(record.role)
    };
    if record.platform.is_none() {
        record.platform = group.iter().find_map(|e| e.platform.clone());
    }
    Some(record)
}

#[cfg(test)]
impl ActivityLog {
    /// How many entries are recorded, before `drain` merges them per package.
    pub(crate) fn recorded(&self) -> usize {
        self.lock().entries.len()
    }
}

#[cfg(test)]
mod tests {
    use ocx_oci::{Digest, PackageRef};

    use super::*;

    fn pinned(repository: &str, tag: Option<&str>, fill: &str) -> PinnedPackageRef {
        let mut package = PackageRef::new_registry(repository, "example.com");
        if let Some(tag) = tag {
            package = package.clone_with_tag(tag);
        }
        PinnedPackageRef::pin(&package, Digest::Sha256(fill.repeat(64)))
    }

    fn entry(pinned: PinnedPackageRef, action: Action, role: Role, store_hit: bool) -> PackageActivity {
        PackageActivity {
            pinned,
            platform: None,
            action,
            outcome: ActivityOutcome::Success,
            role,
            store_hit,
            download_size: 0,
            resolve: None,
            download: None,
            extract: None,
        }
    }

    /// One digest seen under two tags reports the root entry's tag, else the smallest, whatever
    /// the arrival order.
    #[test]
    fn the_reported_tag_does_not_depend_on_arrival_order() {
        let dependency = pinned("acme/tool", Some("3"), "a");
        let root = pinned("acme/tool", Some("3.28"), "a");
        let tags = |first: &PinnedPackageRef, second: &PinnedPackageRef, roles: (Role, Role)| {
            let log = ActivityLog::new();
            log.record(entry(first.clone(), Action::Pulled, roles.0, true));
            log.record(entry(second.clone(), Action::Pulled, roles.1, true));
            log.drain()[0].pinned.tag().map(str::to_owned)
        };

        for (a, b, roles) in [
            (&root, &dependency, (Role::Root, Role::Dependency)),
            (&dependency, &root, (Role::Dependency, Role::Root)),
        ] {
            assert_eq!(tags(a, b, roles).as_deref(), Some("3.28"), "root entry wins");
        }
        for (a, b) in [(&root, &dependency), (&dependency, &root)] {
            assert_eq!(
                tags(a, b, (Role::Dependency, Role::Dependency)).as_deref(),
                Some("3"),
                "smallest tag without a root entry"
            );
        }
    }

    /// A root that lost the singleflight race to its own dependency path is recorded once, as the
    /// dependency-role setup entry, yet stays a root.
    #[test]
    fn a_root_that_waited_is_still_root() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", Some("1.0"), "a");
        log.record_roots([tool.clone()]);
        log.record(entry(tool.strip_advisory(), Action::Pulled, Role::Dependency, false));

        let drained = log.drain();

        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].role, Role::Root);
    }

    /// One digest recorded under several roles reports the strongest: root, then dependency, then
    /// companion, whichever entry fetched.
    #[test]
    fn a_companion_yields_to_a_dependency_and_to_a_root() {
        let log = ActivityLog::new();
        let patch = pinned("acme/patch", None, "a");
        let shared = pinned("acme/shared", None, "b");
        let tool = pinned("acme/tool", None, "c");
        let named = pinned("acme/named", None, "d");
        log.record(entry(patch, Action::Pulled, Role::Companion, false));
        log.record(entry(shared.clone(), Action::Pulled, Role::Companion, false));
        log.record(entry(shared, Action::Pulled, Role::Dependency, true));
        log.record(entry(tool.clone(), Action::Pulled, Role::Companion, false));
        log.record(entry(tool, Action::Pulled, Role::Root, true));
        log.record(entry(named.clone(), Action::Pulled, Role::Companion, false));
        log.record_roots([named]);

        let roles: Vec<(String, Role)> = log
            .drain()
            .iter()
            .map(|e| (e.pinned.repository().to_string(), e.role))
            .collect();

        assert_eq!(
            roles,
            [
                ("acme/named".to_string(), Role::Root),
                ("acme/patch".to_string(), Role::Companion),
                ("acme/shared".to_string(), Role::Dependency),
                ("acme/tool".to_string(), Role::Root),
            ]
        );
    }

    /// The store hit says nothing about the cost; the entry that fetched does.
    #[test]
    fn the_fetching_entry_keeps_its_performance_fields() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", None, "a");
        let mut fetched = entry(tool.clone(), Action::Pulled, Role::Dependency, false);
        fetched.download_size = 4096;
        fetched.resolve = Some(Duration::from_millis(5));
        fetched.download = Some(Duration::from_millis(40));
        fetched.extract = Some(Duration::from_millis(7));
        log.record(entry(tool.clone(), Action::Pulled, Role::Dependency, true));
        log.record(fetched);

        let drained = log.drain();

        assert_eq!(drained.len(), 1);
        assert!(!drained[0].store_hit);
        assert_eq!(drained[0].download_size, 4096);
        assert_eq!(drained[0].download, Some(Duration::from_millis(40)));
        assert_eq!(drained[0].extract, Some(Duration::from_millis(7)));
    }

    #[test]
    fn installed_wins_over_pulled_and_keeps_the_fetching_fields() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", None, "a");
        let mut fetched = entry(tool.clone(), Action::Pulled, Role::Root, false);
        fetched.download_size = 10;
        log.record(fetched);
        log.record(entry(tool, Action::Installed, Role::Root, true));

        let drained = log.drain();

        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].action, Action::Installed);
        assert_eq!(drained[0].download_size, 10);
        assert!(!drained[0].store_hit);
    }

    /// An install and a removal of one digest are two records; removals follow the other record.
    #[test]
    fn a_removal_is_its_own_record() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", None, "a");
        log.record(entry(tool.clone(), Action::Removed, Role::Root, false));
        log.record(entry(tool, Action::Installed, Role::Root, true));

        let actions: Vec<Action> = log.drain().iter().map(|e| e.action).collect();

        assert_eq!(actions, [Action::Installed, Action::Removed]);
    }

    /// Arrival order is a race, so the drain orders by identifier; a second drain finds nothing.
    #[test]
    fn drain_orders_by_identifier_and_empties_the_log() {
        let log = ActivityLog::new();
        log.record(entry(pinned("zeta/tool", None, "b"), Action::Pulled, Role::Root, false));
        log.record(entry(
            pinned("alpha/tool", None, "c"),
            Action::Pulled,
            Role::Root,
            false,
        ));

        let repositories: Vec<String> = log.drain().iter().map(|e| e.pinned.repository().to_string()).collect();

        assert_eq!(repositories, ["alpha/tool", "zeta/tool"]);
        assert!(log.drain().is_empty());
    }

    /// Two tags of one digest are one package.
    #[test]
    fn entries_for_one_digest_under_two_tags_merge() {
        let log = ActivityLog::new();
        log.record(entry(
            pinned("acme/tool", Some("1"), "a"),
            Action::Pulled,
            Role::Root,
            false,
        ));
        log.record(entry(
            pinned("acme/tool", Some("1.0"), "a"),
            Action::Pulled,
            Role::Dependency,
            true,
        ));

        assert_eq!(log.drain().len(), 1);
    }

    fn failure(error: &str) -> SharedError {
        SharedError::for_test(std::io::Error::other(error.to_owned()))
    }

    /// A failure and a success of one digest stay two records, the success first.
    #[test]
    fn a_failure_is_its_own_record() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", Some("1.0"), "a");
        log.record_failure(&tool, Role::Root, Action::Pulled, failure("boom"));
        log.record(entry(tool.clone(), Action::Pulled, Role::Dependency, false));

        let drained = log.drain();

        assert_eq!(drained.len(), 2);
        assert!(matches!(drained[0].outcome, ActivityOutcome::Success));
        assert!(matches!(drained[1].outcome, ActivityOutcome::Failure(_)));
    }

    /// A post-resolve failure is one root/pulled record at the pinned identity, with no platform.
    #[test]
    fn a_failure_keeps_the_pinned_identity_and_the_role() {
        let log = ActivityLog::new();
        let tool = pinned("acme/tool", Some("1.0"), "a");
        log.record_failure(&tool, Role::Root, Action::Pulled, failure("boom"));

        let drained = log.drain();

        assert_eq!(drained.len(), 1);
        let ActivityOutcome::Failure(error) = &drained[0].outcome else {
            panic!("expected a failure, got {:?}", drained[0].outcome);
        };
        assert_eq!(error.to_string(), "boom");
        assert_eq!(drained[0].action, Action::Pulled);
        assert_eq!(drained[0].role, Role::Root);
        assert_eq!(drained[0].pinned, tool);
        assert!(drained[0].platform.is_none());
        assert!(!drained[0].store_hit);
    }

    /// Two leaders failing one digest give one record, the same one whichever finished first, with
    /// the strongest role.
    #[test]
    fn failures_of_one_digest_merge_deterministically() {
        let tool = pinned("acme/tool", None, "a");
        let message = |first: (Role, &str), second: (Role, &str)| {
            let log = ActivityLog::new();
            log.record_failure(&tool, first.0, Action::Pulled, failure(first.1));
            log.record_failure(&tool, second.0, Action::Pulled, failure(second.1));
            let drained = log.drain();
            assert_eq!(drained.len(), 1);
            assert_eq!(drained[0].role, Role::Root);
            let ActivityOutcome::Failure(error) = &drained[0].outcome else {
                panic!("expected a failure");
            };
            error.to_string()
        };

        let one = message((Role::Dependency, "b"), (Role::Root, "a"));
        let other = message((Role::Root, "a"), (Role::Dependency, "b"));

        assert_eq!(one, "a");
        assert_eq!(other, "a");
    }
}
