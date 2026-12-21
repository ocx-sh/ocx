// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

/// Whether the vendored tree carries the site patches that apply to its packages.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct VendorPatches {
    /// Apply site patches to the vendored packages
    ///
    /// Writes each matching patch companion into the directory beside the packages it patches and
    /// lists it in the manifest. The launchers of the tree carry the patch environment, entry-point
    /// launchers included, and run without evaluating a rule. Without this flag the directory holds
    /// the packages as published. `--manifest-only` ignores it.
    ///
    /// <https://ocx.sh/docs/guides/vendor/>
    #[clap(long = "vendor-patches", overrides_with = "no_vendor_patches")]
    vendor_patches: bool,

    /// Write the packages as published, without site patches
    ///
    /// Overrides OCX_VENDOR_PATCHES for this run.
    #[clap(long = "no-vendor-patches", overrides_with = "vendor_patches")]
    no_vendor_patches: bool,
}

impl VendorPatches {
    /// What the user typed, or `None` when they typed neither flag.
    ///
    /// `None` lets [`OCX_VENDOR_PATCHES`](ocx_env::OCX_VENDOR_PATCHES) answer without ever outranking a typed flag.
    pub fn explicit(&self) -> Option<bool> {
        if self.vendor_patches {
            Some(true)
        } else if self.no_vendor_patches {
            Some(false)
        } else {
            None
        }
    }

    /// Flag if typed, else `OCX_VENDOR_PATCHES`, else off; an invalid variable is exit 78.
    pub fn enabled(&self) -> anyhow::Result<bool> {
        match self.explicit() {
            Some(typed) => Ok(typed),
            None => Ok(ocx_env::OCX_VENDOR_PATCHES.bool_or(false)?),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    #[derive(clap::Parser)]
    struct Harness {
        #[clap(flatten)]
        patches: VendorPatches,
    }

    fn explicit(args: &[&str]) -> Option<bool> {
        let mut argv = vec!["harness"];
        argv.extend_from_slice(args);
        Harness::try_parse_from(argv).expect("parse").patches.explicit()
    }

    #[test]
    fn vendor_patches_flag_pair_resolves_neither_on_and_off() {
        assert_eq!(explicit(&[]), None);
        assert_eq!(explicit(&["--vendor-patches"]), Some(true));
        assert_eq!(explicit(&["--no-vendor-patches"]), Some(false));
    }

    fn enabled(args: &[&str]) -> bool {
        let mut argv = vec!["harness"];
        argv.extend_from_slice(args);
        Harness::try_parse_from(argv)
            .expect("parse")
            .patches
            .enabled()
            .expect("enabled")
    }

    #[test]
    fn a_typed_flag_outranks_the_variable_in_both_directions() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::OCX_VENDOR_PATCHES, "false");
        assert!(enabled(&["--vendor-patches"]));
        env.set(&ocx_env::OCX_VENDOR_PATCHES, "true");
        assert!(!enabled(&["--no-vendor-patches"]));
        assert!(enabled(&[]), "control: the variable alone opts in");
    }

    #[test]
    fn vendor_patches_flag_pair_is_last_wins() {
        assert_eq!(explicit(&["--vendor-patches", "--no-vendor-patches"]), Some(false));
        assert_eq!(explicit(&["--no-vendor-patches", "--vendor-patches"]), Some(true));
    }
}
