// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_package::vendor::{LinkMode, LinkModes};

/// Where `ocx vendor` and `ocx package vendor` write, and how much of it.
#[derive(clap::Args, Debug, Clone)]
pub struct VendorOutput {
    // Both commands flatten this after `--platform`; order 0 lists `--output` first
    // (it wins the tie with `--platform` by name). Change it only with the help text of
    // `ocx vendor` and `ocx package vendor` in view.
    /// Directory to write; absent or empty.
    #[arg(
        short = 'o',
        long = "output",
        value_name = "PATH",
        required = true,
        display_order = 0
    )]
    pub output: PathBuf,

    /// Write `manifest.json` only: no package content and no launcher.
    #[arg(
        long = "manifest-only",
        conflicts_with_all = ["link_mode", "symlink_mode", "hardlink_mode"]
    )]
    pub manifest_only: bool,

    /// How links are written: keep, copy or skip. Default: keep.
    ///
    /// `keep` writes each link as a link, `copy` writes what it resolves to and `skip` writes
    /// none. Every symbolic link must stay inside its package, or the vendor is refused in
    /// every mode.
    #[arg(long = "link-mode", value_name = "MODE", value_enum, default_value = "keep")]
    pub link_mode: LinkModeArg,

    /// Mode for symbolic links; overrides `--link-mode`.
    ///
    /// Values are keep, copy or skip, as for `--link-mode`. Every symbolic link must stay
    /// inside its package, or the vendor is refused in every mode.
    #[arg(long = "symlink-mode", value_name = "MODE", value_enum)]
    pub symlink_mode: Option<LinkModeArg>,

    /// Mode for hard links; overrides `--link-mode`.
    ///
    /// Values are keep, copy or skip, as for `--link-mode`. `keep` writes the first name of a
    /// group as a file and links the others to it.
    #[arg(long = "hardlink-mode", value_name = "MODE", value_enum)]
    pub hardlink_mode: Option<LinkModeArg>,
}

impl VendorOutput {
    /// The mode of each link kind: its own flag, else `--link-mode`.
    pub fn link_modes(&self) -> LinkModes {
        LinkModes {
            symlink: self.symlink_mode.unwrap_or(self.link_mode).into(),
            hardlink: self.hardlink_mode.unwrap_or(self.link_mode).into(),
        }
    }
}

/// How one kind of link is written.
#[derive(clap::ValueEnum, Debug, Clone, Copy)]
pub enum LinkModeArg {
    /// Write the link.
    Keep,
    /// Write what the link resolves to.
    Copy,
    /// Write no link.
    Skip,
}

impl From<LinkModeArg> for LinkMode {
    fn from(mode: LinkModeArg) -> Self {
        match mode {
            LinkModeArg::Keep => Self::Keep,
            LinkModeArg::Copy => Self::Copy,
            LinkModeArg::Skip => Self::Skip,
        }
    }
}
