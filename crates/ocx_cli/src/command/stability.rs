// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The stability level of each command leaf.

use super::leaf::Leaf;

/// How far a published command may still change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stability {
    Stable,
    Experimental,
    Internal,
}

impl Stability {
    /// The published spelling of the level.
    pub const fn as_str(self) -> &'static str {
        match self {
            Stability::Stable => "stable",
            Stability::Experimental => "experimental",
            Stability::Internal => "internal",
        }
    }
}

impl Leaf {
    /// The level of this leaf; the single row function for stability.
    pub const fn stability(self) -> Stability {
        let _ = self;
        Stability::Stable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_str_words_are_the_published_spellings() {
        assert_eq!(Stability::Stable.as_str(), "stable");
        assert_eq!(Stability::Experimental.as_str(), "experimental");
        assert_eq!(Stability::Internal.as_str(), "internal");
    }

    #[test]
    fn every_leaf_is_stable() {
        for leaf in Leaf::ALL {
            assert_eq!(leaf.stability(), Stability::Stable, "{leaf:?}");
        }
    }
}
