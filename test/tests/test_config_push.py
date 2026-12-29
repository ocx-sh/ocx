# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx config push`` (managed-config v2 publish leg).

Managed config v2 publishes the payload as an ORDINARY ocx package (content =
``config.toml``, tar+gzip layer, synthesized bundle metadata) — no custom
artifact type. These tests pin that wire shape and the operator-facing
validation/exit-code contract.

Design record: ``.claude/artifacts/adr_managed_config_tier.md`` (v2
amendment).
"""

from __future__ import annotations

import json
import os
import subprocess
import tomllib
import urllib.request
from pathlib import Path
from typing import Any

import pytest

from src.helpers import SIGSTORE_DIR, push_managed_config
from src.registry import fetch_manifest_from_registry, push_raw_config_package
from src.runner import OcxRunner

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


# A real self-signed CA (the test stack's Fulcio root): the positive case needs
# material the certificate parser accepts, not a placeholder string.
_CA_PEM = (SIGSTORE_DIR / "keys" / "fulcio-ca.crt.pem").read_text()


def _write_payload(tmp_path: Path, content: str, name: str = "corp-config.toml") -> Path:
    """Writes a payload file (deliberately NOT named ``config.toml`` by
    default — the push must stage it under the canonical name regardless)."""
    path = tmp_path / name
    path.write_text(content)
    return path


def _fetch_manifest_by_digest(registry: str, repo: str, digest: str) -> dict[str, Any]:
    """Fetches a manifest by digest reference (``fetch_manifest_from_registry``
    only accepts tags)."""
    url = f"http://{registry}/v2/{repo}/manifests/{digest}"
    request = urllib.request.Request(
        url,
        headers={"Accept": "application/vnd.oci.image.manifest.v1+json"},
    )
    with urllib.request.urlopen(request, timeout=5) as response:
        return json.loads(response.read())


def _list_tags(registry: str, repo: str) -> set[str]:
    try:
        with urllib.request.urlopen(f"http://{registry}/v2/{repo}/tags/list", timeout=5) as response:
            return set(json.loads(response.read()).get("tags") or [])
    except urllib.error.HTTPError as error:
        if error.code == 404:  # repository was never created
            return set()
        raise


# ---------------------------------------------------------------------------
# Signing
# ---------------------------------------------------------------------------


def test_a_legacy_push_refuses_sign_and_writes_no_tag(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """The older format is not signed, so `--sign` must fail instead of publishing an unsigned config."""
    payload = _write_payload(tmp_path, '[registry]\ndefault = "corp.example"\n')
    key = Path(__file__).parent / "fixtures" / "golden" / "keys" / "cosign.key"

    result = ocx.run(
        "config", "push", "--legacy", "-i", f"{registry}/{unique_repo}:1.0.0",
        "--sign", "--key", str(key), str(payload),
        format=None, check=False, env_overrides={"OCX_KEY_PASSWORD": "ocxtest"},
    )

    assert result.returncode == 64, f"got {result.returncode}\nstdout: {result.stdout}\nstderr: {result.stderr}"
    assert "--sign" in result.stderr and "--legacy" in result.stderr, result.stderr
    assert _list_tags(registry, unique_repo) == set()


# ---------------------------------------------------------------------------
# Wire shape
# ---------------------------------------------------------------------------


def test_config_push_produces_ordinary_package_manifest(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """`config push` produces an ordinary package: image index with a single
    `any/any` entry pointing at an image manifest whose one layer is tar+gzip.
    The report surfaces the index digest (operator TOFU signal)."""
    payload = _write_payload(tmp_path, '[registry]\ndefault = "corp.example.com"\n')

    report = ocx.json("config", "push", "-i", f"{unique_repo}:1.0.0", "--legacy", str(payload))
    assert report["status"] == "pushed"
    assert report["digest"].startswith("sha256:")
    assert report["rolling_tags_written"] == []

    index = fetch_manifest_from_registry(registry, unique_repo, "1.0.0")
    assert index["mediaType"] == "application/vnd.oci.image.index.v1+json"
    entries = index["manifests"]
    platforms = {
        f"{entry['platform']['os']}/{entry['platform']['architecture']}"
        for entry in entries
        if entry.get("platform")
    }
    # The CLI `--platform` default is the grammar string `any` (D2 of
    # adr_platform_model_unification.md), which is `Platform::Any` — that
    # value's OCI wire representation is unchanged: `{"os":"any","architecture":"any"}`.
    assert platforms == {"any/any"}, f"default --platform must serialize as OCI any/any, got {platforms}"

    manifest = _fetch_manifest_by_digest(registry, unique_repo, entries[0]["digest"])
    layers = manifest["layers"]
    assert len(layers) == 1
    assert layers[0]["mediaType"] == "application/vnd.oci.image.layer.v1.tar+gzip"


# ---------------------------------------------------------------------------
# Validation (exit 78)
# ---------------------------------------------------------------------------


def test_config_push_rejects_managed_section_exit_78(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    payload = _write_payload(tmp_path, '[managed]\nsource = "corp.example.com/ocx-config:user"\n')
    result = ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)
    assert result.returncode == 78, result.stderr
    assert "[managed]" in result.stderr


def test_config_push_rejects_invalid_toml_exit_78(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> None:
    payload = _write_payload(tmp_path, "not = [valid\n")
    result = ocx.run("config", "push", "--legacy", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)
    assert result.returncode == 78, result.stderr


def test_config_push_rejects_oversize_payload_exit_78(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    payload = _write_payload(tmp_path, "# padding\n" * 7_000)  # ~70 KiB > 64 KiB cap
    result = ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)
    assert result.returncode == 78, result.stderr


_NINE_SUCCESSORS = "".join(f'[[successor]]\nsource = "registry.corp/ocx/config-v{n}/leaf:1"\n' for n in range(9))


@pytest.mark.parametrize(
    "content",
    [
        pytest.param(_NINE_SUCCESSORS, id="nine_successors"),
        pytest.param('[[successor]]\nsource = "a b:1"\n', id="source_with_space"),
    ],
)
def test_legacy_package_payload_with_a_malformed_successor_is_refused_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, content: str
) -> None:
    """A malformed `[[successor]]` is a usage defect for both `config push --legacy` and
    `config test --legacy`, never a silent push."""
    payload = _write_payload(tmp_path, content)
    pushed = ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", "--legacy", str(payload), check=False)
    assert pushed.returncode == 65, pushed.stderr
    tested = ocx.run("config", "test", "--legacy", str(payload), check=False)
    assert tested.returncode == 65, tested.stderr


@pytest.mark.skipif(not hasattr(os, "mkfifo"), reason="FIFOs are POSIX")
def test_config_push_fifo_candidate_exits_74_promptly(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """A candidate that is a FIFO exits 74 promptly — the bounded reader
    refuses a non-regular file before ever opening it, rather than blocking
    forever on `open(2)` with no writer on the other end — and publishes
    nothing."""
    fifo = tmp_path / "corp-config.fifo"
    os.mkfifo(fifo)

    try:
        result = subprocess.run(
            [str(ocx.binary), "--format", "json", "config", "push", "-i", f"{unique_repo}:1.0.0", str(fifo)],
            env=ocx.env,
            capture_output=True,
            text=True,
            stdin=subprocess.DEVNULL,
            timeout=5,
            check=False,
        )
    except subprocess.TimeoutExpired:
        pytest.fail("ocx config push hung on a FIFO candidate instead of refusing it")

    assert result.returncode == 74, (
        f"a FIFO candidate must exit IoError(74); rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "corp-config.fifo" in result.stderr, f"the refusal must name the path: {result.stderr}"
    assert "not a regular file" in result.stderr, (
        f"the refusal must state why the FIFO is refused: {result.stderr}"
    )
    assert _list_tags(registry, unique_repo) == set(), "a refused payload must leave the repository absent"


def test_config_push_inlines_extra_ca_certs_path(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """C-003/S-003: a path-form `extra_ca_certs` is read at publish time and
    inlined as `extra_ca_certs_pem` in the published payload.

    The published bytes are what a fleet consumer receives, so they are read
    back through the real product path (`config update` persists the payload
    verbatim) and parsed — a text grep would pass on a file no parser accepts.
    """
    # newline="": the published bytes are compared with the source PEM, so Windows must not translate "\n".
    (tmp_path / "corp-ca.pem").write_text(_CA_PEM, newline="")
    pushed_digest = push_managed_config(ocx, unique_repo, "user", 'extra_ca_certs = "corp-ca.pem"\n', tmp_path)

    ref = f"{registry}/{unique_repo}:user"
    update = ocx.json("config", "update", env_overrides={"OCX_MANAGED_CONFIG": ref})
    assert update["digest"] == pushed_digest

    published = tomllib.loads(
        (Path(ocx.env["OCX_HOME"]) / "state" / "managed-config" / "config.toml").read_text()
    )
    assert "extra_ca_certs" not in published, (
        f"the operator's path names a file on the operator's disk and must not be published: {published}"
    )
    assert published["extra_ca_certs_pem"] == _CA_PEM, (
        "the bundle the path named replaces it, byte-for-byte, at the document root"
    )


def test_config_push_missing_extra_ca_certs_path_exits_79(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """S-003: `ocx config push` with a missing `extra_ca_certs` path exits 79,
    naming the path — and, like every other refusal, publishes nothing."""
    payload = _write_payload(tmp_path, 'extra_ca_certs = "absent-ca.pem"\n')

    result = ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)

    assert result.returncode == 79, result.stderr
    assert "absent-ca.pem" in result.stderr, f"the refusal must name the missing path: {result.stderr}"
    assert _list_tags(registry, unique_repo) == set(), "a refused payload must leave the repository absent"


def test_config_push_garbage_extra_ca_certs_pem_exits_78(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """C-003 (inline form): an `extra_ca_certs_pem` authored directly in the
    payload is validated at push — garbage exits 78 (the loader's verdict on
    inline text, delivered to the operator instead of every consumer's every
    command) and publishes nothing. The path-form sibling above covers the
    positive case through the real inlining path."""
    payload = _write_payload(tmp_path, 'extra_ca_certs_pem = "not a pem"\n')

    result = ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)

    assert result.returncode == 78, result.stderr
    assert "extra_ca_certs_pem" in result.stderr, f"the refusal must name the key: {result.stderr}"
    assert _list_tags(registry, unique_repo) == set(), "a refused payload must leave the repository absent"


def test_config_push_rejected_payload_pushes_nothing(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """Validation happens before any registry write — a rejected payload must
    leave the repository absent."""
    payload = _write_payload(tmp_path, '[managed]\nsource = "x/y:z"\n')
    ocx.run("config", "push", "-i", f"{unique_repo}:1.0.0", str(payload), check=False)
    assert _list_tags(registry, unique_repo) == set()


# ---------------------------------------------------------------------------
# Cascade variants
# ---------------------------------------------------------------------------


def test_config_push_cascade_writes_variant_tags_without_latest(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """`user-1.4.2 --cascade` on an empty repo writes the rolling
    variant tags `user-1.4`, `user-1`, `user` — variant pushes are terminal at
    the bare variant tag, never `latest`."""
    payload = _write_payload(tmp_path, '[registry]\ndefault = "corp.example.com"\n')

    report = ocx.json(
        "config", "push", "-i", f"{unique_repo}:user-1.4.2", "--cascade", str(payload)
    )
    assert set(report["rolling_tags_written"]) == {"user-1.4", "user-1", "user"}

    tags = _list_tags(registry, unique_repo)
    assert {"user-1.4.2", "user-1.4", "user-1", "user"} <= tags
    assert "latest" not in tags, "variant cascade must never write latest"


def test_config_push_cascade_rollforward_updates_variant_tags(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """A newer version cascades the rolling tags forward to its digest."""
    payload_a = _write_payload(tmp_path, '[registry]\ndefault = "a.example.com"\n', name="a.toml")
    payload_b = _write_payload(tmp_path, '[registry]\ndefault = "b.example.com"\n', name="b.toml")

    ocx.json("config", "push", "-i", f"{unique_repo}:user-1.0.0", "--cascade", str(payload_a))
    report_b = ocx.json("config", "push", "-i", f"{unique_repo}:user-1.0.1", "--cascade", str(payload_b))
    assert set(report_b["rolling_tags_written"]) == {"user-1.0", "user-1", "user"}

    floating = fetch_manifest_from_registry(registry, unique_repo, "user")
    pinned = fetch_manifest_from_registry(registry, unique_repo, "user-1.0.1")
    assert floating == pinned, "floating variant tag must follow the newest version"


def test_config_push_cascade_first_publish_writes_variant_tags(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """`config push --cascade` into a repository that has no tags yet succeeds.

    The tag-list 404 is the authoritative "nothing is published here", so the
    cascade computes against an empty version set and writes the rolling
    variant tags on the first publish. This used to exit 79 unless the operator
    passed `--new`; the flag is gone (#366)."""
    payload = _write_payload(tmp_path, '[registry]\ndefault = "corp.example.com"\n')

    report = ocx.json(
        "config", "push", "-i", f"{unique_repo}:user-1.0.0", "--cascade", str(payload)
    )
    assert set(report["rolling_tags_written"]) == {"user-1.0", "user-1", "user"}
    assert {"user-1.0.0", "user-1.0", "user-1", "user"} <= _list_tags(registry, unique_repo)


# ---------------------------------------------------------------------------
# Round-trip: config push → config update (product path, both legs)
# ---------------------------------------------------------------------------


def test_config_push_then_update_round_trip(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path
) -> None:
    """The full product path: publish via `config push`, adopt via env-only
    `config update`, and the tier merges on a later command. The snapshot's
    digest equals the push report's digest (drift-identity coherence)."""
    ref = f"{registry}/{unique_repo}:user"
    pushed_digest = push_managed_config(
        ocx, unique_repo, "user", '[registry]\ndefault = "round-trip.example"\n', tmp_path
    )

    update = ocx.json("config", "update", env_overrides={"OCX_MANAGED_CONFIG": ref})
    assert update["status"] == "updated"
    assert update["digest"] == pushed_digest, "snapshot digest must equal the pushed index digest"

    state_dir = Path(ocx.env["OCX_HOME"]) / "state" / "managed-config"
    snapshot = json.loads((state_dir / "snapshot.json").read_text())
    assert snapshot["digest"] == pushed_digest
    assert snapshot["tag"] == "user", "snapshot v2 must carry the source tag"
    # The payload lives in the readable sibling config.toml, not embedded in the metadata JSON.
    assert "round-trip.example" in (state_dir / "config.toml").read_text()


def test_config_update_package_without_config_toml_exits_65(
    ocx: OcxRunner, unique_repo: str, registry: str
) -> None:
    """A package whose layer has no config.toml is malformed registry data."""
    ref = f"{registry}/{unique_repo}:v1"
    push_raw_config_package(registry, unique_repo, "v1", b"not a config\n", entry_name="README.md")

    result = ocx.run("config", "update", check=False, env_overrides={"OCX_MANAGED_CONFIG": ref})
    assert result.returncode == 65, f"missing config.toml must exit 65, got {result.returncode}: {result.stderr}"


def test_config_update_ignores_extra_archive_entries(
    ocx: OcxRunner, unique_repo: str, registry: str
) -> None:
    """Extra entries in the package layer are ignored — only config.toml is
    consumed."""
    ref = f"{registry}/{unique_repo}:v1"
    push_raw_config_package(
        registry,
        unique_repo,
        "v1",
        b'[registry]\ndefault = "extras-ignored.example"\n',
        extra_entries={"README.md": b"docs\n", "scripts/setup.sh": b"#!/bin/sh\n"},
    )

    update = ocx.json("config", "update", env_overrides={"OCX_MANAGED_CONFIG": ref})
    assert update["status"] == "updated"
    # Only config.toml is consumed from the layer; it lands in the payload sibling.
    config_payload = (Path(ocx.env["OCX_HOME"]) / "state" / "managed-config" / "config.toml").read_text()
    assert "extras-ignored.example" in config_payload


@pytest.mark.parametrize("torn", ["snapshot.json", "config.toml"])
def test_torn_legacy_snapshot_is_reported_and_update_repairs_it(
    ocx: OcxRunner, unique_repo: str, registry: str, tmp_path: Path, torn: str
) -> None:
    """An emptied snapshot file warns on every reader and `config update` refetches; the remedy stays quiet about itself."""
    ref = f"{registry}/{unique_repo}:user"
    push_managed_config(
        ocx, unique_repo, "user", '[registry]\ndefault = "torn.example"\n', tmp_path
    )
    env = {"OCX_MANAGED_CONFIG": ref}
    ocx.json("config", "update", env_overrides=env)
    state_dir = Path(ocx.env["OCX_HOME"]) / "state" / "managed-config"
    (state_dir / torn).write_text("")

    why = ocx.run("config", "why", env_overrides=env, check=False)
    assert "not usable" in why.stderr and "ocx config update" in why.stderr, why.stderr
    check = ocx.run("config", "update", "--check", env_overrides=env, check=False)
    assert "unchanged" not in check.stdout, check.stdout

    update = ocx.run("config", "update", env_overrides=env, check=False)
    assert update.returncode == 0, update.stderr
    assert "not usable" not in update.stderr, update.stderr
    assert "torn.example" in (state_dir / "config.toml").read_text()
    again = ocx.run("config", "why", env_overrides=env, check=False)
    assert "not usable" not in again.stderr, again.stderr
