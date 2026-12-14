# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx package inspect``.

Read-only, ref-shape adaptive:
  * default + image-index ref → platform ``candidates`` (no metadata).
  * default + single-manifest / ``@digest`` ref → ``metadata`` + ``layers``
    (no chain).
  * ``--resolve`` → platform-selected ``metadata`` + ``layers`` +
    ``resolution`` chain (layers live at the top level, not inside the chain).

``-p/--platform`` applies only with ``--resolve``. Honors global
``--offline`` / ``--format``.

Exit codes per quality-rust-exit_codes.md:
  0  = Success
  79 = NotFound (unknown tag)
  81 = PolicyBlocked (offline + config blob absent locally)
"""
from __future__ import annotations

import json
import shutil
import urllib.request
from pathlib import Path
from uuid import uuid4

import pytest

from src import OcxRunner
from src.helpers import (
    dep_entry,
    inspect_entry,
    inspect_names,
    make_package,
    rglob_no_links,
)
from src.registry import fetch_manifest_digest
from src.runner import registry_dir

pytestmark = pytest.mark.command("package_inspect")


def test_inspect_default_lists_index_candidates(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Default inspect of an image-index tag lists platform candidates only."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    data = inspect_entry(ocx.json("package", "inspect", pkg.short), pkg.short)

    assert "metadata" not in data, "candidate listing must not load metadata"
    assert "resolution" not in data
    assert "layers" not in data, "an index candidate listing selects no manifest"
    candidates = data["candidates"]
    assert len(candidates) >= 1
    c = candidates[0]
    assert c["digest"].startswith("sha256:")
    assert c["platform"]["os"] and c["platform"]["architecture"]
    assert c["media_type"]
    assert isinstance(c["size"], int)
    assert "pinned" not in c, "the candidate key is `pinned_identifier`"
    assert c["pinned_identifier"].endswith(f"@{c['digest']}"), (
        "each candidate is a pullable reference, so a caller never splices one"
    )


def test_inspect_rejects_duplicate_references(ocx: OcxRunner) -> None:
    """Naming the same package twice is a usage error (exit 64).

    The identifier-keyed report collapses duplicates through
    ``drain_package_tasks`` and would silently drop a result row, so the
    duplicate is rejected before any fetch.
    """
    result = ocx.run(
        "package", "inspect", "dup-tool:1.0.0", "dup-tool:1.0.0", format=None, check=False
    )

    assert result.returncode == 64, f"expected usage error, got {result.returncode}: {result.stderr}"
    assert "duplicate" in result.stderr.lower()


def test_inspect_digest_manifest_shows_metadata(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A ``<repo>@<digest>`` ref pointing at a child manifest shows metadata."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    child = inspect_entry(ocx.json("package", "inspect", pkg.short), pkg.short)[
        "candidates"
    ][0]["digest"]

    digest_ref = f"{unique_repo}@{child}"
    data = inspect_entry(ocx.json("package", "inspect", digest_ref), digest_ref)

    assert "candidates" not in data
    assert "resolution" not in data
    assert data["digest"] == child
    assert "@" not in data["identifier"], "identifier never carries a digest"
    assert data["pinned_identifier"] == f"{data['identifier']}@{child}"
    assert "pinned_digest" not in data, "the digest key is `digest`"
    assert data["metadata"]["version"] == 1
    env_keys = {v["key"] for v in data["metadata"]["env"]}
    assert "PATH" in env_keys, f"expected PATH env var, got {env_keys}"
    # Default-mode manifest inspect surfaces the manifest's layers directly,
    # no --resolve required.
    assert len(data["layers"]) >= 1, "default manifest inspect must show layers"
    layer = data["layers"][0]
    assert layer["digest"].startswith("sha256:")
    assert layer["media_type"]
    assert isinstance(layer["size"], int)


def test_inspect_resolve_adds_metadata_and_chain(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """``--resolve`` platform-selects and adds the resolution chain."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    data = inspect_entry(ocx.json("package", "inspect", "--resolve", pkg.short), pkg.short)

    assert data["metadata"]["version"] == 1
    resolution = data["resolution"]
    assert resolution["pinned_identifier"]
    assert "pinned" not in resolution, "the resolution key is `pinned_identifier`"
    assert "layers" not in resolution, "layers moved out of the resolution chain"
    chain = resolution["chain"]
    assert len(chain) >= 2, chain
    # Every chain entry is a descriptor object, not a bare digest string:
    # digest + role + media_type + a non-negative integer size, omitted when
    # the walk never saw a descriptor for the blob (the plain tree humanises it).
    for entry in chain:
        assert entry["digest"].startswith("sha256:"), entry
        assert entry["role"] in {"image_index", "manifest", "config"}, entry
        assert entry["media_type"], entry
        if "size" in entry:
            assert isinstance(entry["size"], int) and entry["size"] >= 0, entry
    roles = [e["role"] for e in chain]
    assert roles[-1] == "config", roles
    assert isinstance(chain[-1]["size"], int), chain[-1]
    assert "manifest" in roles, roles
    # Layers render alongside metadata (same surface as default mode), not
    # inside the resolution chain.
    assert len(data["layers"]) >= 1
    layer = data["layers"][0]
    assert layer["digest"].startswith("sha256:")
    assert layer["media_type"]
    assert isinstance(layer["size"], int)


def test_inspect_resolve_platform_selects_child(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Multi-platform tag: default lists both; ``--resolve -p`` picks one."""
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path / "amd64",
        platform="linux/amd64", cascade=False,
    )
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path / "arm64",
        platform="linux/arm64", cascade=False,
    )
    short = f"{unique_repo}:1.0.0"

    listed = {
        f"{c['platform']['os']}/{c['platform']['architecture']}"
        for c in inspect_entry(ocx.json("package", "inspect", short), short)["candidates"]
    }
    assert {"linux/amd64", "linux/arm64"} <= listed, listed

    amd = inspect_entry(
        ocx.json("package", "inspect", "--resolve", "-p", "linux/amd64", short), short
    )
    arm = inspect_entry(
        ocx.json("package", "inspect", "--resolve", "-p", "linux/arm64", short), short
    )
    assert amd["digest"] != arm["digest"]


def test_inspect_unknown_tag_exits_79(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """An unknown tag resolves to NotFound (exit 79)."""
    make_package(ocx, unique_repo, "1.0.0", tmp_path)

    result = ocx.run(
        "package", "inspect", f"{unique_repo}:9.9.9", format=None, check=False
    )

    assert result.returncode == 79, (
        f"expected 79, got {result.returncode}\nstderr: {result.stderr}"
    )


def test_inspect_resolve_offline_missing_config_blob_exits_81(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """``--resolve --offline`` with the config blob absent is PolicyBlocked (81).

    ``make_package`` runs ``index update`` which persists the manifest chain
    but not the OCX config blob, so an offline resolve selects the platform
    manifest locally yet cannot load metadata.
    """
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    result = ocx.run(
        "--offline", "package", "inspect", "--resolve", pkg.short,
        format=None, check=False,
    )

    assert result.returncode == 81, (
        f"expected 81, got {result.returncode}\nstderr: {result.stderr}"
    )


# ---------------------------------------------------------------------------
# Specification tests for documented gaps in the `package inspect` design
# record (`subsystem-cli-commands.md` "package inspect" gotcha checklist).
# Each test traces to one gap (F1..F5). They are written before the
# `resolve_top_manifest` implementation lands and currently fail (the stub
# panics with `unimplemented!()` in every default-mode path, F2/F3/F5, and
# F1 covers a genuinely uncovered ref shape).
# ---------------------------------------------------------------------------


def _registry_get(url: str, accept: str) -> tuple[bytes, str]:
    """GET a manifest, returning ``(body, content_type)``."""
    req = urllib.request.Request(url, headers={"Accept": accept})
    with urllib.request.urlopen(req, timeout=5) as resp:
        return resp.read(), resp.headers.get("Content-Type", "")


def _registry_put(url: str, body: bytes, content_type: str) -> None:
    """PUT a manifest body under ``url`` with the given media type."""
    req = urllib.request.Request(
        url, data=body, method="PUT",
        headers={"Content-Type": content_type},
    )
    with urllib.request.urlopen(req, timeout=5):
        return


def test_inspect_default_platform_flag_ignored_without_resolve(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """F2 (Block gap): ``-p`` is ignored in default mode.

    A multi-platform tag (image index, two platforms) inspected without
    ``--resolve`` must return the FULL candidate set regardless of ``-p`` —
    byte-identical to the same invocation without ``-p``. Proves the
    platform flag does not narrow the candidate listing in default mode.
    """
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path / "amd64",
        platform="linux/amd64", cascade=False,
    )
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path / "arm64",
        platform="linux/arm64", cascade=False,
    )
    short = f"{unique_repo}:1.0.0"

    without_flag = ocx.run("package", "inspect", short).stdout
    with_flag = ocx.run(
        "package", "inspect", "-p", "linux/amd64", short
    ).stdout

    assert with_flag == without_flag, (
        "-p must be ignored in default mode (byte-identical output expected)\n"
        f"without -p: {without_flag!r}\nwith -p: {with_flag!r}"
    )
    listed = {
        f"{c['platform']['os']}/{c['platform']['architecture']}"
        for c in inspect_entry(json.loads(with_flag), short)["candidates"]
    }
    assert {"linux/amd64", "linux/arm64"} <= listed, (
        f"default mode must list ALL platforms even with -p, got {listed}"
    )


def test_inspect_default_flat_tag_shows_metadata_no_chain(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """F1 (Warn gap): a flat (non-index) image-manifest *tag*.

    The existing suite only covers the flat shape via ``@digest``. This
    covers the flat-*tag* entry shape: a tag pointing directly at a single
    image manifest (no image index) must yield the ``metadata`` shape with
    NO ``candidates`` and NO ``resolution`` keys.

    ``ocx package push`` always wraps in an image index, so the flat-tag
    manifest is materialized by retagging a child manifest digest directly
    on the registry, then re-indexing that tag.
    """
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False)
    tag_ref = f"{unique_repo}:1.0.0"
    child = inspect_entry(ocx.json("package", "inspect", tag_ref), tag_ref)[
        "candidates"
    ][0]["digest"]

    # Retag the child image manifest under a new tag so the tag points
    # directly at a bare image manifest (not an image index).
    img_mt = "application/vnd.oci.image.manifest.v1+json"
    base = f"http://{ocx.registry}/v2/{unique_repo}/manifests"
    body, _ = _registry_get(f"{base}/{child}", img_mt)
    _registry_put(f"{base}/flat", body, img_mt)
    flat_ref = f"{unique_repo}:flat"
    # A bare image manifest is not indexable: the index locks image indices, so
    # there is nothing to record and `index update` says so rather than
    # committing a root tag pointing at a manifest with no `o/` object.
    result = ocx.plain("index", "update", flat_ref, check=False)
    assert result.returncode == 79, (
        "a tag resolving to a bare image manifest must report no indexable tag, "
        f"got {result.returncode}: {result.stderr}"
    )

    data = inspect_entry(ocx.json("package", "inspect", flat_ref), flat_ref)

    assert "candidates" not in data, "flat-tag manifest must not list candidates"
    assert "resolution" not in data, "default mode must not add a resolution chain"
    assert data["metadata"]["version"] == 1
    assert len(data["layers"]) >= 1, "flat-tag manifest inspect must show layers"
    env_keys = {v["key"] for v in data["metadata"]["env"]}
    assert "PATH" in env_keys, f"expected PATH env var, got {env_keys}"


def test_inspect_default_offline_missing_manifest_blob_exits_81(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """F3 (Warn gap): default-mode offline with the manifest blob absent.

    Distinct from ``test_inspect_resolve_offline_missing_config_blob_exits_81``
    (which is ``--resolve`` + config-blob miss). Here the tag→digest pointer
    is pinned locally (``index update`` persists it) but the manifest blob
    itself is removed before going offline, so a *default-mode* inspect
    cannot fetch the manifest and must exit 81 (PolicyBlocked).
    """
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False)

    # `index update` persisted the tag→digest root document (A2) and the
    # verbatim dispatch-object CAS as siblings under the local index
    # collection (`$OCX_HOME/index/<source>/p/<repo>.json` +
    # `$OCX_HOME/index/<source>/p/<repo>/o/<algo>/<hex>.json`). Drop only the
    # dispatch-object cache so the digest stays pinned locally (the root
    # document survives) but the manifest content is gone — default-mode
    # offline inspect must report PolicyBlocked rather than NotFound.
    # Note: `$OCX_HOME/blobs/` (the raw OCI BlobStore) is unrelated to this
    # scenario — it never holds index-layer manifest chain content, only
    # actual package layer bytes fetched during install. Remove it
    # defensively too in case a future change starts persisting there.
    blobs_root = Path(ocx.env["OCX_HOME"]) / "blobs"
    if blobs_root.exists():
        shutil.rmtree(blobs_root)
    source_dir = Path(ocx.env["OCX_HOME"]) / "index" / registry_dir(ocx.registry)
    repo_index_dir = source_dir / "p" / unique_repo
    manifest_objects = repo_index_dir / "o"
    if manifest_objects.exists():
        shutil.rmtree(manifest_objects)
    root_document = source_dir / "p" / f"{unique_repo}.json"
    assert root_document.exists(), "root document must remain so the digest stays pinned"

    result = ocx.run(
        "--offline", "package", "inspect", pkg.short,
        format=None, check=False,
    )

    assert result.returncode == 81, (
        f"expected 81 (PolicyBlocked), got {result.returncode}\n"
        f"stderr: {result.stderr}"
    )


def test_inspect_default_has_no_install_side_effects(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """F5 (Block gap, reframed): inspect performs no install/symlink mutation.

    After a default-mode inspect, no install or symlink side effects may
    exist for the inspected repo: no candidate symlink and no assembled
    package directory. The local index / blob CAS MAY be populated on a
    cache miss (default-mode inspect uses ``IndexOperation::Resolve`` and is
    permitted to warm the index) — only install/symlink mutation is forbidden.
    """
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    ocx.json("package", "inspect", pkg.short)

    home = Path(ocx.env["OCX_HOME"])
    reg = registry_dir(ocx.registry)

    repo_symlink_root = home / "symlinks" / reg / unique_repo
    assert not repo_symlink_root.exists(), (
        f"inspect must not create symlinks for the repo: {repo_symlink_root}"
    )

    candidates_root = home / "symlinks" / reg / unique_repo / "candidates"
    assert not candidates_root.exists(), (
        f"inspect must not create a candidate symlink: {candidates_root}"
    )

    packages_root = home / "packages"
    if packages_root.exists():
        for entry in rglob_no_links(packages_root, "metadata.json"):
            assert unique_repo not in entry.read_text(), (
                f"inspect must not assemble a package for {unique_repo}: {entry}"
            )


# ---------------------------------------------------------------------------
# Multi-package `inspect PKGS...` — pluralization + deterministic batch order.
# ---------------------------------------------------------------------------


def test_inspect_multiple_packages_plain_renders_in_input_order(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Plain ``package inspect A B C`` renders each package's tree in input order."""
    short_id = uuid4().hex[:8]
    repo_a = f"t_{short_id}_inspect_multi_a"
    repo_b = f"t_{short_id}_inspect_multi_b"
    repo_c = f"t_{short_id}_inspect_multi_c"
    a = make_package(ocx, repo_a, "1.0.0", tmp_path)
    b = make_package(ocx, repo_b, "1.0.0", tmp_path)
    c = make_package(ocx, repo_c, "1.0.0", tmp_path)

    result = ocx.plain("package", "inspect", a.short, b.short, c.short)

    offset_a = result.stdout.index(repo_a)
    offset_b = result.stdout.index(repo_b)
    offset_c = result.stdout.index(repo_c)
    assert offset_a < offset_b < offset_c, (
        f"expected trees in input order (a, b, c), got offsets {offset_a}, {offset_b}, {offset_c}\n"
        f"stdout: {result.stdout}"
    )


def test_inspect_multiple_packages_json_keyed_by_raw_identifier(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """JSON ``package inspect A B`` is an object keyed by each raw request identifier."""
    short_id = uuid4().hex[:8]
    repo_a = f"t_{short_id}_inspect_json_multi_a"
    repo_b = f"t_{short_id}_inspect_json_multi_b"
    a = make_package(ocx, repo_a, "1.0.0", tmp_path)
    b = make_package(ocx, repo_b, "1.0.0", tmp_path)

    data = ocx.json("package", "inspect", a.short, b.short)

    assert set(inspect_names(data)) == {a.short, b.short}
    assert "candidates" in inspect_entry(data, a.short)
    assert "candidates" in inspect_entry(data, b.short)


def test_inspect_single_package_json_still_keyed(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A single-package inspect is still keyed by the raw identifier (parity with ``which``)."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    data = ocx.json("package", "inspect", pkg.short)

    assert inspect_names(data) == [pkg.short]


def test_inspect_partial_failure_exits_nonzero_and_stable(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Partial failure exits nonzero; the exit code is stable across repeated runs.

    ``inspect A_good B_missing C_good`` — the missing package's failure
    determines the batch exit code (input-order-first, per
    ``drain_package_tasks``'s index sort). Running the same invocation twice
    proves the code is not completion-order dependent — the race the index
    sort fixed.
    """
    short_id = uuid4().hex[:8]
    repo_a = f"t_{short_id}_inspect_partial_a"
    repo_c = f"t_{short_id}_inspect_partial_c"
    a = make_package(ocx, repo_a, "1.0.0", tmp_path)
    c = make_package(ocx, repo_c, "1.0.0", tmp_path)
    missing = f"t_{short_id}_inspect_partial_b:9.9.9"

    first = ocx.run("package", "inspect", a.short, missing, c.short, format=None, check=False)
    second = ocx.run("package", "inspect", a.short, missing, c.short, format=None, check=False)

    assert first.returncode != 0, f"expected nonzero exit, stderr: {first.stderr}"
    assert first.returncode == second.returncode, (
        "exit code must be stable across repeated runs, "
        f"got {first.returncode} then {second.returncode}"
    )



def _hostile_registry(body: bytes):
    """A loopback registry answering every request with HTTP 500 and ``body``."""
    import threading
    from contextlib import contextmanager
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    class Handler(BaseHTTPRequestHandler):
        def _answer(self) -> None:
            self.send_response(500)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        do_GET = do_HEAD = do_POST = _answer

        def log_message(self, *args: object) -> None:
            """Keep the pytest output free of the server's access log."""

    @contextmanager
    def serve():
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"127.0.0.1:{server.server_address[1]}"
        finally:
            server.shutdown()
            server.server_close()
            thread.join()

    return serve()


def test_a_registry_error_body_cannot_forge_a_stderr_line(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A line break in a remote error body never starts a fresh diagnostic line on stderr."""
    with _hostile_registry(b"boom \r\nspoof: ok\nerror: fake\n") as authority:
        env = {"OCX_INSECURE_REGISTRIES": authority}
        result = ocx.run(
            "package", "inspect", f"{authority}/x/y:1",
            check=False, format=None, env_overrides=env,
        )
    assert result.returncode != 0
    assert "spoof: ok" in result.stderr or "fake" in result.stderr, result.stderr
    for line in result.stderr.splitlines():
        assert not line.startswith(("spoof:", "fake")), result.stderr
    assert sum(line.startswith("error:") for line in result.stderr.splitlines()) <= 1, result.stderr


def test_a_usage_error_escapes_invisible_characters_in_the_echoed_value(ocx: OcxRunner) -> None:
    """clap echoes the rejected value; bidi and zero-width characters in it reach stderr escaped."""
    result = ocx.run("--format", "js\u202eon\u200b", "package", "inspect", "x", check=False, format=None)
    assert result.returncode == 64, result.stderr
    assert "\u202e" not in result.stderr and "\u200b" not in result.stderr, repr(result.stderr)
    assert "\\u{202e}" in result.stderr, repr(result.stderr)


def test_inspect_resolve_chain_is_the_same_on_a_cold_and_a_warm_home(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """One selection gives one report: the cache state changes no field of ``resolution.chain``."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    homes = []
    for name in ("cold", "warm"):
        home = tmp_path / f"{name}-home"
        home.mkdir()
        homes.append(OcxRunner(ocx.binary, home, ocx.registry))
    cold, warm = homes
    warm.run("package", "pull", pkg.short)

    cold_report = inspect_entry(cold.json("package", "inspect", "--resolve", pkg.short), pkg.short)
    warm_report = inspect_entry(warm.json("package", "inspect", "--resolve", pkg.short), pkg.short)

    assert cold_report["resolution"]["chain"] == warm_report["resolution"]["chain"]
    assert "size" in cold_report["resolution"]["chain"][0], cold_report["resolution"]["chain"][0]


def test_inspect_resolve_reports_a_default_env_row_with_type_default(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A package's ``default`` env row keeps its declared type in the metadata report."""
    var_name = f"T_{unique_repo.upper().replace('-', '_')}_LICENSE_FILE"
    pkg = make_package(
        ocx, unique_repo, "1.0.0", tmp_path, cascade=False,
        env=[{"key": var_name, "type": "default", "value": "/opt/license.dat", "visibility": "public"}],
    )

    data = inspect_entry(ocx.json("package", "inspect", "--resolve", pkg.short), pkg.short)

    rows = [v for v in data["metadata"]["env"] if v["key"] == var_name]
    assert [r["type"] for r in rows] == ["default"], rows
    assert rows[0]["value"] == "/opt/license.dat"


ANNOTATION_KEY = "org.example.inspect"
VERSION_KEY = "org.opencontainers.image.version"


def test_inspect_shows_index_annotations_beside_candidates(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """An image index reference reports the index's own annotations next to its candidates."""
    pkg = make_package(
        ocx, unique_repo, "1.0.0", tmp_path, extra_push_args=["--annotation", f"{ANNOTATION_KEY}=index-value"]
    )

    data = inspect_entry(ocx.json("package", "inspect", pkg.short), pkg.short)

    assert data["candidates"], "the index lists its platforms"
    assert data["annotations"][ANNOTATION_KEY] == "index-value", data


def test_inspect_resolve_shows_platform_manifest_annotations(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The platform manifest carries the default version annotation `push` writes."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)

    data = inspect_entry(ocx.json("package", "inspect", "--resolve", pkg.short), pkg.short)

    assert data["annotations"][VERSION_KEY] == "1.0.0", data


def test_inspect_plain_prints_annotations_branch(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The plain tree lists each annotation under an `annotations` branch."""
    pkg = make_package(
        ocx, unique_repo, "1.0.0", tmp_path, extra_push_args=["--annotation", f"{ANNOTATION_KEY}=index-value"]
    )

    stdout = ocx.plain("package", "inspect", pkg.short).stdout

    assert "annotations" in stdout
    assert ANNOTATION_KEY in stdout and "index-value" in stdout, stdout


@pytest.mark.parametrize("flags", [[], ["--resolve"]], ids=["listing", "resolved"])
def test_inspect_of_a_digest_request_keeps_the_identifier_digest_free(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, flags: list[str]
) -> None:
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    request = f"{pkg.fq.rsplit(':', 1)[0]}@{fetch_manifest_digest(ocx.registry, unique_repo, '1.0.0')}"

    report = ocx.json("package", "inspect", *flags, request)

    (entry,) = report["packages"]
    assert entry["name"] == request, entry
    assert "@" not in entry["identifier"], entry
    assert entry["identifier"] == pkg.fq.rsplit(":", 1)[0], entry


def test_inspect_report_uses_the_frozen_identity_keys(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Every row naming a package carries ``identifier``; a pinned row adds ``pinned_identifier``
    and ``digest`` with it; the old keys are gone and the index blob's role is ``image_index``."""
    dep = make_package(ocx, f"{unique_repo}_dep", "1.0.0", tmp_path)
    pkg = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        dependencies=[dep_entry(ocx, dep, visibility="public")],
    )

    listing = inspect_entry(ocx.json("package", "inspect", pkg.short), pkg.short)
    for candidate in listing["candidates"]:
        assert candidate["pinned_identifier"].endswith(f"@{candidate['digest']}"), candidate
        assert "pinned" not in candidate, candidate

    data = inspect_entry(
        ocx.json("package", "inspect", "--resolve", "--closure", pkg.short), pkg.short
    )
    assert "pinned_digest" not in data, data
    assert data["pinned_identifier"] == f"{data['identifier']}@{data['digest']}", data
    assert "pinned" not in data["resolution"], data["resolution"]
    assert data["resolution"]["pinned_identifier"] == data["pinned_identifier"]
    (node,) = data["closure"]["deps"]
    assert "@" not in node["identifier"], node
    assert node["pinned_identifier"] == f"{node['identifier']}@{node['digest']}", node
    roles = {blob["role"] for blob in data["resolution"]["chain"]}
    assert "index" not in roles, roles
