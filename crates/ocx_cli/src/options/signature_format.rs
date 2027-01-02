// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use crate::error::UsageError;
use ocx_sign::sign::SignatureFormat;

/// Which cosign wire shape a command writes, or which shape a verify accepts.
// Read only through `write_format`/`pin`: a direct read lets `both` reach a verify, which must pin one shape.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct SignatureFormatOpt {
    /// Signature wire format: bundle (default), simplesigning, or both. Signing again adds a layer to the cosign tag, never replacing one; `attest` with no signing identity refuses it (exit 64).
    ///
    /// `bundle` writes an OCI 1.1 referrer carrying a Sigstore bundle.
    /// `simplesigning` writes the `sha256-<hex>.sig` cosign tag
    /// instead. `both` writes each of them.
    ///
    /// Verifying or listing SBOMs, this pins the one shape to accept. Omitted, a bundle is tried
    /// first, then the cosign tag. There `both` is a usage error (exit 64).
    #[clap(long = "signature-format", value_enum, value_name = "FORMAT")]
    signature_format: Option<SignatureFormat>,
}

/// Help for a command that reads signatures: it accepts one shape, so `both` is not offered.
pub fn read_side(arg: clap::Arg) -> clap::Arg {
    arg.hide_possible_values(true)
        .help("Signature wire format to accept: bundle or simplesigning")
        .long_help(
            "Signature wire format to accept: bundle or simplesigning.\n\n\
             Pins the one shape to accept. Omitted, a bundle is tried first, then the cosign tag.",
        )
}

impl SignatureFormatOpt {
    /// The shape to write. Defaults to [`SignatureFormat::Bundle`].
    pub fn write_format(&self) -> SignatureFormat {
        self.signature_format.unwrap_or_default()
    }

    /// The shape to accept when reading; `Ok(None)` means no pin: prefer a bundle, fall back to simplesigning.
    ///
    /// # Errors
    /// [`SignatureFormatPinError`] when `both` is named.
    pub fn pin(&self) -> Result<Option<SignatureFormat>, SignatureFormatPinError> {
        match self.signature_format {
            Some(SignatureFormat::Both) => Err(SignatureFormatPinError),
            other => Ok(other),
        }
    }
}

/// `--signature-format both` reached a read-side resolver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("--signature-format both selects what to write; verify pins a single format (bundle or simplesigning)")]
pub struct SignatureFormatPinError;

impl From<SignatureFormatPinError> for UsageError {
    /// Call sites spell `opt.pin().map_err(UsageError::from)?`; a bare error classifies as generic, not exit 64.
    fn from(error: SignatureFormatPinError) -> Self {
        Self::new(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::*;

    #[derive(clap::Parser)]
    struct Harness {
        #[clap(flatten)]
        signature_format: SignatureFormatOpt,
    }

    fn parse(args: &[&str]) -> SignatureFormatOpt {
        let mut argv = vec!["harness"];
        argv.extend_from_slice(args);
        Harness::try_parse_from(argv).expect("parse").signature_format
    }

    /// T-21, write side. Unset writes a bundle; each named value round-trips
    /// through the clap channel to the enum the library froze.
    #[test]
    fn the_write_side_defaults_to_bundle_and_round_trips_every_value() {
        assert_eq!(parse(&[]).write_format(), SignatureFormat::Bundle);
        for (value, expected) in [
            ("bundle", SignatureFormat::Bundle),
            ("simplesigning", SignatureFormat::Simplesigning),
            ("both", SignatureFormat::Both),
        ] {
            assert_eq!(
                parse(&["--signature-format", value]).write_format(),
                expected,
                "`{value}` must reach the write side verbatim"
            );
        }
    }

    /// T-21, read side. `both` is the one value the write side accepts and the
    /// read side refuses, and the refusal names why rather than saying "invalid
    /// value" -- which is what a `PossibleValuesParser` narrowed to two values
    /// would have produced.
    #[test]
    fn the_read_side_pins_one_shape_and_refuses_both() {
        assert_eq!(
            parse(&[]).pin(),
            Ok(None),
            "no pin means prefer bundle, then cosign tag"
        );
        assert_eq!(
            parse(&["--signature-format", "bundle"]).pin(),
            Ok(Some(SignatureFormat::Bundle))
        );
        assert_eq!(
            parse(&["--signature-format", "simplesigning"]).pin(),
            Ok(Some(SignatureFormat::Simplesigning))
        );
        assert_eq!(
            parse(&["--signature-format", "both"]).pin(),
            Err(SignatureFormatPinError)
        );

        let message = SignatureFormatPinError.to_string();
        assert!(
            message.contains("both") && message.contains("single format"),
            "the refusal must say what `both` is for and what a verify needs: {message}"
        );
    }

    /// An unknown value is clap's error, not a silent fallback to the default.
    #[test]
    fn an_unknown_format_is_a_parse_error() {
        assert!(Harness::try_parse_from(["harness", "--signature-format", "dsse"]).is_err());
    }

    /// The refusal carries exit-64 classification through the house type,
    /// rather than leaving the code to whatever the call site remembers.
    #[test]
    fn the_pin_refusal_converts_into_a_usage_error() {
        let usage = UsageError::from(SignatureFormatPinError);
        assert_eq!(usage.to_string(), SignatureFormatPinError.to_string());
    }
}
