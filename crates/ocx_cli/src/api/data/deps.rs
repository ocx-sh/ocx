// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::Serialize;

use ocx_console::{Annotation, Cell, Theme, TreeItem};
use ocx_oci::PinnedIdentity;
use ocx_package::metadata::visibility::Visibility;

use crate::api::Printable;

/// `registry/repo[:tag]` with the tag coloured; the digest has its own column.
fn name_tag(id: &ocx_oci::PackageRef, theme: &Theme) -> String {
    let mut out = format!("{}/{}", id.registry(), id.repository());
    if let Some(tag) = id.tag() {
        out.push_str(&theme.tag(format!(":{tag}")));
    }
    out
}

/// A node in the dependency tree (for tree view output).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[schemars(rename = "DependencyNode")]
pub struct Dependency {
    /// The package as declared, and the artifact it resolved to.
    #[serde(flatten)]
    package: PinnedIdentity,
    /// What `package` pinned, kept for the plain rendering.
    #[serde(skip)]
    #[schemars(skip)]
    pinned: ocx_oci::PinnedPackageRef,
    /// Whether this package already appeared earlier in the tree; its dependencies are listed there.
    pub repeated: bool,
    /// The visibility the parent declared for this edge, not the propagated result; absent on a root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// This package's own dependencies.
    pub dependencies: Vec<Dependency>,
}

impl Dependency {
    pub fn new(
        pinned: ocx_oci::PinnedPackageRef,
        repeated: bool,
        visibility: Option<Visibility>,
        dependencies: Vec<Dependency>,
    ) -> Self {
        Self {
            package: PinnedIdentity::from_pinned(&pinned),
            pinned,
            repeated,
            visibility,
            dependencies,
        }
    }
}

impl FlatDependency {
    pub fn new(pinned: ocx_oci::PinnedPackageRef, visibility: Visibility) -> Self {
        Self {
            package: PinnedIdentity::from_pinned(&pinned),
            pinned,
            visibility,
        }
    }
}

/// Tree view of the dependency graph (default output).
#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "DependencyTree")]
pub struct Dependencies {
    /// One tree per requested package, in request order.
    pub items: Vec<Dependency>,
}

impl Dependencies {
    pub fn new(items: Vec<Dependency>) -> Self {
        Self { items }
    }
}

impl TreeItem for Dependency {
    fn label(&self, theme: &Theme) -> String {
        name_tag(&self.pinned.as_identifier().without_digest(), theme)
    }

    fn children(&self) -> &[Self] {
        if self.repeated { &[] } else { &self.dependencies }
    }

    fn annotations(&self, theme: &Theme) -> Vec<Annotation> {
        // Digest last, or the full-length hash pushes the short tags out of eyeline.
        let mut out = Vec::new();
        if let Some(vis) = self.visibility {
            out.push(Annotation::new(
                theme.visibility(crate::api::data::visibility_style(vis), vis.to_string()),
            ));
        }
        if self.repeated {
            out.push(Annotation::new(theme.repeated("repeated")));
        }
        if let Some(digest) = Some(self.pinned.digest()) {
            out.push(Annotation::new(theme.digest(digest.to_string())));
        }
        out
    }
}

impl Printable for Dependencies {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Dependencies";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        for root in &self.items {
            printer.print_tree(root);
        }
    }
}

/// Flat view of the resolved dependency order.
#[derive(Serialize, schemars::JsonSchema)]
pub struct FlatDependencies {
    /// Every dependency in resolution order.
    pub items: Vec<FlatDependency>,
}

/// One dependency in the flat view.
#[derive(Serialize, schemars::JsonSchema)]
pub struct FlatDependency {
    /// The package as declared, and the artifact it resolved to.
    #[serde(flatten)]
    package: PinnedIdentity,
    /// What `package` pinned, kept for the plain rendering.
    #[serde(skip)]
    #[schemars(skip)]
    pinned: ocx_oci::PinnedPackageRef,
    /// The dependency's resolved visibility; a requested root is `public`.
    pub visibility: Visibility,
}

impl FlatDependencies {
    pub fn new(items: Vec<FlatDependency>) -> Self {
        Self { items }
    }
}

impl Printable for FlatDependencies {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "FlatDependencies";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        // Cells are pre-inked and carry no style of their own, so colour-off output is byte-identical.
        let theme = printer.theme();
        let mut rows: [Vec<Cell>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(Cell::new(name_tag(
                &entry.pinned.as_identifier().without_digest(),
                &theme,
            )));
            rows[1].push(Cell::new(theme.visibility(
                crate::api::data::visibility_style(entry.visibility),
                entry.visibility.to_string(),
            )));
            rows[2].push(Cell::new(theme.digest(entry.pinned.digest().to_string())));
        }
        printer.print_table(&["Package".into(), "Visibility".into(), "Digest".into()], &rows);
    }
}

/// Why view: all paths from roots to a target dependency.
#[derive(Serialize, schemars::JsonSchema)]
pub struct DependenciesTrace {
    /// Every path from a requested root to the target.
    pub items: Vec<TracePath>,
    /// Why no path was found; present only when `items` is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// One path from a requested root to the target.
#[derive(Serialize, schemars::JsonSchema)]
pub struct TracePath {
    /// The packages on the path as declared, root first.
    pub identifiers: Vec<ocx_oci::PackageRef>,
    /// The same packages with the digests they resolved to, for the plain rendering.
    #[serde(skip)]
    #[schemars(skip)]
    pinned: Vec<ocx_oci::PackageRef>,
}

impl DependenciesTrace {
    /// Takes each path as resolved, digests included; JSON drops them, plain keeps them.
    pub fn new(paths: Vec<Vec<ocx_oci::PackageRef>>) -> Self {
        Self {
            items: paths
                .into_iter()
                .map(|pinned| TracePath {
                    identifiers: pinned.iter().map(ocx_oci::PackageRef::without_digest).collect(),
                    pinned,
                })
                .collect(),
            message: None,
        }
    }
}

impl Printable for DependenciesTrace {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "DependenciesTrace";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        if self.items.is_empty() {
            if let Some(ref msg) = self.message {
                printer.print_hint(msg);
            } else {
                printer.print_hint("No dependency paths found.");
            }
            return;
        }
        let theme = printer.theme();
        for path in &self.items {
            printer.print_steps(&path.plain_steps(&theme));
        }
    }
}

impl TracePath {
    /// The plain rendering keeps each step's digest; JSON names the packages without it.
    fn plain_steps(&self, theme: &Theme) -> Vec<String> {
        self.pinned
            .iter()
            .map(|id| crate::api::data::ink_identifier(theme, id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_console::TreeItem;
    use ocx_package::metadata::visibility::Visibility;

    fn make_digest(hex_char: char) -> ocx_oci::Digest {
        ocx_oci::Digest::Sha256(hex_char.to_string().repeat(64))
    }

    fn make_identifier(s: &str) -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry(s, "ocx.sh").unwrap()
    }

    fn make_node(identifier: &str, digest: ocx_oci::Digest, repeated: bool, deps: Vec<Dependency>) -> Dependency {
        let pinned =
            ocx_oci::PinnedPackageRef::try_from(make_identifier(identifier).clone_with_digest(digest)).unwrap();
        Dependency::new(pinned, repeated, Some(Visibility::PUBLIC), deps)
    }

    // Colour off: pre-inked text equals the plain form, so these
    // assertions exercise composition without ANSI noise.
    fn theme() -> Theme {
        Theme::new(false)
    }

    #[test]
    fn tree_node_label_returns_identifier() {
        let node = make_node("ocx.sh/cmake:3.28", make_digest('a'), false, vec![]);
        assert_eq!(node.label(&theme()), "ocx.sh/cmake:3.28");
    }

    fn annotation_texts(node: &Dependency) -> Vec<String> {
        node.annotations(&theme())
            .into_iter()
            .map(|a| a.text.into_owned())
            .collect()
    }

    #[test]
    fn tree_node_digest_annotation() {
        let node = make_node("ocx.sh/cmake:3.28", make_digest('a'), false, vec![]);
        let texts = annotation_texts(&node);
        // Digest is full-length and the last annotation.
        assert_eq!(*texts.last().unwrap(), make_digest('a').to_string());
    }

    #[test]
    fn tree_root_only_digest_annotation() {
        let mut node = make_node("pkg", make_digest('a'), false, vec![]);
        node.visibility = None;
        let texts = annotation_texts(&node);
        assert_eq!(texts.len(), 1, "root node should only have digest");
        assert_eq!(texts[0], make_digest('a').to_string());
    }

    #[test]
    fn tree_node_public_annotation() {
        let node = make_node("pkg", make_digest('a'), false, vec![]);
        let texts = annotation_texts(&node);
        assert!(texts.contains(&make_digest('a').to_string()));
        assert!(texts.contains(&"public".to_string()));
    }

    #[test]
    fn tree_node_repeated_public_has_three_annotations() {
        let node = make_node("pkg", make_digest('a'), true, vec![]);
        let texts = annotation_texts(&node);
        assert!(texts.contains(&make_digest('a').to_string()));
        assert!(texts.contains(&"repeated".to_string()));
        assert!(texts.contains(&"public".to_string()));
    }

    #[test]
    fn tree_node_sealed_annotation() {
        let mut node = make_node("pkg", make_digest('a'), false, vec![]);
        node.visibility = Some(Visibility::SEALED);
        let texts = annotation_texts(&node);
        assert!(texts.contains(&"sealed".to_string()));
    }

    #[test]
    fn tree_node_repeated_and_sealed_shows_both() {
        let mut node = make_node("pkg", make_digest('a'), true, vec![]);
        node.visibility = Some(Visibility::SEALED);
        let texts = annotation_texts(&node);
        assert!(texts.contains(&"repeated".to_string()));
        assert!(texts.contains(&"sealed".to_string()));
    }

    #[test]
    fn tree_node_private_annotation() {
        let mut node = make_node("pkg", make_digest('a'), false, vec![]);
        node.visibility = Some(Visibility::PRIVATE);
        assert!(annotation_texts(&node).contains(&"private".to_string()));
    }

    #[test]
    fn tree_node_interface_annotation() {
        let mut node = make_node("pkg", make_digest('a'), false, vec![]);
        node.visibility = Some(Visibility::INTERFACE);
        assert!(annotation_texts(&node).contains(&"interface".to_string()));
    }

    #[test]
    fn tree_node_repeated_and_private_shows_both() {
        let mut node = make_node("pkg", make_digest('a'), true, vec![]);
        node.visibility = Some(Visibility::PRIVATE);
        let texts = annotation_texts(&node);
        assert!(texts.contains(&"repeated".to_string()));
        assert!(texts.contains(&"private".to_string()));
    }

    #[test]
    fn annotations_order_is_visibility_repeated_digest() {
        let node = make_node("pkg", make_digest('a'), true, vec![]);
        let texts = annotation_texts(&node);
        assert_eq!(texts.len(), 3);
        assert_eq!(texts[0], "public");
        assert_eq!(texts[1], "repeated");
        assert_eq!(texts[2], make_digest('a').to_string());
    }

    #[test]
    fn tree_node_repeated_suppresses_children() {
        let child = make_node("child", make_digest('b'), false, vec![]);
        let node = make_node("parent", make_digest('a'), true, vec![child]);
        assert!(node.children().is_empty(), "repeated node should return empty children");
    }

    #[test]
    fn leaf_node_has_empty_dependencies() {
        let node = make_node("ocx.sh/leaf", make_digest('a'), false, vec![]);
        assert!(node.dependencies.is_empty());
        assert!(!node.repeated);
    }

    #[test]
    fn tree_and_flat_rows_serialise_the_identity_triple() {
        let node = make_node("ocx.sh/cmake:3.28", make_digest('a'), false, vec![]);
        let tree = serde_json::to_value(&node).unwrap();
        assert_eq!(tree["identifier"], "ocx.sh/cmake:3.28");
        assert_eq!(
            tree["pinned_identifier"],
            format!("ocx.sh/cmake:3.28@{}", make_digest('a'))
        );
        assert_eq!(tree["digest"], make_digest('a').to_string());
        assert_eq!(tree["repeated"], false);
        assert_eq!(tree["visibility"], "public");
        assert!(tree["dependencies"].is_array());

        let flat = FlatDependency::new(node.pinned.clone(), Visibility::PUBLIC);
        let flat = serde_json::to_value(&flat).unwrap();
        assert_eq!(flat["identifier"], "ocx.sh/cmake:3.28");
        assert_eq!(flat["digest"], make_digest('a').to_string());
        assert!(flat.get("pinned").is_none() && flat.get("package").is_none());
    }

    #[test]
    fn trace_json_names_packages_without_digest_and_plain_keeps_them() {
        let digest = make_digest('b');
        let pinned = vec![
            make_identifier("a").clone_with_digest(make_digest('a')),
            make_identifier("b").clone_with_digest(digest.clone()),
        ];
        let trace = DependenciesTrace::new(vec![pinned]);
        let value = serde_json::to_value(&trace).unwrap();
        assert!(value.get("paths").is_none());
        assert_eq!(
            value["items"][0]["identifiers"],
            serde_json::json!(["ocx.sh/a", "ocx.sh/b"])
        );
        let steps = trace.items[0].plain_steps(&Theme::new(false));
        assert_eq!(
            steps,
            [format!("ocx.sh/a@{}", make_digest('a')), format!("ocx.sh/b@{digest}")]
        );
    }
}
