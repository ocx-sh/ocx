"""Raw `config.v2` / `patch.v2` document manifests and the CLI wrappers that push them.

The raw builders write manifests the `ocx` writer never would (wrong kind,
index-wrapped, oversize, annotation-heavy), so reader refusals are testable.
Shapes follow ADR patch_config_v2 section 7.1: image manifest, `artifactType`
naming the document kind, `+toml` config media type, `"layers": []`.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any

from src import registry as reg
from src.runner import OcxRunner

CONFIG_V2_TYPE = "application/vnd.sh.ocx.config.v2"
CONFIG_V2_MEDIA = "application/vnd.sh.ocx.config.v2+toml"
RULE_SET_TYPE = "application/vnd.sh.ocx.patch.v2"
RULE_SET_MEDIA = "application/vnd.sh.ocx.patch.v2+toml"
VERSION_ANNOTATION = "org.opencontainers.image.version"
EMPTY_LAYER_MEDIA = "application/vnd.oci.empty.v1+json"
IMAGE_MANIFEST = "application/vnd.oci.image.manifest.v1+json"
IMAGE_INDEX = "application/vnd.oci.image.index.v1+json"

#: Caps from ADR 7.1.1: config document 64 KiB, rule set 1 MiB.
CONFIG_CAP = 64 * 1024
RULE_SET_CAP = 1024 * 1024


def digest_of(data: bytes) -> str:
    return "sha256:" + hashlib.sha256(data).hexdigest()


def document_manifest(
    config_digest: str,
    config_size: int,
    *,
    artifact_type: str | None = CONFIG_V2_TYPE,
    config_media_type: str = CONFIG_V2_MEDIA,
    layers: str = "none",
    annotations: dict[str, str] | None = None,
) -> dict[str, Any]:
    """A document manifest dict. `layers`: `none` (`"layers": []`), `empty` (the one accepted empty descriptor), `data` (a refused real layer)."""
    layer_list: list[dict[str, Any]] = {
        "none": [],
        "empty": [
            {"mediaType": EMPTY_LAYER_MEDIA, "digest": digest_of(b"{}"), "size": 2}
        ],
        "data": [
            {
                "mediaType": "application/octet-stream",
                "digest": digest_of(b"x"),
                "size": 1,
            }
        ],
    }[layers]
    manifest: dict[str, Any] = {
        "schemaVersion": 2,
        "mediaType": IMAGE_MANIFEST,
        "config": {
            "mediaType": config_media_type,
            "digest": config_digest,
            "size": config_size,
        },
        "layers": layer_list,
    }
    if artifact_type is not None:
        manifest["artifactType"] = artifact_type
    if annotations:
        manifest["annotations"] = annotations
    return manifest


def push_raw_document(
    registry: str,
    repo: str,
    toml: str | bytes,
    *,
    tag: str,
    kind: str = "config",
    version: str | None = None,
    **manifest_kwargs: Any,
) -> str:
    """Push `toml` as a document of `kind` (`config` or `rule_set`) by hand; returns the manifest digest.

    `manifest_kwargs` override the manifest shape (see `document_manifest`), e.g.
    `layers="empty"`, `artifact_type=None`, `annotations={...}`.
    """
    body = toml.encode() if isinstance(toml, str) else toml
    artifact_type, media = (
        (CONFIG_V2_TYPE, CONFIG_V2_MEDIA)
        if kind == "config"
        else (RULE_SET_TYPE, RULE_SET_MEDIA)
    )
    manifest_kwargs.setdefault("artifact_type", artifact_type)
    manifest_kwargs.setdefault("config_media_type", media)
    if version is not None:
        manifest_kwargs["annotations"] = {
            VERSION_ANNOTATION: version,
            **(manifest_kwargs.get("annotations") or {}),
        }
    config_digest = reg.push_blob(registry, repo, body)
    # A strict registry refuses a manifest naming a layer blob it does not hold.
    layer_blob = {"empty": b"{}", "data": b"x"}.get(
        manifest_kwargs.get("layers", "none")
    )
    if layer_blob is not None:
        reg.push_blob(registry, repo, layer_blob)
    manifest = document_manifest(config_digest, len(body), **manifest_kwargs)
    digest, _ = reg.push_manifest(registry, repo, manifest, reference=tag)
    return digest


def push_index_wrapped(
    registry: str, repo: str, toml: str, *, tag: str, kind: str = "config"
) -> str:
    """Wrap a document manifest in an image index under `tag` (refused on read, 65)."""
    child = push_raw_document(registry, repo, toml, tag="child-" + tag, kind=kind)
    body = json.dumps(
        {
            "schemaVersion": 2,
            "mediaType": IMAGE_INDEX,
            "manifests": [{"mediaType": IMAGE_MANIFEST, "digest": child, "size": 0}],
        }
    ).encode()
    return reg.put_manifest(registry, repo, tag, body, IMAGE_INDEX)


def many_annotations(count: int) -> dict[str, str]:
    """`count` distinct annotations; more than 64 is refused on read (ADR 7.1.2)."""
    return {f"test.annotation.{i}": "v" for i in range(count)}


def oversize_config(kind: str = "config") -> bytes:
    """A TOML body one byte over the kind's cap, still valid TOML."""
    cap = CONFIG_CAP if kind == "config" else RULE_SET_CAP
    head = b"# "
    return head + b"x" * (cap + 1 - len(head))


def write_document(directory: Path, name: str, body: str) -> Path:
    """Write a document file for a CLI push."""
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / name
    # Bytes: `write_text` would write CRLF on Windows, and a script is inlined as it is on disk.
    path.write_bytes(body.encode("utf-8"))
    return path


def sign_args(key: Path | None = None, *extra: str) -> list[str]:
    """`--sign` flags for `config push` / `patch push` (key-based when `key` is given)."""
    return ["--sign", *(["--key", str(key)] if key else []), *extra]


def push_config_v2(
    ocx: OcxRunner,
    ref: str,
    toml: str,
    directory: Path,
    *,
    cascade: bool = False,
    legacy: bool = False,
    sign: list[str] | None = None,
    check: bool = True,
    **run_kwargs: Any,
):
    """`ocx config push -i REF [--cascade] [--legacy-package] [sign...] FILE`; returns the completed process."""
    file = write_document(directory, "config.toml", toml)
    args = ["config", "push", "-i", ref]
    if cascade:
        args.append("--cascade")
    if legacy:
        args.append("--legacy-package")
    args += sign or []
    return ocx.run(*args, str(file), check=check, **run_kwargs)


def push_rule_set(
    ocx: OcxRunner,
    ref: str,
    toml: str,
    directory: Path,
    *,
    cascade: bool = False,
    sign: list[str] | None = None,
    scripts: dict[str, str] | None = None,
    check: bool = True,
    **run_kwargs: Any,
):
    """`ocx patch push -i REF [--cascade] [sign...] FILE`; `scripts` are written beside the document for inlining."""
    for name, source in (scripts or {}).items():
        write_document(directory, name, source)
    file = write_document(directory, "rules.toml", toml)
    args = ["patch", "push", "-i", ref]
    if cascade:
        args.append("--cascade")
    args += sign or []
    return ocx.run(*args, str(file), check=check, **run_kwargs)


def sign_document(
    ocx: OcxRunner, ref: str, *sign_flags: str, check: bool = True, **run_kwargs: Any
):
    """Sign an already pushed document manifest through the package sign pipeline."""
    return ocx.run("package", "sign", ref, *sign_flags, check=check, **run_kwargs)


# --- rule-set TOML builders (ADR 7.3) ---------------------------------------


def condition(
    on: str | None,
    match: str,
    values: str | list[str] | None = None,
    *,
    script: str | None = None,
) -> str:
    """One `[[rule.when]]` / `[[rule.unless]]` body (without the header line)."""
    lines = []
    if on is not None:
        lines.append(f'on = "{on}"')
    lines.append(f'match = "{match}"')
    if values is not None:
        lines.append(f"values = {json.dumps(values)}")
    if script is not None:
        lines.append(f'script = "{script}"')
    return "\n".join(lines)


def rule(
    name: str,
    packages: list[str],
    when: list[str],
    *,
    unless: list[str] | None = None,
    mode: str | None = None,
) -> str:
    """One `[[rule]]` block; `when`/`unless` are `condition()` bodies."""
    out = [f'[[rule]]\nname = "{name}"']
    if mode:
        out.append(f'mode = "{mode}"')
    out.append(f"packages = {json.dumps(packages)}")
    for header, bodies in (("rule.when", when), ("rule.unless", unless or [])):
        for body in bodies:
            out.append(f"[[{header}]]\n{body}")
    return "\n".join(out) + "\n"


def rule_set(*rules: str, api: int = 1) -> str:
    """A whole rule-set document from `rule()` blocks."""
    return f"api = {api}\n\n" + "\n".join(rules)


def published_script_rule(
    name: str, packages: list[str], script_source: str, *, mode: str | None = None
) -> str:
    """A rule with a script matcher already in published form (`script_source` inlined), for raw pushes."""
    body = f'match = "script"\nscript = "{name}.star"\nscript_source = {json.dumps(script_source)}'
    return rule(name, packages, [body], mode=mode)
