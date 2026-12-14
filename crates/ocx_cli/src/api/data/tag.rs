// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::sanitize_for_terminal;

/// Tag listing for one or more packages, optionally including platform or variant details.
///
/// Plain format: two-column table (Package | Tag) by default, or
/// (Package | Platform) with `--platforms`, or (Package | Variant) with `--variants`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Tags {
    /// One entry per requested package, in request order; a repeated argument gives a repeated entry.
    pub items: Vec<TagsEntry>,
    #[serde(skip)]
    header: &'static str,
}

/// One package's listing; exactly one of `tags`, `platforms` and `variants` is present, chosen by the flag.
#[derive(Serialize, schemars::JsonSchema)]
pub struct TagsEntry {
    /// The package as the caller addressed it, registry applied, with the pin when the caller named a digest.
    #[serde(flatten)]
    pub identity: ocx_oci::PackageIdentity,
    /// Its tags, sorted; present without `--platforms` and `--variants`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// The platforms of the listed tag, sorted; present under `--platforms`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<ocx_oci::Platform>>,
    /// Its variant names, sorted, `""` naming the default variant; present under `--variants`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variants: Option<Vec<String>>,
    /// The package as the caller spelled it; the plain table prints this.
    #[serde(skip)]
    plain_package: String,
}

impl TagsEntry {
    fn new(plain_package: String, identifier: &ocx_oci::PackageRef) -> Self {
        Self {
            plain_package,
            identity: ocx_oci::PackageIdentity::from_request(identifier),
            tags: None,
            platforms: None,
            variants: None,
        }
    }

    /// The listed values as the plain table spells them.
    fn values(&self) -> Vec<String> {
        match (&self.tags, &self.platforms, &self.variants) {
            (Some(values), _, _) | (_, _, Some(values)) => values.clone(),
            (_, Some(platforms), _) => platforms.iter().map(ToString::to_string).collect(),
            (None, None, None) => Vec::new(),
        }
    }
}

impl Tags {
    pub fn from_tags(packages: Vec<(String, ocx_oci::PackageRef, impl IntoIterator<Item = String>)>) -> Self {
        Self::collect(packages, "Tag", |entry, values| entry.tags = Some(sorted(values)))
    }

    pub fn from_platforms(packages: Vec<(String, ocx_oci::PackageRef, Vec<ocx_oci::Platform>)>) -> Self {
        Self::collect(packages, "Platform", |entry, mut values| {
            values.sort_by_cached_key(ToString::to_string);
            entry.platforms = Some(values);
        })
    }

    pub fn from_variants(packages: Vec<(String, ocx_oci::PackageRef, Vec<String>)>) -> Self {
        Self::collect(packages, "Variant", |entry, values| {
            entry.variants = Some(sorted(values))
        })
    }

    /// Keeps request order: the report is positional, one row per argument.
    fn collect<V>(
        packages: Vec<(String, ocx_oci::PackageRef, V)>,
        header: &'static str,
        fill: impl Fn(&mut TagsEntry, V),
    ) -> Self {
        let items: Vec<TagsEntry> = packages
            .into_iter()
            .map(|(plain_package, identifier, values)| {
                let mut entry = TagsEntry::new(plain_package, &identifier);
                fill(&mut entry, values);
                entry
            })
            .collect();
        Self { items, header }
    }

    fn plain_header(&self) -> &'static str {
        self.header
    }

    /// Column-major rows, neutralized (CWE-150): names and values are index-authored.
    fn plain_rows(&self, theme: &ocx_console::Theme) -> [Vec<String>; 2] {
        let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for entry in &self.items {
            for value in entry.values() {
                rows[0].push(sanitize_for_terminal(&entry.plain_package));
                // Sanitize before `theme.tag`, never after, or its own ANSI is stripped instead of the attack.
                rows[1].push(theme.tag(sanitize_for_terminal(&value)));
            }
        }
        rows
    }
}

/// Sorts one value list; lexical, so the empty default variant comes first.
fn sorted(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut list: Vec<String> = values.into_iter().collect();
    list.sort();
    list
}

impl Printable for Tags {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Tags";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        printer.print_table(
            &["Package".into(), self.plain_header().into()],
            &self
                .plain_rows(&printer.theme())
                .map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a package list from `(repository, [values])` pairs, owning every string.
    fn package_map(pairs: &[(&str, &[&str])]) -> Vec<(String, ocx_oci::PackageRef, Vec<String>)> {
        pairs
            .iter()
            .map(|(key, values)| {
                (
                    (*key).to_string(),
                    ocx_oci::PackageRef::new_registry(*key, "ocx.sh"),
                    values.iter().map(|value| (*value).to_string()).collect(),
                )
            })
            .collect()
    }

    /// The plain-spelled values one package lists.
    fn values_of(tags: &Tags, package: &str) -> Vec<String> {
        tags.items
            .iter()
            .find(|entry| entry.identity.identifier().to_string() == format!("ocx.sh/{package}"))
            .map(TagsEntry::values)
            .expect("the package is listed")
    }

    /// [`package_map`] with every value parsed as a platform.
    fn platform_map(pairs: &[(&str, &[&str])]) -> Vec<(String, ocx_oci::PackageRef, Vec<ocx_oci::Platform>)> {
        package_map(pairs)
            .into_iter()
            .map(|(raw, key, values)| {
                let platforms = values
                    .iter()
                    .map(|value| value.parse().expect("a valid platform"))
                    .collect();
                (raw, key, platforms)
            })
            .collect()
    }

    /// The identifiers of the rows, in the order the report lists them.
    fn row_order(tags: &Tags) -> Vec<String> {
        let value = serde_json::to_value(tags).expect("serializes");
        value["items"]
            .as_array()
            .expect("items is an array")
            .iter()
            .map(|row| row["identifier"].as_str().expect("a row names its package").to_owned())
            .collect()
    }

    #[test]
    fn a_platforms_row_for_a_digest_request_is_digest_free_and_pinned() {
        let digest = ocx_oci::Digest::Sha256("a".repeat(64));
        let request = ocx_oci::PackageRef::new_registry("cmake", "ocx.sh").clone_with_digest(digest.clone());
        let tags = Tags::from_platforms(vec![(
            "cmake".to_string(),
            request.clone(),
            vec!["linux/amd64".parse().unwrap()],
        )]);
        let row = serde_json::to_value(&tags).unwrap()["items"][0].clone();
        assert_eq!(row["identifier"], "ocx.sh/cmake");
        assert_eq!(row["pinned_identifier"], request.to_string());
        assert_eq!(row["digest"], digest.to_string());
        assert_eq!(values_of(&tags, "cmake"), ["linux/amd64"]);
    }

    #[test]
    fn from_tags_keeps_request_order_and_sorts_inner_lists() {
        // Out of alphabetical order, with `alpha` repeated: the report is one row per argument.
        let tags = Tags::from_tags(package_map(&[
            ("mike", &["3.2", "1.0", "2.1"]),
            ("alpha", &["9.0", "1.1"]),
            ("zeta", &["0.2", "0.10", "0.1"]),
            ("alpha", &["9.0", "1.1"]),
        ]));

        assert_eq!(
            row_order(&tags),
            ["ocx.sh/mike", "ocx.sh/alpha", "ocx.sh/zeta", "ocx.sh/alpha"]
        );
        // Lexical (byte) sort, not semver: "0.10" < "0.2".
        assert_eq!(values_of(&tags, "zeta"), ["0.1", "0.10", "0.2"]);
        assert_eq!(values_of(&tags, "mike"), ["1.0", "2.1", "3.2"]);
        assert_eq!(
            serde_json::to_value(&tags).expect("serializes")["items"][1],
            serde_json::json!({"identifier": "ocx.sh/alpha", "tags": ["1.1", "9.0"]}),
            "a tag listing carries `tags` only"
        );
    }

    #[test]
    fn from_variants_keeps_request_order_with_empty_default_first() {
        let tags = Tags::from_variants(package_map(&[
            ("zeta", &[""]),
            ("mike", &["musl", "", "gnu"]),
            ("alpha", &["static"]),
        ]));
        assert_eq!(row_order(&tags), ["ocx.sh/zeta", "ocx.sh/mike", "ocx.sh/alpha"]);
        // Lexical sort keeps the empty default variant first.
        assert_eq!(values_of(&tags, "mike"), ["", "gnu", "musl"]);
    }

    #[test]
    fn from_platforms_keeps_request_order_and_sorts_inner_lists() {
        let tags = Tags::from_platforms(platform_map(&[
            ("zeta", &["linux/amd64"]),
            ("mike", &["windows/amd64", "linux/amd64", "darwin/arm64"]),
            ("alpha", &["linux/arm64"]),
        ]));
        assert_eq!(row_order(&tags), ["ocx.sh/zeta", "ocx.sh/mike", "ocx.sh/alpha"]);
        assert_eq!(
            values_of(&tags, "mike"),
            ["darwin/arm64", "linux/amd64", "windows/amd64"],
            "inner list must be sorted"
        );
        assert_eq!(
            serde_json::to_value(&tags).expect("serializes")["items"][2],
            serde_json::json!({"identifier": "ocx.sh/alpha", "platforms": [{"architecture": "arm64", "os": "linux"}]}),
            "a platform is the OCI platform object, not its flag spelling"
        );
    }

    /// A name carrying every shape the finding measured: a raw ESC (the start of
    /// a CSI sequence), a newline, a NUL, and a right-to-left override.
    const HOSTILE: &str = "ns/\u{1b}[31mev\nil\u{0}\u{202e}gnp.exe";

    /// The no-colour theme, so a row's only escapes would be ones that survived
    /// the sanitizer rather than ones the theme added.
    fn plain_theme() -> ocx_console::Theme {
        ocx_console::Theme::new(false)
    }

    #[test]
    fn every_plain_row_is_neutralized() {
        // Behavioural, against the rows `print_table` receives, across all three
        // variants — they share one row builder, and a variant added later that
        // does not is exactly what this must catch. A count of sanitizer calls
        // in the source would pass with one raw `.push(` offset by one sanitizer
        // call that is not a row push, and would miss `.extend(...)` entirely.
        let hostile = || package_map(&[(HOSTILE, &[HOSTILE])]);
        let all_variants = [
            Tags::from_tags(hostile()),
            // A platform is parsed, so only its package name can carry the attack.
            Tags::from_platforms(platform_map(&[(HOSTILE, &["linux/amd64"])])),
            Tags::from_variants(hostile()),
        ];
        for tags in all_variants {
            for column in tags.plain_rows(&plain_theme()) {
                for cell in column {
                    assert!(
                        !cell
                            .chars()
                            .any(|c| c.is_control() || crate::api::data::is_bidi_control(c)),
                        "tag row {cell:?} reached the terminal unneutralized"
                    );
                }
            }
        }
    }

    #[test]
    fn a_package_entry_is_keyed_identifier() {
        let package = ocx_oci::PackageRef::new_registry("alpha", "ocx.sh");
        let value = serde_json::to_value(Tags::from_tags(vec![(
            "alpha".to_string(),
            package,
            vec!["1.0".to_string()],
        )]))
        .expect("serializes");
        assert_eq!(value["items"][0]["identifier"], "ocx.sh/alpha");
        assert!(
            value["items"][0].get("package").is_none(),
            "the old key is gone: {value}"
        );
    }

    #[test]
    fn an_ordinary_listing_passes_through_verbatim() {
        // The neutralization must be invisible for every name OCX itself
        // produces, or it silently rewrites the listing.
        let tags = Tags::from_tags(package_map(&[("kitware/cmake", &["3.31.0", "latest"])]));
        let rows = tags.plain_rows(&plain_theme());
        assert_eq!(rows[0], ["kitware/cmake", "kitware/cmake"]);
        assert_eq!(rows[1], ["3.31.0", "latest"]);
    }
}
