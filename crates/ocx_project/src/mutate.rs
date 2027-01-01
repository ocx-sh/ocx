// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Mutating writes to the project's files, each published whole by atomic
//! rename under the scoped mutation lock. Helpers take the resolved config
//! path (`ocx.toml` or a `--project` name); the lock is keyed by it.

use std::path::{Path, PathBuf};

use crate::Error;
use crate::error::{ProjectError, ProjectErrorKind};
use crate::mutation::ManifestSnapshot;
use crate::project_lock::acquire_project_lock_for_file;
use ocx_oci::PackageRef;

/// Publish `bytes` as the whole of `path` by atomic rename. Blocking; async
/// code uses [`publish_by_rename_async`].
/// Rename, so unlocked readers never see a spliced document; not
/// `write_private_file_atomic`, whose `0o600` is wrong for a committed file.
/// A symlink at `path` is written through and kept; mode and owner carry over.
pub(crate) fn publish_by_rename(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent).map_err(|e| ProjectError::new(parent.to_path_buf(), ProjectErrorKind::Io(e)))?;

    ocx_util::fs::replace_user_file(path, bytes, ocx_util::fs::NewFileMode::UmaskDefault)
        .map_err(|e| ProjectError::new(path.to_path_buf(), ProjectErrorKind::Io(e)))?;
    Ok(())
}

/// [`publish_by_rename`] on the blocking pool.
pub(crate) async fn publish_by_rename_async(path: &Path, bytes: Vec<u8>) -> Result<(), Error> {
    let target = path.to_path_buf();
    let error_path = path.to_path_buf();
    match tokio::task::spawn_blocking(move || publish_by_rename(&target, &bytes)).await {
        Ok(result) => result,
        Err(join) => Err(Error::from(ProjectError::new(
            error_path,
            ProjectErrorKind::Io(std::io::Error::other(format!(
                "project file publish task panicked: {join}"
            ))),
        ))),
    }
}

// ── read-modify-write helpers ─────────────────────────────────────────────

/// The binding key for an identifier: its repository basename
/// (`ghcr.io/acme/cmake` → `cmake`).
pub fn binding_key(identifier: &PackageRef) -> String {
    identifier
        .repository()
        .rsplit('/')
        .next()
        .unwrap_or_else(|| identifier.repository())
        .to_owned()
}

/// Validate the `[tools]` key `ocx add` writes, typed or derived, with the
/// reader's grammar, so the user gets its diagnosis, not a late `ManifestEditDiverged`.
///
/// # Errors
///
/// [`ProjectErrorKind::InvalidToolchainNameCharset`].
fn validate_tool_key(key: &str, group: Option<&str>, path: &Path) -> Result<(), Error> {
    let scope = match group {
        None => "tools".to_owned(),
        Some(group_name) => format!("group.{group_name}.tools"),
    };
    super::config::validate_toolchain_name(&scope, key, path)
}

/// Validate a `--group` name: the reserved `default`/`all` (ASCII
/// case-folded), then the reader's charset and length.
/// # Errors
///
/// [`ProjectErrorKind::InvalidGroupName`], exit 64: a charset refusal is
/// re-attributed from the reader's `ConfigError` (78), since the user typed it.
fn validate_group_name(name: &str, path: &Path) -> Result<(), Error> {
    if name.eq_ignore_ascii_case(super::internal::DEFAULT_GROUP)
        || name.eq_ignore_ascii_case(super::internal::ALL_GROUP)
    {
        return Err(invalid_group_name(name, path));
    }
    super::config::validate_toolchain_name("group", name, path).map_err(|error| match &error {
        // The charset diagnosis is dropped: the right exit code beats a precise sentence.
        Error::Project(project_error)
            if matches!(project_error.kind, ProjectErrorKind::InvalidToolchainNameCharset { .. }) =>
        {
            invalid_group_name(name, path)
        }
        _ => error,
    })
}

/// [`ProjectErrorKind::InvalidGroupName`] for `name`, attached to `path`.
fn invalid_group_name(name: &str, path: &Path) -> Error {
    Error::from(ProjectError::new(
        path.to_path_buf(),
        ProjectErrorKind::InvalidGroupName { name: name.to_owned() },
    ))
}

// ── public API ────────────────────────────────────────────────────────────

/// Read the config at `config_path` into a [`ManifestSnapshot`], taking no
/// lock: writers hold [`crate::acquire_project_lock_for_file`] across this read
/// and the publish. An absent file reads as an empty document.
///
/// # Errors
///
/// - [`ProjectErrorKind::FileTooLarge`] — over `FILE_SIZE_LIMIT_BYTES`.
/// - [`ProjectErrorKind::Io`] — unreadable, not a regular file, or not UTF-8.
/// - [`ProjectErrorKind::TomlParse`] — the text is not a project config.
pub async fn read_manifest_snapshot(config_path: &Path) -> Result<ManifestSnapshot, Error> {
    let bytes = match crate::internal::read_capped(config_path).await {
        Ok(bytes) => bytes,
        Err(Error::Project(pe)) if matches!(&pe.kind, ProjectErrorKind::Io(io) if io.kind() == std::io::ErrorKind::NotFound) => {
            Vec::new()
        }
        Err(error) => return Err(error),
    };

    let config = crate::config::ProjectConfig::from_toml_bytes_with_path(&bytes, config_path.to_path_buf())?;
    // The parse above already established the bytes are UTF-8.
    let text = String::from_utf8(bytes).map_err(|e| {
        Error::from(ProjectError::new(
            config_path.to_path_buf(),
            ProjectErrorKind::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        ))
    })?;
    Ok(ManifestSnapshot { config, text })
}

/// Apply an `add` binding to `config` in memory, returning the key; no I/O,
/// `path` is error context. `name` is the explicit key, else [`binding_key`].
///
/// # Errors
///
/// - [`ProjectErrorKind::InvalidGroupName`] — `group` is a reserved selector.
/// - [`ProjectErrorKind::InvalidToolchainNameCharset`] — `group` or the key,
///   typed or derived, is not a name the reader accepts.
/// - [`ProjectErrorKind::BindingAlreadyExists`] — the key is taken in the target
///   group, whatever its identifier; the command decides which re-adds are no-ops.
pub fn add_binding_in_memory(
    config: &mut crate::config::ProjectConfig,
    path: &Path,
    identifier: &PackageRef,
    name: Option<&str>,
    group: Option<&str>,
) -> Result<String, Error> {
    if let Some(group_name) = group {
        validate_group_name(group_name, path)?;
    }

    // Validated whether typed or derived, or a bad derived key fails late at
    // the write with a diagnosis naming neither key nor rule.
    let key = name.map_or_else(|| binding_key(identifier), str::to_owned);
    validate_tool_key(&key, group, path)?;

    // Scoped to the target group; the occupant is read so the refusal names it.
    match group {
        None => {
            if let Some(existing) = config.tools.get(&key) {
                return Err(Error::from(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::BindingAlreadyExists {
                        group: "default".to_owned(),
                        name: key,
                        existing: Box::new(existing.clone()),
                        requested: Box::new(identifier.clone()),
                    },
                )));
            }
            config.tools.insert(key.clone(), identifier.clone());
        }
        Some(group_name) => {
            if let Some(existing) = config.groups.get(group_name).and_then(|g| g.tools.get(&key)) {
                return Err(Error::from(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::BindingAlreadyExists {
                        group: group_name.to_owned(),
                        name: key,
                        existing: Box::new(existing.clone()),
                        requested: Box::new(identifier.clone()),
                    },
                )));
            }
            config
                .groups
                .entry(group_name.to_owned())
                .or_default()
                .tools
                .insert(key.clone(), identifier.clone());
        }
    }

    sync_inherited(config);
    // The mutation stales any cached declaration hash.
    config.invalidate_declaration_hash_cache();
    Ok(key)
}

/// Re-point every `{ from = "default" }` group binding at its `[tools]` entry; one whose
/// source is gone keeps its last identifier and list as a literal.
fn sync_inherited(config: &mut crate::config::ProjectConfig) {
    let defaults = &config.tools;
    for group in config.groups.values_mut() {
        let tools = &mut group.tools;
        let platforms = &mut group.platforms;
        group.inherited.retain(|name| match defaults.get(name) {
            Some(source) => {
                tools.insert(name.clone(), source.clone());
                match config.platforms.get(name) {
                    Some(list) => platforms.insert(name.clone(), list.clone()),
                    None => platforms.remove(name),
                };
                true
            }
            None => false,
        });
    }
}

/// Apply a `remove` binding to `config` in memory; no I/O. `name` is the key
/// verbatim: deriving it would make an explicit-alias binding unremovable by its own name.
///
/// # Errors
///
/// - [`ProjectErrorKind::BindingNotFound`] — not in the targeted group (or any,
///   when `group` is `None`).
/// - [`ProjectErrorKind::BindingAmbiguous`] — `group` is `None` and several groups hold it.
pub fn remove_binding_in_memory(
    config: &mut crate::config::ProjectConfig,
    path: &Path,
    name: &str,
    group: Option<&str>,
) -> Result<(), Error> {
    let key = name.to_owned();

    match group {
        Some("default") => {
            if config.tools.remove(&key).is_none() {
                return Err(Error::from(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::BindingNotFound { name: key },
                )));
            }
        }
        Some(group_name) => {
            let group = config.groups.get_mut(group_name).filter(|g| g.tools.contains_key(&key));
            if let Some(g) = group {
                g.tools.remove(&key);
                g.inherited.remove(&key);
            } else {
                return Err(Error::from(ProjectError::new(
                    path.to_path_buf(),
                    ProjectErrorKind::BindingNotFound { name: key },
                )));
            }
        }
        None => {
            let mut hits: Vec<String> = Vec::new();
            if config.tools.contains_key(&key) {
                hits.push("default".to_owned());
            }
            for group_name in config.groups.keys() {
                if config.groups[group_name].tools.contains_key(&key) {
                    hits.push(group_name.clone());
                }
            }
            hits.sort();

            match hits.len() {
                0 => {
                    return Err(Error::from(ProjectError::new(
                        path.to_path_buf(),
                        ProjectErrorKind::BindingNotFound { name: key },
                    )));
                }
                1 => {
                    let target = &hits[0];
                    if target == "default" {
                        config.tools.remove(&key);
                    } else {
                        let group = config.groups.get_mut(target).expect("group must exist — just found it");
                        group.tools.remove(&key);
                        group.inherited.remove(&key);
                    }
                }
                _ => {
                    return Err(Error::from(ProjectError::new(
                        path.to_path_buf(),
                        ProjectErrorKind::BindingAmbiguous {
                            name: key,
                            groups: hits,
                        },
                    )));
                }
            }
        }
    }

    config.platforms.retain(|name, _| config.tools.contains_key(name));
    for group in config.groups.values_mut() {
        group.platforms.retain(|name, _| group.tools.contains_key(name));
    }
    sync_inherited(config);
    // Any successful path mutated `config`: drop the cached hash.
    config.invalidate_declaration_hash_cache();
    Ok(())
}

/// Point the `name` binding of `group` ([`crate::DEFAULT_GROUP`] for `[tools]`) at `tag`, keeping
/// its registry and repository, and return the retagged identifier; no I/O, `path` is error
/// context. A digest on the old identifier is dropped with the tag it pinned.
///
/// # Errors
///
/// [`ProjectErrorKind::BindingNotFound`] — `group` holds no `name` binding.
pub fn retag_binding_in_memory(
    config: &mut crate::config::ProjectConfig,
    path: &Path,
    name: &str,
    group: &str,
    tag: &str,
) -> Result<PackageRef, Error> {
    // A `{ from = "default" }` binding follows `[tools]`: retag the source, never
    // turn the reference into a literal.
    let inherited = config
        .groups
        .get(group)
        .is_some_and(|body| body.inherited.contains(name));
    let table = if group == super::internal::DEFAULT_GROUP || inherited {
        Some(&mut config.tools)
    } else {
        config.groups.get_mut(group).map(|body| &mut body.tools)
    };
    let Some(binding) = table.and_then(|tools| tools.get_mut(name)) else {
        return Err(Error::from(ProjectError::new(
            path.to_path_buf(),
            ProjectErrorKind::BindingNotFound { name: name.to_owned() },
        )));
    };
    *binding = binding.clone_with_tag(tag);
    let retagged = binding.clone();
    sync_inherited(config);

    config.invalidate_declaration_hash_cache();
    Ok(retagged)
}

/// Create a minimal config (schema directive plus empty `[tools]`) at
/// `config_path` and return the path; fails if one exists.
///
/// # Errors
///
/// - [`ProjectErrorKind::ConfigAlreadyExists`] — anything is at the path, a
///   dangling symlink included.
/// - [`ProjectErrorKind::Io`] — the path could not be written.
pub fn init_project(config_path: &Path) -> Result<PathBuf, Error> {
    // SAFETY: `symlink_metadata`, not `exists()`, which is `false` for a dangling
    // symlink, so a planted link would be written through.
    if config_path.symlink_metadata().is_ok() {
        return Err(Error::from(ProjectError::new(
            config_path.to_path_buf(),
            ProjectErrorKind::ConfigAlreadyExists {
                path: config_path.to_path_buf(),
            },
        )));
    }

    // No `registry` hint: `ocx.toml` has no such key, and `deny_unknown_fields`
    // rejects it once uncommented.
    let content = "\
#:schema https://ocx.sh/schemas/project/v1.json
# OCX project toolchain — managed by `ocx add` / `ocx remove`

[tools]
";

    publish_by_rename(config_path, content.as_bytes())?;
    Ok(config_path.to_path_buf())
}

/// [`init_project`] for `<project_root>/ocx.toml`, with its errors.
pub fn init_project_at_default(project_root: &Path) -> Result<PathBuf, Error> {
    init_project(&project_root.join("ocx.toml"))
}

/// Persist the top-level `activate` key, the writer behind `ocx self setup
/// --toolchain-activate`. An absent file is created with only this key, never
/// the `[tools]` template. Rendered like a guard commit: a second `toml_edit`
/// site would drop the comments `ocx add` keeps.
///
/// # Errors
///
/// [`ProjectErrorKind::Io`], [`ProjectErrorKind::FileTooLarge`],
/// [`ProjectErrorKind::TomlParse`], [`ProjectErrorKind::ManifestEditParse`],
/// [`ProjectErrorKind::ManifestEditDiverged`], [`ProjectErrorKind::Locked`].
pub async fn set_activate(
    config_path: &Path,
    locks_root: &Path,
    mode: crate::activate::ActivateMode,
) -> Result<(), Error> {
    let _guard = acquire_project_lock_for_file(config_path, locks_root).await?;

    let ManifestSnapshot {
        mut config,
        text: original,
    } = read_manifest_snapshot(config_path).await?;
    if config.activate == Some(mode) {
        // Already set: leave the bytes alone so a re-run cannot disturb decor or mtime.
        return Ok(());
    }
    // No cache invalidation: `activate` is outside `declaration_hash`.
    config.activate = Some(mode);

    let serialized = super::document::render_preserving(&original, &config, config_path)?;
    publish_by_rename_async(config_path, serialized.into_bytes()).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;
    use crate::{ProjectConfig, ProjectErrorKind};
    use ocx_oci::PackageRef;

    // ── helpers ──────────────────────────────────────────────────────────────

    fn test_id(registry: &str, repo: &str, tag: &str) -> PackageRef {
        PackageRef::new_registry(repo, registry).clone_with_tag(tag)
    }

    fn write_minimal_toml(dir: &std::path::Path, body: &str) {
        fs::write(dir.join("ocx.toml"), body).unwrap();
    }

    /// The fixture's stand-in for `$OCX_HOME/locks` — the machine-global lock
    /// root every mutator keys its scoped lock into. Deliberately not the
    /// project directory: a lock file there is the sidecar litter the scoped
    /// lock exists to avoid.
    fn locks(dir: &std::path::Path) -> PathBuf {
        dir.join(".ocx-home").join("locks")
    }

    fn reload_config(dir: &std::path::Path) -> ProjectConfig {
        let text = fs::read_to_string(dir.join("ocx.toml")).unwrap();
        ProjectConfig::from_toml_str(&text).expect("config must parse after mutation")
    }

    /// Resolve the canonical `<dir>/ocx.toml` path used by the post-Cluster B
    /// mutation API (which takes a config-file path, not a directory).
    fn toml(dir: &std::path::Path) -> std::path::PathBuf {
        dir.join("ocx.toml")
    }

    // ── the production mutation path, as a fixture ───────────────────────────

    /// Run `mutate` through the sequence every binding command actually runs:
    /// acquire the scoped mutation lock, snapshot `ocx.toml`, stage the
    /// in-memory mutator against a clone, and commit — `ocx.lock` first, then
    /// the format-preserving `ocx.toml` publish.
    ///
    /// This is the fixture the tests below drive instead of the `add_binding` /
    /// `remove_binding` pair they used to call. That pair was `pub`, took the
    /// filesystem itself, and had no production caller left once `ocx add` and
    /// `ocx remove` moved onto [`MutationGuard`] — so every assertion here was
    /// guarding a second write path nothing shipped. Routing them through the
    /// guard makes the same assertions cover the code that runs.
    ///
    /// The resolver is the one production step not reproduced: it needs a
    /// registry, and nothing below asserts on `ocx.lock`'s tool list. The lock
    /// handed to `commit` is therefore an empty one carrying the candidate's
    /// declaration hash — which is exactly what the commit's coherence gate
    /// checks, so that gate is exercised rather than bypassed.
    ///
    /// `home` is derived as `locks_root`'s parent, matching the [`locks`]
    /// fixture's `<dir>/.ocx-home/locks` layout.
    async fn commit_through_guard<F>(config_path: &Path, locks_root: &Path, mutate: F) -> Result<(), Error>
    where
        F: FnOnce(&mut ProjectConfig) -> Result<(), Error>,
    {
        use crate::lock::{LockMetadata, LockVersion, ProjectLock};
        use crate::mutation::MutationGuard;

        let lock_path = crate::lock::lock_path_for(config_path);
        let home = locks_root.parent().unwrap_or(locks_root).to_path_buf();

        let mutate_lock = crate::acquire_project_lock_for_file(config_path, locks_root).await?;
        let manifest = read_manifest_snapshot(config_path).await?;
        let previous_bytes = tokio::fs::read(&lock_path).await.ok();
        let previous = ProjectLock::from_path(&lock_path).await?;

        let guard = MutationGuard::from_parts(
            mutate_lock,
            config_path.to_path_buf(),
            lock_path,
            home,
            manifest,
            previous,
            previous_bytes,
        );
        let staged = guard.stage(mutate)?;

        let new_lock = ProjectLock {
            metadata: LockMetadata {
                lock_version: LockVersion::V3,
                declaration_hash_version: crate::DECLARATION_HASH_VERSION,
                declaration_hash: staged.config().declaration_hash_cached().to_owned(),
                generated_by: "ocx (test fixture)".to_owned(),
                generated_at: "2026-01-01T00:00:00Z".to_owned(),
            },
            tools: Vec::new(),
            locked_self: None,
        };

        guard.commit(staged, new_lock).await.map(|_| ())
    }

    /// Append a binding through the production path — the `ocx add` shape.
    async fn add_binding(
        config_path: &Path,
        locks_root: &Path,
        identifier: &PackageRef,
        name: Option<&str>,
        group: Option<&str>,
    ) -> Result<(), Error> {
        commit_through_guard(config_path, locks_root, |config| {
            add_binding_in_memory(config, config_path, identifier, name, group).map(|_| ())
        })
        .await
    }

    /// Drop a binding through the production path — the `ocx remove` shape.
    async fn remove_binding(
        config_path: &Path,
        locks_root: &Path,
        name: &str,
        group: Option<&str>,
    ) -> Result<(), Error> {
        commit_through_guard(config_path, locks_root, |config| {
            remove_binding_in_memory(config, config_path, name, group)
        })
        .await
    }

    /// Retag a binding through the production path — the `ocx upgrade` shape.
    async fn retag_binding(
        config_path: &Path,
        locks_root: &Path,
        name: &str,
        group: &str,
        tag: &str,
    ) -> Result<(), Error> {
        commit_through_guard(config_path, locks_root, |config| {
            retag_binding_in_memory(config, config_path, name, group, tag).map(|_| ())
        })
        .await
    }

    // ── retag_binding ────────────────────────────────────────────────────────

    #[tokio::test(flavor = "multi_thread")]
    async fn retag_binding_moves_default_tag_and_keeps_comments() {
        let dir = tempdir().unwrap();
        write_minimal_toml(
            dir.path(),
            "# project tools\n[tools]\n# build system\ncmake = \"example.com/cmake:3.28\"  # pinned minor\nninja = \"example.com/ninja:1.11\"\n",
        );

        retag_binding(
            &toml(dir.path()),
            &locks(dir.path()),
            "cmake",
            crate::DEFAULT_GROUP,
            "3.29",
        )
        .await
        .unwrap();

        let rendered = fs::read_to_string(toml(dir.path())).unwrap();
        assert!(rendered.contains("# project tools"), "{rendered}");
        assert!(rendered.contains("# build system"), "{rendered}");
        assert!(rendered.contains("# pinned minor"), "{rendered}");
        assert!(rendered.contains("example.com/ninja:1.11"), "{rendered}");
        let cfg = reload_config(dir.path());
        assert_eq!(cfg.tools["cmake"], test_id("example.com", "cmake", "3.29"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn retag_binding_targets_named_group_only() {
        let dir = tempdir().unwrap();
        write_minimal_toml(
            dir.path(),
            "[tools]\ncmake = \"example.com/cmake:3.28\"\n\n[group.ci.tools]\ncmake = \"example.com/cmake:3.28\"\n",
        );

        retag_binding(&toml(dir.path()), &locks(dir.path()), "cmake", "ci", "4")
            .await
            .unwrap();

        let cfg = reload_config(dir.path());
        assert_eq!(cfg.tools["cmake"], test_id("example.com", "cmake", "3.28"));
        assert_eq!(cfg.groups["ci"].tools["cmake"], test_id("example.com", "cmake", "4"));
    }

    #[test]
    fn retag_binding_errors_when_missing_and_drops_a_digest() {
        let path = Path::new("ocx.toml");
        let mut cfg = ProjectConfig::from_toml_str(&format!(
            "[tools]\ncmake = \"example.com/cmake:3.28@sha256:{}\"\n",
            "a".repeat(64)
        ))
        .unwrap();

        let err = retag_binding_in_memory(&mut cfg, path, "ninja", crate::DEFAULT_GROUP, "1.12")
            .expect_err("an absent binding must be refused");
        assert!(
            matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::BindingNotFound { .. })),
            "expected BindingNotFound; got: {err}"
        );
        let err = retag_binding_in_memory(&mut cfg, path, "cmake", "ci", "3.29")
            .expect_err("an absent group must be refused");
        assert!(
            matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::BindingNotFound { .. })),
            "expected BindingNotFound; got: {err}"
        );

        let retagged = retag_binding_in_memory(&mut cfg, path, "cmake", crate::DEFAULT_GROUP, "3.29").unwrap();
        assert_eq!(retagged, test_id("example.com", "cmake", "3.29"));
        assert_eq!(retagged.digest(), None);
        assert_eq!(cfg.tools["cmake"], retagged);
    }

    // ── platform lists ───────────────────────────────────────────────────────

    #[test]
    fn platform_lists_follow_their_tools_through_mutations() {
        let path = Path::new("ocx.toml");
        let mut config = ProjectConfig::from_toml_str(
            "[tools]\nuv = { package = \"example.com/uv:1\", platforms = [\"linux\"] }\n\n[group.ci.tools]\nuv = { from = \"default\" }\n",
        )
        .unwrap();
        let list = config.platforms["uv"].clone();

        retag_binding_in_memory(&mut config, path, "uv", "ci", "2").unwrap();
        add_binding_in_memory(&mut config, path, &test_id("example.com", "jq", "1"), None, None).unwrap();
        assert_eq!(config.platforms["uv"], list);

        // A follower takes the source's list again, whatever it held.
        config.groups.get_mut("ci").unwrap().platforms.clear();
        sync_inherited(&mut config);
        assert_eq!(config.groups["ci"].platforms["uv"], list);

        remove_binding_in_memory(&mut config, path, "uv", Some("default")).unwrap();
        assert!(config.platforms.is_empty());
        assert_eq!(config.groups["ci"].platforms["uv"], list);
        remove_binding_in_memory(&mut config, path, "uv", None).unwrap();
        assert!(config.groups["ci"].platforms.is_empty());
    }

    // ── add_binding ──────────────────────────────────────────────────────────

    /// Spec: mutate §5 bullet 1 — default group (group: None).
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_appends_to_default_group() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .unwrap();

        let cfg = reload_config(dir.path());
        assert!(
            cfg.tools.contains_key("cmake"),
            "cmake must appear in the default [tools] group"
        );
    }

    /// Spec: mutate §5 bullet 2 — named group.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_into_named_group() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("ci"))
            .await
            .unwrap();

        let cfg = reload_config(dir.path());
        assert!(
            cfg.groups
                .get("ci")
                .map(|g| g.tools.contains_key("cmake"))
                .unwrap_or(false),
            "cmake must appear under [group.ci] after add_binding with group=ci"
        );
    }

    /// Spec: mutate §5 bullet 3 — duplicate binding in the same group returns BindingAlreadyExists.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_errors_on_same_group_duplicate() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        // Dup in default group → error when re-added to default.
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .unwrap();
        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect_err("second add to default must fail");
        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::BindingAlreadyExists { group, .. } if group == "default")),
            "expected BindingAlreadyExists with group=default; got: {err}"
        );

        // Dup in [group.ci] → error only when re-added to [group.ci],
        // NOT when added to [group.staging].
        let id2 = test_id("example.com", "ninja", "1.11");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("ci"))
            .await
            .unwrap();
        let err2 = add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("ci"))
            .await
            .expect_err("second add to ci must fail");
        assert!(
            matches!(&err2, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::BindingAlreadyExists { group, .. } if group == "ci")),
            "expected BindingAlreadyExists with group=ci; got: {err2}"
        );
        // Same name in [group.staging] must succeed.
        add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("staging"))
            .await
            .expect("same name in staging must succeed");
    }

    /// Allow same binding name in default group AND a named group.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_allows_same_name_default_and_named_group() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        let id2 = test_id("example.com", "cmake", "3.29");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect("add cmake to default must succeed");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("ci"))
            .await
            .expect("add cmake to [group.ci] must succeed");

        let cfg = reload_config(dir.path());
        assert!(cfg.tools.contains_key("cmake"), "cmake in [tools]");
        assert!(
            cfg.groups
                .get("ci")
                .map(|g| g.tools.contains_key("cmake"))
                .unwrap_or(false),
            "cmake in [group.ci]"
        );
    }

    // ── explicit binding name (NAME=IDENTIFIER) ──────────────────────────────

    /// An explicit name becomes the binding key verbatim, with the full
    /// identifier as the value.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_with_explicit_name_uses_that_key() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "gitlab/cli", "1.0");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, Some("glab"), None)
            .await
            .expect("explicit name must be accepted");

        let cfg = reload_config(dir.path());
        assert_eq!(
            cfg.tools.get("glab").map(ToString::to_string),
            Some(id.to_string()),
            "explicit name must key the full identifier; got: {:?}",
            cfg.tools
        );
        assert!(
            !cfg.tools.contains_key("cli"),
            "the basename key must NOT be written when a name is explicit"
        );
    }

    /// Issue #279: two packages sharing a repository basename coexist when
    /// the second is bound under an explicit name.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_explicit_name_resolves_basename_collision() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let gitlab = test_id("example.com", "gitlab/cli", "1.0");
        let github = test_id("example.com", "github/cli", "2.0");

        add_binding(&toml(dir.path()), &locks(dir.path()), &gitlab, None, None)
            .await
            .expect("first add derives the basename key");
        add_binding(&toml(dir.path()), &locks(dir.path()), &github, Some("cli2"), None)
            .await
            .expect("colliding basename must succeed under an explicit name");

        let cfg = reload_config(dir.path());
        assert!(cfg.tools.contains_key("cli"), "derived key must remain");
        assert!(cfg.tools.contains_key("cli2"), "explicit key must be present");
    }

    /// A duplicate explicit name in the same group is still rejected.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_errors_on_duplicate_explicit_name() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let first = test_id("example.com", "gitlab/cli", "1.0");
        let second = test_id("example.com", "github/cli", "2.0");

        add_binding(&toml(dir.path()), &locks(dir.path()), &first, Some("glab"), None)
            .await
            .unwrap();
        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &second, Some("glab"), None)
            .await
            .expect_err("second add under the same explicit name must fail");

        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::BindingAlreadyExists { name, group, existing, requested } if name == "glab" && group == "default" && **existing == first && **requested == second)),
            "expected BindingAlreadyExists for the explicit name, naming both identifiers; got: {err}"
        );
        let message = err.to_string();
        let (first_text, second_text) = (first.to_string(), second.to_string());
        for needle in [
            first_text.as_str(),
            second_text.as_str(),
            "ocx remove glab",
            "ocx update glab",
        ] {
            assert!(
                message.contains(needle),
                "the refusal must name {needle:?} so the remedy is readable from the failure alone; got: {message}"
            );
        }
    }

    /// An explicit name the reader's charset refuses is rejected before
    /// anything is written — and with the reader's own error, so `ocx add`
    /// and a hand-written `ocx.toml` give one answer for one string (R-W21).
    ///
    /// The candidates cover both halves of the merged charset variant: three
    /// off-charset spellings, one leading-punctuation spelling the old
    /// `[A-Za-z0-9._-]` test admitted, and one over the 64-byte cap.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_rejects_invalid_explicit_name() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "gitlab/cli", "1.0");
        let too_long = "a".repeat(65);

        for candidate in [
            "gitlab/cli",
            "",
            "with space",
            "-leading",
            ".leading",
            "_leading",
            too_long.as_str(),
        ] {
            let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, Some(candidate), None)
                .await
                .expect_err("invalid explicit name must be rejected");
            assert!(
                matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidToolchainNameCharset { scope, name } if scope == "tools" && name == candidate)),
                "expected InvalidToolchainNameCharset {{ scope: \"tools\" }} for {candidate:?}; got: {err}"
            );
        }

        let cfg = reload_config(dir.path());
        assert!(cfg.tools.is_empty(), "a rejected name must leave [tools] untouched");
    }

    /// R-W21: the **derived** key is validated too. `ocx add` names no key at
    /// all, so validating only the typed name leaves the one input nobody
    /// typed unguarded.
    ///
    /// The probe was `acme/bin` until C-073, whose derived key was the one
    /// word the reader reserved. That reservation is gone, so the probe is now
    /// an over-long basename — still derived, still refused, and still by the
    /// reader's own validator rather than a second one here.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_rejects_a_derived_key_the_reader_refuses() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let over_long = "a".repeat(ocx_package::metadata::slug::SLUG_MAX_LEN + 1);
        let id = test_id("example.com", &format!("acme/{over_long}"), "1.0");

        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect_err("a derived key past the length cap must be rejected");
        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidToolchainNameCharset { scope, name } if scope == "tools" && name == &over_long)),
            "expected InvalidToolchainNameCharset for the derived key; got: {err}"
        );

        let cfg = reload_config(dir.path());
        assert!(cfg.tools.is_empty(), "a rejected key must leave [tools] untouched");
    }

    /// C-073 / S-003 from the writer side: `bin` is an ordinary tool name and
    /// an ordinary group name, in every ASCII case — including the key
    /// `ocx add example.com/acme/bin` derives without anyone typing it.
    ///
    /// This is the user-visible half of the reservation's deletion: the same
    /// command that exited 78 now writes `[tools] bin = …`, and the tree
    /// renders it at `links/<group>/bin`.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_accepts_bin_as_a_tool_and_a_group_name_case_folded() {
        let id = test_id("example.com", "acme/tool", "1.0");

        for candidate in ["bin", "Bin", "BIN"] {
            let dir = tempdir().unwrap();
            write_minimal_toml(dir.path(), "[tools]\n");
            add_binding(&toml(dir.path()), &locks(dir.path()), &id, Some(candidate), None)
                .await
                .unwrap_or_else(|e| panic!("C-073 — tool {candidate:?} must be accepted; got {e}"));
            assert!(
                reload_config(dir.path()).tools.contains_key(candidate),
                "the accepted tool must actually be written to [tools]"
            );

            let dir = tempdir().unwrap();
            write_minimal_toml(dir.path(), "[tools]\n");
            add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some(candidate))
                .await
                .unwrap_or_else(|e| panic!("C-073 — group {candidate:?} must be accepted; got {e}"));
            assert!(
                reload_config(dir.path()).groups.contains_key(candidate),
                "the accepted group must actually be written to [group.<g>]"
            );
        }

        // The derived key, which nobody types: `acme/bin` -> `bin`.
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let derived = test_id("example.com", "acme/bin", "1.0");
        add_binding(&toml(dir.path()), &locks(dir.path()), &derived, None, None)
            .await
            .expect("C-073 — a derived `bin` key must be accepted");
        assert!(
            reload_config(dir.path()).tools.contains_key("bin"),
            "S-003 — `ocx add example.com/acme/bin` writes `[tools] bin`"
        );
    }

    /// R-W21: the group charset was `char::is_alphanumeric`, which is
    /// **Unicode**, and excluded `.`. It was therefore wrong in both
    /// directions at once — admitting a name the reader refuses and refusing
    /// one the reader accepts. Both directions are asserted here, because
    /// fixing only the first would still leave `ocx add -g my.tools` unusable.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_group_charset_matches_the_reader_in_both_directions() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("café"))
            .await
            .expect_err("a non-ASCII group name must be rejected");
        // RUL-73 — refused by the reader's charset, reported as the *usage*
        // fault a `--group` value is (`InvalidGroupName`, exit 64). Which names
        // the charset admits is what R-W21 is about, and that is unchanged:
        // `café` is still refused and `my.tools` still accepted below.
        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidGroupName { name } if name == "café")),
            "expected InvalidGroupName for a Unicode group name; got: {err}"
        );

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("my.tools"))
            .await
            .expect("a dotted group name is legal to the reader and must be legal to the writer");
        let cfg = reload_config(dir.path());
        assert!(
            cfg.groups
                .get("my.tools")
                .is_some_and(|g| g.tools.contains_key("cmake")),
            "the dotted group must round-trip through the reader"
        );
    }

    /// D-V17 from the writer side: the reserved-selector comparison folds
    /// ASCII case, so `[group.Default]` cannot be written to coexist with the
    /// `default` group it would collide with.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_rejects_a_reserved_selector_whatever_its_case() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        for candidate in ["Default", "DEFAULT", "All", "ALL"] {
            let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some(candidate))
                .await
                .expect_err("a case variant of a reserved selector must be rejected");
            assert!(
                matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidGroupName { name } if name == candidate)),
                "expected InvalidGroupName for {candidate:?}; got: {err}"
            );
        }
    }

    // ── set_activate (C-042) ─────────────────────────────────────────────

    /// C-042: an absent `$OCX_HOME/ocx.toml` is created carrying **only** the
    /// key — no `[tools]` template, no invented declarations.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_creates_the_file_with_only_that_key() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        let target = toml(dir.path());
        assert!(!target.exists(), "the fixture starts with no ocx.toml");

        set_activate(&target, &locks(dir.path()), ActivateMode::Bin)
            .await
            .expect("write succeeds");

        assert_eq!(fs::read_to_string(&target).unwrap(), "activate = \"bin\"\n");
        assert_eq!(reload_config(dir.path()).activate, Some(ActivateMode::Bin));
    }

    /// C-042: an existing file keeps everything the typed model does not own —
    /// the schema directive, the bindings, the comments — and gains one key.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_leaves_the_rest_of_the_file_alone() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        let original = "#:schema https://ocx.sh/schemas/project/v1.json\n\
                        # my toolchain\n\
                        \n\
                        [tools]\n\
                        cmake    =    \"example.com/cmake:3.28\"  # pinned\n";
        write_minimal_toml(dir.path(), original);

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::None)
            .await
            .expect("write succeeds");

        let rendered = fs::read_to_string(toml(dir.path())).unwrap();
        assert!(rendered.contains("#:schema"), "{rendered}");
        assert!(rendered.contains("# my toolchain"), "{rendered}");
        assert!(
            rendered.contains("cmake    =    \"example.com/cmake:3.28\"  # pinned"),
            "the untouched binding keeps its spacing and comment: {rendered}"
        );
        assert_eq!(reload_config(dir.path()).activate, Some(ActivateMode::None));
    }

    #[tokio::test]
    async fn a_manifest_edit_keeps_use_version() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "use-version = \"0.8\" # ours\n\n[tools]\n");

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Bin)
            .await
            .unwrap();

        let rendered = fs::read_to_string(toml(dir.path())).unwrap();
        assert!(rendered.contains("use-version = \"0.8\" # ours"), "{rendered}");
    }

    /// Re-running `ocx self setup --toolchain-activate <same>` must leave the
    /// file **byte-identical**, not merely equivalent — the same contract the
    /// `[shell]` toggles keep for `config.toml`.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_is_byte_identical_on_a_re_run() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Env)
            .await
            .unwrap();
        let first = fs::read_to_string(toml(dir.path())).unwrap();
        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Env)
            .await
            .unwrap();
        assert_eq!(fs::read_to_string(toml(dir.path())).unwrap(), first);
    }

    /// Writing `activate` must not stale `ocx.lock`: the declaration hash
    /// covers `tools` and `group.*.tools` only, so this key cannot force a
    /// re-lock. Asserted rather than assumed, because the cheapest wrong
    /// implementation — folding the key into the hash — would make every
    /// `ocx self setup --toolchain-activate` demand an `ocx lock`.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_does_not_stale_the_lock() {
        use crate::activate::ActivateMode;
        use crate::declaration_hash;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\ncmake = \"example.com/cmake:3.28\"\n");
        let before = declaration_hash(&reload_config(dir.path()));

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Bin)
            .await
            .unwrap();

        assert_eq!(declaration_hash(&reload_config(dir.path())), before);
    }

    /// R-W21's whole point, as one property: **the writer accepts a name if
    /// and only if the reader does.** Each candidate is put through
    /// `add_binding` and, independently, through a hand-written `ocx.toml`
    /// carrying the same key — and the two verdicts must agree.
    ///
    /// **The direction this test uniquely guards is "the writer refuses a
    /// name the reader accepts"** — the half R-W21's `my.tools` case names,
    /// and the half no other test here covers as a property rather than as a
    /// listed example. Measured, not assumed: deleting the key guard leaves
    /// this test **green**, because `render_preserving` re-parses what it
    /// renders and refuses the write a second time. Two independent guards
    /// defend the other direction, so neither one alone reds it.
    ///
    /// That second guard is also why the shipped defect was not a corrupt
    /// file: pre-fix, `ocx add ghcr.io/acme/bin` failed late with
    /// `ManifestEditDiverged` — a diagnosis naming nothing the user could act
    /// on — rather than writing an unloadable `ocx.toml`. Validating up front
    /// is what turns that into a named refusal before the lock is taken.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_writer_accepts_exactly_the_names_the_reader_accepts() {
        let too_long = "a".repeat(65);
        let candidates = [
            "cmake",
            "python3.13",
            "MSBuild",
            "my-tool",
            "my.tool",
            "my_tool",
            "bin",
            "Bin",
            "-leading",
            ".leading",
            "_leading",
            "with space",
            "gitlab/cli",
            "café",
            "",
            too_long.as_str(),
        ];

        for candidate in candidates {
            let dir = tempdir().unwrap();
            write_minimal_toml(dir.path(), "[tools]\n");
            let id = test_id("example.com", "acme/tool", "1.0");

            let written = add_binding(&toml(dir.path()), &locks(dir.path()), &id, Some(candidate), None)
                .await
                .is_ok();
            let read =
                ProjectConfig::from_toml_str(&format!("[tools]\n\"{candidate}\" = \"example.com/acme/tool:1.0\"\n"))
                    .is_ok();

            assert_eq!(
                written, read,
                "writer and reader disagree about {candidate:?}: writer accepted = {written}, reader accepted = {read}"
            );
        }
    }

    /// A binding added under an explicit name is removable by that name, and
    /// the sibling that owns the derived basename key survives.
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_targets_the_explicit_name_not_the_basename() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let gitlab = test_id("example.com", "gitlab/cli", "1.0");
        let github = test_id("example.com", "github/cli", "2.0");

        add_binding(&toml(dir.path()), &locks(dir.path()), &gitlab, None, None)
            .await
            .unwrap();
        add_binding(&toml(dir.path()), &locks(dir.path()), &github, Some("glab"), None)
            .await
            .unwrap();

        remove_binding(&toml(dir.path()), &locks(dir.path()), "glab", None)
            .await
            .expect("remove by explicit name must succeed");

        let cfg = reload_config(dir.path());
        assert!(!cfg.tools.contains_key("glab"), "the named binding must be gone");
        assert!(
            cfg.tools.contains_key("cli"),
            "the basename-keyed sibling must survive; got: {:?}",
            cfg.tools
        );
    }

    // ── remove_binding ───────────────────────────────────────────────────────

    /// Spec: mutate §5 bullet 4 — remove from default group (no --group).
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_drops_default_group_entry() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .unwrap();

        remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", None)
            .await
            .unwrap();

        let cfg = reload_config(dir.path());
        assert!(
            !cfg.tools.contains_key("cmake"),
            "cmake must be gone from [tools] after remove_binding"
        );
    }

    /// Spec: mutate §5 bullet 5 — remove from named group (no --group).
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_drops_named_group_entry() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("ci"))
            .await
            .unwrap();

        remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", None)
            .await
            .unwrap();

        let cfg = reload_config(dir.path());
        let gone = cfg
            .groups
            .get("ci")
            .map(|g| !g.tools.contains_key("cmake"))
            .unwrap_or(true);
        assert!(gone, "cmake must be gone from [group.ci] after remove_binding");
    }

    /// Spec: mutate §5 bullet 6 — missing binding returns BindingNotFound.
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_errors_when_missing() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");

        let err = remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", None)
            .await
            .expect_err("remove_binding on absent entry must fail");

        let is_not_found = matches!(
            &err,
            Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::BindingNotFound { .. })
        );
        assert!(is_not_found, "expected BindingNotFound; got: {err}");
    }

    /// Explicit --group targets only that group; sibling groups untouched.
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_with_explicit_group_targets_that_group() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        let id2 = test_id("example.com", "cmake", "3.29");

        // Same binding name in default and [group.ci].
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .unwrap();
        add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("ci"))
            .await
            .unwrap();

        // Remove from ci only.
        remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", Some("ci"))
            .await
            .expect("targeted remove from ci must succeed");

        let cfg = reload_config(dir.path());
        assert!(cfg.tools.contains_key("cmake"), "cmake must remain in [tools]");
        let ci_gone = cfg
            .groups
            .get("ci")
            .map(|g| !g.tools.contains_key("cmake"))
            .unwrap_or(true);
        assert!(ci_gone, "cmake must be gone from [group.ci]");
    }

    /// Without --group, ambiguous binding (in multiple groups) returns BindingAmbiguous.
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_without_group_errors_when_ambiguous() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        let id2 = test_id("example.com", "cmake", "3.29");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .unwrap();
        add_binding(&toml(dir.path()), &locks(dir.path()), &id2, None, Some("ci"))
            .await
            .unwrap();

        let err = remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", None)
            .await
            .expect_err("remove_binding without --group on ambiguous entry must fail");
        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::BindingAmbiguous { name, groups } if name == "cmake" && groups.contains(&"default".to_owned()) && groups.contains(&"ci".to_owned()))),
            "expected BindingAmbiguous with groups=[ci, default]; got: {err}"
        );
    }

    /// Without --group, unique binding (only in one group) removes successfully.
    #[tokio::test(flavor = "multi_thread")]
    async fn remove_binding_without_group_succeeds_when_unique() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("ci"))
            .await
            .unwrap();

        remove_binding(&toml(dir.path()), &locks(dir.path()), "cmake", None)
            .await
            .expect("unique binding without --group must succeed");

        let cfg = reload_config(dir.path());
        let gone = cfg
            .groups
            .get("ci")
            .map(|g| !g.tools.contains_key("cmake"))
            .unwrap_or(true);
        assert!(gone, "cmake must be removed from [group.ci]");
    }

    // ── init_project ─────────────────────────────────────────────────────────

    /// Spec: mutate §5 bullet 7 — creates minimal ocx.toml with [tools].
    #[test]
    fn init_project_writes_minimal_toml() {
        let dir = tempdir().unwrap();
        let toml_path = toml(dir.path());

        let path = init_project(&toml_path).unwrap();

        assert_eq!(path, toml_path, "init_project must return the config-file path");
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("[tools]"), "ocx.toml must contain [tools] after init");
    }

    /// Cluster D.4 — `init_project` writes a `#:schema URL` directive on the
    /// first line so taplo / VS Code / Zed pick up the canonical project
    /// schema with no extra configuration. Anchored to the published URL so
    /// any drift between the schema URL emitted by `ocx_schema::schema_for`
    /// and the URL embedded in the init template surfaces here.
    #[test]
    fn init_project_emits_schema_directive_on_first_line() {
        let dir = tempdir().unwrap();
        let toml_path = toml(dir.path());

        init_project(&toml_path).unwrap();

        let content = fs::read_to_string(&toml_path).unwrap();
        let first_line = content.lines().next().expect("init must write at least one line");
        assert_eq!(
            first_line, "#:schema https://ocx.sh/schemas/project/v1.json",
            "first line must be the canonical taplo `#:schema` directive"
        );
    }

    /// Spec: mutate §5 bullet 8 — idempotent failure on existing file.
    #[test]
    fn init_project_errors_on_existing_file() {
        let dir = tempdir().unwrap();
        let toml_path = toml(dir.path());
        fs::write(&toml_path, "[tools]\n").unwrap();

        let err = init_project(&toml_path).expect_err("init_project must fail when ocx.toml already exists");

        let is_already_exists = matches!(
            &err,
            Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::ConfigAlreadyExists { .. })
        );
        assert!(is_already_exists, "expected ConfigAlreadyExists; got: {err}");
    }

    /// `init_project` honours a custom config-file name end-to-end: passing
    /// `<dir>/custom.toml` writes that file and does NOT create `ocx.toml`.
    /// Pins the Cluster B Codex H3 contract at the lib boundary.
    #[test]
    fn init_project_writes_custom_config_path() {
        let dir = tempdir().unwrap();
        let custom = dir.path().join("custom-name.toml");

        let path = init_project(&custom).unwrap();

        assert_eq!(path, custom, "init_project must return the supplied path verbatim");
        assert!(custom.is_file(), "custom config file must exist");
        assert!(
            !dir.path().join("ocx.toml").exists(),
            "init_project must NOT create a sibling ocx.toml when given a custom path"
        );
    }

    /// `init_project_at_default` is the bare-directory wrapper that
    /// preserves the previous "give me a directory, get ocx.toml" ergonomics
    /// for callers without a resolved file path.
    #[test]
    fn init_project_at_default_writes_ocx_toml_in_directory() {
        let dir = tempdir().unwrap();

        let path = init_project_at_default(dir.path()).unwrap();

        assert_eq!(path, dir.path().join("ocx.toml"));
        assert!(path.is_file(), "default init must create <dir>/ocx.toml");
    }

    // ── rename-publish (ocx#494) ─────────────────────────────────────────────

    /// `ocx.toml` is published by rename, so every mutation rotates its inode.
    ///
    /// The inverse of what the in-place design asserted. Inode stability was
    /// the property that made a lock *on* the data file sound; rotating it is
    /// the property that makes an unlocked reader sound, and the two cannot
    /// both hold. The lock moved to `$OCX_HOME/locks` so this one can.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn publishing_ocx_toml_rotates_its_inode() {
        use std::os::unix::fs::MetadataExt as _;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let config_path = toml(dir.path());
        let before = fs::metadata(&config_path).expect("ocx.toml must exist").ino();

        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&config_path, &locks(dir.path()), &id, None, None)
            .await
            .expect("the mutation must land");

        let after = fs::metadata(&config_path)
            .expect("ocx.toml must still exist after the publish")
            .ino();
        assert_ne!(
            before, after,
            "a rename-published ocx.toml must rotate its inode; an unchanged inode means the write went in place"
        );
        assert!(
            reload_config(dir.path()).tools.contains_key("cmake"),
            "the published document must carry the mutation"
        );
    }

    /// The published replacement wears the mode the file already had.
    ///
    /// Without this, publishing through `ocx_util::fs::write_private_file_atomic`
    /// (`0o600`, correct for a credential file) or through a bare
    /// `NamedTempFile` (`0o600` by `tempfile` default) would silently turn
    /// every VCS-committed project manifest owner-only on the first `ocx add`.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_published_manifest_keeps_its_unix_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        for mode in [0o644u32, 0o664u32, 0o600u32] {
            let dir = tempdir().unwrap();
            write_minimal_toml(dir.path(), "[tools]\n");
            let config_path = toml(dir.path());
            fs::set_permissions(&config_path, fs::Permissions::from_mode(mode)).expect("chmod the fixture");

            let id = test_id("example.com", "cmake", "3.28");
            add_binding(&config_path, &locks(dir.path()), &id, None, None)
                .await
                .expect("the mutation must land");

            let published = fs::metadata(&config_path)
                .expect("ocx.toml must exist")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                published, mode,
                "a {mode:o} ocx.toml must still be {mode:o} after a mutation; got {published:o}"
            );
        }
    }

    /// The publish carries permission bits only: setuid/setgid/sticky
    /// confer nothing on a manifest and are dropped on publish.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_published_manifest_drops_setuid_setgid_and_sticky_bits() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let config_path = toml(dir.path());
        fs::set_permissions(&config_path, fs::Permissions::from_mode(0o2664)).expect("chmod the fixture");

        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&config_path, &locks(dir.path()), &id, None, None)
            .await
            .expect("the mutation must land");

        let published = fs::metadata(&config_path)
            .expect("ocx.toml must exist")
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(
            published, 0o664,
            "a 2664 ocx.toml must publish as 664 — setgid dropped, group-write kept; got {published:o}"
        );
    }

    /// Regression (ocx#494, the ocx#441 shape): an unlocked reader that opened
    /// `ocx.toml` before a mutation still finishes its read against the
    /// document it opened.
    ///
    /// `ocx.toml` has readers that take no lock at all — `ocx status`, the
    /// per-prompt reconciler, direnv, git, an editor — and one buffered read
    /// is several `read(2)` calls. An in-place rewrite landing between two of
    /// them splices the tail of the longer replacement onto the head of the
    /// document the reader had already buffered. Publishing by rename keeps
    /// the reader's descriptor on the inode it opened, so its tail read comes
    /// back empty.
    ///
    /// The assertion is *identity with one of the two documents*, not
    /// "parses": a splice of two TOML fragments can very well parse, and then
    /// the reader acts on a manifest nobody ever wrote.
    ///
    /// `cfg(unix)` for the reason the `ocx_oci::auth::store` sibling names: on
    /// Windows the publish is *refused* rather than torn while another handle
    /// holds the destination, which is the better failure but not the one this
    /// asserts.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unlocked_reader_sees_one_document_across_a_split_read() {
        use std::io::Read as _;

        let dir = tempdir().unwrap();
        // A section *after* the insertion point, so the mutation shifts bytes
        // the reader has already buffered. Without it the added key lands at
        // the very end, the new document shares its whole prefix with the old
        // one, and an in-place rewrite splices back together into exactly the
        // new document — a test that could not tell the two designs apart.
        write_minimal_toml(
            dir.path(),
            "[tools]\nzlib = \"example.com/zlib:1.3\"\n\n[group.ci.tools]\nninja = \"example.com/ninja:1.11\"\n",
        );
        let config_path = toml(dir.path());
        let before = fs::read(&config_path).expect("read the seeded manifest");

        // Model a buffered reader mid-read: the whole current document is in
        // hand, the descriptor is still open and one read short of EOF.
        let mut reader = fs::File::open(&config_path).expect("open unlocked");
        let mut observed = vec![0u8; before.len()];
        reader.read_exact(&mut observed).expect("read the opened document");

        // A strictly longer document lands before the reader's next read.
        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&config_path, &locks(dir.path()), &id, None, None)
            .await
            .expect("the mutation must land");
        let after = fs::read(&config_path).expect("read the published manifest");
        assert!(
            after.len() > before.len(),
            "the fixture must publish a strictly longer document for the splice to be observable"
        );
        assert_ne!(
            after[..before.len()],
            before[..],
            "the fixture must differ within the reader's first read, or a splice is invisible"
        );

        let mut tail = Vec::new();
        reader.read_to_end(&mut tail).expect("finish the read");
        observed.extend_from_slice(&tail);

        assert!(
            observed == before || observed == after,
            "the unlocked reader observed neither document whole — it spliced two:\n{}",
            String::from_utf8_lossy(&observed)
        );
    }

    /// Windows: publishing `ocx.toml` while this process holds the project
    /// mutation lock must not hit os error 33 (`ERROR_LOCK_VIOLATION`).
    ///
    /// That error is what a rename over a *locked* destination raised under
    /// the in-place design, and is the whole reason the lock could not live on
    /// the data file. With the lock on a content-keyed file under the locks
    /// root, the rename has nothing of ours to collide with.
    #[cfg(target_os = "windows")]
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_succeeds_while_the_mutation_lock_is_held() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let config_path = toml(dir.path());

        let _held = crate::acquire_project_lock_for_file(&config_path, &locks(dir.path()))
            .await
            .expect("the mutation lock must be acquirable");

        for i in 0u32..10 {
            publish_by_rename(&config_path, format!("[tools]\n# iteration {i}\n").as_bytes())
                .expect("a publish under the held mutation lock must not hit os error 33");
        }

        assert_eq!(
            fs::read_to_string(&config_path).unwrap(),
            "[tools]\n# iteration 9\n",
            "the last publish must be the one on disk"
        );
    }

    // ── advisory lock integration ─────────────────────────────────────────────

    /// `add_binding` returns `Locked` when another task holds the project
    /// mutation lock for the same config file.
    ///
    /// The lock is the scoped entry under the locks root, not a handle on
    /// `ocx.toml` — the manifest is published by rename, so a lock on the data
    /// file would strand on the inode the rename orphans.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_returns_locked_when_the_mutation_lock_is_held() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");

        let _held = crate::acquire_project_lock_for_file(&toml(dir.path()), &locks(dir.path()))
            .await
            .expect("the first mutation lock must be acquirable");

        let id = test_id("example.com", "cmake", "3.28");
        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect_err("add_binding must fail with Locked while the mutation lock is held");

        assert!(
            matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::Locked)),
            "expected ProjectErrorKind::Locked; got: {err}"
        );
    }

    /// A flock held on `ocx.toml` itself does **not** block a mutation.
    ///
    /// The inverse of the test above, and the one that states what moved: the
    /// data file is no longer the lock target, so an editor, a `flock(1)`
    /// wrapper or a stale descriptor on `ocx.toml` cannot wedge `ocx add`.
    /// Mutual exclusion lives entirely in the locks root.
    ///
    /// POSIX only: `flock(2)` is advisory, so the publish reads and renames
    /// past it. Windows' `LockFileEx` is mandatory and refuses the read
    /// (error 33), which is the documented divergence the acceptance twin
    /// skips on Windows for.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_flock_on_ocx_toml_itself_does_not_block_a_mutation() {
        use ocx_util::fs::LockedFile;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");

        let _squatter = LockedFile::try_exclusive(&toml(dir.path()))
            .await
            .unwrap()
            .expect("an exclusive flock on ocx.toml must be takeable");

        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect("a flock on the data file must not block the mutation lock");

        assert!(
            reload_config(dir.path()).tools.contains_key("cmake"),
            "the binding must have landed"
        );
    }

    // ── reserved group name rejection ────────────────────────────────────

    /// Plan §Phase 3.1: `add_binding_rejects_reserved_group_all`
    ///
    /// `add_binding(dir, id, Some("all"))` must return
    /// `Err(InvalidGroupName { name: "all" })`.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_rejects_reserved_group_all() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("all"))
            .await
            .expect_err("add_binding with group 'all' must fail");

        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidGroupName { name } if name == "all")),
            "expected InvalidGroupName {{ name: \"all\" }}; got: {err}"
        );
    }

    /// Plan §Phase 3.1: `add_binding_rejects_reserved_group_default`
    ///
    /// `add_binding(dir, id, Some("default"))` must return
    /// `Err(InvalidGroupName { name: "default" })`.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_rejects_reserved_group_default() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("default"))
            .await
            .expect_err("add_binding with group 'default' must fail");

        assert!(
            matches!(&err, Error::Project(pe) if matches!(&pe.kind, ProjectErrorKind::InvalidGroupName { name } if name == "default")),
            "expected InvalidGroupName {{ name: \"default\" }}; got: {err}"
        );
    }

    /// Plan §Phase 3.1: `add_binding_accepts_normal_group_name_unchanged`
    ///
    /// Regression: a normal group name like `"ci"` must still succeed.
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_accepts_normal_group_name_unchanged() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let id = test_id("example.com", "cmake", "3.28");

        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, Some("ci"))
            .await
            .expect("add_binding with group 'ci' must succeed");

        let cfg = reload_config(dir.path());
        assert!(
            cfg.groups
                .get("ci")
                .map(|g| g.tools.contains_key("cmake"))
                .unwrap_or(false),
            "cmake must appear under [group.ci] after add with normal group name"
        );
    }

    /// R-W21 / E-R10 / D-V14: **no second name grammar lives in this module.**
    ///
    /// The finding is not "the writer refuses the wrong names" — it is that a
    /// second copy of the grammar existed at all, and that it had drifted from
    /// the reader's in both directions. A fix that leaves a hand-rolled charset
    /// loop beside the shared validator re-creates the drift the moment either
    /// side changes, so the deleted validators must stay deleted.
    ///
    /// `SLUG_MAX_LEN` is included because RUL-21 makes a hand-rolled length cap
    /// the other half of the same copy.
    ///
    /// Comment lines and the test module are cut first: the doc comments in
    /// this file quote `is_alphanumeric` when they explain what was removed,
    /// and this test's own needle list is a literal in the file it scans.
    #[test]
    fn no_second_name_grammar_lives_in_this_module() {
        let source = include_str!("mutate.rs");
        let code: String = source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source)
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(
            code.contains("validate_toolchain_name"),
            "the writer must route through the reader's grammar, not re-implement it"
        );
        for forbidden in [
            "is_alphanumeric",
            "is_ascii_alphanumeric",
            "SLUG_MAX_LEN",
            "fn validate_binding_name",
        ] {
            assert!(
                !code.contains(forbidden),
                "{forbidden:?} is a second copy of the grammar `project::config` owns"
            );
        }
    }

    /// A symlink at the config path is written through: the link survives, the
    /// target takes the edit and keeps its mode.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_writes_through_a_symlink_at_the_config_path() {
        use crate::activate::ActivateMode;
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().unwrap();
        let elsewhere = dir.path().join("elsewhere.toml");
        fs::write(&elsewhere, "[tools]\n").unwrap();
        fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&elsewhere, toml(dir.path())).unwrap();

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Bin)
            .await
            .expect("a symlinked config path must be written through");

        assert_eq!(fs::read_link(toml(dir.path())).unwrap(), elsewhere);
        assert!(fs::read_to_string(&elsewhere).unwrap().contains("activate"));
        assert_eq!(fs::metadata(&elsewhere).unwrap().permissions().mode() & 0o7777, 0o644);
    }

    /// A mutation through a symlinked `ocx.toml` edits the target and writes
    /// `ocx.lock` beside the link, not beside the target.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_through_a_symlinked_manifest_keeps_the_link() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().unwrap();
        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let target = real_dir.join("ocx.toml");
        fs::write(&target, "[tools]\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&target, toml(dir.path())).unwrap();

        let id = test_id("example.com", "cmake", "3.28");
        add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect("the mutation must write through the link");

        assert_eq!(fs::read_link(toml(dir.path())).unwrap(), target);
        assert!(fs::read_to_string(&target).unwrap().contains("cmake"));
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o7777, 0o644);
        assert!(
            dir.path().join("ocx.lock").exists(),
            "the lock lands beside the named path"
        );
        assert!(!real_dir.join("ocx.lock").exists(), "not beside the target");
    }

    /// A dangling `ocx.toml` link fails the mutation as `Io` and stays as it was.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_refuses_a_dangling_manifest_link() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing.toml");
        std::os::unix::fs::symlink(&missing, toml(dir.path())).unwrap();

        let id = test_id("example.com", "cmake", "3.28");
        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect_err("a dangling link must be refused");

        assert!(matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::Io(_))));
        assert_eq!(fs::read_link(toml(dir.path())).unwrap(), missing);
        assert!(!missing.exists());
    }

    /// A dangling `ocx.lock` link fails the mutation as `Io`; the link and `ocx.toml` stay as they were.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn add_binding_refuses_a_dangling_lock_link() {
        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let missing = dir.path().join("missing.lock");
        let lock_link = dir.path().join("ocx.lock");
        std::os::unix::fs::symlink(&missing, &lock_link).unwrap();

        let id = test_id("example.com", "cmake", "3.28");
        let err = add_binding(&toml(dir.path()), &locks(dir.path()), &id, None, None)
            .await
            .expect_err("a dangling lock link must be refused");

        assert!(matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::Io(_))));
        assert_eq!(fs::read_link(&lock_link).unwrap(), missing);
        assert!(!missing.exists());
        assert_eq!(fs::read_to_string(toml(dir.path())).unwrap(), "[tools]\n");
    }

    /// `init_project` still refuses a dangling link at the path.
    #[cfg(unix)]
    #[test]
    fn init_project_refuses_a_dangling_symlink() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing.toml");
        std::os::unix::fs::symlink(&missing, toml(dir.path())).unwrap();

        let err = init_project(&toml(dir.path())).expect_err("a dangling link counts as present");

        assert!(matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::ConfigAlreadyExists { .. })));
        assert!(!missing.exists());
    }

    /// A fresh `ocx.toml` gets the umask default, as a plain `File::create` would.
    #[cfg(unix)]
    #[test]
    fn init_project_creates_the_manifest_with_the_umask_default_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempdir().unwrap();
        let probe = dir.path().join("probe");
        fs::File::create(&probe).unwrap();

        init_project(&toml(dir.path())).expect("init must succeed");

        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode(&toml(dir.path())), mode(&probe));
    }

    /// C-042 / E-C10: another process holding the mutation lock yields
    /// [`ProjectErrorKind::Locked`] after the contention budget — never a
    /// half-written file. The sibling of
    /// `add_binding_returns_locked_when_the_mutation_lock_is_held`, asserted
    /// for the new writer because it is a second entry into the same lock.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_returns_locked_when_the_mutation_lock_is_held() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "[tools]\n");
        let _held = crate::acquire_project_lock_for_file(&toml(dir.path()), &locks(dir.path()))
            .await
            .expect("the first mutation lock must be acquirable");

        let err = set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Bin)
            .await
            .expect_err("set_activate must fail with Locked while the mutation lock is held");

        assert!(
            matches!(&err, Error::Project(pe) if matches!(pe.kind, ProjectErrorKind::Locked)),
            "expected ProjectErrorKind::Locked; got: {err}"
        );

        assert_eq!(
            fs::read_to_string(toml(dir.path())).unwrap(),
            "[tools]\n",
            "a contended write must leave the file byte-identical"
        );
    }

    /// C-042 / E-C12: a file whose last line carries no trailing newline must
    /// not have the `activate` key glued onto it.
    ///
    /// The table-less case is the one that reaches `document::take_header` —
    /// `toml_edit` files every comment of a table-less document under trailing
    /// trivia — and `$OCX_HOME/ocx.toml` is table-less exactly when a corporate
    /// rollout creates it for this key alone.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_does_not_glue_the_key_onto_an_unterminated_last_line() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        write_minimal_toml(dir.path(), "# how the toolchain reaches PATH");

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::Env)
            .await
            .expect("write succeeds");

        let rendered = fs::read_to_string(toml(dir.path())).unwrap();
        assert!(
            rendered
                .lines()
                .any(|line| line.trim_start().starts_with("activate") && line.contains("\"env\"")),
            "the key must occupy its own line: {rendered:?}"
        );
        assert!(rendered.contains("# how the toolchain reaches PATH"), "{rendered:?}");
        assert_eq!(reload_config(dir.path()).activate, Some(ActivateMode::Env));
    }

    /// C-042 / E-C8: every legal value round-trips through the **parser**, not
    /// through a text grep — a grep for `activate = "bin"` passes for a file
    /// the reader would refuse.
    #[tokio::test(flavor = "multi_thread")]
    async fn every_activate_mode_round_trips_through_the_reader() {
        use crate::activate::ActivateMode;

        for mode in [ActivateMode::Env, ActivateMode::Bin, ActivateMode::None] {
            let dir = tempdir().unwrap();
            write_minimal_toml(dir.path(), "[tools]\ncmake = \"example.com/cmake:3.28\"\n");

            set_activate(&toml(dir.path()), &locks(dir.path()), mode)
                .await
                .expect("write succeeds");

            let cfg = reload_config(dir.path());
            assert_eq!(cfg.activate, Some(mode), "for {mode}");
            assert!(
                cfg.tools.contains_key("cmake"),
                "the binding must survive the activate write: {mode}"
            );
        }
    }

    /// C-042 / E-C4: an existing `activate` set to a **different** value is
    /// replaced in place and the surrounding bytes survive.
    #[tokio::test(flavor = "multi_thread")]
    async fn set_activate_replaces_a_different_value_in_place() {
        use crate::activate::ActivateMode;

        let dir = tempdir().unwrap();
        let original = "#:schema https://ocx.sh/schemas/project/v1.json\nactivate = \"env\"\n\n[tools]\ncmake = \"example.com/cmake:3.28\"\n";
        write_minimal_toml(dir.path(), original);

        set_activate(&toml(dir.path()), &locks(dir.path()), ActivateMode::None)
            .await
            .expect("write succeeds");

        let rendered = fs::read_to_string(toml(dir.path())).unwrap();
        assert_eq!(rendered, original.replace("activate = \"env\"", "activate = \"none\""));
    }
}
