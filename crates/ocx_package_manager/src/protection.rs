// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Which installed package is protected, which is writable and which is left as it is.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use ocx_oci::{PackageRef, PinnedPackageRef};
use ocx_store::file_structure::PackageDir;

/// How one install lays down its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Hard links, then every write permission is removed.
    Protected,
    /// A private copy the package may change.
    Writable,
    /// Hard links, modes unchanged.
    Plain,
}

/// A `[packages] writable` entry that is not a plain package name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, ocx_exit::Classify)]
#[error("[packages] writable: \"{entry}\" {reason}")]
#[exit(
    ConfigError,
    slug = "writable_package_invalid",
    summary = "A [packages] writable entry is not a plain package name"
)]
pub struct WritablePackageInvalid {
    /// The entry as the config spells it.
    pub entry: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

/// The `[packages]` settings an install reads.
#[derive(Debug, Clone)]
pub struct PackageProtection {
    read_only: bool,
    writable: Vec<String>,
    /// Packages already looked at; every clone shares it, so one command looks, and warns, once.
    looked: Arc<Mutex<HashSet<PinnedPackageRef>>>,
}

impl Default for PackageProtection {
    fn default() -> Self {
        Self::new(true, Vec::new())
    }
}

impl PackageProtection {
    /// `read_only` and `writable` as `config.toml` holds them; entries are checked by [`Self::decide`].
    pub fn new(read_only: bool, writable: Vec<String>) -> Self {
        Self {
            read_only,
            writable,
            looked: Arc::default(),
        }
    }

    /// Says how to reinstall the listed package `requested` when its installed `package` still shares files.
    ///
    /// A package installed as writable is not looked at: a tool's own hard links in it are not shared files.
    /// Advisory: a tree that cannot be read gives no warning and fails nothing.
    pub(crate) async fn warn_if_installed_before(
        &self,
        placement: Placement,
        requested: &PackageRef,
        pinned: &PinnedPackageRef,
        package: &PackageDir,
    ) {
        if placement != Placement::Writable {
            return;
        }
        let first = self
            .looked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(pinned.strip_advisory());
        if !first {
            return;
        }
        let package = package.clone();
        let shared = move || {
            Ok::<_, std::io::Error>(!package.writable_marker().try_exists()? && shares_files(&package.content())?)
        };
        match tokio::task::spawn_blocking(shared).await {
            Ok(Ok(true)) => tracing::warn!("{}", installed_before_message(requested)),
            Ok(Ok(false)) => {}
            Ok(Err(error)) => log::debug!("could not look for shared files of '{pinned}': {error}"),
            Err(error) => log::debug!("could not look for shared files of '{pinned}': {error}"),
        }
    }

    /// Checks every `writable` entry; nothing is checked without `read_only`.
    ///
    /// # Errors
    ///
    /// [`WritablePackageInvalid`] for a `writable` entry with a tag, a digest or a pattern.
    pub(crate) fn check(&self, default_registry: &str) -> Result<(), WritablePackageInvalid> {
        // Any name does: every entry is checked before the answer.
        let any = PackageRef::new_registry("any", default_registry);
        self.decide(&any, default_registry).map(|_| ())
    }

    /// The placement of the package the caller asked for as `requested`.
    ///
    /// # Errors
    ///
    /// [`WritablePackageInvalid`] for a `writable` entry with a tag, a digest or a pattern.
    pub fn decide(&self, requested: &PackageRef, default_registry: &str) -> Result<Placement, WritablePackageInvalid> {
        // Off means "as before this setting existed", so a bad entry must not fail anything here.
        if !self.read_only {
            return Ok(Placement::Plain);
        }
        // Every entry is checked before any answer, or a bad one is reported only for some packages.
        let mut listed = false;
        for entry in &self.writable {
            let name = parse_entry(entry, default_registry).map_err(|reason| WritablePackageInvalid {
                entry: entry.clone(),
                reason,
            })?;
            listed |= name.registry() == requested.registry() && name.repository() == requested.repository();
        }
        Ok(if listed {
            Placement::Writable
        } else {
            Placement::Protected
        })
    }
}

/// How to install again the listed package `requested`, installed before it was listed.
fn installed_before_message(requested: &PackageRef) -> String {
    // A digest alone has no name to install it by: the bare repository would install `latest`.
    let by_name = if requested.tag().is_none() && requested.digest().is_some() {
        String::new()
    } else {
        // `uninstall` refuses a digest, so the commands name the package without one.
        let name = requested.without_digest();
        format!("\n        installed by name       ocx package uninstall --purge {name} && ocx package install {name}")
    };
    format!(
        "{package} is listed in [packages] writable, but was installed before that\n\
         help: install it again{by_name}\n        \
         pinned by a project     ocx clean --force && ocx pull\n        \
         A package that is selected, or that another tag or package uses, stays in place until that is removed too.",
        package = requested.without_specifiers(),
    )
}

/// Whether a regular file below `content` has a second name; links are not entered. Stops at the first.
fn shares_files(content: &Path) -> std::io::Result<bool> {
    let mut directories = vec![content.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() && ocx_util::fs::link_count(&entry.path())? > 1 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// `entry` as a package name, or what is wrong with it.
fn parse_entry(entry: &str, default_registry: &str) -> Result<PackageRef, &'static str> {
    if entry.contains(['*', '?', '[', '{']) {
        return Err("is a pattern, name each package");
    }
    let name = PackageRef::parse_with_default_registry(entry, default_registry).map_err(|_| "is not a package name")?;
    if name.tag().is_some() {
        return Err("has a tag, name the package alone");
    }
    if name.digest().is_some() {
        return Err("has a digest, name the package alone");
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = "ocx.sh";

    fn decide(writable: &[&str], requested: &str) -> Result<Placement, WritablePackageInvalid> {
        let requested = PackageRef::parse_with_default_registry(requested, DEFAULT).expect("a package name");
        PackageProtection::new(true, writable.iter().map(|entry| (*entry).to_owned()).collect())
            .decide(&requested, DEFAULT)
    }

    #[test]
    fn a_digest_alone_prints_only_the_project_line() {
        let message = |name: &str| installed_before_message(&PackageRef::parse(name).expect("a package name"));
        let head = "ghcr.io/acme/flutter is listed in [packages] writable, but was installed before that\n\
                    help: install it again\n";
        let project = "        pinned by a project     ocx clean --force && ocx pull\n        \
                       A package that is selected, or that another tag or package uses, stays in place until that is \
                       removed too.";
        let by_name = |name: &str| {
            format!(
                "        installed by name       ocx package uninstall --purge {name} && ocx package install {name}\n"
            )
        };
        let digest = format!("@sha256:{}", "a".repeat(64));

        assert_eq!(
            message(&format!("ghcr.io/acme/flutter{digest}")),
            format!("{head}{project}")
        );
        assert_eq!(
            message(&format!("ghcr.io/acme/flutter:3{digest}")),
            format!("{head}{}{project}", by_name("ghcr.io/acme/flutter:3"))
        );
    }

    fn refused(entry: &str) {
        let error = decide(&[entry], "ghcr.io/acme/other:1").expect_err("a bad entry is refused");
        assert_eq!(error.entry, entry, "the error names the entry");
    }

    /// A listed name is writable under any tag; every other package is protected.
    #[test]
    fn c066_listed_name_is_writable() {
        let list = ["ghcr.io/acme/flutter"];
        assert_eq!(decide(&list, "ghcr.io/acme/flutter:3"), Ok(Placement::Writable));
        assert_eq!(decide(&list, "ghcr.io/acme/tool:3"), Ok(Placement::Protected));
        assert_eq!(decide(&list, "ocx.sh/acme/flutter:3"), Ok(Placement::Protected));
    }

    /// An entry without a registry takes the default registry.
    #[test]
    fn c066_entry_without_a_registry_takes_the_default() {
        let list = ["acme/flutter"];
        assert_eq!(decide(&list, "ocx.sh/acme/flutter:3"), Ok(Placement::Writable));
        assert_eq!(decide(&list, "ghcr.io/acme/flutter:3"), Ok(Placement::Protected));
    }

    /// A port is part of the registry, not a tag.
    #[test]
    fn c066_registry_port_is_not_a_tag() {
        let list = ["localhost:5000/acme/flutter"];
        assert_eq!(decide(&list, "localhost:5000/acme/flutter:3"), Ok(Placement::Writable));
    }

    #[test]
    fn c066_tag_is_refused() {
        refused("acme/flutter:3");
    }

    #[test]
    fn c066_digest_is_refused() {
        refused(&format!("acme/flutter@sha256:{}", "a".repeat(64)));
    }

    #[test]
    fn c066_pattern_is_refused() {
        refused("ghcr.io/acme/*");
    }

    /// Only a second name of a file counts, and a link out of the package is not entered.
    #[cfg(unix)]
    #[test]
    fn c068_a_file_with_a_second_name_is_shared() {
        let dir = tempfile::tempdir().unwrap();
        let (content, outside) = (dir.path().join("content"), dir.path().join("outside"));
        std::fs::create_dir_all(content.join("lib")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("file"), b"x").unwrap();
        std::fs::hard_link(outside.join("file"), outside.join("second")).unwrap();
        std::os::unix::fs::symlink(&outside, content.join("link")).unwrap();
        std::fs::write(content.join("lib/own"), b"x").unwrap();
        assert!(!shares_files(&content).unwrap());

        std::fs::hard_link(content.join("lib/own"), outside.join("third")).unwrap();
        assert!(shares_files(&content).unwrap());
    }

    /// `read_only = false` leaves every package as it is, listed or not.
    #[test]
    fn c066_without_read_only_nothing_changes() {
        let protection = PackageProtection::new(false, vec!["ghcr.io/acme/flutter".to_owned()]);
        for name in ["ghcr.io/acme/flutter:3", "ghcr.io/acme/tool:3"] {
            let requested = PackageRef::parse(name).expect("a package name");
            assert_eq!(protection.decide(&requested, DEFAULT), Ok(Placement::Plain), "{name}");
        }
    }
}
