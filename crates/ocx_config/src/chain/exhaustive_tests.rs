// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Resolver against the naive oracle over generated graphs, plus metamorphic properties.
//!
//! A space is enumerated completely when it fits its budget; a larger one is covered by a fixed
//! multiplicative spread over the whole index range, so a rerun checks the same graphs.

use std::collections::{BTreeMap, BTreeSet};

use super::oracle_tests::{
    Entry, Expect, Fixture, Graph, Kind, Lcg, Projection, check_graph, compare, mirrored_name, oracle, plain_name,
    project, resolve,
};

#[derive(Debug, Clone, Copy)]
struct Space {
    repositories: usize,
    versions: usize,
    /// Both version labels of a repository name one digest.
    alias_all: bool,
    /// A document extends only repositories with a higher index, so no cycle can form.
    forward_only: bool,
    max_entries: usize,
    budget: u64,
}

#[derive(Debug, Default)]
struct Tally {
    resolved: usize,
    cycle: usize,
    conflict: usize,
    skipped: usize,
}

impl Tally {
    fn record(&mut self, kind: Kind) {
        match kind {
            Kind::Resolved => self.resolved += 1,
            Kind::Cycle => self.cycle += 1,
            Kind::Conflict => self.conflict += 1,
            Kind::Skipped => self.skipped += 1,
        }
    }

    fn total(&self) -> usize {
        self.resolved + self.cycle + self.conflict + self.skipped
    }

    fn absorb(&mut self, other: &Tally) {
        self.resolved += other.resolved;
        self.cycle += other.cycle;
        self.conflict += other.conflict;
        self.skipped += other.skipped;
    }
}

/// Every ordered list of at most `max_entries` entries over distinct repositories of `allowed`.
fn entry_lists(allowed: &[usize], versions: usize, max_entries: usize) -> Vec<Vec<Entry>> {
    fn grow(
        prefix: &mut Vec<Entry>,
        allowed: &[usize],
        versions: usize,
        max_entries: usize,
        out: &mut Vec<Vec<Entry>>,
    ) {
        if prefix.len() == max_entries {
            return;
        }
        for &repo in allowed {
            if prefix.iter().any(|entry| entry.repo == repo) {
                continue;
            }
            for version in 0..versions {
                for by_digest in [false, true] {
                    prefix.push(Entry {
                        repo,
                        version,
                        by_digest,
                    });
                    out.push(prefix.clone());
                    grow(prefix, allowed, versions, max_entries, out);
                    prefix.pop();
                }
            }
        }
    }
    let mut out = vec![Vec::new()];
    grow(&mut Vec::new(), allowed, versions, max_entries, &mut out);
    out
}

fn for_each_graph(space: Space, mut visit: impl FnMut(&Graph)) {
    let classes = if space.alias_all { 1 } else { space.versions };
    let aliased: BTreeSet<usize> = if space.alias_all {
        (0..space.repositories).collect()
    } else {
        BTreeSet::new()
    };
    let mut slots = Vec::new();
    let mut options = Vec::new();
    for repo in 0..space.repositories {
        let allowed: Vec<usize> = if space.forward_only {
            (repo + 1..space.repositories).collect()
        } else {
            (0..space.repositories).collect()
        };
        for class in 0..classes {
            slots.push((repo, class));
            options.push(entry_lists(&allowed, space.versions, space.max_entries));
        }
    }
    let total: u128 = options.iter().map(|lists| lists.len() as u128).product();
    let count = if total <= u128::from(space.budget) {
        total as u64
    } else {
        space.budget
    };
    for step in 0..count {
        let mut index = if count as u128 == total {
            u128::from(step)
        } else {
            u128::from(step)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835)
                .wrapping_add(0x1234_5678_9ABC_DEF1)
                % total
        };
        let mut nodes = BTreeMap::new();
        for (slot, lists) in slots.iter().zip(&options) {
            let radix = lists.len() as u128;
            nodes.insert(*slot, lists[(index % radix) as usize].clone());
            index /= radix;
        }
        visit(&Graph {
            root: (0, 0),
            versions: space.versions,
            aliased: aliased.clone(),
            nodes,
        });
    }
}

const SPACES: &[Space] = &[
    // Fully enumerated: every graph of the space.
    Space {
        repositories: 2,
        versions: 1,
        alias_all: false,
        forward_only: false,
        max_entries: 2,
        budget: 100_000,
    },
    Space {
        repositories: 2,
        versions: 2,
        alias_all: true,
        forward_only: false,
        max_entries: 2,
        budget: 100_000,
    },
    Space {
        repositories: 4,
        versions: 1,
        alias_all: false,
        forward_only: true,
        max_entries: 3,
        budget: 100_000,
    },
    Space {
        repositories: 3,
        versions: 2,
        alias_all: false,
        forward_only: true,
        max_entries: 3,
        budget: 100_000,
    },
    Space {
        repositories: 3,
        versions: 2,
        alias_all: true,
        forward_only: true,
        max_entries: 3,
        budget: 100_000,
    },
    // Spread over a space too large to enumerate: up to four repositories, two versions.
    Space {
        repositories: 2,
        versions: 2,
        alias_all: false,
        forward_only: false,
        max_entries: 2,
        budget: 20_000,
    },
    Space {
        repositories: 3,
        versions: 1,
        alias_all: false,
        forward_only: false,
        max_entries: 3,
        budget: 20_000,
    },
    Space {
        repositories: 4,
        versions: 1,
        alias_all: false,
        forward_only: false,
        max_entries: 3,
        budget: 20_000,
    },
    Space {
        repositories: 4,
        versions: 2,
        alias_all: false,
        forward_only: true,
        max_entries: 3,
        budget: 20_000,
    },
    Space {
        repositories: 4,
        versions: 2,
        alias_all: false,
        forward_only: false,
        max_entries: 3,
        budget: 20_000,
    },
];

fn run_spaces(mut check: impl FnMut(&Graph) -> Result<Kind, String>) -> Tally {
    let mut tally = Tally::default();
    for space in SPACES {
        for_each_graph(*space, |graph| match check(graph) {
            Ok(kind) => tally.record(kind),
            Err(disagreement) => panic!("space {space:?}: {disagreement}"),
        });
    }
    tally
}

/// A random graph of up to twelve repositories and two versions; edges mostly point forward.
fn random_graph(lcg: &mut Lcg) -> Graph {
    let repositories = 2 + lcg.below(11);
    let versions = 1 + lcg.below(2);
    let aliased: BTreeSet<usize> = (0..repositories)
        .filter(|_| versions == 2 && lcg.below(4) == 0)
        .collect();
    let mut nodes = BTreeMap::new();
    for repo in 0..repositories {
        let classes = if aliased.contains(&repo) { 1 } else { versions };
        for class in 0..classes {
            let wanted = if repo + 1 < repositories { 1 + lcg.below(3) } else { 0 };
            let mut entries: Vec<Entry> = Vec::new();
            for _ in 0..wanted {
                let target = if lcg.below(100) >= 4 {
                    repo + 1 + lcg.below(repositories - repo - 1)
                } else {
                    lcg.below(repositories)
                };
                if entries.iter().any(|entry| entry.repo == target) {
                    continue;
                }
                entries.push(Entry {
                    repo: target,
                    version: lcg.below(versions),
                    by_digest: lcg.below(2) == 0,
                });
            }
            nodes.insert((repo, class), entries);
        }
    }
    Graph {
        root: (0, lcg.below(versions)),
        versions,
        aliased,
        nodes,
    }
}

fn run_random(seed: u64, count: usize, mut check: impl FnMut(&Graph) -> Result<Kind, String>) -> Tally {
    let mut lcg = Lcg::new(seed);
    let mut tally = Tally::default();
    for round in 0..count {
        let graph = random_graph(&mut lcg);
        match check(&graph) {
            Ok(kind) => tally.record(kind),
            Err(disagreement) => panic!("seed {seed}, graph {round}: {disagreement}"),
        }
    }
    tally
}

fn oracle_only(graph: &Graph) -> Result<Kind, String> {
    Ok(match oracle(graph) {
        Expect::Resolved { .. } => Kind::Resolved,
        Expect::Cycle => Kind::Cycle,
        Expect::Conflict(_) => Kind::Conflict,
        Expect::TooBig => Kind::Skipped,
    })
}

const RANDOM_SEED: u64 = 0x0C0F_FEE5_EED5;
const RANDOM_GRAPHS: usize = 20_000;

// Floors on the reader: a tally that stopped counting is not a clean run.
fn assert_covers_every_kind(tally: &Tally, minimum_graphs: usize) {
    assert!(
        tally.total() >= minimum_graphs,
        "only {} graphs were generated",
        tally.total()
    );
    assert!(tally.resolved >= 100, "too few resolved graphs: {tally:?}");
    assert!(tally.cycle >= 100, "too few cycles: {tally:?}");
    assert!(tally.conflict >= 100, "too few conflicts: {tally:?}");
    assert!(
        tally.skipped * 10 <= tally.total(),
        "too many skipped graphs: {tally:?}"
    );
}

#[test]
fn oracle_enumerated_spaces_cover_every_outcome_kind() {
    let tally = run_spaces(oracle_only);
    assert_covers_every_kind(&tally, 100_000);
}

#[test]
fn oracle_random_graphs_cover_every_outcome_kind() {
    let tally = run_random(RANDOM_SEED, RANDOM_GRAPHS, oracle_only);
    assert_covers_every_kind(&tally, RANDOM_GRAPHS);
}

#[test]
fn chain_exhaustive_small_graphs_match_oracle() {
    let tally = run_spaces(check_graph);
    assert_covers_every_kind(&tally, 100_000);
}

#[test]
fn chain_seeded_random_graphs_match_oracle() {
    let tally = run_random(RANDOM_SEED, RANDOM_GRAPHS, check_graph);
    assert_covers_every_kind(&tally, RANDOM_GRAPHS);
}

const METAMORPHIC_GRAPHS: usize = 3_000;

#[test]
fn chain_renaming_repositories_preserves_outcome() {
    let tally = run_random(0xA11CE, METAMORPHIC_GRAPHS, |graph| {
        let expect = oracle(graph);
        if expect == Expect::TooBig {
            return Ok(Kind::Skipped);
        }
        let plain = Fixture::build(graph, plain_name);
        let mirrored = Fixture::build(graph, mirrored_name);
        let before = project(&plain, &resolve(&plain));
        let after = project(&mirrored, &resolve(&mirrored));
        // Which of several conflicts is reported may follow repository order; one conflict is exact.
        let one_conflict = matches!(&expect, Expect::Conflict(infos) if infos.len() == 1);
        let same = match (&before, &after) {
            (Projection::Conflict { .. }, Projection::Conflict { .. }) if !one_conflict => true,
            _ => before == after,
        };
        if !same {
            return Err(format!(
                "renaming changed the outcome: {before:?} vs {after:?}\n{graph:?}"
            ));
        }
        Ok(Kind::Resolved)
    });
    assert!(
        tally.resolved >= METAMORPHIC_GRAPHS / 2,
        "too few graphs compared: {tally:?}"
    );
}

#[test]
fn chain_adding_unreachable_nodes_never_changes_outcome() {
    let mut lcg = Lcg::new(0xB0B);
    let mut compared = 0;
    for round in 0..METAMORPHIC_GRAPHS {
        let graph = random_graph(&mut lcg);
        let repositories = graph.nodes.keys().map(|&(repo, _)| repo).max().unwrap_or(0) + 1;
        let mut extended = graph.clone();
        for extra in 0..3 {
            let repo = repositories + extra;
            let entries: Vec<Entry> = (0..lcg.below(4))
                .map(|_| Entry {
                    repo: lcg.below(repositories + extra),
                    version: lcg.below(graph.versions),
                    by_digest: lcg.below(2) == 0,
                })
                .fold(Vec::new(), |mut kept, entry| {
                    if kept.iter().all(|other: &Entry| other.repo != entry.repo) {
                        kept.push(entry);
                    }
                    kept
                });
            extended.nodes.insert((repo, 0), entries);
        }
        let before = Fixture::build(&graph, plain_name);
        let after = Fixture::build(&extended, plain_name);
        assert_eq!(
            resolve(&before),
            resolve(&after),
            "round {round}: unreachable nodes changed the outcome\n{graph:?}\n{extended:?}"
        );
        compared += 1;
    }
    assert_eq!(compared, METAMORPHIC_GRAPHS);
}

#[test]
fn chain_resolution_is_idempotent_over_its_own_lookup() {
    let mut lcg = Lcg::new(0x1DE);
    let mut resolved = 0;
    for round in 0..METAMORPHIC_GRAPHS {
        let graph = random_graph(&mut lcg);
        let fixture = Fixture::build(&graph, plain_name);
        let first = resolve(&fixture);
        let super::ChainOutcome::Resolved(resolution) = &first else {
            continue;
        };
        let loaded = resolution.layers.iter().map(|layer| layer.digest.clone()).collect();
        let narrowed = fixture.restricted_to(&loaded);
        assert_eq!(
            first,
            resolve(&narrowed),
            "round {round}: resolving over only the loaded documents changed the outcome\n{graph:?}"
        );
        resolved += 1;
    }
    assert!(
        resolved >= METAMORPHIC_GRAPHS / 4,
        "too few resolved graphs: {resolved}"
    );
}

#[test]
fn chain_permuting_lookup_insertion_never_changes_outcome() {
    let mut lcg = Lcg::new(0x9E41);
    let mut compared = 0;
    for round in 0..METAMORPHIC_GRAPHS {
        let graph = random_graph(&mut lcg);
        let fixture = Fixture::build(&graph, plain_name);
        let baseline = resolve(&fixture);
        for seed in 1..=3 {
            assert_eq!(
                baseline,
                resolve(&fixture.permuted(seed + round as u64)),
                "round {round}: insertion order changed the outcome\n{graph:?}"
            );
        }
        compared += 1;
    }
    assert_eq!(compared, METAMORPHIC_GRAPHS);
}

#[test]
fn tally_absorbs_by_kind() {
    let mut total = Tally::default();
    let mut part = Tally::default();
    part.record(Kind::Cycle);
    part.record(Kind::Conflict);
    total.absorb(&part);
    assert_eq!((total.cycle, total.conflict, total.total()), (1, 1, 2));
    // `compare` skips an oracle-too-big graph without touching the resolver.
    let graph = random_graph(&mut Lcg::new(1));
    let fixture = Fixture::build(&graph, plain_name);
    let skipped = compare(
        &graph,
        &fixture,
        &super::ChainOutcome::NeedFetch(BTreeSet::new()),
        &Expect::TooBig,
    );
    assert_eq!(skipped, Ok(Kind::Skipped));
}
