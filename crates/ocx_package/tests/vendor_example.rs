// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `src/vendor/example.json` is the serialization of a realistic full-run `VendorManifest`.
//!
//! The report types have no `Deserialize`, so the check builds the manifest and compares its serialization with the
//! committed example byte for byte.

use ocx_launch::{
    ApplyKind,
    launch::{EnvVarAttribution, NameAttribution},
};
use ocx_oci::{PinnedIdentity, PinnedPackageRef, Platform};
use ocx_package::{
    metadata::Metadata,
    report::{
        Body, ClosureOut, ConflictsOut, EnvEntry, InspectReport, Layer, PackageInspect, Resolution, SurfaceOut,
        SurfacesOut,
    },
    vendor::{
        HardlinkGroup, LinkMode, LinkModes, SCHEMA_VERSION, SymlinkEntry, VendorLauncher, VendorManifest,
        VendorPackage, VendorTree,
    },
};
use ocx_util::fs::path::RelativePath;

fn example() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("vendor")
        .join("example.json");
    std::fs::read_to_string(path).expect("example.json is readable")
}
const DIGEST: &str = "sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";
const PATCH_DIGEST: &str = "sha256:a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718a1b2c3d4e5f60718";
const LAYER_DIGEST: &str = "sha256:9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b";

fn pinned() -> PinnedPackageRef {
    serde_json::from_value(format!("ocx.sh/kitware/cmake:3.31.6@{DIGEST}").into()).expect("pinned identifier parses")
}

fn companion() -> PinnedPackageRef {
    serde_json::from_value(format!("ocx.sh/acme/cmake-site-patch:1@{PATCH_DIGEST}").into())
        .expect("companion identifier parses")
}

fn attribution(name: &str) -> NameAttribution {
    NameAttribution {
        name: name.to_owned(),
        package: Some(DIGEST.to_owned()),
    }
}

fn surface(with_env: bool) -> SurfaceOut {
    SurfaceOut {
        binaries: vec![attribution("cmake"), attribution("ctest")],
        entrypoints: vec![attribution("cmake-gui")],
        env: if with_env {
            vec![EnvVarAttribution {
                key: "CMAKE_ROOT".to_owned(),
                kind: ApplyKind::Constant,
                separator: None,
                package: Some(DIGEST.to_owned()),
                value: Some("${installPath}/share/cmake-3.31".to_owned()),
            }]
        } else {
            Vec::new()
        },
        integrations: Vec::new(),
        binaries_complete: true,
    }
}

fn relative(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("relative path parses")
}

fn manifest() -> VendorManifest {
    let platform: Platform = "linux/amd64".parse().expect("platform parses");
    let metadata: Metadata =
        serde_json::from_value(serde_json::json!({"type": "bundle", "version": 1})).expect("metadata parses");
    let package = PackageInspect {
        name: "cmake".to_owned(),
        identifier: pinned().as_identifier().without_digest(),
        body: Body::Resolved {
            pinned: pinned(),
            platform: platform.clone(),
            metadata,
            layers: vec![Layer {
                digest: LAYER_DIGEST.try_into().expect("digest parses"),
                media_type: "application/vnd.oci.image.layer.v1.tar+xz".to_owned(),
                size: None,
            }],
            annotations: Default::default(),
            resolution: Resolution {
                pinned: pinned(),
                chain: Vec::new(),
            },
            closure: Some(ClosureOut {
                deps: Vec::new(),
                surface: SurfacesOut {
                    interface: surface(true),
                    private: surface(false),
                },
                conflicts: ConflictsOut {
                    entrypoints: Vec::new(),
                    repositories: Vec::new(),
                },
            }),
        },
    };
    VendorManifest {
        schema_version: SCHEMA_VERSION,
        report: InspectReport {
            platform: Some(platform),
            packages: vec![package],
            env: vec![EnvEntry {
                key: "CMAKE_ROOT".to_owned(),
                value: "p/1f2e3d4c5b6a7988/c/share/cmake-3.31".to_owned(),
                kind: ocx_package::metadata::env::var::ModifierKind::Constant,
                separator: None,
                package: None,
                source: None,
            }],
        },
        vendor: Some(VendorTree {
            link_mode: LinkModes {
                symlink: LinkMode::Keep,
                hardlink: LinkMode::Keep,
            },
            packages: vec![
                VendorPackage {
                    identity: PinnedIdentity::from_pinned(&pinned()),
                    package_dir: relative("p/1f2e3d4c5b6a7988"),
                    content_dir: relative("p/1f2e3d4c5b6a7988/c"),
                    entrypoints_dir: Some(relative("p/1f2e3d4c5b6a7988/e")),
                    symlinks: vec![SymlinkEntry {
                        path: "p/1f2e3d4c5b6a7988/c/bin/cmake3".to_owned(),
                        target: "cmake".to_owned(),
                    }],
                    hardlinks: vec![HardlinkGroup {
                        paths: vec![
                            "p/1f2e3d4c5b6a7988/c/bin/cmake".to_owned(),
                            "p/1f2e3d4c5b6a7988/c/bin/ctest".to_owned(),
                        ],
                    }],
                    patches: vec![PinnedIdentity::from_pinned(&companion())],
                },
                VendorPackage {
                    identity: PinnedIdentity::from_pinned(&companion()),
                    package_dir: relative("p/a1b2c3d4e5f60718"),
                    content_dir: relative("p/a1b2c3d4e5f60718/c"),
                    entrypoints_dir: None,
                    symlinks: Vec::new(),
                    hardlinks: Vec::new(),
                    patches: Vec::new(),
                },
            ],
            launchers: vec![
                VendorLauncher {
                    name: "cmake".to_owned(),
                    launcher_path: relative("l/cmake"),
                    record_path: relative("l/cmake.launch"),
                },
                VendorLauncher {
                    name: "cmake-gui".to_owned(),
                    launcher_path: relative("l/cmake-gui"),
                    record_path: relative("l/cmake-gui.launch"),
                },
            ],
        }),
    }
}

/// The example document is exactly what the manifest type writes.
#[test]
fn example_json_is_the_serialization_of_a_full_run_manifest() {
    let mut actual = serde_json::to_string_pretty(&manifest()).expect("manifest serializes");
    actual.push('\n');
    assert_eq!(actual, example());
}

/// The example carries the new shape and none of the retired keys.
#[test]
fn example_json_has_vendor_object_and_no_retired_keys() {
    let value: serde_json::Value = serde_json::from_str(&example()).expect("example is JSON");
    assert_eq!(value["schema_version"], 1);
    assert!(
        value["vendor"]["packages"][0]["hardlinks"][0]["files"]
            .as_array()
            .is_some_and(|p| p.len() == 2)
    );
    assert_eq!(value["vendor"]["packages"][0]["symlinks"][0]["link_target"], "cmake");
    assert!(value["vendor"]["link_modes"].is_object());
    let patched = &value["vendor"]["packages"][0]["patches"][0];
    assert!(
        patched["identifier"].is_string() && patched["pinned_identifier"].is_string() && patched["digest"].is_string()
    );
    assert_eq!(
        patched["pinned_identifier"],
        value["vendor"]["packages"][1]["pinned_identifier"]
    );
    assert!(
        value["vendor"]["packages"][1].get("patches").is_none(),
        "an empty patches list is omitted"
    );
    assert_eq!(
        value["packages"].as_array().map(Vec::len),
        Some(1),
        "companions are not report rows"
    );
    let package = &value["vendor"]["packages"][0];
    assert!(
        package["identifier"].is_string() && package["pinned_identifier"].is_string() && package["digest"].is_string()
    );
    for row in [&value["packages"][0], package] {
        let identifier = row["identifier"].as_str().expect("identifier is a string");
        assert!(!identifier.contains('@'), "identifier carries a digest: {identifier}");
        assert_eq!(
            row["pinned_identifier"],
            format!("{identifier}@{}", row["digest"].as_str().expect("digest is a string"))
        );
    }
    assert!(
        value["vendor"].get("link_mode").is_none(),
        "retired key `link_mode` still present"
    );
    assert!(
        package["hardlinks"][0].get("paths").is_none(),
        "retired key `paths` still present"
    );
    assert!(
        package["symlinks"][0].get("target").is_none(),
        "retired key `target` still present"
    );
    for retired in [
        "tools",
        "environments",
        "selections",
        "dir_token",
        "content",
        "vendor_id",
        "available_platforms",
    ] {
        assert!(value.get(retired).is_none(), "retired key `{retired}` still present");
    }
}
