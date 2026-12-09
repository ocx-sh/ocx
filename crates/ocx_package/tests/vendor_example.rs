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
use ocx_oci::{PinnedPackageRef, Platform};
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

fn example() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("vendor")
        .join("example.json");
    std::fs::read_to_string(path).expect("example.json is readable")
}
const DIGEST: &str = "sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";
const LAYER_DIGEST: &str = "sha256:9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b9c8b7a6f5e4d3c2b";

fn pinned() -> PinnedPackageRef {
    serde_json::from_value(format!("ocx.sh/kitware/cmake:3.31.6@{DIGEST}").into()).expect("pinned identifier parses")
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

fn manifest() -> VendorManifest {
    let platform: Platform = "linux/amd64".parse().expect("platform parses");
    let metadata: Metadata =
        serde_json::from_value(serde_json::json!({"type": "bundle", "version": 1})).expect("metadata parses");
    let package = PackageInspect {
        name: "cmake".to_owned(),
        identifier: pinned().as_identifier().clone(),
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
            packages: vec![VendorPackage {
                identifier: pinned().to_string(),
                package_dir: "p/1f2e3d4c5b6a7988".to_owned(),
                content_dir: "p/1f2e3d4c5b6a7988/c".to_owned(),
                entrypoints_dir: Some("p/1f2e3d4c5b6a7988/e".to_owned()),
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
            }],
            launchers: vec![
                VendorLauncher {
                    name: "cmake".to_owned(),
                    launcher_path: "l/cmake".to_owned(),
                    record_path: "l/cmake.launch".to_owned(),
                },
                VendorLauncher {
                    name: "cmake-gui".to_owned(),
                    launcher_path: "l/cmake-gui".to_owned(),
                    record_path: "l/cmake-gui.launch".to_owned(),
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
        value["vendor"]["packages"][0]["hardlinks"][0]["paths"]
            .as_array()
            .is_some_and(|p| p.len() == 2)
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
