// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use super::architecture::Architecture;
use super::operating_system::OperatingSystem;

/// An error that occurred while parsing or validating an OCI platform.
#[derive(Debug, Clone, thiserror::Error, ocx_exit::Classify)]
#[error("invalid platform '{input}': {kind}")]
#[exit(
    DataError,
    slug = "invalid_platform",
    summary = "A platform string does not follow the platform grammar"
)]
#[non_exhaustive]
pub struct PlatformError {
    pub input: String,
    pub kind: PlatformErrorKind,
}

/// The specific reason a platform string failed to parse or validate.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum PlatformErrorKind {
    #[error("expected format 'os/arch[/variant][+feature[,feature...]]' or 'any'")]
    InvalidFormat,

    #[error("unsupported OS '{os}'. Possible values are: {}", OperatingSystem::VARIANTS.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))]
    UnsupportedOs { os: String },

    #[error("unsupported architecture '{arch}'. Possible values are: {}", Architecture::VARIANTS.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))]
    UnsupportedArch { arch: String },

    #[error("unsupported platform '{os}/{arch}'. Possible values are: {}", super::SUPPORTED_PAIRS.iter().map(|(os, arch)| format!("{os}/{arch}")).collect::<Vec<_>>().join(", "))]
    UnsupportedPair { os: OperatingSystem, arch: Architecture },

    #[error("unsupported platform: {0}")]
    Unsupported(String),

    #[error("a platform filter takes no variant, expected 'os[/arch][+feature[,feature]]'")]
    FilterVariant,

    #[error("'any' is not accepted here, name an operating system")]
    FilterAny,

    #[error("empty part, expected 'os[/arch][+feature[,feature]]'")]
    EmptyPart,

    #[error("a value cannot be negated, name the platforms to include")]
    Negation,

    #[error("unknown name, use '{expected}'")]
    Misspelled { expected: &'static str },

    #[error("unsupported feature '{feature}'. Possible values are: libc.glibc, libc.musl")]
    UnsupportedFeature { feature: String },

    #[error("features apply to linux only, not '{os}'")]
    FeatureOutsideLinux { os: OperatingSystem },
}
