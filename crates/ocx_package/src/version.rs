// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::{Deserialize, Serialize};

use crate::error::Error;

type Result<T> = std::result::Result<T, Error>;

pub mod build_meta;
mod identifier_order;
#[cfg(test)]
mod shared_cases;
pub use build_meta::{BuildTimestampFormat, build_timestamp};
pub(crate) use identifier_order::cmp_identifiers;

type PatchRest = (Option<String>, Option<String>);
type MinorRest = Option<(u64, PatchRest)>;

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct Version {
    /// `None` is the default variant.
    variant: Option<String>,
    major: u64,
    /// `(minor, (patch, (build, prerelease)))`, nested so no part exists without its parent.
    rest: Option<(u64, MinorRest)>,
}

/// Semver-like version with rolling parents (`3`, `3.28`) and an optional variant prefix
/// (`debug-3.12.5`, see `adr_variants.md`).
impl Version {
    pub fn new_major(major: u64) -> Self {
        Self {
            variant: None,
            major,
            rest: None,
        }
    }

    pub fn new_minor(major: u64, minor: u64) -> Self {
        Self {
            variant: None,
            major,
            rest: Some((minor, None)),
        }
    }

    pub fn new_patch(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            variant: None,
            major,
            rest: Some((minor, Some((patch, (None, None))))),
        }
    }

    pub fn new_build(major: u64, minor: u64, patch: u64, build: impl Into<String>) -> Self {
        Self {
            variant: None,
            major,
            rest: Some((minor, Some((patch, (Some(build.into()), None))))),
        }
    }

    pub fn new_prerelease(major: u64, minor: u64, patch: u64, prerelease: impl Into<String>) -> Self {
        Self {
            variant: None,
            major,
            rest: Some((minor, Some((patch, (None, Some(prerelease.into())))))),
        }
    }

    pub fn new_prerelease_with_build(
        major: u64,
        minor: u64,
        patch: u64,
        prerelease: impl Into<String>,
        build: impl Into<String>,
    ) -> Self {
        Self {
            variant: None,
            major,
            rest: Some((minor, Some((patch, (Some(build.into()), Some(prerelease.into())))))),
        }
    }

    /// Returns the parent version with the variant kept, or `None` for a bare major.
    pub fn parent(&self) -> Option<Self> {
        if let Some((minor, patch)) = &self.rest {
            if let Some((patch, (build, prerelease))) = patch {
                if build.is_some() {
                    Some(Self {
                        variant: self.variant.clone(),
                        major: self.major,
                        rest: Some((*minor, Some((*patch, (None, prerelease.clone()))))),
                    })
                } else if prerelease.is_some() {
                    Some(Self {
                        variant: self.variant.clone(),
                        major: self.major,
                        rest: Some((*minor, Some((*patch, (None, None))))),
                    })
                } else {
                    Some(Self {
                        variant: self.variant.clone(),
                        major: self.major,
                        rest: Some((*minor, None)),
                    })
                }
            } else {
                Some(Self {
                    variant: self.variant.clone(),
                    major: self.major,
                    rest: None,
                })
            }
        } else {
            None
        }
    }

    pub fn major(&self) -> u64 {
        self.major
    }

    pub fn minor(&self) -> Option<u64> {
        if let Some((minor, _)) = self.rest {
            Some(minor)
        } else {
            None
        }
    }

    pub fn has_minor(&self) -> bool {
        matches!(self.rest, Some((_, _)))
    }

    pub fn patch(&self) -> Option<u64> {
        if let Some((_, Some((patch, _)))) = self.rest {
            Some(patch)
        } else {
            None
        }
    }

    pub fn has_patch(&self) -> bool {
        matches!(self.rest, Some((_, Some((_, _)))))
    }

    pub fn build(&self) -> Option<String> {
        if let Some((_, Some((_, (Some(build), _))))) = &self.rest {
            Some(build.clone())
        } else {
            None
        }
    }

    pub fn has_build(&self) -> bool {
        matches!(self.rest, Some((_, Some((_, (Some(_), _))))))
    }

    pub fn prerelease(&self) -> Option<String> {
        if let Some((_, Some((_, (_, Some(prerelease)))))) = &self.rest {
            Some(prerelease.clone())
        } else {
            None
        }
    }

    pub fn has_prerelease(&self) -> bool {
        matches!(self.rest, Some((_, Some((_, (_, Some(_)))))))
    }

    pub fn is_rolling(&self) -> bool {
        !matches!(&self.rest, Some((_, Some((_, (Some(_), _))))))
    }

    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }

    pub fn has_variant(&self) -> bool {
        self.variant.is_some()
    }

    pub fn with_variant(mut self, variant: impl Into<String>) -> Self {
        self.variant = Some(variant.into());
        self
    }

    /// Returns a copy of this version with the given build-metadata segment.
    ///
    /// # Errors
    ///
    /// If the version has no `X.Y.Z` core or already carries build metadata.
    pub fn with_build(self, build: impl Into<String>) -> std::result::Result<Self, build_meta::BuildMetaError> {
        if !self.has_patch() {
            return Err(build_meta::BuildMetaError::NoPatch(self.to_string()));
        }
        if self.has_build() {
            return Err(build_meta::BuildMetaError::AlreadyPresent(self.to_string()));
        }
        let variant = self.variant;
        let major = self.major;
        let (minor, patch_rest) = self.rest.expect("has_patch ensures rest is Some");
        let (patch, (_, prerelease)) = patch_rest.expect("has_patch ensures patch tuple is Some");
        Ok(Self {
            variant,
            major,
            rest: Some((minor, Some((patch, (Some(build.into()), prerelease))))),
        })
    }

    pub fn without_variant(&self) -> Version {
        Version {
            variant: None,
            ..self.clone()
        }
    }

    /// Parses `[<variant>-]<version>`, e.g. `"pgo.lto-3.12.5_b1"`; a bare variant name
    /// (`"debug"`) is `None`, and so is a major, minor or patch beyond `u64`.
    pub fn parse(value: &str) -> Option<Self> {
        use regex::Regex;
        use std::sync::LazyLock;

        static VERSION_REGEX: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"^(([a-z][a-z0-9.]*)-)?(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)(-([0-9a-zA-Z]+(?:\.[0-9a-zA-Z]+)*))?([_+]([0-9a-zA-Z]+(?:\.[0-9a-zA-Z]+)*))?)?)?$",
            )
            .expect("Invalid version regex!")
        });

        let captures = VERSION_REGEX.captures(value)?;

        let variant = match captures.get(2).map(|m| m.as_str()) {
            Some("latest") => return None, // "latest" is reserved and not a valid variant
            Some(variant) => Some(variant.to_string()),
            None => None,
        };

        let major = captures
            .get(3)
            .expect("group 3 always captures")
            .as_str()
            .parse::<u64>()
            .ok()?;
        let minor = match captures.get(5).map(|m| m.as_str()) {
            Some("") | None => {
                return Some(Version {
                    variant,
                    major,
                    rest: None,
                });
            }
            Some(minor) => minor.parse::<u64>().ok()?,
        };
        let patch = match captures.get(7).map(|m| m.as_str()) {
            Some("") | None => {
                return Some(Version {
                    variant,
                    major,
                    rest: Some((minor, None)),
                });
            }
            Some(patch) => patch.parse::<u64>().ok()?,
        };
        let prerelease = captures.get(9).map(|x| x.as_str().to_string());
        let build = captures.get(11).map(|x| x.as_str().to_string());
        Some(Version {
            variant,
            major,
            rest: Some((minor, Some((patch, (build, prerelease))))),
        })
    }
}

/// The distinct variant names across `tags`, sorted; unprefixed and non-version tags
/// contribute nothing.
// The index bot's `core/version_order.py::variant_names` must match this; the vendored
// `with-variants.json` vector pins the two together.
pub fn variant_names<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    tags.into_iter()
        .filter_map(Version::parse)
        .filter_map(|version| version.variant().map(str::to_string))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

impl Ord for Version {
    fn cmp(&self, rhs: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;

        let lhs = self;

        // The default variant sorts last, so it lists first in reverse-sorted listings.
        match (&lhs.variant, &rhs.variant) {
            (None, None) => {}
            (None, Some(_)) => return Ordering::Greater,
            (Some(_), None) => return Ordering::Less,
            (Some(a), Some(b)) => match a.cmp(b) {
                Ordering::Equal => {}
                ordering => return ordering,
            },
        }

        match lhs.major.cmp(&rhs.major) {
            Ordering::Equal => {}
            ordering => return ordering,
        };

        let (lhs_minor, lhs_rest) = match lhs.rest.as_ref() {
            Some(minor) => minor,
            None => {
                return if rhs.rest.is_some() {
                    Ordering::Greater
                } else {
                    Ordering::Equal
                };
            }
        };
        let (rhs_minor, rhs_rest) = match rhs.rest.as_ref() {
            Some(minor) => minor,
            None => return Ordering::Less,
        };
        match lhs_minor.cmp(rhs_minor) {
            Ordering::Equal => {}
            ordering => return ordering,
        };

        let (lhs_patch, lhs_rest) = match lhs_rest {
            Some(patch) => patch,
            None => {
                return if rhs.patch().is_some() {
                    Ordering::Greater
                } else {
                    Ordering::Equal
                };
            }
        };
        let (rhs_patch, rhs_rest) = match rhs_rest {
            Some(patch) => patch,
            None => return Ordering::Less,
        };
        match lhs_patch.cmp(rhs_patch) {
            Ordering::Equal => {}
            ordering => return ordering,
        };

        let (lhs_build, lhs_prerelease) = lhs_rest;
        let (rhs_build, rhs_prerelease) = rhs_rest;

        // `_007` and `_7` have one value but are two tags, so the text breaks the tie.
        let cmp_exact = |lhs: &str, rhs: &str| cmp_identifiers(lhs, rhs).then_with(|| lhs.cmp(rhs));
        match (&lhs_prerelease, &rhs_prerelease) {
            (Some(lhs_prerelease), Some(rhs_prerelease)) => match cmp_exact(lhs_prerelease, rhs_prerelease) {
                Ordering::Equal => {}
                ordering => return ordering,
            },
            (Some(_), None) => return Ordering::Less,
            (None, Some(_)) => return Ordering::Greater,
            (None, None) => {}
        };
        match (&lhs_build, &rhs_build) {
            (Some(lhs_build), Some(rhs_build)) => cmp_exact(lhs_build, rhs_build),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, rhs: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(rhs))
    }
}

impl TryFrom<&str> for Version {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self> {
        match Self::parse(value) {
            Some(version) => Ok(version),
            None => Err(Error::VersionInvalid(value.into())),
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(variant) = &self.variant {
            write!(f, "{}-", variant)?;
        }

        let mut version = self.major.to_string();

        if let Some((minor, rest)) = self.rest.as_ref() {
            version.push_str(&format!(".{}", minor));
            if let Some((patch, rest)) = rest {
                version.push_str(&format!(".{}", patch));
                if let (_, Some(prerelease)) = rest {
                    version.push_str(&format!("-{}", prerelease));
                }
                if let (Some(build), _) = rest {
                    version.push_str(&format!("_{}", build));
                }
            }
        }

        write!(f, "{}", version)
    }
}

impl std::fmt::Debug for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Version({})", self)
    }
}

impl From<Version> for String {
    fn from(val: Version) -> Self {
        val.to_string()
    }
}

impl Serialize for Version {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_string().serialize(serializer)
    }
}

// Not `Version`: schemars keys `$defs` by name, and `metadata::bundle::Version` shares
// the `package inspect` schema document.
impl schemars::JsonSchema for Version {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PackageVersion".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "An OCX package version, e.g. `3.28.1`, a rolling `3.28`, `0.5.0-canary` or a variant `debug-3.12.5`."
        })
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Self::try_from(s.as_str()).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── variant_names ────────────────────────────────────────────────────

    #[test]
    fn variant_names_is_empty_when_only_the_default_variant_ships() {
        assert!(variant_names(["latest", "3", "3.28", "3.28.1"]).is_empty());
    }

    #[test]
    fn variant_names_sorts_and_deduplicates() {
        let tags = ["musl-3", "slim-3.28", "musl-3.28.1", "slim-3", "3.28.1"];
        assert_eq!(variant_names(tags), vec!["musl", "slim"]);
    }

    #[test]
    fn variant_names_never_yields_the_reserved_latest_prefix() {
        // `Version::parse` refuses `latest` as a prefix outright, so the tag
        // is not a version and contributes nothing.
        assert!(variant_names(["latest-3.28.1"]).is_empty());
    }

    #[test]
    fn variant_names_ignores_a_bare_rolling_tag() {
        // `slim` alone is not a version. It becomes legible as a variant
        // pointer only next to a versioned sibling, and even then this
        // function reads the sibling, never the bare tag.
        assert!(variant_names(["slim", "latest"]).is_empty());
        assert_eq!(variant_names(["slim", "slim-3.28.1"]), vec!["slim"]);
    }

    #[test]
    fn variant_names_survives_prerelease_and_build_suffixes() {
        // The index bot's narrower `_VERSION_RE` stops at `major.minor.patch`;
        // this is the case that would silently drop `slim` if either side
        // reused it for this derivation.
        assert_eq!(variant_names(["slim-3.28.1-rc1"]), vec!["slim"]);
        assert_eq!(variant_names(["slim-3.28.1_20260101"]), vec!["slim"]);
        assert_eq!(variant_names(["slim-3.28.1+20260101"]), vec!["slim"]);
    }

    #[test]
    fn variant_names_treats_a_dotted_prefix_as_one_variant() {
        assert_eq!(variant_names(["pgo.lto-3.28.1"]), vec!["pgo.lto"]);
    }

    #[test]
    fn variant_names_ignores_tags_that_are_not_versions() {
        assert!(variant_names(["__ocx.desc", "v3.28.1", "nightly", "SLIM-3.28.1"]).is_empty());
        // A leading-zero component is not a version, so its prefix is not a
        // variant either.
        assert!(variant_names(["slim-01.2.3"]).is_empty());
    }

    #[test]
    fn with_build_attaches_to_variant_prerelease() {
        let v = Version::parse("mirror-0.3.0-dev").expect("parses");
        let with = v.with_build("20260514120000").expect("attach succeeds");
        assert_eq!(with.variant(), Some("mirror"));
        assert_eq!(with.prerelease().as_deref(), Some("dev"));
        assert_eq!(with.build().as_deref(), Some("20260514120000"));
        // Display always uses `_` per OCI tag rules (ADR adr_version_build_separator).
        assert_eq!(with.to_string(), "mirror-0.3.0-dev_20260514120000");
    }

    #[test]
    fn with_build_attaches_to_bare_patch() {
        let v = Version::parse("0.3.0").expect("parses");
        let with = v.with_build("20260514120000").expect("attach succeeds");
        assert_eq!(with.to_string(), "0.3.0_20260514120000");
    }

    #[test]
    fn with_build_rejects_when_build_already_present() {
        let v = Version::parse("0.3.0+already").expect("parses");
        let err = v.with_build("20260514120000").expect_err("must reject");
        assert!(
            matches!(err, build_meta::BuildMetaError::AlreadyPresent(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn with_build_rejects_when_no_patch() {
        let v = Version::parse("1.2").expect("parses");
        let err = v.with_build("20260514120000").expect_err("must reject");
        assert!(matches!(err, build_meta::BuildMetaError::NoPatch(_)), "got {err:?}");
    }

    #[test]
    fn test_version_parsing() {
        let expected_version = Version::new_prerelease(1, 2, 3, "alpha".to_string());
        assert_eq!("1.2.3-alpha", expected_version.to_string());
        assert_eq!(Version::parse("1.2.3-alpha").unwrap(), expected_version);
        assert_eq!(
            Version::parse(expected_version.to_string().as_ref()).unwrap(),
            expected_version
        );
        let expected_version = expected_version.parent().expect("Expected parent version");
        assert_eq!("1.2.3", expected_version.to_string());
        assert_eq!(Version::parse("1.2.3").unwrap(), expected_version);
        assert_eq!(
            Version::parse(expected_version.to_string().as_ref()).unwrap(),
            expected_version
        );
        let expected_version = expected_version.parent().expect("Expected parent version");
        assert_eq!("1.2", expected_version.to_string());
        assert_eq!(Version::parse("1.2").unwrap(), expected_version);
        assert_eq!(
            Version::parse(expected_version.to_string().as_ref()).unwrap(),
            expected_version
        );
        let expected_version = expected_version.parent().expect("Expected parent version");
        assert_eq!("1", expected_version.to_string());
        assert_eq!(Version::parse("1").unwrap(), expected_version);
        assert_eq!(
            Version::parse(expected_version.to_string().as_ref()).unwrap(),
            expected_version
        );
        assert!(expected_version.parent().is_none());
    }

    #[test]
    fn test_version_getters() {
        let version = Version::new_prerelease(1, 2, 3, "alpha".to_string());
        assert_eq!(version.major(), 1);
        assert_eq!(version.minor(), Some(2));
        assert_eq!(version.patch(), Some(3));
        assert_eq!(version.prerelease(), Some("alpha".to_string()));

        let version = version.parent().expect("Expected parent version");
        assert_eq!(version.prerelease(), None);
        let version = version.parent().expect("Expected parent version");
        assert_eq!(version.prerelease(), None);
        assert_eq!(version.patch(), None);
        let version = version.parent().expect("Expected parent version");
        assert_eq!(version.prerelease(), None);
        assert_eq!(version.patch(), None);
        assert_eq!(version.minor(), None);
    }

    #[test]
    fn test_version_is_rolling() {
        let version = Version::parse("1").unwrap();
        assert!(version.is_rolling());
        let version = Version::parse("1.2").unwrap();
        assert!(version.is_rolling());
        let version = Version::parse("1.2.3").unwrap();
        assert!(version.is_rolling());
        let version = Version::parse("1.2.3-alpha").unwrap();
        assert!(version.is_rolling());
        let version = Version::parse("1.2.3_20260216").unwrap();
        assert!(!version.is_rolling());
        let version = Version::parse("1.2.3+20260216").unwrap();
        assert!(!version.is_rolling());
        assert_eq!(version.to_string(), "1.2.3_20260216");
        let version = Version::parse("1.2.3-alpha+20260216").unwrap();
        assert!(!version.is_rolling());
        assert_eq!(version.to_string(), "1.2.3-alpha_20260216");
        let version = Version::parse("1.2.3-alpha_20260216").unwrap();
        assert!(!version.is_rolling());
    }

    #[test]
    fn test_version_ordering() {
        let version_1 = Version::parse("1").unwrap();
        let version_1_2 = Version::parse("1.2").unwrap();
        let version_1_2_3 = Version::parse("1.2.3").unwrap();
        let version_1_2_3_alpha = Version::parse("1.2.3-alpha").unwrap();

        assert!(version_1_2_3_alpha < version_1_2_3);
        assert!(version_1_2_3 > version_1_2_3_alpha);
        assert!(version_1_2_3 < version_1_2);
        assert!(version_1_2 > version_1_2_3);
        assert!(version_1_2 < version_1);
        assert!(version_1 > version_1_2);

        let version_2 = Version::new_major(2);
        for version in &[version_1, version_1_2, version_1_2_3, version_1_2_3_alpha] {
            assert!(version < &version_2);
            assert!(&version_2 > version);
        }
    }

    /// Every pair is asserted: pre-releases, then the release's builds, then the release that rolls over them.
    #[test]
    fn identifiers_order_versions_and_a_rolling_tag_stays_above_its_builds() {
        let ascending = [
            "1.2.3-9_1",
            "1.2.3-9",
            "1.2.3-10",
            "1.2.3-rc.1_5",
            "1.2.3-rc.1_5.2",
            "1.2.3-rc.1_10",
            "1.2.3-rc.1",
            "1.2.3-rc.1.1_1",
            "1.2.3-rc.1.1",
            "1.2.3-rc.10",
            "1.2.3-rc01_9",
            "1.2.3-rc01",
            "1.2.3-rc1_1",
            "1.2.3-rc1",
            "1.2.3-rc9",
            "1.2.3-rc10",
            "1.2.3_007",
            "1.2.3_7",
            "1.2.3_9",
            "1.2.3_9.1",
            "1.2.3_9.1.1",
            "1.2.3_9.2",
            "1.2.3_10",
            "1.2.3_8001",
            "1.2.3_10001",
            "1.2.3_20270101120000",
            "1.2.3_1a",
            "1.2.3_b08",
            "1.2.3_b9",
            "1.2.3_b10",
            "1.2.3",
            "1.2.4-rc.1",
            "1.2.4_1",
            "1.2.4",
            "1.2",
            "1",
        ]
        .map(|text| Version::parse(text).expect(text));
        for (i, lhs) in ascending.iter().enumerate() {
            for (j, rhs) in ascending.iter().enumerate() {
                assert_eq!(lhs.cmp(rhs), i.cmp(&j), "{lhs} against {rhs}");
                assert_eq!(lhs.cmp(rhs).is_eq(), lhs == rhs, "{lhs} against {rhs}");
            }
        }
        let set = ascending
            .iter()
            .rev()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            set.iter().eq(&ascending),
            "a BTreeSet keeps every tag, zero-padded ones included"
        );
    }

    #[test]
    fn dotted_identifiers_parse_and_print_unchanged() {
        for (text, prerelease, build) in [
            ("1.2.3-rc.1", Some("rc.1"), None),
            ("1.2.3-rc.1.1", Some("rc.1.1"), None),
            ("1.2.3-0.3.7", Some("0.3.7"), None),
            ("1.2.3_9.1", None, Some("9.1")),
            ("1.2.3_2027.01.02", None, Some("2027.01.02")),
            ("1.2.3-rc.1_9.1", Some("rc.1"), Some("9.1")),
            ("debug-1.2.3-rc.1_9.1", Some("rc.1"), Some("9.1")),
            ("pgo.lto-1.2.3_b9.1", None, Some("b9.1")),
        ] {
            let version = Version::parse(text).expect(text);
            assert_eq!(version.prerelease().as_deref(), prerelease, "{text}");
            assert_eq!(version.build().as_deref(), build, "{text}");
            assert_eq!((version.minor(), version.patch()), (Some(2), Some(3)), "{text}");
            assert_eq!(version.to_string(), text);
        }
        assert_eq!(Version::parse("1.2.3+9.1"), Version::parse("1.2.3_9.1"));
        assert_eq!(Version::parse("1.2.3-rc.1+9.1"), Version::parse("1.2.3-rc.1_9.1"));
    }

    #[test]
    fn a_malformed_identifier_is_not_a_version() {
        for text in [
            "1.2.3-",
            "1.2.3-.",
            "1.2.3-.1",
            "1.2.3-rc.",
            "1.2.3-rc..1",
            "1.2.3_",
            "1.2.3_.1",
            "1.2.3_9.",
            "1.2.3_9..1",
            "1.2.3-rc.1_",
            "1.2.3-rc.1_9.",
            "1.2.3_9_1",
            "1.2.3_9-rc.1",
            "1.2.3-rc-1",
            "1.2-rc.1",
            "1.2_9.1",
            "1-rc.1",
            "1.2.3.4",
        ] {
            assert!(Version::parse(text).is_none(), "{text}");
        }
    }

    /// A dropped minor would turn the tag into the rolling tag above it: `1.18446744073709551616` is not `1`.
    #[test]
    fn a_number_beyond_u64_is_refused_not_dropped() {
        assert!(Version::parse("18446744073709551615.18446744073709551615.18446744073709551615").is_some());
        for text in [
            "18446744073709551616",
            "1.18446744073709551616",
            "1.2.18446744073709551616",
            "1.2.18446744073709551616-rc1",
            "debug-1.99999999999999999999",
        ] {
            assert!(Version::parse(text).is_none(), "{text}");
        }
        // Pre-release and build ids are never read as an integer.
        assert!(Version::parse("1.2.3-99999999999999999999").is_some());
        assert!(Version::parse("1.2.3_20261112175442").is_some());
    }

    /// Dots order versions; only `_` and the numeric components make rolling tags.
    #[test]
    fn the_parent_drops_the_whole_identifier_never_one_dotted_part() {
        for (text, parents) in [
            ("17.0.9_9.1", &["17.0.9", "17.0", "17"][..]),
            ("17.0.9_9.1.1.1", &["17.0.9", "17.0", "17"]),
            ("17.0.9_2027.01.02", &["17.0.9", "17.0", "17"]),
            ("debug-17.0.9_9.1", &["debug-17.0.9", "debug-17.0", "debug-17"]),
            ("1.0.0-rc.1_9.1", &["1.0.0-rc.1", "1.0.0", "1.0", "1"]),
            ("1.0.0-rc.1.1", &["1.0.0", "1.0", "1"]),
        ] {
            let version = Version::parse(text).expect(text);
            let walked: Vec<_> = std::iter::successors(version.parent(), Version::parent)
                .map(|parent| parent.to_string())
                .collect();
            assert_eq!(walked, parents, "{text}");
        }
    }

    #[test]
    fn test_has_fragment() {
        let version = Version::new_prerelease_with_build(1, 2, 3, "alpha", "build");
        assert!(version.has_minor());
        assert!(version.has_patch());
        assert!(version.has_prerelease());
        assert!(version.has_build());

        let version = Version::new_build(1, 2, 3, "build");
        assert!(version.has_minor());
        assert!(version.has_patch());
        assert!(!version.has_prerelease());
        assert!(version.has_build());

        let version = Version::new_prerelease(1, 2, 3, "alpha".to_string());
        assert!(version.has_minor());
        assert!(version.has_patch());
        assert!(version.has_prerelease());
        assert!(!version.has_build());

        let version = Version::new_minor(1, 2);
        assert!(version.has_minor());
        assert!(!version.has_patch());
        assert!(!version.has_prerelease());
        assert!(!version.has_build());

        let version = Version::new_major(1);
        assert!(!version.has_minor());
        assert!(!version.has_patch());
        assert!(!version.has_prerelease());
        assert!(!version.has_build());
    }

    #[test]
    fn test_build_separator_normalization() {
        // Underscore input
        let v1 = Version::parse("1.2.3_build").unwrap();
        assert_eq!(v1.to_string(), "1.2.3_build");

        // Plus input normalizes to underscore
        let v2 = Version::parse("1.2.3+build").unwrap();
        assert_eq!(v2.to_string(), "1.2.3_build");

        // Both parse to the same value
        assert_eq!(v1, v2);

        // With prerelease
        let v3 = Version::parse("1.2.3-alpha_build").unwrap();
        let v4 = Version::parse("1.2.3-alpha+build").unwrap();
        assert_eq!(v3, v4);
        assert_eq!(v3.to_string(), "1.2.3-alpha_build");
        assert_eq!(v4.to_string(), "1.2.3-alpha_build");

        // Round-trip
        let v = Version::new_build(1, 2, 3, "b1");
        assert_eq!(Version::parse(&v.to_string()), Some(v));
    }

    #[test]
    fn test_version_display_uses_underscore() {
        assert_eq!(Version::new_build(1, 2, 3, "b1").to_string(), "1.2.3_b1");
        assert_eq!(
            Version::new_prerelease_with_build(1, 2, 3, "alpha", "b1").to_string(),
            "1.2.3-alpha_b1"
        );
    }

    // ── Variant parsing tests ─────────────────────────────────────

    #[test]
    fn variant_parse_basic() {
        let v = Version::parse("debug-3.12.5").unwrap();
        assert_eq!(v.variant(), Some("debug"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), Some(12));
        assert_eq!(v.patch(), Some(5));
        assert!(!v.has_prerelease());
        assert!(!v.has_build());
    }

    #[test]
    fn variant_parse_dotted_name() {
        let v = Version::parse("pgo.lto-3.12.5_b1").unwrap();
        assert_eq!(v.variant(), Some("pgo.lto"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.build(), Some("b1".to_string()));
    }

    #[test]
    fn variant_parse_with_prerelease_and_build() {
        let v = Version::parse("debug-3.12.5-alpha_b1").unwrap();
        assert_eq!(v.variant(), Some("debug"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), Some(12));
        assert_eq!(v.patch(), Some(5));
        assert_eq!(v.prerelease(), Some("alpha".to_string()));
        assert_eq!(v.build(), Some("b1".to_string()));
    }

    #[test]
    fn variant_parse_major_only() {
        let v = Version::parse("debug-3").unwrap();
        assert_eq!(v.variant(), Some("debug"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), None);
    }

    #[test]
    fn variant_parse_minor_only() {
        let v = Version::parse("debug-3.12").unwrap();
        assert_eq!(v.variant(), Some("debug"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), Some(12));
        assert_eq!(v.patch(), None);
    }

    #[test]
    fn variant_parse_rejects_bare_variant() {
        assert!(Version::parse("debug").is_none());
        assert!(Version::parse("pgo.lto").is_none());
    }

    #[test]
    fn variant_parse_rejects_no_digit_after_hyphen() {
        assert!(Version::parse("debug-latest").is_none());
        assert!(Version::parse("debug-abc").is_none());
    }

    #[test]
    fn variant_parse_rejects_uppercase() {
        assert!(Version::parse("DEBUG-3.12").is_none());
        assert!(Version::parse("Debug-3.12").is_none());
    }

    #[test]
    fn variant_parse_rejects_reserved_latest() {
        assert!(Version::parse("latest-3.12").is_none());
    }

    #[test]
    fn variant_parse_canary_is_valid_variant() {
        // "canary" is not reserved — it's just a variant name
        let v = Version::parse("canary-3.12").unwrap();
        assert_eq!(v.variant(), Some("canary"));
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), Some(12));
    }

    #[test]
    fn variant_parse_rejects_invalid_variant_chars() {
        // Hyphens not allowed in variant names
        assert!(Version::parse("my-variant-3.12").is_none());
        // Underscores not allowed in variant names
        assert!(Version::parse("my_variant-3.12").is_none());
    }

    #[test]
    fn variant_display_round_trip() {
        let cases = [
            "debug-3.12.5",
            "pgo.lto-3.12.5_b1",
            "debug-3.12.5-alpha_b1",
            "debug-3",
            "debug-3.12",
            "slim-1.0.0",
        ];
        for case in cases {
            let v = Version::parse(case).unwrap();
            assert_eq!(v.to_string(), case, "Round-trip failed for {case}");
            assert_eq!(Version::parse(&v.to_string()), Some(v), "Re-parse failed for {case}");
        }
    }

    #[test]
    fn variant_non_variant_versions_have_no_variant() {
        for tag in ["3.28.1", "3.28.1-alpha", "3.28.1_b1", "3.28.1-alpha_b1", "1", "1.2"] {
            let v = Version::parse(tag).unwrap();
            assert_eq!(v.variant(), None, "Expected no variant for {tag}");
            assert!(!v.has_variant());
        }
    }

    // ── Variant ordering tests ────────────────────────────────────

    #[test]
    fn variant_ordering_none_after_some() {
        let default = Version::new_major(3);
        let debug = Version::parse("debug-3").unwrap();
        assert!(default > debug, "None (default) variant should sort after Some variant");
    }

    #[test]
    fn variant_ordering_alphabetical() {
        let debug = Version::parse("debug-3").unwrap();
        let pgo = Version::parse("pgo-3").unwrap();
        let slim = Version::parse("slim-3").unwrap();
        assert!(debug < pgo);
        assert!(pgo < slim);
    }

    #[test]
    fn variant_ordering_same_variant_uses_version() {
        let v1 = Version::parse("debug-3.28.0_b1").unwrap();
        let v2 = Version::parse("debug-3.28.1_b1").unwrap();
        let v3 = Version::parse("debug-3.29.0_b1").unwrap();
        assert!(v1 < v2);
        assert!(v2 < v3);
    }

    #[test]
    fn variant_ordering_btreeset_clusters() {
        use std::collections::BTreeSet;
        let versions: BTreeSet<Version> = [
            "debug-3.28.0_b1",
            "3.28.0_b1",
            "pgo-3.28.0_b1",
            "debug-3.29.0_b1",
            "3.29.0_b1",
            "pgo-1.0.0_b1",
        ]
        .iter()
        .map(|s| Version::parse(s).unwrap())
        .collect();

        let ordered: Vec<_> = versions.iter().map(|v| v.to_string()).collect();
        // Named variants first (alphabetical), then None (default) last
        assert_eq!(
            ordered,
            vec![
                "debug-3.28.0_b1",
                "debug-3.29.0_b1",
                "pgo-1.0.0_b1",
                "pgo-3.28.0_b1",
                "3.28.0_b1",
                "3.29.0_b1",
            ]
        );
    }

    // ── Variant parent chain tests ────────────────────────────────

    #[test]
    fn variant_parent_preserves_variant() {
        let v = Version::parse("debug-3.12.5_b1").unwrap();
        assert_eq!(v.variant(), Some("debug"));

        let p1 = v.parent().unwrap(); // debug-3.12.5
        assert_eq!(p1.to_string(), "debug-3.12.5");
        assert_eq!(p1.variant(), Some("debug"));

        let p2 = p1.parent().unwrap(); // debug-3.12
        assert_eq!(p2.to_string(), "debug-3.12");
        assert_eq!(p2.variant(), Some("debug"));

        let p3 = p2.parent().unwrap(); // debug-3
        assert_eq!(p3.to_string(), "debug-3");
        assert_eq!(p3.variant(), Some("debug"));

        // Major has no parent
        assert!(p3.parent().is_none());
    }

    #[test]
    fn variant_parent_with_prerelease() {
        let v = Version::parse("debug-3.12.5-alpha_b1").unwrap();

        let p1 = v.parent().unwrap(); // debug-3.12.5-alpha
        assert_eq!(p1.to_string(), "debug-3.12.5-alpha");
        assert_eq!(p1.variant(), Some("debug"));

        let p2 = p1.parent().unwrap(); // debug-3.12.5
        assert_eq!(p2.to_string(), "debug-3.12.5");
        assert_eq!(p2.variant(), Some("debug"));
    }

    // ── Variant track tests ───────────────────────────────────────

    #[test]
    fn variant_same_track() {
        let v1 = Version::parse("debug-3.28.0_b1").unwrap();
        let v2 = Version::parse("debug-3.29.0_b1").unwrap();
        assert_eq!(v1.variant(), v2.variant());
    }

    #[test]
    fn variant_different_tracks() {
        let debug = Version::parse("debug-3.28.0_b1").unwrap();
        let pgo = Version::parse("pgo-3.28.0_b1").unwrap();
        let default = Version::new_build(3, 28, 0, "b1");
        assert_ne!(debug.variant(), pgo.variant());
        assert_ne!(debug.variant(), default.variant());
        assert_ne!(pgo.variant(), default.variant());
    }

    #[test]
    fn variant_default_track() {
        let v1 = Version::new_build(3, 28, 0, "b1");
        let v2 = Version::new_build(3, 29, 0, "b1");
        assert_eq!(v1.variant(), v2.variant());
    }

    #[test]
    fn without_variant_strips_variant() {
        let v = Version::parse("debug-3.12.5_b1").unwrap();
        assert_eq!(v.variant(), Some("debug"));
        let bare = v.without_variant();
        assert_eq!(bare.variant(), None);
        assert_eq!(bare.to_string(), "3.12.5_b1");
        assert_eq!(bare.major(), 3);
    }

    #[test]
    fn with_variant_sets_variant() {
        let v = Version::new_patch(3, 12, 5).with_variant("debug");
        assert_eq!(v.variant(), Some("debug"));
        assert_eq!(v.to_string(), "debug-3.12.5");
        assert_eq!(v.major(), 3);
        assert_eq!(v.minor(), Some(12));
        assert_eq!(v.patch(), Some(5));
    }

    #[test]
    fn with_variant_replaces_existing() {
        let v = Version::parse("debug-3.12.5").unwrap().with_variant("pgo");
        assert_eq!(v.variant(), Some("pgo"));
        assert_eq!(v.to_string(), "pgo-3.12.5");
    }

    #[test]
    fn with_variant_preserves_prerelease_and_build() {
        let v = Version::new_prerelease_with_build(1, 2, 3, "alpha", "b1").with_variant("slim");
        assert_eq!(v.variant(), Some("slim"));
        assert_eq!(v.prerelease(), Some("alpha".to_string()));
        assert_eq!(v.build(), Some("b1".to_string()));
        assert_eq!(v.to_string(), "slim-1.2.3-alpha_b1");
    }

    #[test]
    fn with_variant_on_major_only() {
        let v = Version::new_major(5).with_variant("canary");
        assert_eq!(v.variant(), Some("canary"));
        assert_eq!(v.to_string(), "canary-5");
        assert_eq!(v.minor(), None);
    }

    #[test]
    fn without_variant_noop_for_default() {
        let v = Version::parse("3.12.5_b1").unwrap();
        let bare = v.without_variant();
        assert_eq!(bare.to_string(), "3.12.5_b1");
        assert_eq!(bare.variant(), None);
    }
}
