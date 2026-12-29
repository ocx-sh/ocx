# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A 0.6.x `ocx` and a new `ocx` on one `OCX_HOME`: the patch side.

Design record: `.claude/artifacts/adr_patch_config_v2.md` sections 11, 7.12.5, 7.13 and 15.9.
Assertions follow the ADR (slugs and exit codes are 9.7, residual risks 11.4), never
what a binary prints. The previous binary is the `previous_ocx` fixture, spelled the 0.6.x
way: `ocx package install -p <platform> <ref>` and `ocx package exec -p <platform> <ref> -- <cmd>`.
Test packages put their variables on the environment with `visibility: "public"`.
"""

from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path
from uuid import uuid4

import pytest

from src import chains, documents, previous_release
from src.documents import condition, rule, rule_set
from src.helpers import make_package, walk_dirs_no_links
from src.registry import fetch_manifest_digest, fetch_manifest_from_registry
from src.runner import OcxRunner, PackageInfo, current_platform, registry_dir

pytestmark = pytest.mark.command(
    "patch_freeze",
    "patch_sync",
    "clean",
    "exec",
    "env",
    "config_update",
    "config_upgrade",
)

PreviousOcx = Callable[[str | None], OcxRunner]

SNAPSHOT_ENV = "OCX_PATCH_SNAPSHOT"


# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class World:
    """One home carrying a base package, companions, a v1 descriptor registry and a rule-set repository."""

    def __init__(self, ocx: OcxRunner, prefix: str, rules, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.rules = rules
        self.tmp = tmp_path
        self.patch_registry = f"{ocx.registry}/p{uuid4().hex[:12]}"
        self._n = 0

    # -- fixtures -----------------------------------------------------------

    def companion(self, name: str, value: str = "on") -> PackageInfo:
        """An env-only companion whose public variable is `CMP_<NAME>`."""
        self._n += 1
        return make_package(
            self.ocx,
            f"{self.prefix}_c_{name}",
            "1.0.0",
            self.tmp / f"companion{self._n}",
            bins=[],
            env=[
                {
                    "key": var(name),
                    "type": "constant",
                    "value": value,
                    "visibility": "public",
                }
            ],
            cascade=False,
            platform="any",
        )

    def base(self) -> PackageInfo:
        """A base package published by the new binary (annotated platform manifest); not installed."""
        self._n += 1
        return make_package(
            self.ocx,
            f"{self.prefix}_b{self._n}",
            "17.0.9",
            self.tmp / f"base{self._n}",
            cascade=False,
        )

    # -- host configuration -------------------------------------------------

    def config(self, *, registry: bool = False, sources: tuple[str, ...] = ()) -> None:
        """`$OCX_HOME/config.toml` naming the v1 registry, the v2 sources, or both."""
        body = chains.toml_facts({}) if sources else ""
        if registry or sources:
            body += "[patches]\n"
            if registry:
                body += f'registry = "{self.patch_registry}"\nrequired = true\n'
            if sources:
                body += f"sources = {json.dumps(list(sources))}\n"
        chains.write_home_config(self.ocx, body)

    def patches_payload(self) -> str:
        """The `[patches]` table naming this world's own v1 registry path, for a legacy config payload."""
        body = "[patches]\n"
        body += f'registry = "{self.patch_registry}"\nrequired = true\n'
        return body

    # -- v1 descriptors -----------------------------------------------------

    def publish_descriptor(self, base: PackageInfo, *companions: PackageInfo) -> None:
        """A v1 descriptor at the per-base path, named by the `[patches]` registry in the config."""
        path = self.tmp / f"descriptor-{base.repo}.json"
        path.write_text(
            json.dumps(
                {
                    "version": 1,
                    "rules": [{"match": "*", "packages": [c.fq for c in companions]}],
                }
            )
        )
        self.ocx.plain("patch", "push", "--legacy", str(path), "--base", base.fq)

    # -- v2 rule sets -------------------------------------------------------

    def rule_set_naming(
        self, base: PackageInfo, *companions: PackageInfo, mode: str | None = None
    ) -> str:
        """Push a rule set matching `base` and naming `companions`; returns its reference."""
        toml = rule_set(
            rule(
                "r",
                [c.fq for c in companions],
                [condition("package:identifier", "glob", f"*/{base.repo}")],
                mode=mode,
            )
        )
        return self.rules.push(toml)

    # -- reads ----------------------------------------------------------------

    def env_keys(
        self, base: PackageInfo, runner: OcxRunner | None = None, **kw
    ) -> set[str]:
        result = (runner or self.ocx).run("package", "env", base.fq, **kw)
        return {e["key"] for e in json.loads(result.stdout)["items"]}


def var(name: str) -> str:
    return f"CMP_{name.upper()}"


def print_env(key: str) -> list[str]:
    """A portable command printing one environment variable (empty when unset)."""
    return [sys.executable, "-c", f"import os;print(os.environ.get({key!r}, ''))"]


def previous_exec(
    previous: OcxRunner, base: PackageInfo, *command: str, **kw
) -> subprocess.CompletedProcess[str]:
    """`ocx package exec -p <platform> <base> -- <command>` of the previous binary, never raising."""
    kw.setdefault("check", False)
    return previous.run(
        "package",
        "exec",
        "-p",
        current_platform(),
        base.fq,
        "--",
        *command,
        format=None,
        **kw,
    )


def error_of(result: subprocess.CompletedProcess[str]) -> dict:
    return json.loads(result.stdout)["error"]


def freeze(ocx: OcxRunner) -> dict:
    """`ocx --global patch freeze`; the report (with `path`, `snapshot_version`, `world`)."""
    return ocx.json("--global", "patch", "freeze")


def blob_paths(home: Path, digest: str) -> list[Path]:
    hex_part = digest.split(":", 1)[1]
    # A blob sits at `<registry>/sha256/<2 hex>/<30 hex>/data`: the store keeps a digest prefix across two directories.
    return [
        p
        for p in (home / "blobs").rglob("data")
        if hex_part.startswith(p.parent.parent.name + p.parent.name)
    ]


def companion_pin(ocx: OcxRunner, companion: PackageInfo) -> Path:
    return (
        ocx.ocx_home
        / "state"
        / "patch-companions"
        / registry_dir(ocx.registry)
        / f"{companion.repo}.json"
    )


def new_exec_in_project(
    ocx: OcxRunner,
    base: PackageInfo,
    project: Path,
    *command: str,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    """`ocx exec -- <command>` of the new binary in a project whose toolchain is `base`."""
    project.mkdir(exist_ok=True)
    (project / "ocx.toml").write_text(f'[tools]\ntool = "{base.fq}"\n')

    def run(
        *args: str, extra: dict[str, str] | None = None
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(ocx.binary), *args],
            cwd=project,
            capture_output=True,
            text=True,
            env={**ocx.env, **(extra or {})},
            stdin=subprocess.DEVNULL,
            check=False,
        )

    assert run("lock").returncode == 0, "setup: the project must lock"
    return run("exec", "--", *command, extra=env)


@pytest.fixture()
def world(ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path) -> World:
    return World(ocx, unique_repo, rule_set_repo, tmp_path)


def v2_world_with_one_rule_set(world: World) -> tuple[PackageInfo, PackageInfo, str]:
    """A v2 host: base installed, one rule set pinned, companion composed. Returns (base, companion, source)."""
    base = world.base()
    companion = world.companion("a")
    source = world.rule_set_naming(base, companion)
    world.config(sources=(source,))
    world.ocx.plain("package", "install", base.fq)
    assert var("a") in world.env_keys(base), "setup: the rule set must compose"
    return base, companion, source


# ---------------------------------------------------------------------------
# v1 descriptors beside patch.v2 repositories (ADR 11.1)
# ---------------------------------------------------------------------------


def test_previous_reads_v1_descriptor_beside_patch_v2_repository(
    world: World, previous_ocx: PreviousOcx
) -> None:
    """A `patch.v2` rule set in the descriptor's own repository does not disturb a 0.6.x binary's `__ocx.patch` read."""
    base = world.base()
    companion = world.companion("d")
    world.config(registry=True)
    world.publish_descriptor(base, companion)
    beside = f"{world.patch_registry}/{base.repo}:1.0.0"
    toml = rule_set(
        rule("r", [companion.fq], [condition("package:identifier", "glob", "*")])
    )
    documents.push_rule_set(world.ocx, beside, toml, world.tmp / "beside")
    previous = previous_ocx(None)

    installed = previous.run(
        "package",
        "install",
        "-p",
        current_platform(),
        base.fq,
        format=None,
        check=False,
    )
    result = previous_exec(previous, base, *print_env(var("d")))

    assert installed.returncode == 0, installed.stderr
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "on", (
        "the descriptor's companion composes as before"
    )


# ---------------------------------------------------------------------------
# Snapshots (ADR 7.12.5)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("verb", ["env", "exec"])
def test_previous_refuses_v3_snapshot_65(
    world: World, previous_ocx: PreviousOcx, verb: str
) -> None:
    """A version 3 `OCX_PATCH_SNAPSHOT` is for new binaries only: a 0.6.x command exits 65, never a silent ignore."""
    base, _, _ = v2_world_with_one_rule_set(world)
    report = freeze(world.ocx)
    assert report["snapshot_version"] == 3, (
        "setup: a pinned rule set freezes as version 3"
    )
    assert json.loads(Path(report["path"]).read_text())["version"] == 3
    previous = previous_ocx(None)

    result = previous.run(
        "package",
        verb,
        *(["-p", current_platform()] if verb == "exec" else []),
        base.fq,
        *(["--", "true"] if verb == "exec" else []),
        format=None,
        check=False,
        env_overlay={SNAPSHOT_ENV: report["path"]},
    )

    assert result.returncode == 65, result.stderr


def test_previous_nested_under_new_exec_with_v3_snapshot_fails_65(
    world: World, previous_ocx: PreviousOcx, tmp_path: Path
) -> None:
    """A 0.6.x binary launched by a new `ocx exec` that carries a version 3 snapshot exits 65."""
    base, _, _ = v2_world_with_one_rule_set(world)
    snapshot = freeze(world.ocx)["path"]
    previous = previous_ocx(None)

    result = new_exec_in_project(
        world.ocx,
        base,
        tmp_path / "project",
        str(previous.binary),
        "package",
        "env",
        base.fq,
        env={SNAPSHOT_ENV: snapshot},
    )

    assert result.returncode == 65, result.stderr


def test_previous_nested_under_new_exec_in_v2_world_succeeds(
    world: World, previous_ocx: PreviousOcx, tmp_path: Path
) -> None:
    """With no snapshot, a 0.6.x child of a new `ocx exec` in a v2 world exits 0 and composes no v2 patches."""
    base, _, _ = v2_world_with_one_rule_set(world)
    previous = previous_ocx(None)
    project = tmp_path / "project"

    direct = new_exec_in_project(world.ocx, base, project, *print_env(var("a")))
    nested = new_exec_in_project(
        world.ocx, base, project, str(previous.binary), "package", "env", base.fq
    )

    assert direct.stdout.strip() == "on", "setup: the new binary composes the rule set"
    assert nested.returncode == 0, nested.stderr
    assert var("a") not in nested.stdout, "the 0.6.x child sees no v2 rules"


def test_previous_reads_v2_snapshot_written_by_new_binary(
    world: World, previous_ocx: PreviousOcx
) -> None:
    """A v1 world freezes as version 2, the format every 0.6.x reads: the descriptor's companion composes."""
    base = world.base()
    companion = world.companion("d")
    world.config(registry=True)
    world.publish_descriptor(base, companion)
    world.ocx.plain("package", "install", base.fq)
    report = freeze(world.ocx)
    assert report["snapshot_version"] == 2
    assert json.loads(Path(report["path"]).read_text())["version"] == 2
    previous = previous_ocx(None)

    result = previous_exec(
        previous, base, *print_env(var("d")), env_overlay={SNAPSHOT_ENV: report["path"]}
    )

    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "on"


# ---------------------------------------------------------------------------
# Companion pins and `ocx clean` (ADR 7.12.1, 7.12.4)
# ---------------------------------------------------------------------------


#: Releases that fetch an uncached descriptor on exec (0.6.4 onward); 0.6.0 to 0.6.3 compose from
#: the descriptor cache alone, which a rule-set world does not write. The pinned release is 0.6.6.
COMPOSING_FROM_PINS = ("0.6.5", "0.6.8")
CACHE_ONLY_RELEASES = ("0.6.0", "0.6.2", "0.6.3")


def _env_name(version: str) -> str:
    return f"{previous_release.PATH_ENV}_{version.replace('.', '_')}"


def _releases(
    candidates: tuple[str, ...], *, with_pinned: bool, none_reason: str
) -> list[object]:
    """Params for the releases a leg names; a leg that names none gets one skip that says why."""
    params: list[object] = []
    # `OCX_TEST_PREVIOUS_OCX` overrides the pinned release (a deep leg): that binary may not qualify.
    if with_pinned and not os.environ.get(previous_release.PATH_ENV):
        params.append(pytest.param(None, id="pinned"))
    for version in candidates:
        if os.environ.get(_env_name(version)):
            params.append(pytest.param(version, id=version))
    return params or [
        pytest.param(None, id="none", marks=pytest.mark.skip(reason=none_reason))
    ]


def _v1_and_v2_world_with_pins(world: World) -> tuple[PackageInfo, PackageInfo, Path]:
    """A host whose config names a v1 registry (descriptor published) and a v2 rule set, with the base installed by the new binary.

    Returns (base, companion, the companion's pin file). The config is then cut back to the v1
    registry alone, the only tier a 0.6.x binary reads.
    """
    base = world.base()
    companion = world.companion("a")
    world.config(registry=True)
    world.publish_descriptor(base, companion)
    source = world.rule_set_naming(base, companion)
    world.config(sources=(source,))
    world.ocx.plain("package", "install", base.fq)
    pin = companion_pin(world.ocx, companion)
    written = json.loads(pin.read_text())
    assert written and all(
        isinstance(k, str) and isinstance(v, str) for k, v in written.items()
    ), f"the pin keeps the v1 string to string shape: {written}"
    world.config(registry=True)
    return base, companion, pin


def test_previous_leaves_companion_pins_intact(
    world: World, previous_ocx: PreviousOcx
) -> None:
    """Whatever it composes, a 0.6.x `exec` succeeds and rewrites no v2 companion pin.

    Runs on every release: the compose-through case below needs a release that fetches an
    uncached descriptor, so 0.6.0 to 0.6.3 would otherwise prove nothing about the pin.
    """
    base, _, pin = _v1_and_v2_world_with_pins(world)
    before = pin.read_bytes()
    previous = previous_ocx(None)

    result = previous_exec(previous, base, *print_env(var("a")))

    assert result.returncode == 0, result.stderr
    assert pin.read_bytes() == before


@pytest.mark.parametrize(
    "version",
    _releases(
        COMPOSING_FROM_PINS,
        with_pinned=True,
        none_reason="this release composes only from state/patch-descriptors and fetches no uncached descriptor on exec "
        "(0.6.4 onward do), so a pin alone composes nothing; the cache-only case pins that",
    ),
)
def test_previous_reads_companion_pins_written_by_new_binary(
    world: World, previous_ocx: PreviousOcx, version: str | None
) -> None:
    """v2 companion pins are the v1 file shape (string to string); a 0.6.4+ binary composes through one and leaves it intact.

    0.6.0 to 0.6.3 read the same pin but compose only from the descriptor cache; a rule-set world
    writes none, so they compose nothing here (`test_previous_cache_only_release_composes_after_its_own_sync`).
    """
    base, _, pin = _v1_and_v2_world_with_pins(world)
    before = pin.read_bytes()
    previous = previous_ocx(version)

    result = previous_exec(previous, base, *print_env(var("a")))

    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "on"
    assert pin.read_bytes() == before


def descriptor_files(home: Path) -> list[Path]:
    root = home / "state" / "patch-descriptors"
    return sorted(p for p in root.rglob("*.json")) if root.exists() else []


@pytest.mark.parametrize(
    "version",
    _releases(
        CACHE_ONLY_RELEASES,
        with_pinned=False,
        none_reason="0.6.4 onward fetch an uncached descriptor on exec, so the cache-only behaviour "
        "needs a 0.6.0, 0.6.2 or 0.6.3 leg",
    ),
)
def test_previous_cache_only_release_composes_after_its_own_sync(
    world: World, previous_ocx: PreviousOcx, version: str
) -> None:
    """0.6.0 to 0.6.3 compose only from `state/patch-descriptors/`: nothing and no error until their own `patch sync`.

    Precondition, checked below: the binary's own tiers name the descriptor registry (its exec
    environment carries it in `OCX_PATCHES`), so the silence is the empty cache and not a missing
    registry. A new binary in a v2 world writes no descriptor, which the test asserts as setup.
    """
    base, _, _ = _v1_and_v2_world_with_pins(world)
    assert not descriptor_files(world.ocx.ocx_home), (
        "setup: the new binary wrote no descriptor"
    )
    previous = previous_ocx(version)
    premise = previous_exec(previous, base, *print_env("OCX_PATCHES"))
    assert premise.returncode == 0, premise.stderr
    assert world.patch_registry in premise.stdout, (
        f"setup: the {version} tiers name the descriptor registry"
    )

    silent = previous_exec(previous, base, *print_env(var("a")))

    assert silent.returncode == 0, silent.stderr
    assert silent.stdout.strip() == "", "no cached descriptor, so no patch"
    assert "error" not in silent.stderr.lower(), silent.stderr
    assert not descriptor_files(world.ocx.ocx_home), "exec fetched no descriptor"

    synced = previous.run("patch", "sync", format=None, check=False)
    assert synced.returncode == 0, synced.stderr
    assert [
        p for p in descriptor_files(world.ocx.ocx_home) if p.name == f"{base.repo}.json"
    ], "its own sync cached the base's descriptor"
    composed = previous_exec(previous, base, *print_env(var("a")))

    assert composed.returncode == 0, composed.stderr
    assert composed.stdout.strip() == "on"


@pytest.mark.parametrize(
    "version",
    _releases(
        CACHE_ONLY_RELEASES,
        with_pinned=False,
        none_reason="0.6.4 onward fetch an uncached descriptor on exec, so the cache-only behaviour "
        "needs a 0.6.0, 0.6.2 or 0.6.3 leg",
    ),
)
def test_previous_cache_only_release_composes_after_its_own_config_update(
    world: World, previous_ocx: PreviousOcx, unique_repo: str, version: str
) -> None:
    """0.6.0 to 0.6.3 on a home seeded with a legacy payload carrying `[patches]`: nothing until their own `config update`, then the companion.

    The new binary installs the base before the seed exists, so no descriptor is cached. Until the
    snapshot exists the seed makes exec exit 78. Their `config update` then fetches the snapshot
    and the descriptors of the installed base in one step.
    """
    ocx = world.ocx
    base = world.base()
    companion = world.companion("a")
    world.config(registry=True)
    world.publish_descriptor(base, companion)
    (ocx.ocx_home / "config.toml").unlink()  # the seed alone names the registry
    flat = f"{ocx.registry}/{unique_repo}_flat:1"
    payload = world.patches_payload()
    pushed = chains.push_legacy_line(ocx, flat, world.tmp / "flat", extra=payload)
    assert pushed.returncode == 0, pushed.stderr
    ocx.plain("package", "install", base.fq)
    assert not descriptor_files(ocx.ocx_home), (
        "setup: the new binary wrote no descriptor"
    )
    previous = previous_ocx(version)
    chains.seed_managed(previous, flat)

    silent = previous_exec(previous, base, *print_env(var("a")))

    assert silent.returncode == 78, silent.stderr  # the seed's snapshot is absent
    assert silent.stdout.strip() == "", "nothing composes before its own update"
    assert not descriptor_files(ocx.ocx_home), "exec fetched no descriptor"

    updated = previous.run("config", "update", format=None, check=False)
    assert updated.returncode == 0, updated.stderr
    assert [
        p for p in descriptor_files(ocx.ocx_home) if p.name == f"{base.repo}.json"
    ], "its own config update cached the base's descriptor"
    composed = previous_exec(previous, base, *print_env(var("a")))

    assert composed.returncode == 0, composed.stderr
    assert composed.stdout.strip() == "on"


def test_moved_host_legacy_refresh_writes_descriptors_a_previous_binary_composes(
    world: World, previous_ocx: PreviousOcx, unique_repo: str
) -> None:
    """A moved host keeps refreshing its legacy seed: a payload with `[patches]` makes the new binary write descriptors a 0.6.x binary composes.

    After `config upgrade` the effective config is the successor's, which names no registry, so
    installing writes no per-base descriptor; the legacy refresh (`config update`) does, and the
    previous binary, whose tier is the legacy snapshot, composes it on any release.
    """
    ocx = world.ocx
    base = world.base()
    companion = world.companion("a")
    world.config(registry=True)
    world.publish_descriptor(base, companion)
    (ocx.ocx_home / "config.toml").unlink()  # the seed alone names the registry
    successor = f"{ocx.registry}/{unique_repo}_next:1.0.0"
    documents.push_config_v2(
        ocx, successor, '[registry]\ndefault = "next.example"\n', world.tmp / "next"
    )
    flat = f"{ocx.registry}/{unique_repo}_flat:1"
    payload = world.patches_payload()
    pushed = chains.push_legacy_line(
        ocx, flat, world.tmp / "flat", successor=successor, extra=payload
    )
    assert pushed.returncode == 0, pushed.stderr
    previous = previous_ocx(None)
    chains.seed_managed(ocx, flat)
    chains.seed_managed(previous, flat)
    assert ocx.run("config", "update").returncode == 0
    assert ocx.json("config", "upgrade")["status"] == "moved"
    ocx.plain("package", "install", base.fq)
    per_base = f"{base.repo}.json"
    assert not [p for p in descriptor_files(ocx.ocx_home) if p.name == per_base], (
        "setup: installing in the moved world writes no per-base descriptor"
    )

    refreshed = ocx.run("config", "update", check=False)

    assert refreshed.returncode == 0, refreshed.stderr
    written = [p for p in descriptor_files(ocx.ocx_home) if p.name == per_base]
    assert len(written) == 1, "the legacy refresh wrote the base's descriptor"
    result = previous_exec(previous, base, *print_env(var("a")))
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "on", (
        "the 0.6.x binary composes the refreshed descriptor"
    )


def test_previous_clean_deletes_rule_set_blob_new_binary_restores_or_reports_unsynced(
    world: World, previous_ocx: PreviousOcx
) -> None:
    """A 0.6.x `clean` deletes the rule set's blobs. Offline the new binary fails 78 `patch_source_unsynced`; online it fetches them again by the pinned digest."""
    base, companion, _ = v2_world_with_one_rule_set(world)
    world.ocx.plain(
        "package", "install", companion.fq
    )  # a candidate roots it: only the blobs are at stake
    repo = world.rules.repo
    manifest_digest = fetch_manifest_digest(world.ocx.registry, repo, "1.0.0")
    config_digest = fetch_manifest_from_registry(world.ocx.registry, repo, "1.0.0")[
        "config"
    ]["digest"]
    home = world.ocx.ocx_home
    assert blob_paths(home, config_digest), "setup: the config blob is stored"
    pins = home / "state" / "patch-rule-sets"
    pin_files = sorted(p.read_bytes() for p in pins.rglob("*.json"))
    assert pin_files, "setup: the rule set is pinned"
    previous = previous_ocx(None)

    cleaned = previous.run("clean", "--force", format=None, check=False)

    assert cleaned.returncode == 0, cleaned.stderr
    assert not blob_paths(home, config_digest), (
        "a 0.6.x clean has no root for the config blob"
    )
    assert not blob_paths(home, manifest_digest), (
        "a 0.6.x clean has no root for the manifest"
    )
    offline = world.ocx.run("--offline", "package", "env", base.fq, check=False)
    assert offline.returncode == 78
    assert error_of(offline)["detail"] == "patch_source_unsynced"

    online = world.ocx.run("package", "env", base.fq, check=False)

    assert online.returncode == 0, online.stderr
    assert var("a") in {e["key"] for e in json.loads(online.stdout)["items"]}
    assert blob_paths(home, config_digest), "the pinned digest is fetched again"
    assert sorted(p.read_bytes() for p in pins.rglob("*.json")) == pin_files, (
        "the repair changes no pin"
    )


def test_previous_clean_deletes_v2_companion_new_binary_reports_missing(
    world: World, previous_ocx: PreviousOcx
) -> None:
    """A 0.6.x `clean` with no `[patches]` registry roots no companion. Offline the new binary fails 78 (the rule set's blob went too) and installs nothing; online it pulls the companion again."""
    base, companion, _ = v2_world_with_one_rule_set(world)
    location = world.ocx.json("package", "which", companion.short)["items"][
        0
    ]["path"]
    companion_path = Path(location)
    assert companion_path.exists(), "setup: the rule's companion was installed"
    previous = previous_ocx(None)
    # A 0.6.x `clean` cannot remove a read-only package, and this case is about the recovery after it.
    for directory in walk_dirs_no_links(world.ocx.ocx_home / "packages"):
        os.chmod(directory, os.stat(directory).st_mode | stat.S_IWUSR)

    cleaned = previous.run("clean", "--force", format=None, check=False)

    assert cleaned.returncode == 0, cleaned.stderr
    assert not companion_path.exists(), "a 0.6.x clean collects the v2 companion"
    offline = world.ocx.run(
        "--offline",
        "package",
        "exec",
        base.fq,
        "--",
        *print_env(var("a")),
        format=None,
        check=False,
    )
    # The same clean removed the rule set's blob, which fails first; the missing companion is not reached.
    assert offline.returncode == 78, offline.stderr
    assert not companion_path.exists(), "an offline run never installs it"

    online = world.ocx.run(
        "package",
        "exec",
        base.fq,
        "--",
        *print_env(var("a")),
        format=None,
        check=False,
    )

    assert online.returncode == 0, online.stderr
    assert online.stdout.strip() == "on"


# ---------------------------------------------------------------------------
# Mixed process trees (ADR 7.13 Children)
# ---------------------------------------------------------------------------


#: Releases whose process exports `OCX_PATCHES` to its children (ADR 7.13); 0.6.5 is the last.
#: A release joins when its `OCX_TEST_PREVIOUS_OCX_<version>` names a binary (a deep-tier leg).
PATCH_WRITING_PARENTS = ("0.6.0", "0.6.2", "0.6.3", "0.6.5")


def _parents() -> list[object]:
    params: list[object] = [pytest.param(None, id="pinned")]
    for version in PATCH_WRITING_PARENTS:
        if os.environ.get(_env_name(version)):
            params.append(pytest.param(version, id=version))
    return params


@pytest.mark.parametrize("version", _parents())
def test_new_child_of_previous_parent_decides_its_own_patch_world(
    world: World, previous_ocx: PreviousOcx, version: str | None
) -> None:
    """A 0.6.0-0.6.5 parent exports `OCX_PATCHES` (v1) to its child; the new child's own tiers pick the v2 world and ignore it.

    The pinned parent (0.6.6) writes no such variable, so only the child's result is asserted for it;
    a versioned parent also proves the premise. A deep leg names its case id in `deep-repo.yml`, so a
    leg that loses the case reds instead of passing without it.
    """
    base = world.base()
    legacy = world.companion("legacy")
    modern = world.companion("modern")
    world.config(registry=True)
    world.publish_descriptor(base, legacy)
    source = world.rule_set_naming(base, modern)
    world.config(registry=True, sources=(source,))
    world.ocx.plain("patch", "sync")
    parent = previous_ocx(version)

    if version is not None:
        premise = previous_exec(parent, base, *print_env("OCX_PATCHES"))
        assert premise.returncode == 0, premise.stderr
        assert world.patch_registry in premise.stdout, (
            f"setup: a {version} parent writes OCX_PATCHES for its children"
        )
        if version in CACHE_ONLY_RELEASES:
            # Composes from its descriptor cache alone, which `patch sync` fills for an installed base.
            world.ocx.plain("package", "install", base.fq)
            assert parent.run("patch", "sync", format=None, check=False).returncode == 0
        parent_sees = previous_exec(parent, base, *print_env(var("legacy")))
        assert parent_sees.stdout.strip() == "on", "the parent composes its descriptors"

    child = previous_exec(
        parent,
        base,
        str(world.ocx.binary),
        "--format",
        "json",
        "package",
        "env",
        base.fq,
    )

    assert child.returncode == 0, child.stderr
    keys = {e["key"] for e in json.loads(child.stdout)["items"]}
    assert var("modern") in keys, "the child composes the rule set its own tiers select"
    assert var("legacy") not in keys, (
        "the parent's OCX_PATCHES does not decide the child's world"
    )
