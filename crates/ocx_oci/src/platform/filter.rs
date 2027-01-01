// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! A filter over target platforms: `os[/arch][+feature[,feature]]`.

use serde::{Deserialize, Serialize};

use super::{Architecture, OperatingSystem, Platform, PlatformError, PlatformErrorKind};
use crate::host_capabilities::LibcFlavor;

/// Selects the platforms of one operating system, optionally narrowed by architecture and libc.
///
/// [`std::str::FromStr`] reads `os[/arch][+feature[,feature]]`; [`std::fmt::Display`]
/// writes the canonical spelling, features sorted and without duplicates.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlatformFilter {
    pub os: OperatingSystem,
    /// `None` admits every architecture of `os`.
    pub arch: Option<Architecture>,
    /// Features a target must all declare; Linux only.
    pub os_features: Vec<String>,
}

impl PlatformFilter {
    /// Whether `target` passes; [`Platform::Any`] never does, and the target's variant is ignored.
    pub fn admits(&self, target: &Platform) -> bool {
        let Platform::Specific {
            os, arch, os_features, ..
        } = target
        else {
            return false;
        };
        self.os == *os
            && self.arch.is_none_or(|wanted| wanted == *arch)
            && self.os_features.iter().all(|feature| os_features.contains(feature))
    }
}

impl std::fmt::Display for PlatformFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.os)?;
        if let Some(arch) = self.arch {
            write!(f, "/{arch}")?;
        }
        let features = super::normalize_os_features(&self.os_features);
        if !features.is_empty() {
            write!(f, "+{}", features.join(","))?;
        }
        Ok(())
    }
}

impl std::str::FromStr for PlatformFilter {
    type Err = PlatformError;

    fn from_str(value: &str) -> Result<Self, PlatformError> {
        parse(value).map_err(|kind| PlatformError {
            input: value.to_string(),
            kind,
        })
    }
}

fn parse(value: &str) -> Result<PlatformFilter, PlatformErrorKind> {
    if value.starts_with('!') {
        return Err(PlatformErrorKind::Negation);
    }
    let (core, feature_list) = match value.split_once('+') {
        Some((core, list)) => (core, Some(list)),
        None => (value, None),
    };
    let parts: Vec<&str> = core.split('/').collect();
    if parts.len() > 2 {
        return Err(PlatformErrorKind::FilterVariant);
    }
    if parts.iter().any(|part| part.is_empty()) {
        return Err(PlatformErrorKind::EmptyPart);
    }

    let os: OperatingSystem = match parts[0] {
        super::ANY_STR => return Err(PlatformErrorKind::FilterAny),
        "macos" => return Err(PlatformErrorKind::Misspelled { expected: "darwin" }),
        name => name.parse()?,
    };
    let arch = match parts.get(1).copied() {
        None => None,
        Some("x86_64") => return Err(PlatformErrorKind::Misspelled { expected: "amd64" }),
        Some("aarch64") => return Err(PlatformErrorKind::Misspelled { expected: "arm64" }),
        Some(name) => Some(name.parse()?),
    };
    if let Some(arch) = arch {
        super::validate_pair(os, arch)?;
    }

    let mut os_features = Vec::new();
    for feature in feature_list.into_iter().flat_map(|list| list.split(',')) {
        if feature.is_empty() {
            return Err(PlatformErrorKind::EmptyPart);
        }
        if !matches!(
            LibcFlavor::from_os_feature_tag(feature),
            Some(LibcFlavor::Glibc | LibcFlavor::Musl)
        ) {
            return Err(PlatformErrorKind::UnsupportedFeature {
                feature: feature.to_string(),
            });
        }
        if os != OperatingSystem::Linux {
            return Err(PlatformErrorKind::FeatureOutsideLinux { os });
        }
        os_features.push(feature.to_string());
    }

    Ok(PlatformFilter {
        os,
        arch,
        os_features: super::normalize_os_features(&os_features),
    })
}

impl Serialize for PlatformFilter {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PlatformFilter {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

impl schemars::JsonSchema for PlatformFilter {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PlatformFilter".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "A platform filter, `os[/arch][+feature[,feature]]`, for example `linux/amd64+libc.musl`."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(value: &str) -> PlatformFilter {
        value.parse().unwrap()
    }

    #[test]
    fn prints_the_canonical_spelling_and_round_trips() {
        for (input, canonical) in [
            ("linux", "linux"),
            ("darwin/arm64", "darwin/arm64"),
            ("wasip1/wasm", "wasip1/wasm"),
            ("linux+libc.musl", "linux+libc.musl"),
            (
                "linux/amd64+libc.musl,libc.glibc,libc.musl",
                "linux/amd64+libc.glibc,libc.musl",
            ),
        ] {
            let parsed = filter(input);
            assert_eq!(parsed.to_string(), canonical);
            assert_eq!(filter(canonical), parsed);
        }
    }

    #[test]
    fn refuses_with_the_matching_kind() {
        use PlatformErrorKind as Kind;
        type Check = fn(&Kind) -> bool;
        let cases: &[(&str, Check)] = &[
            ("linux/arm64/v8", |k| matches!(k, Kind::FilterVariant)),
            ("any", |k| matches!(k, Kind::FilterAny)),
            ("freebsd", |k| matches!(k, Kind::UnsupportedOs { .. })),
            ("linux/386", |k| matches!(k, Kind::UnsupportedArch { .. })),
            ("linux/wasm", |k| matches!(k, Kind::UnsupportedPair { .. })),
            ("", |k| matches!(k, Kind::EmptyPart)),
            ("linux/", |k| matches!(k, Kind::EmptyPart)),
            ("/amd64", |k| matches!(k, Kind::EmptyPart)),
            ("linux+", |k| matches!(k, Kind::EmptyPart)),
            ("linux+libc.glibc,", |k| matches!(k, Kind::EmptyPart)),
            ("linux+libc.uclibc", |k| matches!(k, Kind::UnsupportedFeature { .. })),
            ("darwin+libc.glibc", |k| matches!(k, Kind::FeatureOutsideLinux { .. })),
            ("!windows", |k| matches!(k, Kind::Negation)),
            ("macos", |k| matches!(k, Kind::Misspelled { expected: "darwin" })),
            ("linux/x86_64", |k| matches!(k, Kind::Misspelled { expected: "amd64" })),
            ("linux/aarch64", |k| matches!(k, Kind::Misspelled { expected: "arm64" })),
        ];
        for (input, expected) in cases {
            let error = input.parse::<PlatformFilter>().unwrap_err();
            assert_eq!(error.input, *input);
            assert!(expected(&error.kind), "{input}: {:?}", error.kind);
        }
    }

    #[test]
    fn admits_by_system_architecture_and_features() {
        for (value, target, admitted) in [
            ("linux", "linux/amd64", true),
            ("linux", "linux/arm64+libc.musl", true),
            ("linux", "darwin/arm64", false),
            ("linux", "any", false),
            ("linux/arm64", "linux/arm64/v8", true),
            ("linux/arm64", "linux/amd64", false),
            ("linux+libc.musl", "linux/amd64+libc.glibc,libc.musl", true),
            ("linux+libc.musl", "linux/amd64+libc.glibc", false),
            ("linux+libc.musl", "linux/amd64", false),
            ("linux+libc.glibc,libc.musl", "linux/amd64+libc.musl", false),
        ] {
            let target: Platform = target.parse().unwrap();
            assert_eq!(filter(value).admits(&target), admitted, "{value} on {target}");
        }
    }

    #[test]
    fn serde_uses_the_string_spelling() {
        let parsed: PlatformFilter = serde_json::from_str("\"linux/amd64\"").unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), "\"linux/amd64\"");
        assert!(serde_json::from_str::<PlatformFilter>("\"any\"").is_err());
    }
}
