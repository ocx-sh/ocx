// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The one order of pre-release and build identifiers. Rolling tags, prune and version ranges all use it.
//!
//! Reader-facing rule, reasons and examples: `explanation/versioning.mdx`, "How versions are ordered".

use std::cmp::Ordering;

/// A maximal stretch of digits or of other bytes. Variant order matters: a number sorts below text.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Run<'a> {
    /// Digits without leading zeros, length first, so the value compares at any size.
    Number(usize, &'a [u8]),
    Text(&'a [u8]),
}

/// Compares two pre-release or two build identifiers by value.
///
/// Dot-separated parts compare left to right, and if one identifier runs out first it is lower. Two numbers
/// compare as numbers, a number is below any other part, and two other parts compare run by run: `rc9 < rc10`.
///
/// `Equal` means the same value, not the same text: `rc01` equals `rc1`. A caller that needs distinct tags to
/// differ breaks the tie on the text.
pub(crate) fn cmp_identifiers(lhs: &str, rhs: &str) -> Ordering {
    lhs.split('.').map(part).cmp(rhs.split('.').map(part))
}

/// A part as a comparable value: `false` (all digits) sorts below `true`.
///
/// Whole runs, never the longest common prefix: the prefix of `a10` and `a1b` ends inside the 10, and
/// comparing the rest gives the cycle `a9 < a10 < a1b < a9`.
fn part(text: &str) -> (bool, Vec<Run<'_>>) {
    let runs: Vec<_> = text
        .as_bytes()
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|run| {
            if !run[0].is_ascii_digit() {
                return Run::Text(run);
            }
            let zeros = run.iter().take_while(|digit| **digit == b'0').count();
            Run::Number(run.len() - zeros, &run[zeros..])
        })
        .collect();
    (!matches!(runs[..], [Run::Number(..)]), runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts every pair of a strictly ascending list, not only the neighbours, so a cycle cannot pass.
    fn assert_ascending(ascending: &[&str]) {
        for (i, lhs) in ascending.iter().enumerate() {
            for (j, rhs) in ascending.iter().enumerate() {
                assert_eq!(cmp_identifiers(lhs, rhs), i.cmp(&j), "{lhs} against {rhs}");
            }
        }
    }

    #[test]
    fn numbers_compare_by_value_at_any_length() {
        assert_ascending(&[
            "0",
            "1",
            "2",
            "9",
            "10",
            "11",
            "100",
            "8001",
            "10001",
            "4294967296",
            "18446744073709551616",
            "99999999999999999999999",
            "100000000000000000000000",
        ]);
    }

    #[test]
    fn timestamps_of_one_format_sort_by_time() {
        assert_ascending(&["20261231", "20270101", "20270102"]);
        assert_ascending(&["20261231235959", "20270101000000", "20270101000001"]);
    }

    /// The documented trap: a `date` id has fewer digits than a `datetime` id, so it is the lower number.
    #[test]
    fn a_later_date_is_below_an_earlier_datetime() {
        assert_ascending(&["20270101", "20261231120000"]);
    }

    #[test]
    fn a_number_is_below_every_other_part() {
        for number in ["0", "9", "99999999999999999999999"] {
            for other in ["0a", "1a", "9a", "A", "a", "a0", "rc1", "zz"] {
                assert_ascending(&[number, other]);
                assert_ascending(&[&format!("rc.{number}"), &format!("rc.{other}")]);
            }
        }
    }

    #[test]
    fn digits_inside_text_compare_as_numbers() {
        assert_ascending(&["rc", "rc1", "rc2", "rc9", "rc10", "rc11", "rc19", "rc20", "rc100"]);
        assert_ascending(&["b8", "b9", "b10", "b17"]);
        assert_ascending(&["rc99999999999999999999999", "rc100000000000000000000000"]);
    }

    /// Where a longest common prefix would end inside a number.
    #[test]
    fn a_shared_digit_does_not_cut_a_number_in_half() {
        assert_ascending(&["a1", "a1b", "a9", "a9b", "a10", "a10b", "a19", "a100"]);
        assert_ascending(&["1a", "1b", "2a", "10a", "11a", "20a", "100a"]);
        assert_ascending(&["rc12b3", "rc12b12", "rc12b120", "rc123b1"]);
    }

    #[test]
    fn the_walk_goes_on_after_an_equal_number() {
        assert_ascending(&["rc10", "rc10a", "rc10b", "rc10b2", "rc10b11", "rc10c", "rc11"]);
        assert_ascending(&["rc1a", "rc1b", "rc2a", "rc2b", "rc10a"]);
        assert_ascending(&["a1b2c3", "a1b2c20", "a1b10c1", "a2b1c1"]);
    }

    #[test]
    fn text_compares_by_ascii_bytes() {
        assert_ascending(&["ALPHA", "RC", "Rc", "alpha", "beta", "dev", "nightly", "rc"]);
        assert_ascending(&["a", "aa", "ab", "b"]);
    }

    #[test]
    fn with_an_equal_start_the_longer_identifier_is_greater() {
        assert_ascending(&["rc", "rc.0", "rc.0.0", "rc.1", "rc.1.0", "rc.1.1", "rc.1.1.1", "rc.1.2"]);
        assert_ascending(&["9", "9.0", "9.1", "9.1.1", "9.2", "9.10", "9.a", "10"]);
    }

    #[test]
    fn the_first_different_part_decides_before_the_length() {
        assert_ascending(&["rc.1.5", "rc.1.5.9.9", "rc.2"]);
        assert_ascending(&["8.9.9.9", "9"]);
        assert_ascending(&["a.9.9", "b"]);
    }

    #[test]
    fn each_dotted_part_follows_the_same_rule() {
        assert_ascending(&["rc.9", "rc.10", "rc.10a", "rc.a", "rc.b9", "rc.b10"]);
        assert_ascending(&["1.9", "1.10", "2.1", "10.1"]);
    }

    /// The documented trap: the first part `rc` is shorter than `rc1`, so the two spellings do not interleave.
    #[test]
    fn the_dotted_spelling_is_below_the_joined_one() {
        assert_ascending(&["rc.1", "rc.2", "rc.10", "rc1", "rc2", "rc10"]);
    }

    /// The example of SemVer 2.0.0, clause 11.4.
    #[test]
    fn the_semver_example_keeps_its_order() {
        assert_ascending(&["alpha", "alpha.1", "alpha.beta", "beta", "beta.2", "beta.11", "rc.1"]);
    }

    #[test]
    fn leading_zeros_do_not_change_the_value() {
        for (lhs, rhs) in [
            ("7", "007"),
            ("0", "000"),
            ("rc1", "rc01"),
            ("b8", "b08"),
            ("rc.1", "rc.01"),
            ("9.1", "09.001"),
            ("a1b2", "a01b002"),
        ] {
            assert_eq!(cmp_identifiers(lhs, rhs), Ordering::Equal, "{lhs} against {rhs}");
        }
        assert_ascending(&["b08", "b9", "b010", "b11"]);
        assert_ascending(&["rc0", "rc00a"]);
    }

    /// Every identifier of up to four characters over `0 1 2 a b .`: the order has no cycle, and only
    /// leading zeros make two of them equal.
    #[test]
    fn the_order_is_total_over_every_short_identifier() {
        let mut all = vec![String::new()];
        let mut longest = all.clone();
        for _ in 0..4 {
            longest = longest
                .iter()
                .flat_map(|head| "012ab.".chars().map(move |next| format!("{head}{next}")))
                .collect();
            all.extend_from_slice(&longest);
        }
        all.retain(|text| text.split('.').all(|part| !part.is_empty()));
        assert!(all.len() > 800, "only {} identifiers", all.len());

        let without_leading_zeros = |text: &str| -> String {
            let mut out = String::new();
            let bytes = text.as_bytes();
            for (i, byte) in bytes.iter().enumerate() {
                let in_number = out.as_bytes().last().is_some_and(u8::is_ascii_digit);
                let more_digits = bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
                if *byte == b'0' && !in_number && more_digits {
                    continue;
                }
                out.push(char::from(*byte));
            }
            out
        };

        all.sort_by(|lhs, rhs| cmp_identifiers(lhs, rhs));
        // Position in the sorted list, equal neighbours sharing one. A cycle leaves some pair that disagrees with it.
        let mut rank = vec![0_usize; all.len()];
        for i in 1..all.len() {
            rank[i] = rank[i - 1] + usize::from(cmp_identifiers(&all[i - 1], &all[i]).is_ne());
        }
        for (i, lhs) in all.iter().enumerate() {
            for (j, rhs) in all.iter().enumerate() {
                let order = cmp_identifiers(lhs, rhs);
                assert_eq!(order, rank[i].cmp(&rank[j]), "{lhs} against {rhs}");
                let same_value = without_leading_zeros(lhs) == without_leading_zeros(rhs);
                assert_eq!(order.is_eq(), same_value, "{lhs} against {rhs}");
            }
        }
    }
}
