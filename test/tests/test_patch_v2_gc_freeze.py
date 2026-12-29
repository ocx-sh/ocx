# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `patch.v2` pins, garbage collection, `patch freeze`, `ocx export` and `ocx import`.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.12.3 to 7.12.6, 9.6, 9.7,
15.8). All nineteen ADR 15.8 acceptance cases live here.

Written ahead of the implementation: every assertion follows the ADR, never what a
binary happens to print. Exit codes and slugs are the ADR 9.7 table; report fields
are the ADR 7.14 shapes; state paths are the ADR 7.12.1 layout.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from dataclasses import dataclass
from itertools import count
from pathlib import Path

import pytest

from src import chains, documents
from src.documents import condition, rule, rule_set
from src.export_dir import MARKER, blob_data_files, read_marker
from src.helpers import make_package
from src.index_signing import toml_inline
from src.registry import fetch_manifest_digest, fetch_manifest_from_registry
from src.registry_guard import RegistryGuard
from src.runner import OcxRunner, PackageInfo
from tests.fixtures import cosign

pytestmark = pytest.mark.command(
    "patch_freeze", "clean", "export", "import", "patch_sync"
)

KEY_PASSWORD = "ocxtest-gc-freeze"
SNAPSHOT_FILE = "patches.snapshot.json"


# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class Rig:
    """Companions, bases and rule sets under one unique prefix, plus the host config that names the sources."""

    def __init__(self, ocx: OcxRunner, prefix: str, rules, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.rules = rules
        self.tmp = tmp_path
        self._n = count()

    def companion(self, name: str, value: str = "on") -> str:
        """An env-only companion whose public variable is `CMP_<NAME>`; returns its reference."""
        repo = f"{self.prefix}_c_{name}"
        make_package(
            self.ocx,
            repo,
            "1.0.0",
            self.tmp,
            bins=[],
            env=[
                {
                    "key": f"CMP_{name.upper()}",
                    "type": "constant",
                    "value": value,
                    "visibility": "public",
                }
            ],
            cascade=False,
            platform="any",
        )
        return f"{self.ocx.registry}/{repo}:1.0.0"

    def base(self, tag: str = "17.0.9", *, install: bool = True) -> PackageInfo:
        """A base package under a repository of its own; installed unless `install` is false."""
        repo = f"{self.prefix}_b{next(self._n)}"
        pkg = make_package(self.ocx, repo, tag, self.tmp, cascade=False)
        if install:
            self.ocx.plain("package", "install", pkg.short)
        return pkg

    def use(self, *sources: str) -> None:
        """Point the `$OCX_HOME` tier at the rule-set sources."""
        chains.write_facts(self.ocx, {}, sources)

    def env(self, base: PackageInfo, *flags: str) -> dict[str, str]:
        result = self.ocx.run(*flags, "package", "env", base.short)
        return {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}

    def sync(self, *, check: bool = True):
        return self.ocx.run("patch", "sync", check=check)

    def push(self, toml: str, tag: str = "1.0.0", **kwargs):
        return documents.push_rule_set(
            self.ocx, self.rules.ref(tag), toml, self.rules.directory, **kwargs
        )

    def other_rule_set(self, name: str, tag: str = "1.0.0") -> tuple[str, Path]:
        """A second rule-set repository; returns its reference and the scratch directory it pushes from."""
        directory = self.tmp / f"rules-{name}"
        directory.mkdir(exist_ok=True)
        return f"{self.ocx.registry}/{self.prefix}_rules_{name}:{tag}", directory


@pytest.fixture()
def rig(ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path) -> Rig:
    return Rig(ocx, unique_repo, rule_set_repo, tmp_path)


def error_of(result) -> dict:
    return json.loads(result.stdout)["error"]


def glob_of(base: PackageInfo) -> str:
    return condition("package:identifier", "glob", f"*/{base.repo}")


def rule_for(base: PackageInfo, companion: str, name: str = "r") -> str:
    return rule(name, [companion], [glob_of(base)])


def published(rig: Rig, name: str = "a", tag: str = "1.0.0", **push_kwargs):
    """One companion, one installed base, a rule set applying the one to the other, and the source configured."""
    companion = rig.companion(name)
    base = rig.base()
    rig.push(rule_set(rule_for(base, companion)), tag, cascade=True, **push_kwargs)
    rig.use(rig.rules.ref(tag))
    return base, companion


def manifest_digest(registry: str, repo: str, tag: str) -> str:
    return fetch_manifest_digest(registry, repo, tag)


def config_digest(registry: str, repo: str, tag: str) -> str:
    return fetch_manifest_from_registry(registry, repo, tag)["config"]["digest"]


def blob_entries(home: Path, digest: str) -> list[Path]:
    """The `blobs/<registry>/<alg>/<2hex>/<30hex>` entries of `digest` (ADR store layout)."""
    algorithm, hex_part = digest.split(":", 1)
    return sorted(
        (home / "blobs").glob(f"*/{algorithm}/{hex_part[:2]}/{hex_part[2:32]}")
    )


def drop_blobs(home: Path, *digests: str) -> None:
    for digest in digests:
        entries = blob_entries(home, digest)
        assert entries, f"setup: no blob for {digest} under {home / 'blobs'}"
        for entry in entries:
            shutil.rmtree(entry)


def pins_root(home: Path) -> Path:
    return home / "state" / "patch-rule-sets" / "pins"


def pin_files(home: Path, prefix: str = "") -> list[Path]:
    """Pin files under the pin tree, optionally only `tag.*` or `digest.*`."""
    root = pins_root(home)
    if not root.exists():
        return []
    return sorted(p for p in root.rglob(f"{prefix}*.json"))


def freeze(
    ocx: OcxRunner,
    *flags: str,
    cwd: Path | None = None,
    env_overlay: dict[str, str] | None = None,
) -> tuple[dict, dict]:
    """`ocx --global patch freeze` (or in a project `cwd`); returns the report and the parsed snapshot file."""
    args = [str(ocx.binary), "--format", "json", *([] if cwd else ["--global"])]
    result = subprocess.run(
        [*args, "patch", "freeze", *flags],
        capture_output=True,
        text=True,
        env={**ocx.env, **(env_overlay or {})},
        cwd=cwd,
        check=False,
    )
    assert result.returncode == 0, f"setup: patch freeze failed:\n{result.stderr}"
    report = json.loads(result.stdout)
    return report, json.loads(Path(report["path"]).read_text())


def with_snapshot(path: Path) -> dict[str, str]:
    return {"OCX_PATCH_SNAPSHOT": str(path)}


def orphan_content(rig: Rig) -> Path:
    """An installed-then-uninstalled package: only a working `ocx clean` removes its content."""
    pkg = rig.base(install=False)
    installed = rig.ocx.json("package", "install", pkg.short)["items"]
    content = Path(installed[0]["path"]).resolve()
    rig.ocx.plain("package", "uninstall", pkg.short)
    assert content.exists(), "setup: uninstall must leave the content for clean"
    return content


def clean(ocx: OcxRunner, **kwargs) -> subprocess.CompletedProcess[str]:
    result = ocx.run("clean", format=None, check=False, **kwargs)
    assert result.returncode == 0, f"ocx clean failed:\n{result.stderr}"
    return result


@dataclass(frozen=True, slots=True)
class Key:
    private: Path
    public: Path


def make_key(directory: Path) -> Key:
    directory.mkdir(parents=True, exist_ok=True)
    try:
        result = cosign.run(
            directory, "generate-key-pair", env={"COSIGN_PASSWORD": KEY_PASSWORD}
        )
    except cosign.CosignUnavailable as unavailable:
        pytest.skip(f"the locked toolchain has no cosign for this host: {unavailable}")
    assert result.returncode == 0, f"cosign generate-key-pair failed: {result.stderr}"
    return Key(directory / "cosign.key", directory / "cosign.pub")


@pytest.fixture()
def key_a(tmp_path: Path) -> Key:
    return make_key(tmp_path / "key_a")


@pytest.fixture()
def key_b(tmp_path: Path) -> Key:
    return make_key(tmp_path / "key_b")


def signed(key: Key) -> dict:
    """`Rig.push` keyword arguments that sign the rule set with `key`."""
    return {
        "sign": documents.sign_args(key.private),
        "env_overlay": {"OCX_KEY_PASSWORD": KEY_PASSWORD},
    }


def policy_config(ocx: OcxRunner, rules_repo: str, key: Key, *sources: str) -> None:
    """`$OCX_HOME/config.toml` with a key policy over the rule-set repository (and the sources)."""
    body = (
        f'[[trust.policy]]\nscope = "{ocx.registry}/{rules_repo}"\n'
        f'signers = [{{ kind = "key", key = {json.dumps(str(key.public))} }}]\n'
    )
    if sources:
        body += chains.toml_sources(sources)
    chains.write_home_config(ocx, body)


# ---------------------------------------------------------------------------
# ocx clean (ADR 7.12.4)
# ---------------------------------------------------------------------------


def test_clean_keeps_rule_set_blobs_named_by_pins(rig: Rig) -> None:
    base, _ = published(rig)
    rig.sync()
    manifest = manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    config = config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    assert blob_entries(rig.ocx.ocx_home, manifest) and blob_entries(
        rig.ocx.ocx_home, config
    ), "setup: sync must have stored both blobs"
    orphan = orphan_content(rig)

    clean(rig.ocx)

    assert not orphan.exists(), "control: clean collected the unreferenced package"
    assert blob_entries(rig.ocx.ocx_home, manifest), "the pinned manifest is a root"
    assert blob_entries(rig.ocx.ocx_home, config), "so is the config blob it names"
    assert "CMP_A" in rig.env(base, "--offline")


def test_clean_keeps_companions_named_by_rooted_rule_sets(rig: Rig) -> None:
    named = rig.companion("a")
    unmatched = rig.companion("b")
    base = rig.base()
    rig.push(
        rule_set(
            rule_for(base, named, "hit"),
            rule("never", [unmatched], [condition("fact:site", "literal", "nowhere")]),
        )
    )
    rig.use(rig.rules.ref())
    rig.sync()

    clean(rig.ocx)

    assert "CMP_A" in rig.env(base, "--offline"), (
        "a companion a rooted rule set names survives clean and composes offline"
    )


def test_clean_collects_rule_set_only_an_unnamed_digest_pin_names(rig: Rig) -> None:
    published(rig)
    rig.sync()
    manifest = manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    config = config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    _, snapshot = freeze(rig.ocx)
    snapshot_path = rig.ocx.ocx_home / SNAPSHOT_FILE
    assert snapshot["version"] == 3, "setup: the freeze must record a version 3 world"
    assert pin_files(rig.ocx.ocx_home, "digest."), "setup: freeze writes a digest pin"
    for tag_pin in pin_files(rig.ocx.ocx_home, "tag."):
        tag_pin.unlink()
    rig.use()

    clean(rig.ocx, env_overlay=with_snapshot(snapshot_path))
    assert blob_entries(rig.ocx.ocx_home, manifest), (
        "a digest pin the active snapshot names is a root"
    )

    clean(rig.ocx)
    assert not blob_entries(rig.ocx.ocx_home, manifest), "nothing names it: collected"
    assert not blob_entries(rig.ocx.ocx_home, config)
    assert pin_files(rig.ocx.ocx_home, "digest."), "pin files are never removed"


def test_clean_unreadable_pin_retains_all(rig: Rig) -> None:
    published(rig)
    rig.sync()
    orphan = orphan_content(rig)
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.write_bytes(b"\x00{ not a pin")

    result = clean(rig.ocx)

    assert orphan.exists(), "an unreadable pin fails closed: nothing is collected"
    assert result.returncode == 0


def test_clean_with_a_snapshot_variable_naming_no_file_fails_closed(rig: Rig) -> None:
    published(rig)
    rig.sync()
    orphan = orphan_content(rig)
    missing = rig.ocx.ocx_home / "no-such-snapshot.json"

    result = rig.ocx.run(
        "clean", format=None, check=False, env_overlay=with_snapshot(missing)
    )

    assert result.returncode == 65, "the same exit as a malformed snapshot"
    assert str(missing) in result.stderr and "OCX_PATCH_SNAPSHOT" in result.stderr, (
        result.stderr
    )
    assert orphan.exists(), "clean never ran, so nothing was collected"
    dry = rig.ocx.run(
        "clean",
        "--dry-run",
        format=None,
        check=False,
        env_overlay=with_snapshot(missing),
    )
    assert dry.returncode == 65, "a dry run refuses too, it lists no removals"


def unrooted_digest_pin(rig: Rig) -> tuple[Path, str]:
    """A frozen rule set whose tag pin is gone and whose source is no longer named: only the snapshot roots it."""
    published(rig)
    rig.sync()
    manifest = manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    freeze(rig.ocx)
    for tag_pin in pin_files(rig.ocx.ocx_home, "tag."):
        tag_pin.unlink()
    rig.use()
    return rig.ocx.ocx_home / SNAPSHOT_FILE, manifest


@pytest.mark.parametrize("flags", [(), ("--dry-run",)])
def test_clean_warns_about_digest_pinned_rule_sets_no_snapshot_roots(
    rig: Rig, flags: tuple[str, ...]
) -> None:
    snapshot, _ = unrooted_digest_pin(rig)

    result = rig.ocx.run("clean", *flags, format=None, check=False)

    assert result.returncode == 0, result.stderr
    assert "1 digest-pinned rule set is not rooted" in result.stderr, result.stderr
    assert "OCX_PATCH_SNAPSHOT" in result.stderr, result.stderr
    kept = rig.ocx.run(
        "clean", *flags, format=None, check=False, env_overlay=with_snapshot(snapshot)
    )
    assert "not rooted" not in kept.stderr, (
        "the snapshot roots it: nothing to warn about"
    )


def test_clean_does_not_warn_for_the_digest_pin_a_freeze_copied(rig: Rig) -> None:
    published(rig)
    rig.sync()
    freeze(rig.ocx)

    result = rig.ocx.run("clean", format=None, check=False)

    assert "not rooted" not in result.stderr, "a tag pin roots the same digest"


def test_clean_malformed_pin_warning_names_the_source_before_the_file(
    rig: Rig,
) -> None:
    published(rig)
    rig.sync()
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.write_bytes(b"\x00{ not a pin")

    result = rig.ocx.run("clean", format=None, check=False)

    source = rig.rules.ref("1.0.0")
    assert source in result.stderr and str(pin) in result.stderr, result.stderr
    assert result.stderr.index(source) < result.stderr.index(str(pin)), result.stderr


def companion_pin_files(home: Path) -> list[Path]:
    root = home / "state" / "patch-companions"
    return sorted(root.rglob("*.json")) if root.exists() else []


def test_clean_unknown_format_pin_retains_all(rig: Rig) -> None:
    published(rig)
    rig.sync()
    orphan = orphan_content(rig)
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.write_text('{"format":99,"reference":"x","digest":"sha256:00"}')

    clean(rig.ocx)

    assert orphan.exists(), "a newer ocx's pin is unreadable here: nothing is collected"
    assert rig.rules.repo and pin.is_file()


def test_clean_directory_in_a_pin_path_retains_all_and_sync_replaces_it(
    rig: Rig,
) -> None:
    published(rig)
    rig.sync()
    orphan = orphan_content(rig)
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.unlink()
    pin.mkdir()

    clean(rig.ocx)
    assert orphan.exists(), (
        "a directory where a pin belongs is unreadable: keep everything"
    )

    rig.sync()
    assert pin.is_file(), "sync replaces the directory with the pin"


@pytest.mark.parametrize("garbage", ["{{", ""])
def test_clean_unreadable_companion_pin_retains_all(rig: Rig, garbage: str) -> None:
    published(rig)
    rig.sync()
    (record,) = companion_pin_files(rig.ocx.ocx_home)
    record.write_text(garbage)
    orphan = orphan_content(rig)

    clean(rig.ocx)

    assert orphan.exists(), "a companion pin that cannot be read keeps everything"


def test_clean_leaves_config_chain_state(
    rig: Rig, config_v2_chain, ocx: OcxRunner
) -> None:
    chain = config_v2_chain({"org": []}, bodies={"org": chains.toml_facts({"a": "b"})})
    chains.seed_managed(ocx, chain.ref("org"))
    ocx.run("config", "update")
    state = ocx.ocx_home / "state" / "config-chain"
    before = {p: p.read_bytes() for p in state.rglob("*") if p.is_file()}
    assert state.joinpath("current.toml").is_file(), "setup: the refresh wrote a chain"
    orphan_content(rig)

    clean(ocx)

    after = {p: p.read_bytes() for p in state.rglob("*") if p.is_file()}
    assert after == before, "clean never walks or collects config-chain state"


def test_clean_runs_when_required_managed_chain_is_unusable(
    rig: Rig, ocx: OcxRunner, unique_repo: str
) -> None:
    """`required = true` with no usable stored chain must not fence `clean` (ADR 7.12.4 recovery command)."""
    orphan = orphan_content(rig)
    chains.write_home_config(
        ocx,
        f'[managed]\nsource = "{ocx.registry}/{unique_repo}_managed:v1"\nrequired = true\n',
    )

    result = ocx.run("--offline", "clean", format=None, check=False)

    assert result.returncode == 0, f"clean must run without the chain:\n{result.stderr}"
    assert not orphan.exists(), "clean reclaimed the orphan"


# ---------------------------------------------------------------------------
# Compose and pins (ADR 7.12.3)
# ---------------------------------------------------------------------------


def test_compose_restores_missing_rule_set_blob_by_pinned_digest(rig: Rig) -> None:
    old = rig.companion("old")
    new = rig.companion("new")
    base = rig.base()
    rig.push(rule_set(rule_for(base, old)), "1.0.0", cascade=True)
    rig.use(rig.rules.ref("1"))
    rig.sync()
    manifest = manifest_digest(rig.ocx.registry, rig.rules.repo, "1")
    config = config_digest(rig.ocx.registry, rig.rules.repo, "1")
    drop_blobs(rig.ocx.ocx_home, manifest, config)
    rig.push(rule_set(rule_for(base, new)), "1.1.0", cascade=True)

    env = rig.env(base)

    assert "CMP_OLD" in env, "the pinned digest is fetched again, not the moved tag"
    assert "CMP_NEW" not in env, "a compose never resolves the tag"
    assert blob_entries(rig.ocx.ocx_home, manifest)
    assert blob_entries(rig.ocx.ocx_home, config)


def test_compose_offline_with_missing_rule_set_blob_fails_unsynced(rig: Rig) -> None:
    base, _ = published(rig)
    rig.sync()
    drop_blobs(
        rig.ocx.ocx_home,
        manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
        config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
    )

    result = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    assert result.returncode == 78
    assert error_of(result)["detail"] == "patch_source_unsynced"


def drop_rule_set_blobs(rig: Rig) -> None:
    drop_blobs(
        rig.ocx.ocx_home,
        manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
        config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
    )


def test_unsynced_offline_names_going_online_not_a_refused_sync(rig: Rig) -> None:
    base, _ = published(rig)
    rig.sync()
    drop_rule_set_blobs(rig)

    result = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    message = error_of(result)["message"]
    assert result.returncode == 78
    assert "while online" in message, message
    assert message.count("ocx patch sync") == 1, f"the remedy is said once: {message}"


def test_unsynced_under_a_snapshot_names_the_import_remedy(rig: Rig) -> None:
    base, _ = published(rig)
    rig.sync()
    freeze(rig.ocx)
    drop_rule_set_blobs(rig)

    result = rig.ocx.run(
        "--offline",
        "package",
        "env",
        base.short,
        check=False,
        env_overlay=with_snapshot(rig.ocx.ocx_home / SNAPSHOT_FILE),
    )

    message = error_of(result)["message"]
    assert result.returncode == 78
    assert "ocx import" in message and "OCX_PATCH_SNAPSHOT" in message, message
    assert "ocx patch sync" not in message, message


def test_offline_unsynced_with_digest_pins_names_the_snapshot_and_import(
    rig: Rig,
) -> None:
    base, _ = published(rig)
    rig.sync()
    freeze(rig.ocx)
    for pin in pin_files(rig.ocx.ocx_home, "tag."):
        pin.unlink()
    drop_rule_set_blobs(rig)

    result = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    message = error_of(result)["message"]
    assert result.returncode == 78
    assert "OCX_PATCH_SNAPSHOT" in message and "ocx import" in message, message


def test_malformed_pin_error_names_the_source_not_the_pin_file(rig: Rig) -> None:
    base, _ = published(rig)
    rig.sync()
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.write_bytes(b"\x00{ not a pin")

    result = rig.ocx.run("package", "env", base.short, check=False)

    message = error_of(result)["message"]
    assert result.returncode == 78
    assert f"rule source '{rig.rules.ref('1.0.0')}'" in message, message
    assert str(pin) in message, message


def test_unreadable_pin_names_the_file_and_the_remedy(rig: Rig) -> None:
    if sys.platform == "win32":
        pytest.skip("POSIX mode bits do not gate reads on Windows")
    if os.geteuid() == 0:
        pytest.skip("running as root: `chmod 000` does not deny a read")
    base, _ = published(rig)
    rig.sync()
    (pin,) = pin_files(rig.ocx.ocx_home, "tag.")
    pin.chmod(0o000)
    try:
        result = rig.ocx.run("package", "env", base.short, check=False)
    finally:
        pin.chmod(0o644)

    message = error_of(result)["message"]
    assert str(pin) in message and "permissions" in message, message


@pytest.mark.parametrize("damage", ["truncate", "overwrite"])
def test_sync_refetches_a_torn_rule_set_blob(rig: Rig, damage: str) -> None:
    base, _ = published(rig)
    rig.sync()
    config = config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    (entry,) = blob_entries(rig.ocx.ocx_home, config)
    data = entry / "data"
    data.write_bytes(
        data.read_bytes()[:5] if damage == "truncate" else b"x" * data.stat().st_size
    )
    torn = rig.ocx.run("--offline", "package", "env", base.short, check=False)
    assert torn.returncode == 78, "setup: the torn blob must refuse the compose"

    rig.sync()

    assert "CMP_A" in rig.env(base, "--offline"), (
        "the remedy the refusal names must repair it"
    )


@pytest.mark.parametrize("garbage", ["", "{{"])
def test_sync_rewrites_an_unreadable_digest_pin(rig: Rig, garbage: str) -> None:
    published(rig)
    rig.sync()
    freeze(rig.ocx)
    (pin,) = pin_files(rig.ocx.ocx_home, "digest.")
    pin.write_text(garbage)
    stuck = rig.ocx.run("patch", "freeze", check=False)
    assert stuck.returncode == 78, "setup: the torn digest pin must stop freeze"

    rig.sync()

    freeze(rig.ocx)


def test_sync_counts_distinct_companions(rig: Rig) -> None:
    companion = rig.companion("a")
    base = rig.base()
    rig.push(rule_set(rule_for(base, companion)), cascade=True)
    rig.use(rig.rules.ref("1.0.0"))

    report = rig.ocx.json("patch", "sync")

    assert report["installed_companion_count"] == 1, report


def test_compose_admits_unpinned_source_when_online(rig: Rig) -> None:
    base, _ = published(rig)
    assert not pin_files(rig.ocx.ocx_home), "setup: no sync has run"

    assert "CMP_A" in rig.env(base), "discovery admits a source with no pin"

    assert pin_files(rig.ocx.ocx_home, "tag."), "and records the pin"


# ---------------------------------------------------------------------------
# ocx patch freeze (ADR 7.12.5)
# ---------------------------------------------------------------------------


def test_freeze_v1_world_writes_version_2(rig: Rig, ocx: OcxRunner) -> None:
    companion_repo = f"{rig.prefix}_v1c"
    companion = make_package(
        ocx,
        companion_repo,
        "1.0.0",
        rig.tmp,
        bins=[],
        env=[
            {
                "key": "V1_CA",
                "type": "constant",
                "value": "/certs/v1.pem",
                "visibility": "public",
            }
        ],
        cascade=True,
        platform="any",
    )
    base = rig.base(install=False)
    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{ocx.registry}/{rig.prefix}_v1p"\nrequired = false\n'
    )
    descriptor = rig.tmp / "descriptor.json"
    descriptor.write_text(
        json.dumps(
            {"version": 1, "rules": [{"match": "*", "packages": [companion.fq]}]}
        )
    )
    ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)
    ocx.plain("package", "install", base.short)

    report, snapshot = freeze(ocx)

    assert report["snapshot_version"] == 2
    assert report["world"] == "v1"
    assert snapshot["version"] == 2, "every 0.6.x reads version 2"
    assert {"companions", "descriptors"} <= snapshot.keys()
    assert "rule_sets" not in snapshot


def test_freeze_v2_world_without_sources_writes_version_2(
    config_v2_chain, ocx: OcxRunner
) -> None:
    chain = config_v2_chain({"org": []}, bodies={"org": chains.toml_facts({"a": "b"})})
    chains.seed_managed(ocx, chain.ref("org"))
    ocx.run("config", "update")

    report, snapshot = freeze(ocx)

    assert report["snapshot_version"] == 2
    assert snapshot == {"version": 2, "companions": {}, "descriptors": {}}, (
        "both keys written, both empty: 0.6.x requires both"
    )


def test_freeze_v2_world_with_sources_writes_version_3_ordered_list(rig: Rig) -> None:
    base, _ = published(rig)
    second_ref, second_dir = rig.other_rule_set("second", "2.0.0")
    other = rig.companion("b")
    documents.push_rule_set(
        rig.ocx, second_ref, rule_set(rule_for(base, other, "s")), second_dir
    )
    rig.use(rig.rules.ref(), second_ref)
    rig.sync()

    report, snapshot = freeze(rig.ocx)

    assert report["snapshot_version"] == 3
    assert report["world"] == "v2"
    assert snapshot["version"] == 3
    assert "descriptors" not in snapshot
    second_repo = second_ref.split("/", 1)[1].rsplit(":", 1)[0]
    assert snapshot["rule_sets"] == [
        {
            "source": rig.rules.ref(),
            "digest": manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
        },
        {
            "source": second_ref,
            "digest": manifest_digest(rig.ocx.registry, second_repo, "2.0.0"),
        },
    ], "the full written source and the compose order, one entry per source"
    assert isinstance(snapshot["companions"], dict)


def test_freeze_two_tags_same_repository_keeps_nearer_only(
    rig: Rig, tmp_path: Path
) -> None:
    far = rig.companion("far")
    near = rig.companion("near")
    base = rig.base()
    rig.push(rule_set(rule_for(base, far)), "1.0.0")
    rig.push(rule_set(rule_for(base, near)), "2.0.0")
    rig.use(rig.rules.ref("1.0.0"))
    nearer = tmp_path / "nearer.toml"
    nearer.write_text(chains.toml_sources([rig.rules.ref("2.0.0")]))
    rig.ocx.env["OCX_CONFIG"] = str(nearer)
    rig.sync()

    _, snapshot = freeze(rig.ocx)

    assert snapshot["version"] == 3
    assert snapshot["rule_sets"] == [
        {
            "source": rig.rules.ref("2.0.0"),
            "digest": manifest_digest(rig.ocx.registry, rig.rules.repo, "2.0.0"),
        }
    ], "one repository is one source; the nearer reference wins"


def test_freeze_under_an_active_snapshot_records_the_host_not_the_snapshot(
    rig: Rig, tmp_path: Path
) -> None:
    published(rig)
    rig.sync()
    _, first = freeze(rig.ocx)
    assert first["version"] == 3 and first["rule_sets"], "setup: a populated snapshot"
    snapshot_path = rig.ocx.ocx_home / SNAPSHOT_FILE
    stale = tmp_path / "stale.snapshot.json"
    stale.write_text(json.dumps({"version": 2, "companions": {}, "descriptors": {}}))

    for active in (snapshot_path, stale):
        report, again = freeze(rig.ocx, env_overlay=with_snapshot(active))
        assert again == first, f"freeze under {active.name} must re-read the host"
        assert report["snapshot_version"] == 3
        assert report["world"] == "v2"


# A rule that never matches a base, so no companion is fetched: a registry that requires signatures would refuse an unsigned one.
NO_COMPANION_RULE = rule(
    "none",
    ["companion.invalid/never/published:1.0.0"],
    [condition("package:identifier", "glob", "*/never")],
)


def seed_requiring_signatures_for(
    rig: Rig, key: Key, named_ref: str, *, signed_by_key: bool = True
) -> None:
    """A managed seed document that names `named_ref` and requires signatures on its registry."""
    registry = rig.ocx.registry
    scope = named_ref.rsplit(":", 1)[0]
    body = f'[patches]\nsources = ["{named_ref}"]\n\n[registries."{registry}"]\nsignatures = "required"\n'
    if signed_by_key:
        pem = key.public.read_text(encoding="utf-8")
        body += (
            f'\n[[trust.policy]]\nscope = "{scope}"\n'
            f"signers = [{toml_inline({'kind': 'key', 'key_pem': pem})}]\n"
        )
    seed = f"{registry}/{rig.prefix}_seed:1.0.0"
    documents.push_config_v2(rig.ocx, seed, body, rig.tmp / "seed")
    chains.seed_managed(rig.ocx, seed)


def test_freeze_requires_a_signature_only_for_the_source_a_chain_document_names(
    rig: Rig, key_a: Key
) -> None:
    """A document that names one rule set and requires signatures does not make an unsigned sibling on the same registry unfreezable."""
    rig.push(rule_set(NO_COMPANION_RULE), cascade=True, **signed(key_a))
    sibling_ref, sibling_dir = rig.other_rule_set("sibling")
    documents.push_rule_set(
        rig.ocx, sibling_ref, rule_set(NO_COMPANION_RULE), sibling_dir
    )
    seed_requiring_signatures_for(rig, key_a, rig.rules.ref())
    chains.write_home_config(rig.ocx, chains.toml_sources([sibling_ref]))
    rig.ocx.run("config", "update")
    synced = json.loads(rig.sync().stdout)["rule_sets"]
    assert {row["source"] for row in synced} == {rig.rules.ref(), sibling_ref}, (
        "setup: the named source and the sibling are both pinned"
    )

    _, snapshot = freeze(rig.ocx)

    assert {entry["source"] for entry in snapshot["rule_sets"]} == {
        rig.rules.ref(),
        sibling_ref,
    }, "the unsigned sibling freezes: the requirement reaches only the named source"


def test_freeze_refuses_an_unsigned_pin_of_the_source_a_chain_document_names(
    rig: Rig, key_a: Key
) -> None:
    rig.push(rule_set(NO_COMPANION_RULE), cascade=True)
    rig.use(rig.rules.ref())
    rig.sync()
    seed_requiring_signatures_for(rig, key_a, rig.rules.ref(), signed_by_key=False)
    rig.ocx.run("config", "update", check=False)

    result = rig.ocx.run("patch", "freeze", check=False)

    assert result.returncode == 78, result.stderr
    assert error_of(result)["detail"] == "patch_source_unsynced"
    assert "signatures are required" in result.stdout + result.stderr


def test_frozen_v3_uses_only_pinned_rule_sets_offline(
    rig: Rig, registry_guard: RegistryGuard
) -> None:
    base, _ = published(rig, tag="1.0.0")
    rig.sync()
    _, _ = freeze(rig.ocx)
    snapshot_path = rig.ocx.ocx_home / SNAPSHOT_FILE
    later = rig.companion("later")
    added = rig.companion("added")
    rig.push(rule_set(rule_for(base, later, "later")), "1.1.0", cascade=True)
    second_ref, second_dir = rig.other_rule_set("added")
    documents.push_rule_set(
        rig.ocx, second_ref, rule_set(rule_for(base, added, "added")), second_dir
    )
    rig.use(rig.rules.ref("1"), second_ref)
    rig.sync()
    assert {"CMP_LATER", "CMP_ADDED"} <= set(rig.env(base)), (
        "setup: the live world sees both changes"
    )

    registry_guard.deny(rig.ocx)
    env = rig.env(base, "--offline")
    result = subprocess.run(
        [
            str(rig.ocx.binary),
            "--format",
            "json",
            "--offline",
            "package",
            "env",
            base.short,
        ],
        capture_output=True,
        text=True,
        env={**rig.ocx.env, **with_snapshot(snapshot_path)},
        check=False,
    )

    assert result.returncode == 0, result.stderr
    frozen = {e["key"] for e in json.loads(result.stdout)["items"]}
    assert "CMP_A" in frozen
    assert not {"CMP_LATER", "CMP_ADDED"} & frozen, (
        "exactly the listed rule sets apply, at their frozen digests"
    )
    assert "CMP_LATER" in env, "control: the same offline compose without the snapshot"
    assert registry_guard.count == 0, registry_guard.requests


@pytest.mark.requires_testing_build
def test_frozen_v3_missing_system_source_refused(rig: Rig, tmp_path: Path) -> None:
    base, _ = published(rig)
    sys_ref, sys_dir = rig.other_rule_set("system")
    system_companion = rig.companion("sys")
    documents.push_rule_set(
        rig.ocx, sys_ref, rule_set(rule_for(base, system_companion, "sys")), sys_dir
    )
    system = tmp_path / "system-config.toml"
    system.write_text(chains.toml_sources([sys_ref]))
    rig.ocx.env["__OCX_TESTING_SYSTEM_CONFIG"] = str(system)
    rig.sync()
    _, snapshot = freeze(rig.ocx)
    assert {e["source"] for e in snapshot["rule_sets"]} == {sys_ref, rig.rules.ref()}, (
        "setup: both sources are frozen"
    )
    snapshot["rule_sets"] = [e for e in snapshot["rule_sets"] if e["source"] != sys_ref]
    path = rig.ocx.ocx_home / SNAPSHOT_FILE
    path.write_text(json.dumps(snapshot))

    result = rig.ocx.run(
        "--offline",
        "package",
        "env",
        base.short,
        check=False,
        env_overlay=with_snapshot(path),
    )

    assert result.returncode == 78
    assert error_of(result)["detail"] == "patch_source_unsynced"
    assert "patch freeze" in result.stdout + result.stderr, (
        "the remedy names the freeze"
    )


def test_frozen_v3_missing_rule_set_fetched_and_admitted_online(
    rig: Rig, registry_guard: RegistryGuard
) -> None:
    base, _ = published(rig)
    rig.sync()
    freeze(rig.ocx)
    path = rig.ocx.ocx_home / SNAPSHOT_FILE
    manifest = manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    drop_blobs(
        rig.ocx.ocx_home,
        manifest,
        config_digest(rig.ocx.registry, rig.rules.repo, "1.0.0"),
    )
    for pin in pin_files(rig.ocx.ocx_home):
        pin.unlink()
    overlay = with_snapshot(path)

    offline = rig.ocx.run(
        "--offline", "package", "env", base.short, check=False, env_overlay=overlay
    )
    assert offline.returncode == 79, "neither admitted nor fetchable"
    assert error_of(offline)["detail"] == "patch_snapshot_descriptor_missing"

    rig.ocx.run("package", "install", base.short, env_overlay=overlay)

    assert blob_entries(rig.ocx.ocx_home, manifest), "fetched by digest"
    assert pin_files(rig.ocx.ocx_home, "digest."), (
        "and admitted by an installing command"
    )
    registry_guard.deny(rig.ocx)
    again = rig.ocx.run("--offline", "package", "env", base.short, env_overlay=overlay)
    assert "CMP_A" in {e["key"] for e in json.loads(again.stdout)["items"]}


# ---------------------------------------------------------------------------
# ocx export and ocx import (ADR 7.12.6)
# ---------------------------------------------------------------------------


@dataclass
class Carried:
    """A connected host's frozen project and its export, ready to import."""

    project: Path
    clone: Path
    export_dir: Path
    base: PackageInfo
    rules_repo: str


def run_in(
    ocx: OcxRunner, cwd: Path, *args: str, check: bool = False
) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", *args],
        capture_output=True,
        text=True,
        env=dict(ocx.env),
        cwd=cwd,
        check=False,
    )
    if check:
        assert result.returncode == 0, f"ocx {' '.join(args)} failed:\n{result.stderr}"
    return result


def carried(rig: Rig, key: Key, tmp_path: Path, *export_flags: str) -> Carried:
    """Sign a rule set, freeze a locked project that uses it, and export that project."""
    companion = rig.companion("a")
    base = rig.base()
    rig.push(rule_set(rule_for(base, companion)), **signed(key))
    policy_config(rig.ocx, rig.rules.repo, key, rig.rules.ref())
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\n{base.repo} = "{rig.ocx.registry}/{base.repo}:{base.tag}"\n'
    )
    run_in(rig.ocx, project, "lock", check=True)
    run_in(rig.ocx, project, "pull", check=True)
    rig.sync()
    frozen = run_in(rig.ocx, project, "patch", "freeze", check=True)
    snapshot = Path(json.loads(frozen.stdout)["path"])
    assert snapshot == project / SNAPSHOT_FILE, (
        "setup: the freeze lands beside the lock"
    )
    assert json.loads(snapshot.read_text())["version"] == 3
    rig.ocx.env["OCX_PATCH_SNAPSHOT"] = str(snapshot)
    export_dir = tmp_path / "export"
    run_in(rig.ocx, project, "export", "-o", str(export_dir), *export_flags, check=True)
    clone = tmp_path / "clone"
    clone.mkdir()
    for name in ("ocx.toml", "ocx.lock", SNAPSHOT_FILE):
        shutil.copy(project / name, clone / name)
    return Carried(project, clone, export_dir, base, rig.rules.repo)


def receiving_home(
    ocx: OcxRunner, tmp_path: Path, name: str, rules_repo: str, key: Key, clone: Path
) -> OcxRunner:
    home = tmp_path / name
    home.mkdir()
    runner = OcxRunner(ocx.binary, home, ocx.registry)
    policy_config(runner, rules_repo, key)
    runner.env["OCX_PATCH_SNAPSHOT"] = str(clone / SNAPSHOT_FILE)
    return runner


def test_export_import_carries_rule_sets_and_referrers(
    rig: Rig,
    second_home: OcxRunner,
    registry_guard: RegistryGuard,
    key_a: Key,
    tmp_path: Path,
) -> None:
    c = carried(rig, key_a, tmp_path)
    manifest = manifest_digest(rig.ocx.registry, c.rules_repo, "1.0.0")
    config = config_digest(rig.ocx.registry, c.rules_repo, "1.0.0")
    assert read_marker(c.export_dir), f"export wrote no {MARKER}"
    carried_blobs = {p.parent.name for p in blob_data_files(c.export_dir)}
    for digest in (manifest, config):
        assert digest.split(":", 1)[1][2:32] in carried_blobs, (
            f"{digest} is a blob of the export"
        )
    (entry,) = [
        p
        for p in (c.export_dir / "blobs").glob(
            f"*/sha256/{manifest.split(':', 1)[1][:2]}/{manifest.split(':', 1)[1][2:32]}"
        )
    ]
    markers = [m for m in (entry / "referrers").glob("*") if not m.name.startswith(".")]
    assert markers, "the signature referrer travels with the rule set"
    assert (entry / "referrers" / ".complete").is_file()

    home = receiving_home(rig.ocx, tmp_path, "air-gapped", c.rules_repo, key_a, c.clone)
    registry_guard.deny(home)
    imported = run_in(home, c.clone, "import", str(c.export_dir))

    assert imported.returncode == 0, imported.stderr
    assert blob_entries(home.ocx_home, manifest), "the rule set lands in the blob store"
    assert blob_entries(home.ocx_home, config)
    assert registry_guard.count == 0, registry_guard.requests


def test_import_admits_under_receiving_policy(
    rig: Rig,
    registry_guard: RegistryGuard,
    key_a: Key,
    tmp_path: Path,
) -> None:
    c = carried(rig, key_a, tmp_path)
    manifest = manifest_digest(rig.ocx.registry, c.rules_repo, "1.0.0")
    home = receiving_home(rig.ocx, tmp_path, "receiving", c.rules_repo, key_a, c.clone)
    registry_guard.deny(home)

    imported = run_in(home, c.clone, "import", str(c.export_dir))

    assert imported.returncode == 0, imported.stderr
    pins = [
        json.loads(p.read_text())
        for p in pin_files(home.ocx_home, "digest.")
        if json.loads(p.read_text()).get("digest") == manifest
    ]
    assert len(pins) == 1, "import admits the rule set by a digest pin"
    assert pins[0]["verified_by"], (
        "verified from the carried referrer under the receiving host's policy"
    )
    assert registry_guard.count == 0, registry_guard.requests


def test_import_refused_rule_set_is_not_pinned_and_compose_fails_closed(
    rig: Rig,
    registry_guard: RegistryGuard,
    key_a: Key,
    key_b: Key,
    tmp_path: Path,
) -> None:
    c = carried(rig, key_a, tmp_path)
    home = receiving_home(rig.ocx, tmp_path, "refusing", c.rules_repo, key_b, c.clone)
    registry_guard.deny(home)

    imported = run_in(home, c.clone, "import", str(c.export_dir))

    assert imported.returncode == 65, "a signer the receiving policy does not allow"
    assert error_of(imported)["detail"] == "signature_invalid"
    assert not pin_files(home.ocx_home), "a refused rule set is never pinned"
    composed = run_in(home, c.clone, "--offline", "env")
    # ADR 7.12.5: a listed rule set that is neither admitted nor fetchable is SnapshotDescriptorMissing.
    assert composed.returncode == 79, "compose fails closed until admitted"
    assert error_of(composed)["detail"] == "patch_snapshot_descriptor_missing"


def test_import_then_offline_compose_applies_v2_patches(
    rig: Rig,
    registry_guard: RegistryGuard,
    key_a: Key,
    tmp_path: Path,
) -> None:
    c = carried(rig, key_a, tmp_path)
    connected = {
        e["key"]: e["value"]
        for e in json.loads(run_in(rig.ocx, c.project, "env", check=True).stdout)[
            "items"
        ]
    }
    assert connected.get("CMP_A") == "on", "setup: the connected env applies the rule"
    home = receiving_home(rig.ocx, tmp_path, "offline", c.rules_repo, key_a, c.clone)
    registry_guard.deny(home)
    assert run_in(home, c.clone, "import", str(c.export_dir)).returncode == 0
    shutil.rmtree(c.export_dir)

    result = run_in(home, c.clone, "--offline", "env")

    assert result.returncode == 0, result.stderr
    offline = {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}
    assert offline.get("CMP_A") == "on", "the v2 patch applies with no registry"
    assert registry_guard.count == 0, registry_guard.requests


def test_v1_descriptor_world_crosses_an_air_gap(
    rig: Rig,
    second_home: OcxRunner,
    registry_guard: RegistryGuard,
    tmp_path: Path,
) -> None:
    ocx = rig.ocx
    companion = make_package(
        ocx,
        f"{rig.prefix}_v1c",
        "1.0.0",
        rig.tmp,
        bins=[],
        env=[
            {
                "key": "V1_CA",
                "type": "constant",
                "value": "/certs/v1.pem",
                "visibility": "public",
            }
        ],
        cascade=True,
        platform="any",
    )
    base = rig.base(install=False)
    config = (
        f'[patches]\nregistry = "{ocx.registry}/{rig.prefix}_v1p"\nrequired = false\n'
    )
    (ocx.ocx_home / "config.toml").write_text(config)
    descriptor = rig.tmp / "descriptor.json"
    descriptor.write_text(
        json.dumps(
            {"version": 1, "rules": [{"match": "*", "packages": [companion.fq]}]}
        )
    )
    ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\n{base.repo} = "{ocx.registry}/{base.repo}:{base.tag}"\n'
    )
    run_in(ocx, project, "lock", check=True)
    run_in(ocx, project, "pull", check=True)
    frozen = run_in(ocx, project, "patch", "freeze", check=True)
    snapshot = Path(json.loads(frozen.stdout)["path"])
    assert json.loads(snapshot.read_text())["descriptors"], (
        "setup: a descriptor is frozen"
    )
    ocx.env["OCX_PATCH_SNAPSHOT"] = str(snapshot)
    export_dir = tmp_path / "export"
    run_in(ocx, project, "export", "-o", str(export_dir), check=True)
    clone = tmp_path / "clone"
    clone.mkdir()
    for name in ("ocx.toml", "ocx.lock", SNAPSHOT_FILE):
        shutil.copy(project / name, clone / name)
    (second_home.ocx_home / "config.toml").write_text(config)
    second_home.env["OCX_PATCH_SNAPSHOT"] = str(clone / SNAPSHOT_FILE)
    registry_guard.deny(second_home)

    imported = run_in(second_home, clone, "import", str(export_dir))
    assert imported.returncode == 0, imported.stderr
    executed = run_in(second_home, clone, "--offline", "exec", "--", "true")
    assert executed.returncode == 0, executed.stderr
    composed = run_in(second_home, clone, "--offline", "env")

    assert composed.returncode == 0, composed.stderr
    items = {e["key"]: e["value"] for e in json.loads(composed.stdout)["items"]}
    assert items.get("V1_CA") == "/certs/v1.pem", (
        "the descriptor's companion applies offline"
    )


def test_frozen_rule_set_without_a_pin_offline_names_the_import_remedy(
    rig: Rig,
) -> None:
    base, _ = published(rig)
    rig.sync()
    freeze(rig.ocx)
    for pin in pin_files(rig.ocx.ocx_home):
        pin.unlink()
    snapshot = rig.ocx.ocx_home / SNAPSHOT_FILE

    result = rig.ocx.run(
        "--offline",
        "package",
        "env",
        base.short,
        check=False,
        env_overlay=with_snapshot(snapshot),
    )

    assert result.returncode == 79
    assert error_of(result)["detail"] == "patch_snapshot_descriptor_missing"
    message = error_of(result)["message"]
    assert "descriptor" not in message, "a rule set is not called a descriptor"
    assert "ocx import" in message, "an air-gapped host needs the import remedy"


def test_export_without_a_snapshot_warns_that_patches_stay_behind(
    rig: Rig, tmp_path: Path
) -> None:
    base, _ = published(rig)
    rig.sync()
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\n{base.repo} = "{rig.ocx.registry}/{base.repo}:{base.tag}"\n'
    )
    run_in(rig.ocx, project, "lock", check=True)
    run_in(rig.ocx, project, "pull", check=True)

    exported = run_in(rig.ocx, project, "export", "-o", str(tmp_path / "out"))

    assert exported.returncode == 0, exported.stderr
    assert "no patch snapshot is active" in exported.stderr


def test_import_without_the_snapshot_variable_warns_that_patch_objects_stay_unrooted(
    rig: Rig,
    registry_guard: RegistryGuard,
    key_a: Key,
    tmp_path: Path,
) -> None:
    c = carried(rig, key_a, tmp_path)
    home = receiving_home(rig.ocx, tmp_path, "unset", c.rules_repo, key_a, c.clone)
    del home.env["OCX_PATCH_SNAPSHOT"]
    registry_guard.deny(home)

    imported = run_in(home, c.clone, "import", str(c.export_dir))

    assert imported.returncode == 0, imported.stderr
    assert "OCX_PATCH_SNAPSHOT" in imported.stderr, imported.stderr
    rooted = receiving_home(rig.ocx, tmp_path, "set", c.rules_repo, key_a, c.clone)
    registry_guard.deny(rooted)
    quiet = run_in(rooted, c.clone, "import", str(c.export_dir))
    assert "OCX_PATCH_SNAPSHOT" not in quiet.stderr, "the variable is set: no warning"
