// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::Serialize;

use crate::api::Printable;

/// One package's repository description.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PackageDescription {
    /// The package as requested.
    identifier: ocx_oci::PackageRef,
    /// Whether the repository publishes a description; when `false` the three
    /// fields below are absent.
    pub published: bool,
    /// The description's title annotation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description's one-line summary annotation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The description's keywords annotation, as published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keywords: Option<String>,
    /// The caller's spelling, for the plain output only.
    #[serde(skip)]
    #[schemars(skip)]
    requested: String,
}

impl PackageDescription {
    /// A package whose repository publishes a description.
    pub fn published(
        requested: String,
        identifier: ocx_oci::PackageRef,
        title: Option<String>,
        description: Option<String>,
        keywords: Option<String>,
    ) -> Self {
        Self {
            published: true,
            title,
            description,
            keywords,
            identifier: identifier.without_digest(),
            requested,
        }
    }

    /// A package whose repository publishes no description.
    pub fn absent(requested: String, identifier: ocx_oci::PackageRef) -> Self {
        Self {
            published: false,
            title: None,
            description: None,
            keywords: None,
            identifier: identifier.without_digest(),
            requested,
        }
    }

    /// The plain rendering of one entry of [`PackageDescriptions`].
    fn print_plain(&self) {
        println!("== {} ==", self.requested);
        if !self.published {
            println!("No description found for {}", self.requested);
            return;
        }
        if let Some(title) = &self.title {
            println!("Title:       {title}");
        }
        if let Some(description) = &self.description {
            println!("Description: {description}");
        }
        if let Some(keywords) = &self.keywords {
            println!("Keywords:    {keywords}");
        }
    }
}

/// The descriptions of every requested package.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PackageDescriptions {
    /// One row per requested package, in request order.
    items: Vec<PackageDescription>,
}

impl PackageDescriptions {
    pub fn new(items: Vec<PackageDescription>) -> Self {
        Self { items }
    }
}

impl Printable for PackageDescriptions {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "PackageDescriptions";

    fn print_plain(&self, _printer: &ocx_console::DataInterface) {
        for description in &self.items {
            description.print_plain();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(name: &str) -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry(name, "ocx.sh").expect("identifier")
    }

    /// Rows keep request order; a missing description is `published: false`,
    /// never `null`, and a published one omits the fields it does not carry.
    #[test]
    fn descriptions_sit_under_items_in_request_order() {
        let report = PackageDescriptions::new(vec![
            PackageDescription::published("zeta:1".into(), id("zeta:1"), Some("Zeta".into()), None, None),
            PackageDescription::absent("alpha:1".into(), id("alpha:1")),
        ]);
        let json = serde_json::to_string(&report).expect("serialize");
        assert_eq!(
            json,
            r#"{"items":[{"identifier":"ocx.sh/zeta:1","published":true,"title":"Zeta"},{"identifier":"ocx.sh/alpha:1","published":false}]}"#
        );
    }
}
