// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! An independent, deliberately naive reference for chain resolution, written from ADR § 7.7.2 prose
//! only. It enumerates every root-to-node path, applies the outermost-ancestor pin per path, compares
//! digests per repository and detects cycles by path membership. It shares no code with `resolve_chain`
//! and works on an abstract graph, never on reference strings.

use std::collections::{BTreeMap, BTreeSet};

use ocx_oci::Digest;

use super::{
    ChainCaps, ChainLookup, ChainOutcome, ChainRefusal, GraphNode, RepositoryKey, pinned_path_flags, resolve_chain,
};

/// Path-walk budget: a graph whose naive walk exceeds it is skipped, never compared.
pub(super) const MAX_PATH_VISITS: usize = 20_000;

/// One `extends` entry: a repository, a version label and whether the entry pins by digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry {
    pub repo: usize,
    pub version: usize,
    pub by_digest: bool,
}

/// Repositories are indices, a source identity is `(repository, class)`: the digest class of a version
/// label. Aliased repositories publish both labels under one digest ("two tags, one digest").
#[derive(Debug, Clone)]
pub(super) struct Graph {
    pub root: (usize, usize),
    pub versions: usize,
    pub aliased: BTreeSet<usize>,
    /// Keyed by `(repository, class)`; the document's `extends` list in order.
    pub nodes: BTreeMap<(usize, usize), Vec<Entry>>,
}

impl Graph {
    pub(super) fn class(&self, repo: usize, version: usize) -> usize {
        if self.aliased.contains(&repo) { 0 } else { version }
    }

    fn root_node(&self) -> (usize, usize) {
        (self.root.0, self.class(self.root.0, self.root.1))
    }
}

/// `(repository, in_repository, pinned_by_repository, pinned_class)`.
pub(super) type PinKey = (usize, usize, usize, usize);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConflictInfo {
    pub repo: usize,
    /// Class → the distinct ancestor paths (repositories, root first, node excluded) that reach it.
    pub by_class: BTreeMap<usize, BTreeSet<Vec<usize>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Expect {
    Resolved {
        order: Vec<(usize, usize)>,
        pins: BTreeSet<PinKey>,
    },
    Cycle,
    Conflict(Vec<ConflictInfo>),
    TooBig,
}

enum Stop {
    Cycle,
    TooBig,
}

type Env = BTreeMap<usize, (usize, usize)>;

struct Walk<'a> {
    graph: &'a Graph,
    budget: usize,
    visits: Vec<((usize, usize), Vec<usize>)>,
    pins: BTreeSet<PinKey>,
}

impl Walk<'_> {
    fn walk(&mut self, node: (usize, usize), env: &Env, path: &mut Vec<usize>) -> Result<(), Stop> {
        if path.contains(&node.0) {
            return Err(Stop::Cycle);
        }
        self.budget += 1;
        if self.budget > MAX_PATH_VISITS {
            return Err(Stop::TooBig);
        }
        let entries = self.graph.nodes.get(&node).cloned().unwrap_or_default();

        let mut children = Vec::new();
        for entry in &entries {
            let own = self.graph.class(entry.repo, entry.version);
            match env.get(&entry.repo) {
                Some(&(pinned_class, pinned_by)) => {
                    children.push((entry.repo, pinned_class));
                    if pinned_class != own {
                        self.pins.insert((entry.repo, node.0, pinned_by, pinned_class));
                    }
                }
                None => children.push((entry.repo, own)),
            }
        }
        let mut inner = env.clone();
        for entry in &entries {
            let own = self.graph.class(entry.repo, entry.version);
            inner.entry(entry.repo).or_insert((own, node.0));
        }

        path.push(node.0);
        for child in children {
            self.walk(child, &inner, path)?;
        }
        path.pop();
        self.visits.push((node, path.clone()));
        Ok(())
    }
}

/// The reference answer for `graph`.
pub(super) fn oracle(graph: &Graph) -> Expect {
    let mut walk = Walk {
        graph,
        budget: 0,
        visits: Vec::new(),
        pins: BTreeSet::new(),
    };
    match walk.walk(graph.root_node(), &Env::new(), &mut Vec::new()) {
        Err(Stop::Cycle) => return Expect::Cycle,
        Err(Stop::TooBig) => return Expect::TooBig,
        Ok(()) => {}
    }

    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    let mut classes: BTreeMap<usize, BTreeMap<usize, BTreeSet<Vec<usize>>>> = BTreeMap::new();
    for (node, ancestors) in &walk.visits {
        if seen.insert(*node) {
            order.push(*node);
        }
        classes
            .entry(node.0)
            .or_default()
            .entry(node.1)
            .or_default()
            .insert(ancestors.clone());
    }
    let conflicts: Vec<ConflictInfo> = classes
        .into_iter()
        .filter(|(_, by_class)| by_class.len() > 1)
        .map(|(repo, by_class)| ConflictInfo { repo, by_class })
        .collect();
    if conflicts.is_empty() {
        Expect::Resolved { order, pins: walk.pins }
    } else {
        Expect::Conflict(conflicts)
    }
}

/// What an ancestor's entry fixed for a repository on one path: the class, whether the pinner's own arrival was
/// pinned, and whether the entry names a digest.
type PinnedEnv = BTreeMap<usize, (usize, bool, bool)>;

fn walk_pinned(
    graph: &Graph,
    node: (usize, usize),
    env: &PinnedEnv,
    arrival_pinned: bool,
    out: &mut BTreeMap<(usize, usize), bool>,
) {
    *out.entry(node).or_insert(false) |= arrival_pinned;
    let entries = graph.nodes.get(&node).cloned().unwrap_or_default();
    let mut inner = env.clone();
    for entry in &entries {
        let own = graph.class(entry.repo, entry.version);
        inner
            .entry(entry.repo)
            .or_insert((own, arrival_pinned, entry.by_digest));
    }
    for entry in &entries {
        let own = graph.class(entry.repo, entry.version);
        let own_edge = arrival_pinned && entry.by_digest;
        let (class, pinned) = match env.get(&entry.repo) {
            // The digest came from the ancestor's entry; this entry also determined it only when it agrees.
            Some(&(class, pinner_pinned, pin_by_digest)) => {
                let pin_edge = pinner_pinned && pin_by_digest;
                (class, if class == own { own_edge || pin_edge } else { pin_edge })
            }
            None => (own, own_edge),
        };
        walk_pinned(graph, (entry.repo, class), &inner, pinned, out);
    }
}

/// ADR § 7.2.2: a node is on a pinned path when some path reaching it is digest-pinned on every edge that
/// determined its digest. Enumerates every path, so a shared subtree is walked again per arrival. Call only
/// on a graph the oracle resolved.
pub(super) fn oracle_pinned(graph: &Graph) -> BTreeMap<(usize, usize), bool> {
    let mut out = BTreeMap::new();
    walk_pinned(graph, graph.root_node(), &PinnedEnv::new(), true, &mut out);
    out
}

/// Last element of the longest common prefix of two ancestor paths (ADR: nearest common ancestor).
pub(super) fn nearest_common_ancestor(a: &[usize], b: &[usize]) -> usize {
    let shared = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    a[shared - 1]
}

// ── Fixture: the graph rendered into references and documents the resolver reads ──

pub(super) type Naming = fn(usize) -> String;

pub(super) fn plain_name(repo: usize) -> String {
    format!("reg.test/ocx/r{repo}")
}

/// Reverses the sort order of the plain names, so any order dependence on repository names shows.
pub(super) fn mirrored_name(repo: usize) -> String {
    format!("mirror.test/z/q{}", 99 - repo)
}

pub(super) fn digest_text(repo: usize, class: usize) -> String {
    format!("sha256:{:064x}", (repo as u128 + 1) * 1_000 + class as u128 + 1)
}

pub(super) fn digest_for(repo: usize, class: usize) -> Digest {
    Digest::try_from(digest_text(repo, class)).expect("valid digest")
}

fn tag_ref(name: Naming, repo: usize, version: usize) -> String {
    format!("{}:v{version}", name(repo))
}

fn entry_ref(graph: &Graph, name: Naming, entry: &Entry) -> String {
    if entry.by_digest {
        format!(
            "{}@{}",
            name(entry.repo),
            digest_text(entry.repo, graph.class(entry.repo, entry.version))
        )
    } else {
        tag_ref(name, entry.repo, entry.version)
    }
}

/// `registry/repository` part of a reference or repository key.
fn repository_part(text: &str) -> &str {
    text.split([':', '@']).next().unwrap_or(text)
}

#[derive(Debug, Clone)]
pub(super) struct Fixture {
    names: BTreeMap<String, usize>,
    refs: Vec<(String, Digest)>,
    nodes: Vec<GraphNode>,
    pub root: String,
}

impl ChainLookup for Fixture {
    fn digest_of(&self, reference: &str) -> Option<Digest> {
        if let Some((_, digest)) = reference.split_once('@') {
            return Digest::try_from(digest.to_string()).ok();
        }
        self.refs
            .iter()
            .find(|(candidate, _)| candidate == reference)
            .map(|(_, digest)| digest.clone())
    }

    fn node(&self, digest: &Digest) -> Option<&GraphNode> {
        self.nodes.iter().find(|node| &node.digest == digest)
    }
}

impl Fixture {
    pub(super) fn build(graph: &Graph, name: Naming) -> Self {
        let mut fixture = Self {
            names: BTreeMap::new(),
            refs: Vec::new(),
            nodes: Vec::new(),
            root: tag_ref(name, graph.root.0, graph.root.1),
        };
        for (&(repo, class), entries) in &graph.nodes {
            let digest = digest_for(repo, class);
            fixture.names.insert(name(repo), repo);
            fixture.nodes.push(GraphNode {
                repository: RepositoryKey::new(name(repo)),
                digest: digest.clone(),
                extends: entries.iter().map(|entry| entry_ref(graph, name, entry)).collect(),
                bytes: 1,
            });
            for version in 0..graph.versions {
                if graph.class(repo, version) == class {
                    fixture.refs.push((tag_ref(name, repo, version), digest.clone()));
                }
            }
        }
        fixture
    }

    /// The same lookup with its insertion order shuffled by `seed`.
    pub(super) fn permuted(&self, seed: u64) -> Self {
        let mut shuffled = self.clone();
        let mut lcg = Lcg::new(seed);
        lcg.shuffle(&mut shuffled.refs);
        lcg.shuffle(&mut shuffled.nodes);
        shuffled
    }

    /// The same references, but only the documents whose digest is in `keep`.
    pub(super) fn restricted_to(&self, keep: &BTreeSet<Digest>) -> Self {
        let mut restricted = self.clone();
        restricted.nodes.retain(|node| keep.contains(&node.digest));
        restricted
    }

    fn index_of(&self, text: &str) -> usize {
        self.names.get(repository_part(text)).copied().unwrap_or(usize::MAX)
    }
}

pub(super) fn caps() -> ChainCaps {
    ChainCaps {
        max_documents: 64,
        max_visits: 1_000_000,
        max_total_bytes: 1 << 30,
    }
}

pub(super) fn resolve(fixture: &Fixture) -> ChainOutcome {
    resolve_chain(&fixture.root, fixture, &caps())
}

/// An outcome in repository-index space, so renamed fixtures compare equal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Projection {
    Resolved {
        order: Vec<(usize, Digest)>,
        pins: BTreeSet<(usize, usize, usize, Digest)>,
    },
    Cycle,
    Conflict {
        repo: usize,
        /// Per conflicting digest: its ancestor path, the node itself dropped when a resolver includes it.
        paths: BTreeMap<Digest, Vec<usize>>,
        fix_site: usize,
    },
    Other(String),
}

pub(super) fn project(fixture: &Fixture, outcome: &ChainOutcome) -> Projection {
    match outcome {
        ChainOutcome::Resolved(resolution) => {
            let mut order = Vec::new();
            for layer in &resolution.layers {
                let Some(node) = fixture.node(&layer.digest) else {
                    return Projection::Other(format!("layer {} has no document", layer.reference));
                };
                order.push((fixture.index_of(node.repository.as_str()), layer.digest.clone()));
            }
            let pins = resolution
                .pins
                .iter()
                .map(|pin| {
                    (
                        fixture.index_of(pin.repository.as_str()),
                        fixture.index_of(&pin.overridden_in),
                        fixture.index_of(&pin.pinned_by),
                        pin.digest.clone(),
                    )
                })
                .collect();
            Projection::Resolved { order, pins }
        }
        ChainOutcome::Refused(ChainRefusal::Cycle { .. }) => Projection::Cycle,
        ChainOutcome::Refused(ChainRefusal::VersionConflict {
            repository,
            first,
            second,
            fix_site,
        }) => {
            let repo = fixture.index_of(repository.as_str());
            let strip = |path: &[String]| {
                let mut indices: Vec<usize> = path.iter().map(|text| fixture.index_of(text)).collect();
                if indices.last() == Some(&repo) {
                    indices.pop();
                }
                indices
            };
            let paths = BTreeMap::from([(first.0.clone(), strip(&first.1)), (second.0.clone(), strip(&second.1))]);
            Projection::Conflict {
                repo,
                paths,
                fix_site: fixture.index_of(fix_site),
            }
        }
        other => Projection::Other(format!("{other:?}")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Resolved,
    Cycle,
    Conflict,
    Skipped,
}

/// Compares the resolver's answer with the oracle's; `Err` carries the disagreement.
#[cfg(test)] // the module is test-only; the attribute tells the boundary scan, which reads files alone
pub(super) fn compare(
    graph: &Graph,
    fixture: &Fixture,
    outcome: &ChainOutcome,
    expect: &Expect,
) -> Result<Kind, String> {
    let actual = project(fixture, outcome);
    match (expect, &actual) {
        (Expect::TooBig, _) => Ok(Kind::Skipped),
        (Expect::Cycle, Projection::Cycle) => Ok(Kind::Cycle),
        (
            Expect::Resolved { order, pins },
            Projection::Resolved {
                order: got_order,
                pins: got_pins,
            },
        ) => {
            let want_order: Vec<(usize, Digest)> = order
                .iter()
                .map(|&(repo, class)| (repo, digest_for(repo, class)))
                .collect();
            let want_pins: BTreeSet<(usize, usize, usize, Digest)> = pins
                .iter()
                .map(|&(repo, inside, by, class)| (repo, inside, by, digest_for(repo, class)))
                .collect();
            if &want_order != got_order {
                return Err(format!(
                    "load order: oracle {want_order:?}, resolver {got_order:?}\n{graph:?}"
                ));
            }
            if &want_pins != got_pins {
                return Err(format!("pins: oracle {want_pins:?}, resolver {got_pins:?}\n{graph:?}"));
            }
            if let ChainOutcome::Resolved(resolution) = outcome {
                let pinned = oracle_pinned(graph);
                let want: Vec<bool> = resolution_nodes(graph, got_order)
                    .iter()
                    .map(|node| pinned.get(node).copied().unwrap_or(false))
                    .collect();
                let got = pinned_path_flags(resolution, true);
                if want != got {
                    return Err(format!("pinned path: oracle {want:?}, resolver {got:?}\n{graph:?}"));
                }
            }
            Ok(Kind::Resolved)
        }
        (Expect::Conflict(infos), Projection::Conflict { repo, paths, fix_site }) => {
            let Some(info) = infos.iter().find(|info| info.repo == *repo) else {
                return Err(format!(
                    "conflict on repository {repo}, oracle conflicts {infos:?}\n{graph:?}"
                ));
            };
            let known: BTreeSet<Digest> = info.by_class.keys().map(|&class| digest_for(*repo, class)).collect();
            if paths.len() != 2 || !paths.keys().all(|digest| known.contains(digest)) {
                return Err(format!(
                    "conflict digests {paths:?} not among oracle {known:?}\n{graph:?}"
                ));
            }
            // Path and fix-site are well defined only when one conflict has exactly one path per digest.
            if infos.len() == 1 && info.by_class.len() == 2 && info.by_class.values().all(|set| set.len() == 1) {
                let mut want_paths = Vec::new();
                for (&class, set) in &info.by_class {
                    let want = set.iter().next().expect("one path").clone();
                    if paths.get(&digest_for(*repo, class)) != Some(&want) {
                        return Err(format!(
                            "conflict path of class {class}: oracle {want:?}, resolver {paths:?}\n{graph:?}"
                        ));
                    }
                    want_paths.push(want);
                }
                let want_site = nearest_common_ancestor(&want_paths[0], &want_paths[1]);
                if *fix_site != want_site {
                    return Err(format!("fix site: oracle {want_site}, resolver {fix_site}\n{graph:?}"));
                }
            }
            Ok(Kind::Conflict)
        }
        _ => Err(format!(
            "outcome kind: oracle {expect:?}, resolver {actual:?}\n{graph:?}"
        )),
    }
}

/// The `(repository, class)` node of each resolved layer, in load order.
fn resolution_nodes(graph: &Graph, order: &[(usize, Digest)]) -> Vec<(usize, usize)> {
    order
        .iter()
        .map(|(repo, digest)| {
            let class = (0..graph.versions)
                .find(|&class| &digest_for(*repo, class) == digest)
                .unwrap_or(usize::MAX);
            (*repo, class)
        })
        .collect()
}

/// Resolve `graph` and compare with the oracle.
#[cfg(test)]
pub(super) fn check_graph(graph: &Graph) -> Result<Kind, String> {
    let expect = oracle(graph);
    if expect == Expect::TooBig {
        return Ok(Kind::Skipped);
    }
    let fixture = Fixture::build(graph, plain_name);
    compare(graph, &fixture, &resolve(&fixture), &expect)
}

// ── Deterministic randomness (no dependency) ──

pub(super) struct Lcg(u64);

impl Lcg {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    pub(super) fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for index in (1..items.len()).rev() {
            items.swap(index, self.below(index + 1));
        }
    }
}

// ── The oracle checked by hand against ADR § 7.7.3 (oracle vs expected, never vs the resolver) ──

#[cfg(test)]
mod worked_cases {
    use super::*;

    // Repository indices used by the worked cases.
    const E: usize = 0;
    const A: usize = 1;
    const B: usize = 2;
    const C: usize = 3;
    const D: usize = 4;
    const F: usize = 5;
    const G: usize = 6;

    fn tag(repo: usize, version: usize) -> Entry {
        Entry {
            repo,
            version,
            by_digest: false,
        }
    }

    fn pinned(repo: usize, version: usize) -> Entry {
        Entry {
            repo,
            version,
            by_digest: true,
        }
    }

    fn graph(root: (usize, usize), aliased: &[usize], nodes: &[((usize, usize), Vec<Entry>)]) -> Graph {
        Graph {
            root,
            versions: 4,
            aliased: aliased.iter().copied().collect(),
            nodes: nodes.iter().cloned().collect(),
        }
    }

    #[test]
    fn oracle_owner_example_loads_bases_first() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), tag(B, 0), tag(C, 0)]),
                ((A, 0), vec![tag(D, 0)]),
                ((C, 0), vec![tag(D, 0)]),
            ],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(D, 0), (A, 0), (B, 0), (C, 0), (E, 0)],
                pins: BTreeSet::new(),
            }
        );
    }

    #[test]
    fn oracle_two_tags_one_digest_is_one_source() {
        let g = graph(
            (E, 0),
            &[D],
            &[
                ((E, 0), vec![tag(A, 0), tag(C, 0)]),
                ((A, 0), vec![tag(D, 0)]),
                ((C, 0), vec![tag(D, 1)]),
            ],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(D, 0), (A, 0), (C, 0), (E, 0)],
                pins: BTreeSet::new(),
            }
        );
    }

    #[test]
    fn oracle_mismatch_reports_both_paths() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), tag(C, 0)]),
                ((A, 0), vec![pinned(D, 0)]),
                ((C, 0), vec![pinned(D, 1)]),
            ],
        );
        let Expect::Conflict(infos) = oracle(&g) else {
            panic!("expected a conflict");
        };
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].repo, D);
        assert_eq!(
            infos[0].by_class,
            BTreeMap::from([(0, BTreeSet::from([vec![E, A]])), (1, BTreeSet::from([vec![E, C]])),])
        );
        assert_eq!(nearest_common_ancestor(&[E, A], &[E, C]), E);
    }

    #[test]
    fn oracle_common_parent_override_replaces_one_entry() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), tag(C, 0), pinned(D, 1)]),
                ((A, 0), vec![pinned(D, 0)]),
                ((C, 0), vec![pinned(D, 1)]),
            ],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(D, 1), (A, 0), (C, 0), (E, 0)],
                pins: BTreeSet::from([(D, A, E, 1)]),
            }
        );
    }

    #[test]
    fn oracle_pin_on_one_path_only_still_conflicts_elsewhere() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), tag(C, 0)]),
                ((A, 0), vec![tag(B, 0), pinned(D, 1)]),
                ((B, 0), vec![pinned(D, 0)]),
                ((C, 0), vec![pinned(D, 2)]),
            ],
        );
        let Expect::Conflict(infos) = oracle(&g) else {
            panic!("expected a conflict");
        };
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].repo, D);
        assert_eq!(infos[0].by_class.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn oracle_outermost_ancestor_pin_wins() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), pinned(D, 1)]),
                ((A, 0), vec![tag(B, 0), pinned(D, 2)]),
                ((B, 0), vec![pinned(D, 3)]),
            ],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(D, 1), (B, 0), (A, 0), (E, 0)],
                pins: BTreeSet::from([(D, A, E, 1), (D, B, E, 1)]),
            }
        );
    }

    #[test]
    fn oracle_pinned_version_brings_its_own_bases() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), pinned(D, 1)]),
                ((A, 0), vec![pinned(D, 0)]),
                ((D, 0), vec![tag(G, 0)]),
                ((D, 1), vec![tag(F, 0)]),
            ],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(F, 0), (D, 1), (A, 0), (E, 0)],
                pins: BTreeSet::from([(D, A, E, 1)]),
            }
        );
    }

    #[test]
    fn oracle_pin_that_creates_a_cycle_is_a_cycle() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), pinned(D, 1)]),
                ((A, 0), vec![pinned(D, 0)]),
                ((D, 1), vec![tag(A, 0)]),
            ],
        );
        assert_eq!(oracle(&g), Expect::Cycle);
    }

    #[test]
    fn oracle_shared_base_under_two_pin_environments_conflicts() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 0), tag(C, 0)]),
                ((A, 0), vec![tag(B, 0), pinned(D, 1)]),
                ((C, 0), vec![tag(B, 0), pinned(D, 2)]),
                ((B, 0), vec![pinned(D, 3)]),
            ],
        );
        let Expect::Conflict(infos) = oracle(&g) else {
            panic!("expected a conflict");
        };
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].repo, D);
        assert_eq!(infos[0].by_class.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn oracle_older_version_of_the_same_repository_is_a_cycle() {
        let g = graph((E, 2), &[], &[((E, 2), vec![tag(E, 1)])]);
        assert_eq!(oracle(&g), Expect::Cycle);
    }

    #[test]
    fn oracle_unreached_nodes_never_load() {
        let g = graph(
            (E, 0),
            &[],
            &[((E, 0), vec![tag(A, 0)]), ((A, 0), vec![]), ((B, 0), vec![tag(E, 0)])],
        );
        assert_eq!(
            oracle(&g),
            Expect::Resolved {
                order: vec![(A, 0), (E, 0)],
                pins: BTreeSet::new(),
            }
        );
    }

    #[test]
    fn fixture_renders_references_the_resolver_can_read() {
        let g = graph(
            (E, 0),
            &[],
            &[
                ((E, 0), vec![tag(A, 1), pinned(D, 0)]),
                ((A, 1), vec![]),
                ((D, 0), vec![]),
            ],
        );
        let fixture = Fixture::build(&g, plain_name);
        assert_eq!(fixture.root, "reg.test/ocx/r0:v0");
        assert_eq!(fixture.digest_of("reg.test/ocx/r1:v1"), Some(digest_for(A, 1)));
        assert_eq!(
            fixture.digest_of(&format!("reg.test/ocx/r4@{}", digest_text(D, 0))),
            Some(digest_for(D, 0))
        );
        let root = fixture.node(&digest_for(E, 0)).expect("root document");
        assert_eq!(
            root.extends,
            vec![
                "reg.test/ocx/r1:v1".to_string(),
                format!("reg.test/ocx/r4@{}", digest_text(D, 0))
            ]
        );
        assert_ne!(plain_name(A), mirrored_name(A));
    }
}
