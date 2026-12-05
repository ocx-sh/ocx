// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Chain resolution (ADR § 7.7): a pure walk over already-fetched documents.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ocx_oci::Digest;

/// `registry/repository` of a reference, without tag or digest: the identity of a config line.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RepositoryKey(String);

impl RepositoryKey {
    #[must_use]
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RepositoryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One fetched document as the resolver sees it.
#[derive(Debug, Clone)]
pub struct GraphNode {
    pub repository: RepositoryKey,
    pub digest: Digest,
    pub extends: Vec<String>,
    /// Document byte length, so the resolver enforces the total-bytes cap itself.
    pub bytes: u64,
}

/// The fetched-so-far view the resolver reads; order of lookups never changes the answer.
pub trait ChainLookup {
    /// The resolved digest of `reference`, when it names one or has been resolved.
    fn digest_of(&self, reference: &str) -> Option<Digest>;
    /// The document stored under `digest`.
    fn node(&self, digest: &Digest) -> Option<&GraphNode>;
}

/// Caps of ADR § 13.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainCaps {
    pub max_documents: usize,
    pub max_visits: usize,
    pub max_total_bytes: u64,
}

impl Default for ChainCaps {
    fn default() -> Self {
        Self {
            max_documents: 64,
            max_visits: 4096,
            max_total_bytes: 2 * 1024 * 1024,
        }
    }
}

/// What one resolver pass answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChainOutcome {
    Resolved(ChainResolution),
    /// References with no digest, or digests with no document; fetch them and call again.
    NeedFetch(BTreeSet<String>),
    Refused(ChainRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainResolution {
    /// Load order: post-order, bases first, root last.
    pub layers: Vec<ResolvedLayer>,
    /// Entries that acted as overrides.
    pub pins: Vec<PinRecord>,
    /// Documents reached by more than one path and loaded once.
    pub deduplicated: Vec<DiamondRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLayer {
    pub reference: String,
    pub digest: Digest,
    pub first_path: Vec<String>,
    pub pinned_by: Option<String>,
    /// The entry text of the ancestor that fixed this digest, when a pin replaced the written one.
    pub pin_entry: Option<String>,
    /// Every edge that fixed this digest on some path is digest-addressed, the seed aside.
    pub edges_pinned: bool,
}

/// An `extends` entry whose digest an outer ancestor's pin replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRecord {
    pub repository: RepositoryKey,
    /// The document holding the entry that was overridden.
    pub overridden_in: String,
    pub overridden: String,
    /// The digest the overridden entry named or resolved to, when known.
    pub overridden_digest: Option<Digest>,
    pub pinned_by: String,
    /// The text of the entry that set the pin.
    pub pin_entry: String,
    pub digest: Digest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiamondRecord {
    pub repository: RepositoryKey,
    pub digest: Digest,
    pub paths: Vec<Vec<String>>,
}

/// Why a graph is refused; every variant is `config_chain_conflict` (65).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, ocx_exit::Classify)]
#[non_exhaustive]
#[exit(
    DataError,
    slug = "config_chain_conflict",
    summary = "The config chain has a version conflict, a cycle or exceeds a cap; fix the chain so every layer is unique and acyclic"
)]
pub enum ChainRefusal {
    #[error(
        "`{repository}` resolves to two digests, via {} and via {}; pin it in `{fix_site}`, or retry if a push is in progress",
        first.1.join(" -> "),
        second.1.join(" -> ")
    )]
    VersionConflict {
        repository: RepositoryKey,
        first: (Digest, Vec<String>),
        second: (Digest, Vec<String>),
        fix_site: String,
    },
    #[error("config chain cycle: {}", path.join(" -> "))]
    Cycle { path: Vec<String> },
    #[error("config chain names more than {limit} documents")]
    TooManyDocuments { limit: usize },
    #[error("config chain needs more than {limit} resolver visits")]
    TooManyVisits { limit: usize },
    #[error("config chain exceeds {limit} bytes")]
    TooManyBytes { limit: u64 },
    #[error("`{document}` extends `{entry}`, which names no repository")]
    InvalidEntry { document: String, entry: String },
}

/// ADR § 7.7.2, pure and deterministic under lookup order.
#[must_use]
pub fn resolve_chain(root: &str, lookup: &impl ChainLookup, caps: &ChainCaps) -> ChainOutcome {
    Walker::new(lookup, caps).run(root)
}

/// Per resolved layer, whether every edge that determined its digest is digest-pinned from the fetched root
/// (ADR § 7.2.2 "pinned path"); `root_is_digest_pinned` is whether that root reference is itself digest-addressed,
/// whatever the seed said. Pure; the refresh stores the result as `pinned_path`.
#[must_use]
pub fn pinned_path_flags(resolution: &ChainResolution, root_is_digest_pinned: bool) -> Vec<bool> {
    resolution
        .layers
        .iter()
        .map(|layer| root_is_digest_pinned && layer.edges_pinned)
        .collect()
}

/// An entry's `registry/repository` with the default registry applied, or `None` when the text names none.
fn repository_of(entry: &str) -> Option<RepositoryKey> {
    let identifier = ocx_oci::OciIdentifier::parse_target(entry, ocx_oci::DEFAULT_REGISTRY).ok()?;
    Some(RepositoryKey::new(format!(
        "{}/{}",
        identifier.registry(),
        identifier.repository()
    )))
}

fn is_digest_entry(entry: &str) -> bool {
    entry.contains('@')
}

/// What an ancestor's entry fixed for one repository: the pin environment `P` of § 7.7.1.
#[derive(Clone)]
struct PinState {
    digest: Digest,
    pinner_reference: String,
    pinner_digest: Digest,
    entry: String,
    pinner_edges_pinned: bool,
}

type Env = BTreeMap<RepositoryKey, PinState>;

struct PathStep {
    reference: String,
    digest: Digest,
    repository: RepositoryKey,
}

/// How a visit was reached: through a pin that replaced the written entry, and whether the
/// determining edges are all digest-addressed.
struct Arrival {
    pinned: Option<(String, String)>,
    edges_pinned: bool,
}

struct Child {
    reference: String,
    digest: Digest,
    arrival: Arrival,
}

/// What a finished subtree read: the repositories it looked up in `P` and the repositories it reached.
#[derive(Default)]
struct Reach {
    deps: BTreeSet<RepositoryKey>,
    repositories: BTreeSet<RepositoryKey>,
}

/// A subtree answer is reusable under any `P` that agrees on every repository the subtree looked up.
struct MemoEntry {
    deps: Vec<(RepositoryKey, Option<(Digest, Digest)>)>,
    repositories: BTreeSet<RepositoryKey>,
}

struct LayerSlot {
    reference: String,
    first_path: Vec<String>,
    pinned_by: Option<String>,
    pin_entry: Option<String>,
    edges_pinned: bool,
}

/// A digest's first path: references for the report, digests to find the nearest common ancestor.
struct Source {
    digest: Digest,
    references: Vec<String>,
    ancestors: Vec<Digest>,
}

struct Walker<'a, L: ChainLookup> {
    lookup: &'a L,
    caps: &'a ChainCaps,
    /// One answer per reference per run, so a tag that moves between lookups cannot split a source.
    resolved: BTreeMap<String, Option<Digest>>,
    visits: usize,
    bytes: u64,
    missing: BTreeSet<String>,
    slots: BTreeMap<Digest, LayerSlot>,
    order: Vec<Digest>,
    pins: Vec<PinRecord>,
    pin_keys: BTreeSet<(RepositoryKey, Digest, Digest, Digest)>,
    diamonds: Vec<DiamondRecord>,
    diamond_index: BTreeMap<Digest, usize>,
    sources: BTreeMap<RepositoryKey, Vec<Source>>,
    memo: BTreeMap<Digest, Vec<MemoEntry>>,
}

impl<'a, L: ChainLookup> Walker<'a, L> {
    fn new(lookup: &'a L, caps: &'a ChainCaps) -> Self {
        Self {
            lookup,
            caps,
            resolved: BTreeMap::new(),
            visits: 0,
            bytes: 0,
            missing: BTreeSet::new(),
            slots: BTreeMap::new(),
            order: Vec::new(),
            pins: Vec::new(),
            pin_keys: BTreeSet::new(),
            diamonds: Vec::new(),
            diamond_index: BTreeMap::new(),
            sources: BTreeMap::new(),
            memo: BTreeMap::new(),
        }
    }

    fn digest_of(&mut self, reference: &str) -> Option<Digest> {
        if let Some(known) = self.resolved.get(reference) {
            return known.clone();
        }
        let answer = self.lookup.digest_of(reference);
        // An unresolved reference is asked again next round, never remembered as absent.
        if answer.is_some() {
            self.resolved.insert(reference.to_string(), answer.clone());
        }
        answer
    }

    fn run(mut self, root: &str) -> ChainOutcome {
        let Some(digest) = self.digest_of(root) else {
            return ChainOutcome::NeedFetch(BTreeSet::from([root.to_string()]));
        };
        let arrival = Arrival {
            pinned: None,
            edges_pinned: true,
        };
        let walked = self.visit(root, &digest, &Env::new(), &mut Vec::new(), &arrival);
        // A refusal seen while references are still unknown may rest on a pin not yet fetched.
        if !self.missing.is_empty() {
            return ChainOutcome::NeedFetch(self.missing);
        }
        if let Err(refusal) = walked {
            return ChainOutcome::Refused(*refusal);
        }
        if let Some(refusal) = self.conflict() {
            return ChainOutcome::Refused(refusal);
        }
        self.resolution()
    }

    fn conflict(&self) -> Option<ChainRefusal> {
        let (repository, found) = self.sources.iter().find(|(_, found)| found.len() > 1)?;
        let (first, second) = (&found[0], &found[1]);
        let shared = first
            .ancestors
            .iter()
            .zip(&second.ancestors)
            .take_while(|(a, b)| a == b)
            .count();
        // Ancestors only: the document itself closes each path.
        let fix_site = first.references[..first.references.len() - 1]
            .get(shared.saturating_sub(1))
            .cloned()
            .unwrap_or_else(|| first.references[0].clone());
        Some(ChainRefusal::VersionConflict {
            repository: repository.clone(),
            first: (first.digest.clone(), first.references.clone()),
            second: (second.digest.clone(), second.references.clone()),
            fix_site,
        })
    }

    fn resolution(self) -> ChainOutcome {
        let mut slots = self.slots;
        let layers = self
            .order
            .into_iter()
            .filter_map(|digest| {
                let slot = slots.remove(&digest)?;
                Some(ResolvedLayer {
                    reference: slot.reference,
                    digest,
                    first_path: slot.first_path,
                    pinned_by: slot.pinned_by,
                    pin_entry: slot.pin_entry,
                    edges_pinned: slot.edges_pinned,
                })
            })
            .collect();
        ChainOutcome::Resolved(ChainResolution {
            layers,
            pins: self.pins,
            deduplicated: self.diamonds,
        })
    }

    fn visit(
        &mut self,
        reference: &str,
        digest: &Digest,
        env: &Env,
        path: &mut Vec<PathStep>,
        arrival: &Arrival,
    ) -> Result<Reach, Box<ChainRefusal>> {
        self.visits += 1;
        if self.visits > self.caps.max_visits {
            return Err(Box::new(ChainRefusal::TooManyVisits {
                limit: self.caps.max_visits,
            }));
        }
        let lookup = self.lookup;
        let Some(node) = lookup.node(digest) else {
            self.missing.insert(reference.to_string());
            return Ok(Reach::default());
        };
        let mut full_path: Vec<String> = path.iter().map(|step| step.reference.clone()).collect();
        full_path.push(reference.to_string());
        if path.iter().any(|step| step.repository == node.repository) {
            return Err(Box::new(ChainRefusal::Cycle { path: full_path }));
        }

        let first_visit = !self.slots.contains_key(digest);
        if first_visit {
            if self.slots.len() >= self.caps.max_documents {
                return Err(Box::new(ChainRefusal::TooManyDocuments {
                    limit: self.caps.max_documents,
                }));
            }
            self.bytes += node.bytes;
            if self.bytes > self.caps.max_total_bytes {
                return Err(Box::new(ChainRefusal::TooManyBytes {
                    limit: self.caps.max_total_bytes,
                }));
            }
            let mut ancestors: Vec<Digest> = path.iter().map(|step| step.digest.clone()).collect();
            ancestors.push(digest.clone());
            self.sources.entry(node.repository.clone()).or_default().push(Source {
                digest: digest.clone(),
                references: full_path.clone(),
                ancestors,
            });
            self.slots.insert(
                digest.clone(),
                LayerSlot {
                    reference: reference.to_string(),
                    first_path: full_path,
                    pinned_by: arrival.pinned.as_ref().map(|(by, _)| by.clone()),
                    pin_entry: arrival.pinned.as_ref().map(|(_, entry)| entry.clone()),
                    edges_pinned: arrival.edges_pinned,
                },
            );
        } else {
            self.record_diamond(&node.repository, digest, full_path);
            let newly_pinned = self.slots.get_mut(digest).is_some_and(|slot| {
                let newly = arrival.edges_pinned && !slot.edges_pinned;
                slot.edges_pinned |= arrival.edges_pinned;
                newly
            });
            // A memo hit would not walk the children, so they would keep the flag of the first arrival.
            if !newly_pinned && let Some(reach) = self.memo_hit(digest, env, path) {
                return Ok(reach);
            }
        }

        let mut children = Vec::new();
        let mut additions = Vec::new();
        let mut deps = BTreeSet::new();
        for entry in &node.extends {
            let Some(repository) = repository_of(entry) else {
                return Err(Box::new(ChainRefusal::InvalidEntry {
                    document: reference.to_string(),
                    entry: entry.clone(),
                }));
            };
            deps.insert(repository.clone());
            let own_edge = arrival.edges_pinned && is_digest_entry(entry);
            if let Some(pin) = env.get(&repository) {
                let own = self.digest_of(entry);
                let overridden = own.as_ref() != Some(&pin.digest);
                let pin_edge = pin.pinner_edges_pinned && is_digest_entry(&pin.entry);
                if overridden
                    && self.pin_keys.insert((
                        repository.clone(),
                        digest.clone(),
                        pin.pinner_digest.clone(),
                        pin.digest.clone(),
                    ))
                {
                    self.pins.push(PinRecord {
                        repository: repository.clone(),
                        overridden_in: reference.to_string(),
                        overridden: entry.clone(),
                        overridden_digest: own.clone(),
                        pinned_by: pin.pinner_reference.clone(),
                        pin_entry: pin.entry.clone(),
                        digest: pin.digest.clone(),
                    });
                }
                children.push(Child {
                    reference: pin.entry.clone(),
                    digest: pin.digest.clone(),
                    arrival: Arrival {
                        pinned: overridden.then(|| (pin.pinner_reference.clone(), pin.entry.clone())),
                        edges_pinned: if overridden { pin_edge } else { own_edge || pin_edge },
                    },
                });
            } else if let Some(own) = self.digest_of(entry) {
                additions.push((
                    repository,
                    PinState {
                        digest: own.clone(),
                        pinner_reference: reference.to_string(),
                        pinner_digest: digest.clone(),
                        entry: entry.clone(),
                        pinner_edges_pinned: arrival.edges_pinned,
                    },
                ));
                children.push(Child {
                    reference: entry.clone(),
                    digest: own,
                    arrival: Arrival {
                        pinned: None,
                        edges_pinned: own_edge,
                    },
                });
            } else {
                self.missing.insert(entry.clone());
            }
        }

        // Outermost wins: an ancestor's entry for a repository is never replaced by a deeper one.
        let mut inner = env.clone();
        for (repository, state) in additions {
            inner.entry(repository).or_insert(state);
        }

        path.push(PathStep {
            reference: reference.to_string(),
            digest: digest.clone(),
            repository: node.repository.clone(),
        });
        let mut repositories = BTreeSet::from([node.repository.clone()]);
        for child in &children {
            match self.visit(&child.reference, &child.digest, &inner, path, &child.arrival) {
                Ok(reach) => {
                    deps.extend(reach.deps);
                    repositories.extend(reach.repositories);
                }
                Err(refusal) => {
                    path.pop();
                    return Err(refusal);
                }
            }
        }
        path.pop();

        if first_visit {
            self.order.push(digest.clone());
        }
        let states = deps
            .iter()
            .map(|repository| {
                let state = env
                    .get(repository)
                    .map(|pin| (pin.digest.clone(), pin.pinner_digest.clone()));
                (repository.clone(), state)
            })
            .collect();
        self.memo.entry(digest.clone()).or_default().push(MemoEntry {
            deps: states,
            repositories: repositories.clone(),
        });
        Ok(Reach { deps, repositories })
    }

    fn memo_hit(&self, digest: &Digest, env: &Env, path: &[PathStep]) -> Option<Reach> {
        let entry = self.memo.get(digest)?.iter().find(|entry| {
            entry.deps.iter().all(|(repository, state)| {
                let current = env.get(repository).map(|pin| (&pin.digest, &pin.pinner_digest));
                current == state.as_ref().map(|(digest, pinner)| (digest, pinner))
            }) && entry
                .repositories
                .iter()
                .all(|repository| path.iter().all(|step| &step.repository != repository))
        })?;
        Some(Reach {
            deps: entry.deps.iter().map(|(repository, _)| repository.clone()).collect(),
            repositories: entry.repositories.clone(),
        })
    }

    fn record_diamond(&mut self, repository: &RepositoryKey, digest: &Digest, path: Vec<String>) {
        let index = *self.diamond_index.entry(digest.clone()).or_insert_with(|| {
            let first = self
                .slots
                .get(digest)
                .map(|slot| slot.first_path.clone())
                .unwrap_or_default();
            self.diamonds.push(DiamondRecord {
                repository: repository.clone(),
                digest: digest.clone(),
                paths: vec![first],
            });
            self.diamonds.len() - 1
        });
        self.diamonds[index].paths.push(path);
    }
}

#[cfg(test)]
mod exhaustive_tests;
#[cfg(test)]
mod oracle_tests;

#[cfg(test)]
mod tests {
    use ocx_exit::{ClassifyErrorKind, ClassifyExitCode, ExitCode};

    use super::*;

    fn digest() -> Digest {
        Digest::try_from(format!("sha256:{}", "a".repeat(64))).expect("valid digest")
    }

    #[test]
    fn chain_refusal_variants_map_to_config_chain_conflict() {
        let refusals = [
            ChainRefusal::VersionConflict {
                repository: RepositoryKey::new("registry.corp/ocx/d"),
                first: (digest(), vec!["e".into(), "a".into()]),
                second: (digest(), vec!["e".into(), "c".into()]),
                fix_site: "e".into(),
            },
            ChainRefusal::Cycle { path: vec!["a".into()] },
            ChainRefusal::TooManyDocuments { limit: 64 },
            ChainRefusal::TooManyVisits { limit: 4096 },
            ChainRefusal::TooManyBytes { limit: 2 * 1024 * 1024 },
            ChainRefusal::InvalidEntry {
                document: "a".into(),
                entry: "not a reference".into(),
            },
        ];
        for refusal in &refusals {
            assert_eq!(refusal.classify(), Some(ExitCode::DataError), "{refusal:?}");
            let ocx_exit::Detail::Fixed(entry) = refusal.kind_detail() else {
                panic!("{refusal:?} must name its own slug");
            };
            assert_eq!(entry.slug, "config_chain_conflict", "{refusal:?}");
        }
    }

    use std::cell::RefCell;

    // ── Fixture: an in-memory lookup ─────────────────────────────────────────────

    /// Digest number `n`: `sha256:` plus the byte `n` repeated.
    fn dig(n: u8) -> Digest {
        Digest::try_from(format!("sha256:{}", format!("{n:02x}").repeat(32))).expect("valid digest")
    }

    /// A tag-addressed entry for document `name`.
    fn t(name: &str, tag: &str) -> String {
        format!("reg.test/{name}:{tag}")
    }

    /// A digest-addressed entry for document `name` at digest number `n`.
    fn p(name: &str, n: u8) -> String {
        format!("reg.test/{name}@{}", dig(n))
    }

    fn repo(name: &str) -> RepositoryKey {
        RepositoryKey::new(format!("reg.test/{name}"))
    }

    /// `registry/repository` of an entry spelled `reg.test/name:tag` or `reg.test/name@sha256:…`.
    fn repo_of(entry: &str) -> &str {
        let head = entry.split('@').next().expect("split yields one item");
        head.rsplit_once(':').map_or(head, |(repository, _)| repository)
    }

    #[derive(Default)]
    struct Fake {
        tags: Vec<(String, Digest)>,
        nodes: Vec<GraphNode>,
        /// `(reference, answers, calls so far)`: a tag that moves between lookups.
        moving: RefCell<Vec<(String, Vec<Digest>, usize)>>,
    }

    impl Fake {
        /// A document reached by its `name:tag` entry; digest number `n`.
        fn node(self, name: &str, tag: &str, n: u8, extends: &[String]) -> Self {
            self.tag(t(name, tag), n).pin_node(name, n, extends)
        }

        /// A document reachable only through a digest-addressed entry.
        fn pin_node(mut self, name: &str, n: u8, extends: &[String]) -> Self {
            self.nodes.push(GraphNode {
                repository: repo(name),
                digest: dig(n),
                extends: extends.to_vec(),
                bytes: 100,
            });
            self
        }

        /// Another reference that resolves to digest number `n`.
        fn tag(mut self, reference: String, n: u8) -> Self {
            self.tags.push((reference, dig(n)));
            self
        }

        fn with_bytes(mut self, name: &str, bytes: u64) -> Self {
            for node in self.nodes.iter_mut().filter(|node| node.repository == repo(name)) {
                node.bytes = bytes;
            }
            self
        }

        /// `reference` answers `answers[call]` on the n-th lookup and the last answer afterwards.
        fn moving_tag(self, reference: String, answers: &[u8]) -> Self {
            self.moving
                .borrow_mut()
                .push((reference, answers.iter().map(|n| dig(*n)).collect(), 0));
            self
        }
    }

    impl ChainLookup for Fake {
        fn digest_of(&self, reference: &str) -> Option<Digest> {
            if let Some((_, answers, calls)) = self.moving.borrow_mut().iter_mut().find(|(r, _, _)| r == reference) {
                let answer = answers[(*calls).min(answers.len() - 1)].clone();
                *calls += 1;
                return Some(answer);
            }
            if let Some((_, digest)) = reference.split_once('@') {
                return Digest::try_from(digest).ok();
            }
            self.tags.iter().find(|(r, _)| r == reference).map(|(_, d)| d.clone())
        }

        fn node(&self, digest: &Digest) -> Option<&GraphNode> {
            self.nodes.iter().find(|node| &node.digest == digest)
        }
    }

    // ── Assertion helpers ────────────────────────────────────────────────────────

    fn run(fake: &Fake, root: &str) -> ChainOutcome {
        resolve_chain(root, fake, &ChainCaps::default())
    }

    #[track_caller]
    fn resolved(outcome: ChainOutcome) -> ChainResolution {
        match outcome {
            ChainOutcome::Resolved(resolution) => resolution,
            other => panic!("expected Resolved, got {other:?}"),
        }
    }

    #[track_caller]
    fn assert_load(resolution: &ChainResolution, expected: &[u8]) {
        let got: Vec<Digest> = resolution.layers.iter().map(|layer| layer.digest.clone()).collect();
        let want: Vec<Digest> = expected.iter().map(|n| dig(*n)).collect();
        assert_eq!(got, want, "load order, bases first, root last");
    }

    /// The fields of a `VersionConflict`, so a test names only what it asserts.
    struct Conflict {
        repository: RepositoryKey,
        first: (Digest, Vec<String>),
        second: (Digest, Vec<String>),
        fix_site: String,
    }

    #[track_caller]
    fn conflict(outcome: ChainOutcome) -> Conflict {
        match outcome {
            ChainOutcome::Refused(ChainRefusal::VersionConflict {
                repository,
                first,
                second,
                fix_site,
            }) => Conflict {
                repository,
                first,
                second,
                fix_site,
            },
            other => panic!("expected VersionConflict, got {other:?}"),
        }
    }

    #[track_caller]
    fn cycle(outcome: ChainOutcome) -> Vec<String> {
        match outcome {
            ChainOutcome::Refused(ChainRefusal::Cycle { path }) => path,
            other => panic!("expected Cycle, got {other:?}"),
        }
    }

    #[track_caller]
    fn need_fetch(outcome: ChainOutcome) -> BTreeSet<String> {
        match outcome {
            ChainOutcome::NeedFetch(references) => references,
            other => panic!("expected NeedFetch, got {other:?}"),
        }
    }

    fn set(references: &[String]) -> BTreeSet<String> {
        references.iter().cloned().collect()
    }

    // D versions used across the pin cases.
    const X: u8 = 0x10;
    const Y: u8 = 0x11;
    const Z: u8 = 0x12;

    // ── ADR § 15.1, part A ───────────────────────────────────────────────────────

    #[test]
    fn chain_linear_three_levels_loads_bases_first() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[t("b", "1")])
            .node("b", "1", 3, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[3, 2, 1]);
        assert_eq!(resolution.layers[0].first_path, [t("r", "1"), t("a", "1"), t("b", "1")]);
        assert_eq!(resolution.layers[2].first_path, [t("r", "1")]);
        assert!(resolution.layers.iter().all(|layer| layer.pinned_by.is_none()));
        assert!(resolution.pins.is_empty() && resolution.deduplicated.is_empty());
    }

    #[test]
    fn chain_extends_order_preserved_left_to_right() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("b", "1"), t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[])
            .node("b", "1", 3, &[])
            .node("c", "1", 4, &[]);
        assert_load(&resolved(run(&fake, &t("r", "1"))), &[3, 2, 4, 1]);
    }

    #[test]
    fn chain_owner_example_orders_d_a_b_c_e() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("b", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("b", "1", 3, &[])
            .node("c", "1", 4, &[t("d", "1")])
            .node("d", "1", 5, &[]);
        assert_load(&resolved(run(&fake, &t("e", "1"))), &[5, 2, 3, 4, 1]);
    }

    #[test]
    fn chain_diamond_same_digest_loads_once_at_first_position() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("b", "1")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("b", "1", 3, &[t("d", "1")])
            .node("d", "1", 5, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[5, 2, 3, 1]);
        assert_eq!(resolution.layers[0].first_path, [t("r", "1"), t("a", "1"), t("d", "1")]);
        let [record] = resolution.deduplicated.as_slice() else {
            panic!("one deduplicated document, got {:?}", resolution.deduplicated);
        };
        assert_eq!((&record.repository, &record.digest), (&repo("d"), &dig(5)));
        assert_eq!(
            record.paths,
            [
                vec![t("r", "1"), t("a", "1"), t("d", "1")],
                vec![t("r", "1"), t("b", "1"), t("d", "1")],
            ]
        );
    }

    #[test]
    fn chain_diamond_two_tags_same_digest_is_one_source() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("c", "1", 4, &[t("d", "latest")])
            .node("d", "1", 5, &[])
            .tag(t("d", "latest"), 5);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[5, 2, 4, 1]);
        assert_eq!(resolution.deduplicated.len(), 1);
    }

    #[test]
    fn chain_diamond_different_digests_refused_naming_both_paths() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Y)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        let found = conflict(run(&fake, &t("e", "1")));
        assert_eq!(found.repository, repo("d"));
        assert_eq!(found.first, (dig(X), vec![t("e", "1"), t("a", "1"), p("d", X)]));
        assert_eq!(found.second, (dig(Y), vec![t("e", "1"), t("c", "1"), p("d", Y)]));
    }

    #[test]
    fn chain_conflict_message_names_both_paths() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Y)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        let ChainOutcome::Refused(refusal) = run(&fake, &t("e", "1")) else {
            panic!("expected a refusal");
        };
        let message = refusal.to_string();
        assert!(
            message.contains(&t("a", "1")) && message.contains(&t("c", "1")),
            "{message}"
        );
    }

    #[test]
    fn chain_refusal_names_nearest_common_ancestor_as_fix_site() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("q", "1")])
            .node("q", "1", 2, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 3, &[t("d", "1")])
            .node("c", "1", 4, &[t("d", "2")])
            .node("d", "1", X, &[])
            .node("d", "2", Y, &[]);
        let found = conflict(run(&fake, &t("r", "1")));
        assert_eq!(
            found.fix_site,
            t("q", "1"),
            "q, not the root, is the nearest common ancestor"
        );
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Y)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        assert_eq!(conflict(run(&fake, &t("e", "1"))).fix_site, t("e", "1"));
    }

    #[test]
    fn chain_nested_diamonds_conflict_three_levels_below_root() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[t("b", "1")])
            .node("b", "1", 3, &[t("c1", "1"), t("c2", "1")])
            .node("c1", "1", 4, &[t("d", "1")])
            .node("c2", "1", 5, &[t("d", "2")])
            .node("d", "1", X, &[])
            .node("d", "2", Y, &[]);
        let found = conflict(run(&fake, &t("r", "1")));
        assert_eq!(found.repository, repo("d"));
        assert_eq!(found.fix_site, t("b", "1"));
        assert_eq!((found.first.0, found.second.0), (dig(X), dig(Y)));
    }

    #[test]
    fn chain_common_parent_pin_settles_conflict_below_it() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1"), p("d", Y)])
            .node("a", "1", 2, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Y)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        let resolution = resolved(run(&fake, &t("e", "1")));
        assert_load(&resolution, &[Y, 2, 4, 1]);
        let [pin] = resolution.pins.as_slice() else {
            panic!("exactly a's entry was overridden, got {:?}", resolution.pins);
        };
        assert_eq!(pin.repository, repo("d"));
        assert_eq!(pin.overridden_in, t("a", "1"));
        assert_eq!(pin.overridden, p("d", X));
        assert_eq!(pin.overridden_digest, Some(dig(X)));
        assert_eq!(pin.pinned_by, t("e", "1"));
        assert_eq!(pin.digest, dig(Y));
        assert_eq!(resolution.layers[0].pinned_by.as_deref(), Some(t("e", "1").as_str()));
    }

    #[test]
    fn chain_pin_applies_three_levels_below_pinning_ancestor() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("d", Y)])
            .node("a", "1", 2, &[t("b", "1")])
            .node("b", "1", 3, &[t("c", "1")])
            .node("c", "1", 4, &[p("d", X)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        assert_load(&resolved(run(&fake, &t("r", "1"))), &[Y, 4, 3, 2, 1]);
    }

    #[test]
    fn chain_pin_reaching_one_conflicting_path_still_refused() {
        // ADR § 7.7.3 "Pin on one path only": A pins D@y for A's subtree, C still reaches D@z.
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("b", "1"), p("d", Y)])
            .node("b", "1", 3, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Z)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[])
            .pin_node("d", Z, &[]);
        let found = conflict(run(&fake, &t("e", "1")));
        assert_eq!(found.repository, repo("d"));
        assert_eq!((found.first.0, found.second.0), (dig(Y), dig(Z)));
        assert_eq!(found.second.1, [t("e", "1"), t("c", "1"), p("d", Z)]);
        assert_eq!(found.fix_site, t("e", "1"));
    }

    #[test]
    fn chain_two_ancestors_pin_same_repository_outermost_wins() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("d", 1 + 0x20)])
            .node("a", "1", 2, &[t("b", "1"), p("d", 2 + 0x20)])
            .node("b", "1", 3, &[p("d", 3 + 0x20)])
            .pin_node("d", 0x21, &[])
            .pin_node("d", 0x22, &[])
            .pin_node("d", 0x23, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[0x21, 3, 2, 1]);
        let mut pins: Vec<_> = resolution.pins.iter().collect();
        pins.sort_by(|left, right| left.overridden.cmp(&right.overridden));
        assert_eq!(pins.len(), 2, "both inner entries were replaced: {pins:?}");
        for pin in &pins {
            assert_eq!(pin.pinned_by, t("r", "1"), "the outermost entry is the pin");
            assert_eq!(pin.digest, dig(0x21));
        }
        assert_eq!(
            pins.iter().map(|pin| pin.overridden.as_str()).collect::<Vec<_>>(),
            [p("d", 0x22), p("d", 0x23)]
        );
    }

    #[test]
    fn chain_sibling_pins_conflict_refused_until_root_names_repository() {
        let siblings = |root_extends: &[String]| {
            Fake::default()
                .node("r", "1", 1, root_extends)
                .node("a", "1", 2, &[t("b", "1"), p("d", 0x21)])
                .node("b", "1", 3, &[p("d", 0x23)])
                .node("c", "1", 4, &[t("f", "1"), p("d", 0x22)])
                .node("f", "1", 5, &[p("d", 0x24)])
                .pin_node("d", 0x21, &[])
                .pin_node("d", 0x22, &[])
                .pin_node("d", 0x23, &[])
                .pin_node("d", 0x24, &[])
        };
        let found = conflict(run(&siblings(&[t("a", "1"), t("c", "1")]), &t("r", "1")));
        assert_eq!((found.first.0, found.second.0), (dig(0x21), dig(0x22)));
        assert_eq!(found.fix_site, t("r", "1"));

        let fixed = siblings(&[t("a", "1"), t("c", "1"), p("d", 0x21)]);
        let resolution = resolved(run(&fixed, &t("r", "1")));
        assert_load(&resolution, &[0x21, 3, 2, 5, 4, 1]);
    }

    #[test]
    fn chain_pinned_version_loads_its_own_bases_not_replaced_ones() {
        // The pin replaces D@x by D@y; D@y's bases load, D@x's do not.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("d", Y)])
            .node("a", "1", 2, &[p("d", X)])
            .pin_node("d", X, &[t("g", "1")])
            .pin_node("d", Y, &[t("f", "1")])
            .node("f", "1", 6, &[])
            .node("g", "1", 7, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[6, Y, 2, 1]);
        assert!(resolution.layers.iter().all(|layer| layer.digest != dig(7)));
    }

    #[test]
    fn chain_pinned_version_introducing_new_repository_resolves() {
        let build = |with_new_base: bool| {
            let fake = Fake::default()
                .node("r", "1", 1, &[t("a", "1"), p("d", Y)])
                .node("a", "1", 2, &[p("d", X)])
                .pin_node("d", X, &[])
                .pin_node("d", Y, &[t("n", "1")]);
            if with_new_base {
                fake.node("n", "1", 8, &[])
            } else {
                fake
            }
        };
        assert_eq!(need_fetch(run(&build(false), &t("r", "1"))), set(&[t("n", "1")]));
        assert_load(&resolved(run(&build(true), &t("r", "1"))), &[8, Y, 2, 1]);
    }

    #[test]
    fn chain_pin_creating_cycle_refused() {
        // R pins D@y, which extends A; A is on the path that reaches D.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("d", Y)])
            .node("a", "1", 2, &[p("d", X)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[t("a", "1")]);
        let path = cycle(run(&fake, &t("r", "1")));
        assert_eq!(path.first().map(String::as_str), Some(t("r", "1").as_str()));
        assert_eq!(repo_of(path.last().expect("non-empty path")), "reg.test/a");
    }

    // ── ADR § 15.1, part B ───────────────────────────────────────────────────────

    #[test]
    fn chain_self_extend_refused() {
        let fake = Fake::default().node("a", "1", 1, &[t("a", "1")]);
        let path = cycle(run(&fake, &t("a", "1")));
        assert!(path.len() >= 2, "the path names the repeated document: {path:?}");
        assert_eq!(repo_of(path.last().expect("non-empty path")), "reg.test/a");
    }

    #[test]
    fn chain_cycle_through_other_tag_of_same_repository_refused() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[t("b", "1")])
            .node("b", "1", 3, &[t("a", "2")])
            .node("a", "2", 4, &[]);
        let path = cycle(run(&fake, &t("r", "1")));
        assert_eq!(repo_of(path.last().expect("non-empty path")), "reg.test/a");
    }

    #[test]
    fn chain_pinned_source_position_is_first_seen_position() {
        // D is first seen under A through R's pin; the later entry in R does not move it.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("b", "1"), p("d", Y)])
            .node("a", "1", 2, &[p("d", X)])
            .node("b", "1", 3, &[p("d", X)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[Y, 2, 3, 1]);
        assert_eq!(resolution.layers[0].first_path[..2], [t("r", "1"), t("a", "1")]);
    }

    #[test]
    fn chain_two_tags_one_digest_with_and_without_pin() {
        let without_pin = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("c", "1", 4, &[t("d", "latest")])
            .node("d", "1", 5, &[])
            .tag(t("d", "latest"), 5);
        assert_load(&resolved(run(&without_pin, &t("r", "1"))), &[5, 2, 4, 1]);

        let with_pin = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("c", "1"), t("d", "latest")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("c", "1", 4, &[t("d", "1")])
            .node("d", "1", 5, &[])
            .tag(t("d", "latest"), 5);
        assert_load(&resolved(run(&with_pin, &t("r", "1"))), &[5, 2, 4, 1]);
    }

    #[test]
    fn chain_digest_pinned_entry_digest_is_overridden_by_ancestor_pin() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("d", "1")])
            .node("a", "1", 2, &[p("d", X)])
            .node("d", "1", Y, &[])
            .pin_node("d", X, &[]);
        let resolution = resolved(run(&fake, &t("e", "1")));
        assert_load(&resolution, &[Y, 2, 1]);
        let [pin] = resolution.pins.as_slice() else {
            panic!("a's digest-addressed entry was replaced, got {:?}", resolution.pins);
        };
        assert_eq!((pin.overridden.as_str(), &pin.digest), (p("d", X).as_str(), &dig(Y)));
        assert_eq!(pin.pinned_by, t("e", "1"));
    }

    #[test]
    fn chain_digest_pinned_entry_without_ancestor_pin_conflicts_with_tag_resolved_sibling() {
        let fake = Fake::default()
            .node("e", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[p("d", X)])
            .node("c", "1", 4, &[t("d", "1")])
            .pin_node("d", X, &[])
            .node("d", "1", Y, &[]);
        let found = conflict(run(&fake, &t("e", "1")));
        assert_eq!((found.first.0, found.second.0), (dig(X), dig(Y)));
        assert_eq!(found.fix_site, t("e", "1"));
    }

    #[test]
    fn chain_shared_base_under_two_pin_environments_refused() {
        // R→[A,C], A→[B,D@1], C→[B,D@2], B→D@3: B is visited under two pins.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("b", "1"), p("d", 0x21)])
            .node("c", "1", 4, &[t("b", "1"), p("d", 0x22)])
            .node("b", "1", 3, &[p("d", 0x23)])
            .pin_node("d", 0x21, &[])
            .pin_node("d", 0x22, &[])
            .pin_node("d", 0x23, &[]);
        let found = conflict(run(&fake, &t("r", "1")));
        assert_eq!(found.repository, repo("d"));
        assert_eq!((found.first.0, found.second.0), (dig(0x21), dig(0x22)));
        assert_eq!(found.fix_site, t("r", "1"));
    }

    #[test]
    fn chain_pin_above_one_path_with_both_paths_below_it_settles() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("m", "1"), p("d", Y)])
            .node("m", "1", 2, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 3, &[p("d", X)])
            .node("c", "1", 4, &[p("d", Z)])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[])
            .pin_node("d", Z, &[]);
        assert_load(&resolved(run(&fake, &t("r", "1"))), &[Y, 3, 4, 2, 1]);
    }

    #[test]
    fn chain_unused_pin_is_ignored_and_reported() {
        // No document below R reaches D, so R's entry acts only as a base: it overrides nothing.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("d", Y)])
            .node("a", "1", 2, &[])
            .pin_node("d", Y, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[2, Y, 1]);
        assert!(resolution.pins.is_empty(), "{:?}", resolution.pins);
    }

    #[test]
    fn chain_pin_entry_whose_tag_is_absent_reports_need_fetch_then_absent() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("d", "9")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("d", "1", X, &[]);
        let expected = set(&[t("d", "9")]);
        assert_eq!(need_fetch(run(&fake, &t("r", "1"))), expected);
        // The fetch finds no such tag, so the lookup never learns it: the resolver keeps asking.
        assert_eq!(need_fetch(run(&fake, &t("r", "1"))), expected);
    }

    #[test]
    fn chain_unparsable_extends_entry_refused() {
        let fake = Fake::default().node("r", "1", 1, &["not a reference!".to_string()]);
        assert!(
            matches!(run(&fake, &t("r", "1")), ChainOutcome::Refused(_)),
            "an entry that names no repository is never fetched"
        );
    }

    #[test]
    fn chain_empty_extends_is_a_leaf() {
        let fake = Fake::default().node("r", "1", 1, &[]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[1]);
        assert_eq!(resolution.layers[0].reference, t("r", "1"));
        assert_eq!(resolution.layers[0].first_path, [t("r", "1")]);
        assert!(resolution.pins.is_empty() && resolution.deduplicated.is_empty());
    }

    #[test]
    fn chain_duplicate_repository_in_one_list_refused() {
        // Document parsing refuses this list; a resolver handed one anyway must not pick a side.
        let fake = Fake::default()
            .node("e", "1", 1, &[t("d", "1"), t("d", "2")])
            .node("d", "1", X, &[])
            .node("d", "2", Y, &[]);
        let found = conflict(run(&fake, &t("e", "1")));
        assert_eq!(found.repository, repo("d"));
        assert_eq!(found.fix_site, t("e", "1"));
    }

    #[test]
    fn chain_same_repository_older_version_is_cycle() {
        let fake = Fake::default()
            .node("org", "2", 1, &[t("org", "1")])
            .node("org", "1", 2, &[]);
        let path = cycle(run(&fake, &t("org", "2")));
        assert_eq!(path.first().map(String::as_str), Some(t("org", "2").as_str()));
        assert_eq!(repo_of(path.last().expect("non-empty path")), "reg.test/org");
    }

    #[test]
    fn chain_root_repository_reappearing_is_cycle() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[t("r", "2")])
            .node("r", "2", 3, &[]);
        let path = cycle(run(&fake, &t("r", "1")));
        assert_eq!(path.first().map(String::as_str), Some(t("r", "1").as_str()));
        assert_eq!(repo_of(path.last().expect("non-empty path")), "reg.test/r");
    }

    #[test]
    fn chain_lookup_missing_node_after_digest_reports_need_fetch() {
        // a:1 has a digest but its document is not stored yet.
        let fake = Fake::default().node("r", "1", 1, &[t("a", "1")]).tag(t("a", "1"), 2);
        assert_eq!(need_fetch(run(&fake, &t("r", "1"))), set(&[t("a", "1")]));
    }

    #[test]
    fn chain_digest_changes_between_fetch_rounds_uses_first_resolution() {
        // d:1 answers X on the first lookup and Y afterwards; two edges name it, one answer serves both.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), t("c", "1")])
            .node("a", "1", 2, &[t("d", "1")])
            .node("c", "1", 4, &[t("d", "1")])
            .pin_node("d", X, &[])
            .pin_node("d", Y, &[])
            .moving_tag(t("d", "1"), &[X, Y]);
        let resolution = resolved(run(&fake, &t("r", "1")));
        assert_load(&resolution, &[X, 2, 4, 1]);
    }

    #[test]
    fn chain_order_independent_of_lookup_insertion_order() {
        type Entry = (&'static str, u8, Vec<String>);
        let entries: Vec<Entry> = vec![
            ("r", 1, vec![t("a", "1"), t("b", "1")]),
            ("a", 2, vec![t("d", "1")]),
            ("b", 3, vec![t("d", "1"), t("c", "1")]),
            ("c", 4, vec![t("d", "1")]),
            ("d", 5, vec![]),
        ];
        let build = |order: &[usize]| {
            order.iter().fold(Fake::default(), |fake, i| {
                fake.node(entries[*i].0, "1", entries[*i].1, &entries[*i].2)
            })
        };
        let expected = run(&build(&[0, 1, 2, 3, 4]), &t("r", "1"));
        assert_load(&resolved(expected.clone()), &[5, 2, 4, 3, 1]);

        // Heap's algorithm over the five entries: every insertion order.
        let mut order = [0usize, 1, 2, 3, 4];
        let mut counters = [0usize; 5];
        let mut checked = 1;
        let mut i = 0;
        while i < order.len() {
            if counters[i] < i {
                order.swap(if i % 2 == 0 { 0 } else { counters[i] }, i);
                assert_eq!(run(&build(&order), &t("r", "1")), expected, "insertion order {order:?}");
                checked += 1;
                counters[i] += 1;
                i = 0;
            } else {
                counters[i] = 0;
                i += 1;
            }
        }
        assert_eq!(checked, 120, "every permutation was tried");
    }

    #[test]
    fn chain_need_fetch_reports_missing_then_resolves() {
        let root = Fake::default();
        assert_eq!(
            need_fetch(run(&root, &t("r", "1"))),
            set(&[t("r", "1")]),
            "the root itself"
        );

        let round_one = Fake::default().node("r", "1", 1, &[t("a", "1"), t("b", "1")]);
        assert_eq!(
            need_fetch(run(&round_one, &t("r", "1"))),
            set(&[t("a", "1"), t("b", "1")])
        );

        let round_two = round_one.node("a", "1", 2, &[t("c", "1")]);
        assert_eq!(
            need_fetch(run(&round_two, &t("r", "1"))),
            set(&[t("b", "1"), t("c", "1")])
        );

        let done = round_two.node("b", "1", 3, &[]).node("c", "1", 4, &[]);
        assert_load(&resolved(run(&done, &t("r", "1"))), &[4, 2, 3, 1]);
    }

    /// 20 diamonds in a row: R→[x1,y1], xi→[ji], yi→[ji], ji→[x(i+1),y(i+1)]; 61 documents.
    fn ladder() -> Fake {
        let (x, y, j) = (
            |i: u8| format!("x{i}"),
            |i: u8| format!("y{i}"),
            |i: u8| format!("j{i}"),
        );
        let mut fake = Fake::default().node("r", "1", 0, &[t(&x(1), "1"), t(&y(1), "1")]);
        for i in 1..=20u8 {
            fake = fake
                .node(&x(i), "1", 3 * i - 2, &[t(&j(i), "1")])
                .node(&y(i), "1", 3 * i - 1, &[t(&j(i), "1")]);
            let below = if i < 20 {
                vec![t(&x(i + 1), "1"), t(&y(i + 1), "1")]
            } else {
                vec![]
            };
            fake = fake.node(&j(i), "1", 3 * i, &below);
        }
        fake
    }

    #[test]
    fn chain_ladder_of_twenty_diamonds_terminates_under_visit_cap() {
        // 2^20 root-to-leaf paths: only a memoised walk finishes inside 4096 visits.
        let resolution = resolved(run(&ladder(), &t("r", "1")));
        assert_eq!(resolution.layers.len(), 61);
        assert_eq!(resolution.deduplicated.len(), 20, "each j is reached by two paths");

        let tight = ChainCaps {
            max_visits: 30,
            ..ChainCaps::default()
        };
        assert_eq!(
            resolve_chain(&t("r", "1"), &ladder(), &tight),
            ChainOutcome::Refused(ChainRefusal::TooManyVisits { limit: 30 }),
            "memo hits count as visits"
        );
    }

    /// `length` documents extending one another: n0→n1→…
    fn linear(length: u8) -> Fake {
        (0..length).fold(Fake::default(), |fake, i| {
            let below = if i + 1 < length {
                vec![t(&format!("n{}", i + 1), "1")]
            } else {
                vec![]
            };
            fake.node(&format!("n{i}"), "1", i + 1, &below)
        })
    }

    #[test]
    fn chain_document_cap_and_byte_cap_refused() {
        assert_eq!(
            run(&linear(65), &t("n0", "1")),
            ChainOutcome::Refused(ChainRefusal::TooManyDocuments { limit: 64 })
        );
        resolved(run(&linear(64), &t("n0", "1")));

        let mib = 1024 * 1024;
        let sized =
            |documents: u8| (0..documents).fold(linear(documents), |fake, i| fake.with_bytes(&format!("n{i}"), mib));
        resolved(run(&sized(2), &t("n0", "1")));
        assert_eq!(
            run(&sized(3), &t("n0", "1")),
            ChainOutcome::Refused(ChainRefusal::TooManyBytes { limit: 2 * mib })
        );
    }

    #[test]
    fn chain_sixty_four_levels_deep_resolves() {
        let resolution = resolved(run(&linear(64), &t("n0", "1")));
        assert_eq!(resolution.layers.len(), 64);
        assert_eq!(resolution.layers[0].first_path.len(), 64);
        assert_eq!(resolution.layers[63].reference, t("n0", "1"));
    }

    // ── Pinned path, ADR § 7.2.2 (§ 15.3) ────────────────────────────────────────

    /// Resolve, then compute the pinned-path flag of every layer in load order.
    #[track_caller]
    fn flags(fake: &Fake, root: &str, root_is_digest_pinned: bool) -> Vec<bool> {
        let resolution = resolved(run(fake, root));
        let flags = pinned_path_flags(&resolution, root_is_digest_pinned);
        assert_eq!(
            flags.len(),
            resolution.layers.len(),
            "one flag per layer, in load order"
        );
        flags
    }

    #[test]
    fn digest_pinned_only_settings_require_pinned_path_from_host_seed() {
        let fake = Fake::default()
            .node("r", "1", 1, &[p("a", 2), p("b", 3)])
            .pin_node("a", 2, &[p("c", 4)])
            .pin_node("b", 3, &[])
            .pin_node("c", 4, &[]);
        assert_eq!(flags(&fake, &t("r", "1"), true), [true, true, true, true]);
        assert_eq!(flags(&fake, &t("r", "1"), false), [false, false, false, false]);
    }

    #[test]
    fn tag_addressed_parent_with_digest_pinned_child_is_not_pinned_path() {
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[p("b", 3)])
            .pin_node("b", 3, &[]);
        // Load order: b, a, r.
        assert_eq!(flags(&fake, &t("r", "1"), true), [false, false, true]);
    }

    #[test]
    fn override_pinned_path_follows_the_pinning_ancestor() {
        // R pins D by digest; A's own tag entry for D is overridden: D's digest was fixed by R's edge.
        let digest_pin = Fake::default()
            .node("r", "1", 1, &[p("a", 2), p("d", Y)])
            .pin_node("a", 2, &[t("d", "1")])
            .node("d", "1", X, &[])
            .pin_node("d", Y, &[]);
        assert_eq!(flags(&digest_pin, &t("r", "1"), true), [true, true, true]);

        // The converse: R pins by tag, A's digest entry is overridden: the tag edge decided.
        let tag_pin = Fake::default()
            .node("r", "1", 1, &[p("a", 2), t("d", "2")])
            .pin_node("a", 2, &[p("d", X)])
            .pin_node("d", X, &[])
            .node("d", "2", Y, &[]);
        assert_eq!(flags(&tag_pin, &t("r", "1"), true), [false, true, true]);

        // A pins by digest but is itself reached through a tag: the path to the pin is not pinned.
        let movable_path = Fake::default()
            .node("r", "1", 1, &[t("a", "1")])
            .node("a", "1", 2, &[p("d", Y), t("b", "1")])
            .node("b", "1", 3, &[t("d", "1")])
            .node("d", "1", X, &[])
            .pin_node("d", Y, &[]);
        // Load order: d, b, a, r.
        assert_eq!(flags(&movable_path, &t("r", "1"), true), [false, false, false, true]);
    }

    #[test]
    fn pinned_path_true_when_any_determining_path_pinned() {
        // D is reached through A:1 (a tag path) and through B@digest; both give one digest.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("b", 3)])
            .node("a", "1", 2, &[t("d", "1")])
            .pin_node("b", 3, &[p("d", 5)])
            .node("d", "1", 5, &[]);
        // Load order: d, a, b, r.
        assert_eq!(flags(&fake, &t("r", "1"), true), [true, false, true, true]);
    }

    #[test]
    fn a_shared_layer_reached_again_by_a_pinned_path_passes_the_pin_to_its_children() {
        // X is first reached through the tag path A:1, then through B@digest; X's own child is digest-pinned.
        let fake = Fake::default()
            .node("r", "1", 1, &[t("a", "1"), p("b", 3)])
            .node("a", "1", 2, &[t("x", "1")])
            .pin_node("b", 3, &[p("x", 5)])
            .node("x", "1", 5, &[p("y", 6)])
            .pin_node("y", 6, &[]);
        // Load order: y, x, a, b, r.
        assert_eq!(flags(&fake, &t("r", "1"), true), [true, true, false, true, true]);
    }

    #[test]
    fn an_entry_on_the_default_registry_is_the_same_repository_however_it_is_written() {
        let node = |repository: &str, n: u8, extends: &[&str]| GraphNode {
            repository: RepositoryKey::new(repository),
            digest: dig(n),
            extends: extends.iter().map(ToString::to_string).collect(),
            bytes: 100,
        };
        // R pins `ocx.sh/x` by digest; A names the same repository without the registry.
        let fake = Fake {
            tags: vec![
                ("ocx.sh/r:1".into(), dig(1)),
                ("ocx.sh/a:1".into(), dig(2)),
                ("x:1".into(), dig(5)),
            ],
            nodes: vec![
                node("ocx.sh/r", 1, &["ocx.sh/a:1", &format!("ocx.sh/x@{}", dig(6))]),
                node("ocx.sh/a", 2, &["x:1"]),
                node("ocx.sh/x", 5, &[]),
                node("ocx.sh/x", 6, &[]),
            ],
            ..Fake::default()
        };
        let resolution = resolved(run(&fake, "ocx.sh/r:1"));
        assert_eq!(resolution.pins.len(), 1, "R's pin replaced A's entry");
        assert_load(&resolution, &[6, 2, 1]);
        // A cycle back to the root through the short spelling is a cycle.
        let cyclic = Fake {
            tags: vec![("ocx.sh/r:1".into(), dig(1)), ("r:2".into(), dig(2))],
            nodes: vec![node("ocx.sh/r", 1, &["r:2"]), node("ocx.sh/r", 2, &[])],
            ..Fake::default()
        };
        cycle(run(&cyclic, "ocx.sh/r:1"));
    }

    #[test]
    fn chain_caps_default_to_the_adr_values() {
        let caps = ChainCaps::default();
        assert_eq!(
            (caps.max_documents, caps.max_visits, caps.max_total_bytes),
            (64, 4096, 2 * 1024 * 1024)
        );
    }
}
