// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The wire types of the inspect report and the composed environment entry.

use std::{collections::BTreeMap, fmt};

use serde::{Serialize, ser::SerializeStruct};

use ocx_oci::{Digest, PinnedPackageRef, Platform};
use ocx_util::{opaque::OpaqueJson, size::ByteSize};

use crate::metadata::{Metadata, env::var::ModifierKind, visibility::Visibility};

/// The env and name rows the launch record shares: defined once in `ocx_launch`.
pub use ocx_launch::launch::{EnvVarAttribution, NameAttribution as BinaryAttribution};

/// Origin of a resolved environment variable entry, shown under `--show-patches`.
///
/// A package-native entry has no `source` object at all. A companion patch
/// overlay entry carries `{"type": "patch", "rule": "<glob>", "companion":
/// "<companion-id>"}`, exactly these three keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum EntrySource {
    /// Declared by the package itself.
    // Never constructed (a native entry's `source` stays `None`); kept so the taxonomy is total.
    Package,
    /// Contributed by a companion patch overlay.
    Patch {
        /// The descriptor rule glob that admitted the companion for the base.
        rule: String,
        /// The identifier of the companion that produced the entry.
        companion: String,
    },
}

impl fmt::Display for EntrySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntrySource::Package => write!(f, "package"),
            EntrySource::Patch { rule, companion } => write!(f, "{companion} (rule: {rule})"),
        }
    }
}

/// A single resolved environment variable entry, tagged with its modifier kind.
///
/// `source` is present only under `--show-patches`, and only for an entry that
/// came from a companion overlay. `separator` carries the fold separator of a
/// `list` entry, absent only when nothing in the composition declared one;
/// every other kind omits it.
#[derive(Serialize, schemars::JsonSchema)]
pub struct EnvEntry {
    /// The environment variable name.
    pub key: String,
    /// The resolved value this entry contributes.
    pub value: String,
    /// How the value combines with the variable's existing value.
    pub kind: ModifierKind,
    /// The separator a `list` entry folds with; absent on every other kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    /// The package that declared this row; absent for project `[env]` and `--env` rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Origin annotation under `--show-patches`: absent for a package-native
    /// entry, the patch provenance object for a companion overlay entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<EntrySource>,
}

/// One admitted integration contribution, attributed to the declaring
/// package.
///
/// `payload` is the interpolated payload, arbitrary JSON OCX does not
/// interpret. An absent `package` means "attribution unknown", never "no
/// payload". One row per (package, namespace) pair: an array longer than the
/// distinct-namespace count is the structural guarantee that nothing merged.
// `integration_key`, not `name`: an integration row is a keyed payload, not a `PATH` name claim
// (`adr_package_integrations.md`).
#[derive(Serialize, schemars::JsonSchema)]
pub struct IntegrationAttribution {
    /// The integration key the payload is keyed under.
    #[serde(rename = "integration_key")]
    pub namespace: String,
    /// The declaring package; absent when attribution is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The interpolated payload, emitted exactly as composed.
    pub payload: OpaqueJson,
}

/// Read-only view of a package, one `Body` variant per shape of reference and `--resolve`.
/// A shape that selected one artifact adds `pinned_identifier` and `digest`.
pub struct PackageInspect {
    pub name: String,
    pub identifier: ocx_oci::PackageRef,
    pub body: Body,
}

pub enum Body {
    /// Default mode over an image index: its platform children.
    Candidates {
        pinned: ocx_oci::PinnedPackageRef,
        candidates: Vec<CandidateOut>,
        /// The index's own annotations; empty when it has none.
        annotations: BTreeMap<String, String>,
    },
    /// A toolchain binding projected straight from `ocx.lock`, nothing resolved or fetched.
    /// No `pinned`: the lock never records the index digest, so there is no single artifact to name.
    Locked { candidates: Vec<CandidateOut> },
    /// Default mode over a single manifest: `{ …, metadata, layers }`.
    Manifest {
        pinned: ocx_oci::PinnedPackageRef,
        metadata: Metadata,
        layers: Vec<Layer>,
        /// The manifest's annotations; empty when it has none.
        annotations: BTreeMap<String, String>,
        closure: Option<ClosureOut>,
    },
    /// `--resolve`: `{ …, platform, metadata, layers, resolution }`.
    Resolved {
        pinned: ocx_oci::PinnedPackageRef,
        platform: ocx_oci::Platform,
        metadata: Metadata,
        layers: Vec<Layer>,
        /// The selected manifest's annotations; empty when it has none.
        annotations: BTreeMap<String, String>,
        resolution: Resolution,
        closure: Option<ClosureOut>,
    },
}

/// The dependency closure emitted with `--closure`. Everything nests under one
/// object: `deps` (the transitive dependencies in transitive-closure order),
/// `surface` (the interface + private projections), and interface-projection
/// `conflicts`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ClosureOut {
    /// Transitive dependencies in transitive-closure order (deps before
    /// dependents). The inspected root is NOT listed here — it is named by the
    /// top-level `identifier` and appears in each surface's attributions.
    pub deps: Vec<ClosureDepOut>,
    /// What would land on each axis if the root were installed.
    pub surface: SurfacesOut,
    /// Conditions on the interface projection that install would refuse.
    pub conflicts: ConflictsOut,
}

/// One transitive dependency in the `--closure` object, in transitive-closure order.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ClosureDepOut {
    /// Short display name — the repository's final path segment (e.g.
    /// `deps-mid`). The flat plain tree labels each dep by this.
    pub name: String,
    /// The node as the registry-qualified package reference, never digest-bearing.
    pub identifier: ocx_oci::PackageRef,
    /// The artifact the node resolved to. A closure node is a resolved artifact, so
    /// `identifier`, `pinned_identifier` and `digest` are always all present.
    pub pinned_identifier: PinnedPackageRef,
    /// The digest of `pinned_identifier`.
    pub digest: Digest,
    /// The visibility composed from the root down to this dependency.
    // Set on every dep: the root, whose axis is undefined, is excluded from `deps`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_visibility: Option<Visibility>,
    /// Tri-state, mirrors `Bundle.binaries`: key absent = undeclared,
    /// `Some(empty)` = publisher asserts zero interface executables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binaries: Option<Vec<String>>,
    /// The dep's declared entrypoint names.
    pub entrypoints: Vec<String>,
    /// The dep's own declared integration namespace keys, lexicographically
    /// ordered. Keys only — a closure node is not installed, so
    /// `${installPath}` has no value and an interpolated payload would be a
    /// half-truth. Always present, `[]` when the dep declares none: absent and
    /// empty are the same state here (unlike `binaries`' tri-state).
    pub integrations: Vec<String>,
    /// The dep's own declared dependency edges (as authored) — lets a consumer
    /// rebuild the DAG from the flat list.
    pub dependencies: Vec<ClosureEdgeOut>,
}

/// A declared dependency edge (as authored) of one closure dependency.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ClosureEdgeOut {
    /// The dependency, digest-pinned.
    #[serde(rename = "pinned_identifier")]
    pub identifier: PinnedPackageRef,
    /// The visibility the edge declares.
    pub visibility: Visibility,
    /// The dependency's name as the edge declares it.
    pub name: String,
}

/// The two symmetric surface projections of a closure — "what binaries /
/// entrypoints / env keys would land, and on which axis, if this were
/// installed", without installing.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SurfacesOut {
    /// Consumer-facing: what reaches someone installing the root.
    pub interface: SurfaceOut,
    /// Internal: what is visible on the package's own private axis. Public
    /// entries appear in both surfaces (public crosses both axes).
    pub private: SurfaceOut,
}

/// One projected surface — binaries/entrypoints/env/integrations admitted on
/// a single axis.
#[derive(Serialize, schemars::JsonSchema)]
pub struct SurfaceOut {
    /// Admitted `binaries` claims on this axis, attributed to their packages.
    pub binaries: Vec<BinaryAttribution>,
    /// Admitted `entrypoints` claims on this axis, attributed to their packages.
    pub entrypoints: Vec<BinaryAttribution>,
    /// Env keys each admitted node exposes on this axis, attributed to the
    /// declaring package (`package`), with the author's value text (`value`),
    /// `${installPath}`-style keys unexpanded: they are only concrete after install.
    pub env: Vec<EnvVarAttribution>,
    /// Integration namespace keys each admitted node declares, attributed to
    /// the declaring package. Payload-free — a closure node is not installed,
    /// so `${installPath}` has no value and the payload would be a half-truth,
    /// the same reason `env` omits values.
    pub integrations: Vec<NamespaceAttribution>,
    /// `false` iff any admitted node has undeclared `binaries`
    /// ("couldn't determine \u{2260} determined zero"). Entrypoints have no
    /// such flag — the entrypoint map keys are always authoritative.
    pub binaries_complete: bool,
}

// `integration_key` matches the flat `ocx env` envelope's key: one concept, one spelling (`adr_package_integrations.md`).
/// One integration namespace a closure node declares, attributed to the
/// declaring package.
///
/// No `value`: the closure envelope is payload-free — a closure node is not
/// installed, so `${installPath}` has no value.
#[derive(Serialize, schemars::JsonSchema)]
pub struct NamespaceAttribution {
    /// The integration key.
    #[serde(rename = "integration_key")]
    pub namespace: String,
    /// The declaring package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// Install/compose-gate conditions detected over the interface projection.
/// Both arrays always present; empty means the surface is
/// realizable. Inspect stays a view, not a gate — exit 0 either way.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ConflictsOut {
    /// Entrypoint names claimed by more than one package.
    pub entrypoints: Vec<EntrypointConflictOut>,
    /// Repositories resolved to more than one digest.
    pub repositories: Vec<RepositoryConflictOut>,
}

/// Two or more interface-admitted closure nodes declare the same entrypoint
/// name.
#[derive(Serialize, schemars::JsonSchema)]
pub struct EntrypointConflictOut {
    /// The contested entrypoint name.
    pub name: String,
    /// Every package claiming it.
    pub packages: Vec<String>,
}

/// One repository resolved to two or more distinct digests on the interface
/// projection.
#[derive(Serialize, schemars::JsonSchema)]
pub struct RepositoryConflictOut {
    /// The contested repository.
    pub repository: String,
    /// Every digest it resolved to.
    pub digests: Vec<Digest>,
}

/// One platform child of an image index, or one locked platform leaf.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CandidateOut {
    /// The candidate manifest's digest.
    pub digest: Digest,
    /// This candidate as a pullable reference — the entry's identifier with
    /// this child's digest attached. A candidate carries no `identifier`: it is a child of the
    /// entry that has one. Its digest is the shared `digest` key.
    #[serde(rename = "pinned_identifier")]
    pub pinned: PinnedPackageRef,
    /// The platform the candidate serves.
    pub platform: Platform,
    /// Absent for a lock-projected candidate: `ocx.lock` records the leaf
    /// digest per platform, not the descriptor that pointed at it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The candidate manifest's size; absent for a lock-projected candidate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

/// The OCI resolution chain for the selected platform. Carries only the walk
/// (`index` → `manifest` → `config`); the platform-selected manifest's layers
/// are rendered alongside the metadata, not inside the chain.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Resolution {
    /// The resolved artifact, digest-pinned.
    #[serde(rename = "pinned_identifier")]
    pub pinned: PinnedPackageRef,
    /// The blobs walked, in order: index when there is one, manifest, config.
    pub chain: Vec<ChainOut>,
}

/// One blob in the resolution chain. Same descriptor surface as a layer
/// (digest, media type, size) plus the OCI `role` so a consumer can tell
/// the index from the manifest from the config without decoding digests.
#[derive(Serialize, schemars::JsonSchema)]
pub struct ChainOut {
    /// The blob's digest.
    pub digest: Digest,
    /// What the blob is in the walk: `image_index`, `manifest` or `config`.
    pub role: String,
    /// The blob's media type.
    pub media_type: String,
    /// The blob's size; absent when it is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

/// A single layer descriptor from the inspected manifest (default mode) or the
/// platform-selected manifest (`--resolve`).
#[derive(Serialize, schemars::JsonSchema)]
pub struct Layer {
    /// The layer's digest.
    pub digest: Digest,
    /// The layer's media type.
    pub media_type: String,
    /// The layer's size; absent when the descriptor records a negative one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<ByteSize>,
}

impl PackageInspect {
    /// The single artifact this entry pinned, digest attached so a consumer never splices one;
    /// `None` for a lock projection, which selects nothing.
    pub fn pinned_identifier(&self) -> Option<&PinnedPackageRef> {
        match &self.body {
            Body::Candidates { pinned, .. } | Body::Manifest { pinned, .. } | Body::Resolved { pinned, .. } => {
                Some(pinned)
            }
            Body::Locked { .. } => None,
        }
    }

    /// The identifier the plain tree roots at: the pinned one, else the declared one. A lock
    /// projection roots at the declared identifier, or the tree drops the `:tag` the lock does not store.
    pub fn root_identifier(&self) -> &ocx_oci::PackageRef {
        self.pinned_identifier()
            .map_or(&self.identifier, PinnedPackageRef::as_identifier)
    }
}

impl Serialize for PackageInspect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Keep `len` in step with the fields written below, per body shape.
        let pinned = self.pinned_identifier();
        let identity = match pinned {
            Some(pinned) => ocx_oci::PackageIdentity::at_digest(self.identifier.clone(), pinned.digest()),
            None => ocx_oci::PackageIdentity::unpinned(self.identifier.clone()),
        };
        let len = 1
            + identity.field_count()
            + match &self.body {
                Body::Locked { .. } => 1,
                Body::Candidates { annotations, .. } => 1 + usize::from(!annotations.is_empty()),
                Body::Manifest {
                    annotations, closure, ..
                } => 2 + usize::from(!annotations.is_empty()) + usize::from(closure.is_some()),
                Body::Resolved {
                    annotations, closure, ..
                } => 4 + usize::from(!annotations.is_empty()) + usize::from(closure.is_some()),
            };
        let mut s = serializer.serialize_struct("PackageInspect", len)?;
        s.serialize_field("name", &self.name)?;
        identity.serialize_fields(&mut s)?;
        match &self.body {
            Body::Locked { candidates } => s.serialize_field("candidates", candidates)?,
            Body::Candidates {
                candidates,
                annotations,
                ..
            } => {
                s.serialize_field("candidates", candidates)?;
                if !annotations.is_empty() {
                    s.serialize_field("annotations", annotations)?;
                }
            }
            Body::Manifest {
                metadata,
                layers,
                annotations,
                closure,
                ..
            } => {
                s.serialize_field("metadata", metadata)?;
                s.serialize_field("layers", layers)?;
                if !annotations.is_empty() {
                    s.serialize_field("annotations", annotations)?;
                }
                if let Some(closure) = closure {
                    s.serialize_field("closure", closure)?;
                }
            }
            Body::Resolved {
                platform,
                metadata,
                layers,
                annotations,
                resolution,
                closure,
                ..
            } => {
                s.serialize_field("platform", platform)?;
                s.serialize_field("metadata", metadata)?;
                s.serialize_field("layers", layers)?;
                if !annotations.is_empty() {
                    s.serialize_field("annotations", annotations)?;
                }
                s.serialize_field("resolution", resolution)?;
                if let Some(closure) = closure {
                    s.serialize_field("closure", closure)?;
                }
            }
        }
        s.end()
    }
}

/// The report both inspect commands emit: `ocx package inspect` over identifiers, `ocx inspect` over `ocx.toml`.
pub struct InspectReport {
    /// Present only when the run selected a platform, so `-p` stays inert in default mode.
    pub platform: Option<Platform>,
    /// An array, not keyed by request: entry order is meaningful and JSON key order is not.
    pub packages: Vec<PackageInspect>,
    /// The composed project-tier environment in application order, empty when nothing applies.
    /// Package-declared env sits per entry in `closure.surface.env`: its templates are concrete only
    /// after install.
    pub env: Vec<EnvEntry>,
}

impl InspectReport {
    /// `platform` is `Some` only when the run selected one, or the report names a platform nothing resolved against.
    pub fn new(platform: Option<&ocx_oci::Platform>, packages: Vec<PackageInspect>, env: Vec<EnvEntry>) -> Self {
        Self {
            platform: platform.cloned(),
            packages,
            env,
        }
    }

    /// Whether the closure walk found any interface-projection conflict; true drives a non-zero exit,
    /// since install would reject the set.
    pub fn has_conflicts(&self) -> bool {
        self.packages.iter().any(|package| {
            let closure = match &package.body {
                Body::Candidates { .. } | Body::Locked { .. } => None,
                Body::Manifest { closure, .. } | Body::Resolved { closure, .. } => closure.as_ref(),
            };
            closure.is_some_and(|closure| {
                !closure.conflicts.entrypoints.is_empty() || !closure.conflicts.repositories.is_empty()
            })
        })
    }
}

impl Serialize for InspectReport {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("InspectReport", 2 + usize::from(self.platform.is_some()))?;
        if let Some(platform) = &self.platform {
            s.serialize_field("platform", platform)?;
        }
        s.serialize_field("packages", &self.packages)?;
        s.serialize_field("env", &self.env)?;
        s.end()
    }
}

/// A `$ref` or inline schema with a description beside it.
fn described(mut schema: schemars::Schema, description: &str) -> schemars::Schema {
    schema.insert("description".to_owned(), description.into());
    schema
}

// Hand-written: both `Serialize` impls build their field list at run time.
impl schemars::JsonSchema for InspectReport {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "InspectReport".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "description": "The report `ocx inspect` and `ocx package inspect` emit.",
            "properties": {
                "platform": described(
                    generator.subschema_for::<Platform>(),
                    "The platform the run selected; absent when it selected none.",
                ),
                "packages": described(
                    generator.subschema_for::<Vec<PackageInspect>>(),
                    "One entry per inspected package, in request order.",
                ),
                "env": described(
                    generator.subschema_for::<Vec<EnvEntry>>(),
                    "The composed project-tier environment in application order; empty when nothing applies.",
                ),
            },
            "required": ["packages", "env"],
        })
    }
}

impl schemars::JsonSchema for PackageInspect {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PackageInspect".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let mut schema = schemars::json_schema!({
            "type": "object",
            "description": "One inspected package. `pinned_identifier` and `digest` appear together, \
        only when the entry pinned one artifact. The other keys come from one shape: `candidates` (an image \
        index or an `ocx.lock` binding), `metadata` + `layers` (a manifest), or `platform` + `metadata` + \
        `layers` + `resolution` (a resolved package); `closure` joins the last two under `--closure`.",
            "properties": {
                "name": {"type": "string", "description": "The package as the caller addressed it."},
                "candidates": described(
                    generator.subschema_for::<Vec<CandidateOut>>(),
                    "The platform children of an image index, or the platforms an `ocx.lock` binding pins.",
                ),
                "platform": described(
                    generator.subschema_for::<Platform>(),
                    "The platform `--resolve` selected.",
                ),
                "metadata": described(generator.subschema_for::<Metadata>(), "The package metadata."),
                "layers": described(
                    generator.subschema_for::<Vec<Layer>>(),
                    "The selected manifest's layers, in order.",
                ),
                "annotations": {
                    "type": "object",
                    "description": "The OCI annotations of the inspected manifest or image index; omitted when it has none.",
                    "additionalProperties": {"type": "string"},
                },
                "resolution": described(
                    generator.subschema_for::<Resolution>(),
                    "The resolution walk `--resolve` took.",
                ),
                "closure": described(
                    generator.subschema_for::<ClosureOut>(),
                    "The dependency closure `--closure` computed.",
                ),
            },
            "required": ["name", "identifier"],
        });
        // The identity keys come from the type every report row shares.
        if let Some(properties) = schema.get_mut("properties").and_then(serde_json::Value::as_object_mut) {
            properties.extend(ocx_oci::PackageIdentity::schema_properties(generator));
        }
        schema
    }
}
