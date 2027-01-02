# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Reading and planting the referrer list kept beside a subject's blob, plus the request log.

The one place in the tests that spells the file and annotation names.
"""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
import lzma
import os
import tarfile
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from src import forward_proxy
from src.registry import (
    fetch_manifest_raw,
    get_manifest,
    list_referrers,
    push_blob,
    push_manifest,
    referrers_fallback_tag,
)
from src.runner import OcxRunner

LIST_FILE = "referrers.json"
TAG_KEY = "org.opencontainers.image.ref.name"
ACCEPTED_KEY = "sh.ocx.referrers.accepted"
COMPLETE_KEY = "sh.ocx.referrers.complete"

INDEX_TYPE = "application/vnd.oci.image.index.v1+json"
MANIFEST_TYPE = "application/vnd.oci.image.manifest.v1+json"


# ── the blob store ───────────────────────────────────────────────────────────


def entry_dirs(root: Path, digest: str) -> list[Path]:
    """The `<registry>/<alg>/<2 hex>/<30 hex>` directories of `digest` under the blob root `root`."""
    algorithm, hex_digest = digest.split(":", 1)
    return sorted(root.glob(f"*/{algorithm}/{hex_digest[:2]}/{hex_digest[2:32]}"))


def has_data(root: Path, digest: str) -> bool:
    return any((entry / "data").is_file() for entry in entry_dirs(root, digest))


def data_file(root: Path, digest: str) -> Path:
    found = [entry / "data" for entry in entry_dirs(root, digest) if (entry / "data").is_file()]
    assert len(found) == 1, f"expected one data file of {digest} under {root}, got {found}"
    return found[0]


def remove_data(root: Path, digest: str) -> None:
    path = data_file(root, digest)
    path.parent.chmod(0o755)
    path.unlink()


def list_files(root: Path) -> list[Path]:
    return sorted(root.rglob(LIST_FILE))


def list_file(root: Path, subject: str) -> Path:
    found = [entry / LIST_FILE for entry in entry_dirs(root, subject) if (entry / LIST_FILE).is_file()]
    assert len(found) == 1, f"expected one {LIST_FILE} for {subject} under {root}, got {found}"
    return found[0]


def read_list(root: Path, subject: str) -> dict[str, Any]:
    document = json.loads(list_file(root, subject).read_bytes())
    assert document["schemaVersion"] == 2 and document["mediaType"] == INDEX_TYPE, document
    return document


def entries(root: Path, subject: str) -> dict[str, dict[str, str]]:
    """digest -> annotations, descriptors of one digest joined."""
    found: dict[str, dict[str, str]] = {}
    for descriptor in read_list(root, subject)["manifests"]:
        found.setdefault(descriptor["digest"], {}).update(descriptor.get("annotations") or {})
    return found


def listed(root: Path, subject: str) -> set[str]:
    """The digests named for `subject`; empty when there is no list at all."""
    if not any((entry / LIST_FILE).is_file() for entry in entry_dirs(root, subject)):
        return set()
    return set(entries(root, subject))


def tagged(root: Path, subject: str, kind: str) -> set[str]:
    tag = cosign_tag(subject, kind)
    return {digest for digest, marks in entries(root, subject).items() if marks.get(TAG_KEY) == tag}


def accepted(root: Path, subject: str) -> set[str]:
    return {digest for digest, marks in entries(root, subject).items() if marks.get(ACCEPTED_KEY) == "true"}


def is_complete(root: Path, subject: str) -> bool:
    return (read_list(root, subject).get("annotations") or {}).get(COMPLETE_KEY) == "true"


def rewrite_list(path: Path, document: dict[str, Any]) -> None:
    path.parent.chmod(0o755)
    path.chmod(0o644)
    path.write_text(json.dumps(document), encoding="utf-8")


def plant_marks(root: Path, subject: str) -> None:
    """Mark every entry `accepted` and the list `complete`, as a stranger could."""
    document = read_list(root, subject)
    for descriptor in document["manifests"]:
        descriptor["annotations"] = {**(descriptor.get("annotations") or {}), ACCEPTED_KEY: "true"}
    document["annotations"] = {COMPLETE_KEY: "true"}
    rewrite_list(list_file(root, subject), document)


def strip_complete(root: Path, subject: str) -> None:
    document = read_list(root, subject)
    assert document.pop("annotations", {}).get(COMPLETE_KEY) == "true", "setup: the export was complete"
    rewrite_list(list_file(root, subject), document)


def drop_entry(root: Path, subject: str, digest: str) -> None:
    document = read_list(root, subject)
    kept = [d for d in document["manifests"] if d["digest"] != digest]
    assert len(kept) < len(document["manifests"]), f"setup: {digest} was not listed"
    document["manifests"] = kept
    rewrite_list(list_file(root, subject), document)


def add_entry(registry_dir: Path, subject: str, descriptor: dict[str, Any]) -> None:
    """List `descriptor` for `subject` under one registry directory of a blob root, creating the list if needed."""
    algorithm, hex_digest = subject.split(":", 1)
    path = registry_dir / algorithm / hex_digest[:2] / hex_digest[2:32] / LIST_FILE
    if path.is_file():
        document = json.loads(path.read_bytes())
    else:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()
        document = {"schemaVersion": 2, "mediaType": INDEX_TYPE, "manifests": []}
    document["manifests"].append(descriptor)
    rewrite_list(path, document)


def named(root: Path) -> set[str]:
    """Every digest that any list under `root` names."""
    return {d["digest"] for path in list_files(root) for d in json.loads(path.read_bytes())["manifests"]}


def plant_list(entry: Path, digests: list[str]) -> None:
    """Put a list into the blob directory `entry` that names `digests` and calls itself complete."""
    path = entry / LIST_FILE
    entry.chmod(0o755)
    path.touch(exist_ok=True)
    rewrite_list(path, {
        "schemaVersion": 2,
        "mediaType": INDEX_TYPE,
        "manifests": [{"mediaType": MANIFEST_TYPE, "digest": d, "size": 1} for d in digests],
        "annotations": {COMPLETE_KEY: "true"},
    })


def block_list(root: Path, subject: str) -> Path:
    """Put a directory where the list of `subject` belongs, so it can be neither read nor written."""
    (entry,) = entry_dirs(root, subject)
    entry.chmod(0o755)
    (entry / LIST_FILE).unlink(missing_ok=True)
    (entry / LIST_FILE).mkdir()
    return entry / LIST_FILE


def snapshot(root: Path) -> dict[str, bytes]:
    """Every file under `root` with its bytes."""
    return {str(p.relative_to(root)): p.read_bytes() for p in sorted(root.rglob("*")) if p.is_file()}


# ── the registry ─────────────────────────────────────────────────────────────


def cosign_tag(subject: str, kind: str) -> str:
    return f"{subject.replace(':', '-')}.{kind}"


def registry_referrers(registry: str, repo: str, subject: str) -> dict[str, dict[str, Any]]:
    """digest -> manifest of every referrer, by the Referrers API or else the fallback tag."""
    status, index = list_referrers(registry, repo, subject)
    if status != 200:
        # `get_manifest` accepts image manifests only, and the fallback tag names an index.
        index = json.loads(fetch_manifest_raw(registry, repo, referrers_fallback_tag(subject))[0])
    assert index is not None
    return {d["digest"]: get_manifest(registry, repo, d["digest"]) for d in index["manifests"]}


def push_sbom_tag(registry: str, repo: str, subject: str, document: bytes) -> str:
    """Hang `document` on the `.sbom` tag the way `cosign attach sbom` does; returns the manifest digest."""
    manifest = {
        "schemaVersion": 2,
        "mediaType": MANIFEST_TYPE,
        "config": {
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "digest": push_blob(registry, repo, b"{}"),
            "size": 2,
        },
        "layers": [
            {
                "mediaType": "application/vnd.cyclonedx+json",
                "digest": push_blob(registry, repo, document),
                "size": len(document),
            }
        ],
    }
    digest, _ = push_manifest(registry, repo, manifest, reference=cosign_tag(subject, "sbom"))
    return digest


def layer_archive(files: dict[str, bytes]) -> bytes:
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as archive:
        for name, content in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(content)
            info.mode = 0o755
            archive.addfile(info, io.BytesIO(content))
    return lzma.compress(raw.getvalue())


def random_layer(name: str, size: int = 2048) -> bytes:
    return layer_archive({f"share/{name}": os.urandom(size)})


def push_layers(
    registry: str, repo: str, tag: str, layers: list[bytes], platform: str, *, marker: str,
) -> tuple[str, list[str]]:
    """Publish a package of exactly these layer archives; returns the platform digest and the layer digests."""
    os_name, architecture = platform.split("/")
    metadata = {"type": "bundle", "version": 1, "env": [{"key": "MARK", "type": "constant", "value": marker}]}
    config = json.dumps(metadata).encode()
    digests = [push_blob(registry, repo, layer) for layer in layers]
    manifest = {
        "schemaVersion": 2,
        "mediaType": MANIFEST_TYPE,
        "artifactType": "application/vnd.sh.ocx.package.v1",
        "config": {
            "mediaType": "application/vnd.sh.ocx.package.v1+json",
            "digest": push_blob(registry, repo, config),
            "size": len(config),
        },
        "layers": [
            {"mediaType": "application/vnd.oci.image.layer.v1.tar+xz", "digest": d, "size": len(layer)}
            for d, layer in zip(digests, layers, strict=True)
        ],
    }
    leaf, _ = push_manifest(registry, repo, manifest)
    index = {
        "schemaVersion": 2,
        "mediaType": INDEX_TYPE,
        "manifests": [
            {
                "mediaType": MANIFEST_TYPE,
                "digest": leaf,
                "size": len(json.dumps(manifest).encode()),
                "platform": {"os": os_name, "architecture": architecture},
            }
        ],
    }
    push_manifest(registry, repo, index, reference=tag)
    return leaf, digests


def digest_of(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


# ── the request log ──────────────────────────────────────────────────────────


@contextlib.contextmanager
def request_log(runner: OcxRunner) -> Iterator[list[str]]:
    """Every request line `runner` sends while the block runs, forwarded to its real target."""
    saved = dict(runner.env)
    lines: list[str] = []
    with forward_proxy.running({}) as proxy:
        for name in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"):
            runner.env[name] = proxy.url
        runner.env["NO_PROXY"] = runner.env["no_proxy"] = ""
        try:
            yield lines
        finally:
            lines.extend(request.request_line for request in proxy.requests)
            runner.env.clear()
            runner.env.update(saved)
