"""Multi-layer package push and pull acceptance tests.

These tests exercise the full lifecycle of multi-layer packages:
push with multiple --layer flags, install with multi-layer assembly,
layer reuse via digest references, and error paths.
"""

from __future__ import annotations

import io
import json
import stat
import tarfile
import time
import urllib.request
from pathlib import Path

from src import OcxRunner, assert_dir_exists, current_platform

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _make_layer_content(
    tmp_path: Path,
    name: str,
    files: dict[str, str],
) -> Path:
    """Create a directory with the given file tree, ready for bundling."""
    layer_dir = tmp_path / f"layer-{name}"
    for rel_path, content in files.items():
        p = layer_dir / rel_path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content)
        if rel_path.startswith("bin/"):
            p.chmod(p.stat().st_mode | stat.S_IEXEC)
    return layer_dir


def _bundle_layer(
    ocx: OcxRunner,
    layer_dir: Path,
    tmp_path: Path,
    *,
    ext: str = "tar.gz",
) -> Path:
    """Bundle a layer directory into an archive.

    `ext` controls the output format — `package create` picks compression
    from the output filename extension, so "tar.gz"/"tgz" → gzip,
    "tar.xz"/"txz" → xz.
    """
    bundle = tmp_path / f"{layer_dir.name}.{ext}"
    metadata_path = tmp_path / f"{layer_dir.name}-meta.json"
    metadata_path.write_text(json.dumps({
        "type": "bundle", "version": 1, "env": [
            {"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"},
        ],
    }))
    ocx.plain(
        "package", "create", "-m", str(metadata_path), "-o", str(bundle),
        "-p", current_platform(), str(layer_dir),
    )
    return bundle


def _push_multi_layer(
    ocx: OcxRunner,
    repo: str,
    tag: str,
    layers: list[str],
    tmp_path: Path,
    *,
    cascade: bool = False,
    metadata_path: Path | None = None,
) -> str:
    """Push a multi-layer package. Layers are positional args after the identifier.

    Returns the fully-qualified identifier.
    """
    fq = f"{ocx.registry}/{repo}:{tag}"
    plat = current_platform()
    if metadata_path is None:
        metadata_path = tmp_path / f"meta-{repo}-{tag}.json"
        metadata_path.write_text(json.dumps({
            "type": "bundle", "version": 1, "env": [
                {"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"},
            ],
        }))

    args = ["package", "push", "-p", plat, "-m", str(metadata_path)]
    if cascade:
        args.append("--cascade")
    args.extend(["-i", fq])
    args.extend(layers)
    ocx.plain(*args)
    return fq


# ---------------------------------------------------------------------------
# Push tests
# ---------------------------------------------------------------------------


def test_push_multi_layer_files(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a 2-layer package from archive files, verify it succeeds."""
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "liba"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho hello\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    fq = _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a), str(bundle_b)], tmp_path)
    # If we get here without error, the push succeeded.
    assert fq.endswith(f"{unique_repo}:1.0.0")


def test_push_single_layer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A single positional layer is accepted (no flag needed)."""
    layer = _make_layer_content(tmp_path, "only", {"bin/tool": "#!/bin/sh\necho ok\n"})
    bundle = _bundle_layer(ocx, layer, tmp_path)

    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle)], tmp_path)


def test_push_zero_layers_succeeds_with_metadata(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push with zero layers but explicit `--metadata` is a valid
    OCI config-only artifact (e.g. referrer-only / description-only
    manifests). Verify it round-trips via the registry manifest API."""
    plat = current_platform()
    meta = tmp_path / "meta.json"
    meta.write_text(json.dumps({
        "type": "bundle", "version": 1,
        "env": [{"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"}],
    }))
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"
    ocx.plain(
        "package", "push", "-p", plat, "-m", str(meta), "-i", fq,
    )

    # Walk the index → per-platform manifest and confirm `layers: []`.
    index = _fetch_manifest(ocx.registry, unique_repo, "1.0.0")
    first_manifest_digest = index["manifests"][0]["digest"]
    image_manifest = _fetch_manifest(ocx.registry, unique_repo, first_manifest_digest)
    assert image_manifest["layers"] == [], (
        f"expected empty layers array for config-only artifact, got: {image_manifest['layers']!r}"
    )


def test_push_zero_layers_without_metadata_fails(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push with zero layers and no `--metadata` is rejected before any
    network I/O — the CLI cannot infer a sibling metadata path without
    a file layer to key off."""
    plat = current_platform()
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"
    result = ocx.run(
        "package", "push", "-p", plat, "-i", fq,
        check=False, format=None,
    )
    assert result.returncode != 0
    combined = (result.stderr + result.stdout).lower()
    assert "--metadata" in combined or "metadata is required" in combined, (
        f"expected a metadata-required error, got:\n{result.stderr}\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# Round-trip tests (push + install)
# ---------------------------------------------------------------------------


def test_round_trip_zero_layers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a config-only package (zero layers + metadata), install it,
    verify the install succeeds and produces an empty content/ directory."""
    plat = current_platform()
    meta = tmp_path / "meta.json"
    meta.write_text(json.dumps({
        "type": "bundle", "version": 1,
        "env": [{"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"}],
    }))
    short = f"{unique_repo}:1.0.0"
    fq = f"{ocx.registry}/{short}"
    ocx.plain("package", "push", "-p", plat, "-m", str(meta), "-i", fq)
    ocx.plain("index", "update", short)

    result = ocx.json("package", "install", short)["packages"]
    content = Path(result[short]["path"]) / "content"

    assert_dir_exists(content)
    assert list(content.iterdir()) == [], (
        f"expected empty content/ for zero-layer package, got: {list(content.iterdir())!r}"
    )


def test_round_trip_multi_layer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a 2-layer package, install it, verify all files from both layers present."""
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "liba-content"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho hello\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    short = f"{unique_repo}:1.0.0"
    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a), str(bundle_b)], tmp_path)
    ocx.plain("index", "update", short)
    result = ocx.json("package", "install", short)["packages"]
    content = Path(result[short]["path"]) / "content"

    assert_dir_exists(content)
    assert (content / "lib" / "liba.so").exists(), "File from layer A missing"
    assert (content / "lib" / "liba.so").read_text() == "liba-content"
    assert (content / "bin" / "tool").exists(), "File from layer B missing"


def test_round_trip_shared_directory(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a 2-layer package where layers share a directory (bin/), install, verify merged."""
    layer_a = _make_layer_content(tmp_path, "a", {"bin/tool_a": "#!/bin/sh\necho a\n"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool_b": "#!/bin/sh\necho b\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    short = f"{unique_repo}:1.0.0"
    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a), str(bundle_b)], tmp_path)
    ocx.plain("index", "update", short)
    result = ocx.json("package", "install", short)["packages"]
    content = Path(result[short]["path"]) / "content"

    assert (content / "bin" / "tool_a").exists(), "File from layer A missing in shared dir"
    assert (content / "bin" / "tool_b").exists(), "File from layer B missing in shared dir"


def test_round_trip_layer_overlap_fails(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a 2-layer package with overlapping files, install fails with overlap error."""
    layer_a = _make_layer_content(tmp_path, "a", {"bin/conflict": "#!/bin/sh\necho a\n"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/conflict": "#!/bin/sh\necho b\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    short = f"{unique_repo}:1.0.0"
    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a), str(bundle_b)], tmp_path)
    ocx.plain("index", "update", short)

    result = ocx.run("package", "install", short, check=False)
    assert result.returncode != 0
    assert "overlap" in result.stderr.lower() or "conflict" in result.stderr.lower()


def _fetch_manifest(registry: str, repo: str, ref: str) -> dict:
    url = f"http://{registry}/v2/{repo}/manifests/{ref}"
    accept = "application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json"
    req = urllib.request.Request(url, headers={"Accept": accept})
    resp = urllib.request.urlopen(req, timeout=5)
    return json.loads(resp.read())


def _fetch_layer_digest(registry: str, repo: str, tag: str) -> str:
    """Walk `repo:tag` (image index → per-platform image manifest) and
    return the first layer descriptor's digest."""
    index = _fetch_manifest(registry, repo, tag)
    first_manifest_digest = index["manifests"][0]["digest"]
    image_manifest = _fetch_manifest(registry, repo, first_manifest_digest)
    return image_manifest["layers"][0]["digest"]


def test_push_digest_layer_reuse(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push layer A (tar.gz) as v1, then push v2 with A by digest + new layer B."""
    layer_a = _make_layer_content(tmp_path, "a", {"lib/shared.so": "shared-lib"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/new_tool": "#!/bin/sh\necho v2\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a)], tmp_path)
    ocx.plain("index", "update", f"{unique_repo}:1.0.0")

    layer_a_digest = _fetch_layer_digest(ocx.registry, unique_repo, "1.0.0")

    # The new CLI syntax requires the caller to declare the media type
    # of the reused layer alongside its digest. `.tar.gz` maps to
    # application/vnd.oci.image.layer.v1.tar+gzip via the existing
    # filename extension table.
    _push_multi_layer(
        ocx, unique_repo, "2.0.0",
        [f"{layer_a_digest}.tar.gz", str(bundle_b)],
        tmp_path,
    )
    ocx.plain("index", "update", f"{unique_repo}:2.0.0")

    result = ocx.json("package", "install", f"{unique_repo}:2.0.0")["packages"]
    content = Path(result[f"{unique_repo}:2.0.0"]["path"]) / "content"
    assert (content / "lib" / "shared.so").exists(), "Digest-referenced layer A missing"
    assert (content / "bin" / "new_tool").exists(), "File layer B missing"


def test_push_digest_layer_reuse_tar_xz(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Regression for the fabricated-media-type bug: a `.tar.xz` layer
    reused by digest must round-trip through push + install without
    the publisher silently declaring it as `tar+gzip`.

    On the buggy code the manifest for v2 would carry
    `application/vnd.oci.image.layer.v1.tar+gzip` regardless of the
    real archive format, and `ocx install` would then fail at pull
    time because `compression::CompressionAlgorithm::from_media_type`
    returns `Gzip` while the bytes on disk are xz-compressed.
    """
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "xz-shared"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho hi\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path, ext="tar.xz")
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path, ext="tar.gz")

    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a)], tmp_path)
    ocx.plain("index", "update", f"{unique_repo}:1.0.0")

    layer_a_digest = _fetch_layer_digest(ocx.registry, unique_repo, "1.0.0")

    _push_multi_layer(
        ocx, unique_repo, "2.0.0",
        [f"{layer_a_digest}.tar.xz", str(bundle_b)],
        tmp_path,
    )
    ocx.plain("index", "update", f"{unique_repo}:2.0.0")

    # Walk the pushed v2 manifest and assert the reused layer descriptor
    # carries the correct media type. Catches the regression at the
    # manifest layer rather than waiting for install-time extraction to
    # blow up on a mismatched compression algorithm.
    index = _fetch_manifest(ocx.registry, unique_repo, "2.0.0")
    image_manifest = _fetch_manifest(
        ocx.registry, unique_repo, index["manifests"][0]["digest"]
    )
    reused = next(
        layer for layer in image_manifest["layers"] if layer["digest"] == layer_a_digest
    )
    assert reused["mediaType"] == "application/vnd.oci.image.layer.v1.tar+xz", (
        f"reused layer A should declare tar+xz, got {reused['mediaType']}"
    )

    result = ocx.json("package", "install", f"{unique_repo}:2.0.0")["packages"]
    content = Path(result[f"{unique_repo}:2.0.0"]["path"]) / "content"
    assert (content / "lib" / "liba.so").exists(), "xz layer A not extracted on consumer"
    assert (content / "lib" / "liba.so").read_text() == "xz-shared"
    assert (content / "bin" / "tool").exists(), "File layer B missing"


def test_round_trip_zstd_layer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A `.tar.zst` layer (OCI 1.1 tar+zstd) round-trips through
    `package create` -> push -> install.

    This is the end-to-end parity test for the zstd backend: `package
    create -o foo.tar.zst` exercises the synchronous zstd encoder, push
    infers the `application/vnd.oci.image.layer.v1.tar+zstd` media type
    from the filename, and `package install` drives the asynchronous
    streaming `ZstdDecoder` decode path in `Client::pull_layer` — the
    same pipeline xz and gzip layers use.
    """
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "zstd-shared"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho hi\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path, ext="tar.zst")
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path, ext="tar.gz")

    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a)], tmp_path)
    ocx.plain("index", "update", f"{unique_repo}:1.0.0")

    # The v1 layer was pushed as a FILE (`.tar.zst`); its manifest media type
    # must come from push-time filename inference (media_type_from_path), not
    # the digest-suffix parsing exercised by the v2 reuse below.
    v1_index = _fetch_manifest(ocx.registry, unique_repo, "1.0.0")
    v1_manifest = _fetch_manifest(
        ocx.registry, unique_repo, v1_index["manifests"][0]["digest"]
    )
    assert v1_manifest["layers"][0]["mediaType"] == "application/vnd.oci.image.layer.v1.tar+zstd", (
        f"file-pushed .tar.zst layer should declare tar+zstd, got {v1_manifest['layers'][0]['mediaType']}"
    )

    layer_a_digest = _fetch_layer_digest(ocx.registry, unique_repo, "1.0.0")

    # Reuse the zstd layer by digest in v2, declaring its format via the
    # `.tar.zst` extension suffix — the same media-type-declaration contract
    # the xz/gzip reuse paths use.
    _push_multi_layer(
        ocx, unique_repo, "2.0.0",
        [f"{layer_a_digest}.tar.zst", str(bundle_b)],
        tmp_path,
    )
    ocx.plain("index", "update", f"{unique_repo}:2.0.0")

    # The reused layer descriptor must declare tar+zstd, not a fabricated
    # default — same assertion shape as the tar+xz regression test.
    index = _fetch_manifest(ocx.registry, unique_repo, "2.0.0")
    image_manifest = _fetch_manifest(
        ocx.registry, unique_repo, index["manifests"][0]["digest"]
    )
    reused = next(
        layer for layer in image_manifest["layers"] if layer["digest"] == layer_a_digest
    )
    assert reused["mediaType"] == "application/vnd.oci.image.layer.v1.tar+zstd", (
        f"reused layer A should declare tar+zstd, got {reused['mediaType']}"
    )

    result = ocx.json("package", "install", f"{unique_repo}:2.0.0")["packages"]
    content = Path(result[f"{unique_repo}:2.0.0"]["path"]) / "content"
    assert (content / "lib" / "liba.so").exists(), "zstd layer A not extracted on consumer"
    assert (content / "lib" / "liba.so").read_text() == "zstd-shared"
    assert (content / "bin" / "tool").exists(), "File layer B missing"


def test_push_bare_digest_is_rejected(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A bare `sha256:<hex>` with no `.<ext>` suffix must be refused at
    the CLI layer — OCX refuses to guess the media type of a reused
    layer, because a wrong guess silently breaks consumers."""
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho ok\n"})
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    (tmp_path / "meta.json").write_text(json.dumps({
        "type": "bundle", "version": 1,
        "env": [{"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"}],
    }))
    bare_digest = "sha256:" + "0" * 64
    result = ocx.run(
        "package", "push", "-p", current_platform(),
        "-m", str(tmp_path / "meta.json"),
        "-i", f"{ocx.registry}/{unique_repo}:1.0.0",
        bare_digest,
        str(bundle_b),
        check=False, format=None,
    )
    assert result.returncode != 0
    combined = (result.stderr + result.stdout).lower()
    assert "bare layer digest" in combined or "extension suffix" in combined, (
        f"expected a bare-digest error mentioning the required suffix, got:\n{result.stderr}\n{result.stdout}"
    )


def test_push_digest_layer_not_found(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A well-formed `sha256:<hex>.tar.gz` pointing at a blob the
    registry doesn't actually have fails with a clear error."""
    fake_digest = "sha256:" + "0" * 64
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho ok\n"})
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    (tmp_path / "meta.json").write_text(json.dumps({
        "type": "bundle", "version": 1,
        "env": [{"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin"}],
    }))
    result = ocx.run(
        "package", "push", "-p", current_platform(),
        "-m", str(tmp_path / "meta.json"),
        "-i", f"{ocx.registry}/{unique_repo}:1.0.0",
        f"{fake_digest}.tar.gz",
        str(bundle_b),
        check=False, format=None,
    )
    assert result.returncode != 0
    assert "blob not found" in result.stderr.lower()


def test_push_digest_only_without_metadata_fails(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """When every layer is a digest reference, `--metadata` is mandatory —
    there is no file layer to sniff a sibling metadata path from. The
    guard must fire before any network I/O."""
    # Stage a real layer so we have a valid digest on the registry to
    # reference. Without this, the push could fail for the wrong reason
    # (BlobNotFound) and hide the guard we're trying to cover.
    layer_a = _make_layer_content(tmp_path, "a", {"lib/a.so": "a"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    _push_multi_layer(ocx, unique_repo, "1.0.0", [str(bundle_a)], tmp_path)
    ocx.plain("index", "update", f"{unique_repo}:1.0.0")
    layer_a_digest = _fetch_layer_digest(ocx.registry, unique_repo, "1.0.0")

    result = ocx.run(
        "package", "push", "-p", current_platform(),
        "-i", f"{ocx.registry}/{unique_repo}:2.0.0",
        f"{layer_a_digest}.tar.gz",
        check=False, format=None,
    )
    assert result.returncode != 0
    combined = (result.stderr + result.stdout).lower()
    assert "--metadata" in combined or "metadata is required" in combined, (
        f"expected a metadata-required error, got:\n{result.stderr}\n{result.stdout}"
    )


def test_cascade_multi_layer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Push a 2-layer package with --cascade, verify rolling tags exist."""
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "liba"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho hi\n"})
    bundle_a = _bundle_layer(ocx, layer_a, tmp_path)
    bundle_b = _bundle_layer(ocx, layer_b, tmp_path)

    _push_multi_layer(
        ocx, unique_repo, "1.2.3",
        [str(bundle_a), str(bundle_b)],
        tmp_path, cascade=True,
    )
    # Index all tags so we can verify cascade
    ocx.plain("index", "update", unique_repo)
    result = ocx.json("index", "list", unique_repo)
    (entry,) = result["items"]
    assert entry["package"] == unique_repo
    tags = entry["tags"]
    assert "1.2.3" in tags
    assert "1.2" in tags
    assert "1" in tags


def test_push_ambiguous_metadata_rejected(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Two file layers with sibling metadata pointing at distinct paths
    must be rejected — the caller has to disambiguate via -m. Plan §5
    Phase 5 acceptance gate for `resolve_metadata_path`.
    """
    # Place two file layers in *separate* parent directories so each
    # infers a distinct sibling metadata path.
    dir_a = tmp_path / "a"
    dir_b = tmp_path / "b"
    layer_a_dir = _make_layer_content(dir_a, "a", {"lib/a.so": "a"})
    layer_b_dir = _make_layer_content(dir_b, "b", {"bin/tool": "#!/bin/sh\necho ok\n"})
    bundle_a = _bundle_layer(ocx, layer_a_dir, dir_a)
    bundle_b = _bundle_layer(ocx, layer_b_dir, dir_b)
    # Write distinct sibling metadata to confirm the inference targets
    # would collide.
    (dir_a / f"{bundle_a.stem}-metadata.json").write_text(
        json.dumps({"type": "bundle", "version": 1})
    )
    (dir_b / f"{bundle_b.stem}-metadata.json").write_text(
        json.dumps({"type": "bundle", "version": 1})
    )

    plat = current_platform()
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"
    result = ocx.run(
        "package", "push", "-p", plat, "-i", fq,
        str(bundle_a), str(bundle_b),
        check=False, format=None,
    )
    assert result.returncode == 64, (
        f"expected exit 64 (UsageError) for ambiguous metadata candidates, "
        f"got {result.returncode}\nstderr: {result.stderr}"
    )
    combined = (result.stderr + result.stdout).lower()
    assert "metadata" in combined and ("ambig" in combined or "distinct" in combined or "--metadata" in combined), (
        f"expected an ambiguity / pass-explicit-metadata message; got:\n{result.stderr}\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# --layers-from: layer lists read from a file or stdin
# ---------------------------------------------------------------------------


def _layer_digests(ocx: OcxRunner, repo: str, tag: str) -> list[str]:
    """Layer digests of the first platform manifest of `repo:tag`, in manifest order."""
    index = _fetch_manifest(ocx.registry, repo, tag)
    manifest = _fetch_manifest(ocx.registry, repo, index["manifests"][0]["digest"])
    return [layer["digest"] for layer in manifest["layers"]]


def _write_meta(tmp_path: Path) -> Path:
    meta = tmp_path / "meta-layers-from.json"
    meta.write_text(json.dumps({
        "type": "bundle", "version": 1, "env": [
            {"key": "PATH", "type": "path", "required": True, "visibility": "public", "value": "${installPath}/bin"},
        ],
    }))
    return meta


def _push_two_bundles(ocx: OcxRunner, repo: str, tmp_path: Path) -> list[str]:
    """Push bundles A and B as 1.0.0 and return their layer digests."""
    layer_a = _make_layer_content(tmp_path, "a", {"lib/liba.so": "liba"})
    layer_b = _make_layer_content(tmp_path, "b", {"bin/tool": "#!/bin/sh\necho b\n"})
    _push_multi_layer(
        ocx, repo, "1.0.0",
        [str(_bundle_layer(ocx, layer_a, tmp_path)), str(_bundle_layer(ocx, layer_b, tmp_path))],
        tmp_path,
    )
    return _layer_digests(ocx, repo, "1.0.0")


def _push_args(ocx: OcxRunner, repo: str, tag: str, meta: Path, *extra: str) -> tuple[str, ...]:
    return (
        "package", "push", "-p", current_platform(), "-m", str(meta),
        "-i", f"{ocx.registry}/{repo}:{tag}", *extra,
    )


def test_push_layers_from_matches_positional(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A listed push yields the manifest layers of the positional push, in order,
    with a layout tail on one line."""
    digest_a, digest_b = _push_two_bundles(ocx, unique_repo, tmp_path)
    meta = _write_meta(tmp_path)
    spec_a, spec_b = f"{digest_a}.tar.gz", f"{digest_b}.tar.gz:strip=0"

    ocx.plain(*_push_args(ocx, unique_repo, "2.0.0", meta, spec_a, spec_b))
    lst = tmp_path / "layers.txt"
    lst.write_text(f"{spec_a}\n{spec_b}\n", encoding="utf-8")
    ocx.plain(*_push_args(ocx, unique_repo, "3.0.0", meta, "--layers-from", str(lst)))

    positional = _layer_digests(ocx, unique_repo, "2.0.0")
    assert positional == [digest_a, digest_b]
    assert _layer_digests(ocx, unique_repo, "3.0.0") == positional

    # A digest absent from the registry fails as it does for a positional.
    absent = "sha256:" + "0" * 64
    lst.write_text(f"{absent}.tar.gz\n", encoding="utf-8")
    listed = ocx.run(*_push_args(ocx, unique_repo, "4.0.0", meta, "--layers-from", str(lst)), check=False)
    positional_missing = ocx.run(*_push_args(ocx, unique_repo, "4.0.0", meta, f"{absent}.tar.gz"), check=False)
    assert listed.returncode != 0
    assert listed.returncode == positional_missing.returncode


def test_layers_from_mixed_with_positional_keeps_order(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """One positional layer, then a list of two: manifest order is positional, listed, listed."""
    digest_a, digest_b = _push_two_bundles(ocx, unique_repo, tmp_path)
    layer_c = _make_layer_content(tmp_path, "c", {"share/c.txt": "c"})
    bundle_c = _bundle_layer(ocx, layer_c, tmp_path)
    meta = _write_meta(tmp_path)
    lst = tmp_path / "layers.txt"
    lst.write_text(f"{digest_a}.tar.gz\n{digest_b}.tar.gz\n", encoding="utf-8")

    ocx.plain(*_push_args(ocx, unique_repo, "2.0.0", meta, str(bundle_c), "--layers-from", str(lst)))

    digests = _layer_digests(ocx, unique_repo, "2.0.0")
    assert len(digests) == 3
    assert digests[1:] == [digest_a, digest_b], "listed layers follow the positional one, in file order"
    assert digests[0] not in (digest_a, digest_b)


def test_layers_from_accepts_crlf_and_utf8_bom(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A list saved by a Windows editor (BOM, CRLF, blank line) reads like the LF file."""
    digest_a, digest_b = _push_two_bundles(ocx, unique_repo, tmp_path)
    meta = _write_meta(tmp_path)
    lst = tmp_path / "layers.txt"
    lst.write_bytes(b"\xef\xbb\xbf" + f"{digest_a}.tar.gz\r\n\r\n{digest_b}.tar.gz\r\n".encode())

    ocx.plain(*_push_args(ocx, unique_repo, "2.0.0", meta, "--layers-from", str(lst)))

    assert _layer_digests(ocx, unique_repo, "2.0.0") == [digest_a, digest_b]


def test_layers_from_malformed_list_exits_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A bad line and a UTF-16 list exit 65 with `layer_list_invalid`; the same text
    as a positional is a usage error (64)."""
    meta = _write_meta(tmp_path)
    bad = tmp_path / "bad.txt"
    bad.write_text("./ok.tar.gz\n\n./bad.tar.gz:strip=x\n", encoding="utf-8")
    result = ocx.run(*_push_args(ocx, unique_repo, "1.0.0", meta, "--layers-from", str(bad)), check=False)
    assert result.returncode == 65, result.stderr
    error = json.loads(result.stdout)["error"]
    assert error["detail"] == "layer_list_invalid"
    assert str(bad) in error["message"] and "line 3" in error["message"], error["message"]

    utf16 = tmp_path / "utf16.txt"
    utf16.write_text("./a.tar.gz\n", encoding="utf-16")
    result = ocx.run(*_push_args(ocx, unique_repo, "1.0.0", meta, "--layers-from", str(utf16)), check=False)
    assert result.returncode == 65, result.stderr
    assert json.loads(result.stdout)["error"]["detail"] == "layer_list_invalid"

    positional = ocx.run(*_push_args(ocx, unique_repo, "1.0.0", meta, "./bad.tar.gz:strip=x"), check=False)
    assert positional.returncode == 64, positional.stderr


def test_layers_from_missing_file_exits_74(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A missing list and a directory in its place both exit 74 and name the path."""
    meta = _write_meta(tmp_path)
    for path in (tmp_path / "missing.txt", tmp_path):
        result = ocx.run(*_push_args(ocx, unique_repo, "1.0.0", meta, "--layers-from", str(path)), check=False)
        assert result.returncode == 74, result.stderr
        assert str(path) in json.loads(result.stdout)["error"]["message"]


def test_layers_from_stdin(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """`--layers-from -` reads the list from stdin; with `--script -` on `package test` it exits 64."""
    digest_a, digest_b = _push_two_bundles(ocx, unique_repo, tmp_path)
    meta = _write_meta(tmp_path)

    ocx.plain(
        *_push_args(ocx, unique_repo, "2.0.0", meta, "--layers-from", "-"),
        stdin=f"{digest_a}.tar.gz\n{digest_b}.tar.gz\n",
    )
    assert _layer_digests(ocx, unique_repo, "2.0.0") == [digest_a, digest_b]

    script = tmp_path / "smoke.star"
    script.write_text("expect.true(True)\n")
    both = ocx.run(
        "package", "test", "-i", f"{ocx.registry}/{unique_repo}:2.0.0", "-p", current_platform(),
        "-m", str(meta), "--layers-from", "-", "--script", "-",
        stdin=f"{digest_a}.tar.gz\n", check=False,
    )
    assert both.returncode == 64, both.stderr
    message = both.stdout + both.stderr
    assert "--layers-from" in message and "--script" in message, message


def _tiny_layer(tmp_path: Path, name: str, files: dict[str, bytes], mode: int = 0o644) -> Path:
    """A distinct one-purpose tar.gz layer built in-process (hundreds of `package create` runs would be slow)."""
    archive = tmp_path / f"tiny-{name}.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        for rel, data in files.items():
            info = tarfile.TarInfo(rel)
            info.size = len(data)
            info.mode = mode
            info.mtime = 0
            tar.addfile(info, io.BytesIO(data))
    return archive


def test_package_test_layers_from_many_digest_layers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """More than 410 digest layers (33,180 characters as arguments, past the 32,767 a Windows
    command line holds) pass through a list: the package materializes and the script runs."""
    count = 420
    # `bin/` must exist: the metadata's PATH entry requires it.
    first = _tiny_layer(tmp_path, "0", {"share/f0.txt": b"layer 0", "bin/placeholder": b""})
    archives = [first] + [
        _tiny_layer(tmp_path, str(i), {f"share/f{i}.txt": f"layer {i}".encode()}) for i in range(1, count)
    ]
    meta = _write_meta(tmp_path)
    push_list = tmp_path / "push-layers.txt"
    push_list.write_text("\n".join(str(a) for a in archives) + "\n", encoding="utf-8")
    ocx.plain(*_push_args(ocx, unique_repo, "1.0.0", meta, "--layers-from", str(push_list)))

    digests = _layer_digests(ocx, unique_repo, "1.0.0")
    assert len(digests) == count
    layers = tmp_path / "digest-layers.txt"
    lines = [f"{d}.tar.gz" for d in digests]
    layers.write_text("\n".join(lines) + "\n", encoding="utf-8")
    assert sum(len(line) + 1 for line in lines) > 32_767

    script = tmp_path / "smoke.star"
    # File reads, not a spawned tool: a shell-script tool cannot run on Windows, the platform this guards.
    script.write_text(
        "".join(f'expect.eq(ocx.read_file("share/f{i}.txt"), "layer {i}")\n' for i in (0, count // 2, count - 1))
    )
    started = time.monotonic()
    result = ocx.run(
        "package", "test", "-i", f"{ocx.registry}/{unique_repo}:1.0.0", "-p", current_platform(),
        "-m", str(meta), "--layers-from", str(layers), "--script", str(script),
        check=False,
    )
    print(f"package test over {count} digest layers took {time.monotonic() - started:.1f}s")
    assert result.returncode == 0, result.stderr
