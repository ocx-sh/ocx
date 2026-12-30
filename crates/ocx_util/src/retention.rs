// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! What a store keeps under an age limit and a size limit.

use std::time::{Duration, SystemTime};

/// How far ahead of the clock a use may lie and still count as now.
const CLOCK_TOLERANCE: Duration = Duration::from_secs(24 * 60 * 60);

/// The limits of one store; an absent one does not limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Longest time since the last use.
    pub max_age: Option<Duration>,
    /// Most bytes all entries may take together.
    pub max_size: Option<u64>,
}

/// One entry a store may remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate<Key> {
    pub key: Key,
    /// Size in bytes.
    pub size: u64,
    pub last_used: SystemTime,
}

/// The candidates `policy` does not keep, in removal order: oldest use first, equal times by key.
///
/// A use up to one day ahead of `now` counts as `now`, a later one as the oldest of all.
pub fn select<Key: Ord>(
    mut candidates: Vec<Candidate<Key>>,
    policy: &RetentionPolicy,
    now: SystemTime,
) -> Vec<Candidate<Key>> {
    let age = |candidate: &Candidate<Key>| match now.duration_since(candidate.last_used) {
        Ok(age) => age,
        Err(ahead) if ahead.duration() <= CLOCK_TOLERANCE => Duration::ZERO,
        Err(_) => Duration::MAX,
    };
    candidates.sort_by(|left, right| age(right).cmp(&age(left)).then_with(|| left.key.cmp(&right.key)));

    // Both limits cut a prefix of this order. Summing from the newest end
    // keeps a saturated total from hiding how much the kept entries take.
    let mut total: u64 = 0;
    let removed = candidates
        .iter()
        .rposition(|candidate| {
            total = total.saturating_add(candidate.size);
            policy.max_size.is_some_and(|max_size| total > max_size)
                || policy.max_age.is_some_and(|max_age| age(candidate) > max_age)
        })
        .map_or(0, |last| last + 1);
    candidates.truncate(removed);
    candidates
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_000 * DAY)
    }

    fn used(key: &'static str, size: u64, seconds_ago: u64) -> Candidate<&'static str> {
        Candidate {
            key,
            size,
            last_used: now() - Duration::from_secs(seconds_ago),
        }
    }

    fn ahead(key: &'static str, size: u64, seconds: u64) -> Candidate<&'static str> {
        Candidate {
            key,
            size,
            last_used: now() + Duration::from_secs(seconds),
        }
    }

    fn gone(
        candidates: Vec<Candidate<&'static str>>,
        max_age: Option<u64>,
        max_size: Option<u64>,
    ) -> Vec<&'static str> {
        let policy = RetentionPolicy {
            max_age: max_age.map(Duration::from_secs),
            max_size,
        };
        select(candidates, &policy, now())
            .into_iter()
            .map(|candidate| candidate.key)
            .collect()
    }

    #[test]
    fn age_removes_only_what_is_older_oldest_first() {
        let entries = vec![
            used("new", 1, 1),
            used("old", 1, 11),
            used("edge", 1, 10),
            used("older", 1, 20),
        ];
        assert_eq!(gone(entries, Some(10), None), ["older", "old"]);
    }

    #[test]
    fn size_removes_the_oldest_until_the_rest_fits() {
        let entries = vec![used("new", 4, 1), used("old", 1, 3), used("middle", 6, 2)];
        assert_eq!(gone(entries.clone(), None, Some(11)), Vec::<&str>::new());
        assert_eq!(gone(entries.clone(), None, Some(10)), ["old"]);
        assert_eq!(gone(entries.clone(), None, Some(9)), ["old", "middle"]);
        assert_eq!(gone(entries, None, Some(0)), ["old", "middle", "new"]);
    }

    #[test]
    fn size_counts_only_what_age_left() {
        let entries = vec![used("new", 4, 1), used("middle", 4, 2), used("expired", 100, 20)];
        assert_eq!(gone(entries.clone(), Some(10), Some(8)), ["expired"]);
        assert_eq!(gone(entries, Some(10), Some(7)), ["expired", "middle"]);
    }

    #[test]
    fn equal_times_go_by_key_whatever_the_input_order() {
        let entries = [used("c", 1, 5), used("a", 1, 5), used("b", 1, 5), used("z", 1, 9)];
        for turn in 0..entries.len() {
            let mut rotated = entries.to_vec();
            rotated.rotate_left(turn);
            assert_eq!(gone(rotated.clone(), None, Some(1)), ["z", "a", "b"]);
            rotated.reverse();
            assert_eq!(gone(rotated, None, Some(1)), ["z", "a", "b"]);
        }
    }

    #[test]
    fn no_limit_selects_nothing() {
        let entries = vec![used("old", u64::MAX, 900 * DAY), ahead("future", u64::MAX, 2 * DAY)];
        assert_eq!(gone(entries, None, None), Vec::<&str>::new());
    }

    #[test]
    fn up_to_a_day_ahead_counts_as_now() {
        let entries = vec![ahead("b", 1, DAY), used("a", 1, 0), used("past", 1, 1)];
        assert_eq!(gone(entries.clone(), Some(0), None), ["past"]);
        assert_eq!(gone(entries, None, Some(0)), ["past", "a", "b"]);
    }

    #[test]
    fn more_than_a_day_ahead_counts_as_oldest() {
        let entries = vec![used("old", 1, 900 * DAY), ahead("broken", 1, DAY + 1)];
        assert_eq!(gone(entries.clone(), None, Some(1)), ["broken"]);
        assert_eq!(gone(entries, Some(1_000 * DAY), None), ["broken"]);
    }

    #[test]
    fn a_sum_past_the_largest_number_stays_over_the_limit() {
        let entries = vec![
            used("new", u64::MAX - 1, 1),
            used("middle", u64::MAX - 1, 2),
            used("old", 1, 3),
        ];
        assert_eq!(gone(entries, None, Some(u64::MAX - 1)), ["old", "middle"]);
    }
}
