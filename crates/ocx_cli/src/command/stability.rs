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
    ///
    /// The level is a label (help prefix, `cli.json`); no runtime gate reads it.
    pub const fn stability(self) -> Stability {
        match self {
            Self::CachePrune
            | Self::Vendor
            | Self::Export
            | Self::Import
            | Self::PackageVendor
            | Self::PackageExport
            | Self::PackageImport => Stability::Experimental,
            Self::LauncherExec | Self::LauncherShim | Self::ShellState => Stability::Internal,
            _ => Stability::Stable,
        }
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
    fn the_levels_are_seven_experimental_three_internal_rest_stable() {
        const EXPERIMENTAL: [Leaf; 7] = [
            Leaf::CachePrune,
            Leaf::Vendor,
            Leaf::Export,
            Leaf::Import,
            Leaf::PackageVendor,
            Leaf::PackageExport,
            Leaf::PackageImport,
        ];
        const INTERNAL: [Leaf; 3] = [Leaf::LauncherExec, Leaf::LauncherShim, Leaf::ShellState];
        for leaf in Leaf::ALL {
            let expected = if EXPERIMENTAL.contains(leaf) {
                Stability::Experimental
            } else if INTERNAL.contains(leaf) {
                Stability::Internal
            } else {
                Stability::Stable
            };
            assert_eq!(leaf.stability(), expected, "{leaf:?}");
        }
    }
}
