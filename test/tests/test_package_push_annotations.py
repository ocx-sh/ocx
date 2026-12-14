# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""`ocx package push` writes OCI annotations on the image index.

`org.opencontainers.image.source` is the only mechanism by which a registry
links a published package back to its source repository, so these tests pin
the wire effect end-to-end against a live registry: the annotation reaches
the index of the primary tag and of every cascade tag, and a push without the
flag leaves the index annotation-free.

The `--ci-annotations` half runs under a faked GitLab environment. The runner
strips ambient environment, so the variables the flag reads exist only where a
test injects them -- which is also what makes the undetectable-CI exit code
testable on a developer machine that may itself be inside CI.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from src import documents, forward_proxy
from src.helpers import make_package, resolved_metadata_path
from src.index_signing import KEY_PASSWORD, make_key
from src.registry import (
    fetch_manifest_digest,
    fetch_manifest_from_registry,
    fetch_manifest_raw,
)
from src.runner import OcxRunner, current_platform

pytestmark = pytest.mark.command("package_push", "package_copy", "package_push/annotations")

SOURCE = "org.opencontainers.image.source"
REVISION = "org.opencontainers.image.revision"
CREATED = "org.opencontainers.image.created"
VERSION = "org.opencontainers.image.version"
SOURCE_URL = "https://github.com/ocx-sh/ocx"

# What a GitLab runner exports, and what `--ci-annotations=gitlab` reads.
GITLAB_ENV = {
    "GITLAB_CI": "true",
    "CI_PROJECT_URL": "https://gitlab.example.com/acme/widget",
    "CI_COMMIT_SHA": "0123456789abcdef0123456789abcdef01234567",
    "CI_PIPELINE_CREATED_AT": "2026-09-10T08:30:00Z",
}


def index_annotations(ocx: OcxRunner, repo: str, tag: str) -> dict[str, str]:
    manifest = fetch_manifest_from_registry(ocx.registry, repo, tag)
    return manifest.get("annotations") or {}


def test_annotation_lands_on_the_primary_tag_and_every_cascade_tag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(
        ocx,
        unique_repo,
        "1.2.3",
        tmp_path,
        cascade=True,
        extra_push_args=[
            "--annotation",
            f"{SOURCE}={SOURCE_URL}",
            "--annotation",
            f"{REVISION}=deadbeef",
        ],
    )

    # A cascading push must not leave a rolling alias with weaker provenance
    # than the version tag it points at.
    for tag in ("1.2.3", "1.2", "1", "latest"):
        annotations = index_annotations(ocx, unique_repo, tag)
        assert annotations.get(SOURCE) == SOURCE_URL, (
            f"missing source annotation on {tag}: {annotations}"
        )
        assert annotations.get(REVISION) == "deadbeef", (
            f"missing revision annotation on {tag}: {annotations}"
        )


def test_push_without_the_flag_writes_no_index_annotations(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The absent-value case: no flag, no annotations, no behaviour change."""
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False)

    assert index_annotations(ocx, unique_repo, "1.0.0") == {}


def test_a_later_plain_push_does_not_unlink_the_source_repository(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Merging into an existing index preserves annotations it already holds,
    so a pipeline that forgets the flag on one release does not silently
    unlink the package from its repository."""
    make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        cascade=True,
        extra_push_args=["--annotation", f"{SOURCE}={SOURCE_URL}"],
    )
    make_package(ocx, unique_repo, "1.0.1", tmp_path, cascade=True)

    # `latest` was re-pointed by the second, annotation-less push.
    assert index_annotations(ocx, unique_repo, "latest").get(SOURCE) == SOURCE_URL


def test_ci_annotations_land_on_the_primary_tag_and_every_cascade_tag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """All four keys, on every tag the cascading push wrote.

    The bare flag rather than `--ci-annotations=gitlab`: it exercises the
    autodetect too, and a run under the faked environment must reach the same
    answer an explicit flavor does.
    """
    make_package(
        ocx,
        unique_repo,
        "1.2.3",
        tmp_path,
        cascade=True,
        extra_push_args=["--ci-annotations"],
        push_env=GITLAB_ENV,
    )

    for tag in ("1.2.3", "1.2", "1", "latest"):
        annotations = index_annotations(ocx, unique_repo, tag)
        assert annotations.get(SOURCE) == GITLAB_ENV["CI_PROJECT_URL"], (
            f"on {tag}: {annotations}"
        )
        assert annotations.get(REVISION) == GITLAB_ENV["CI_COMMIT_SHA"], (
            f"on {tag}: {annotations}"
        )
        assert annotations.get(CREATED) == GITLAB_ENV["CI_PIPELINE_CREATED_AT"], (
            f"on {tag}: {annotations}"
        )
        # The version the push resolved, not the rolling alias it also wrote:
        # `latest` names the same artifact as `1.2.3` and carries its version.
        assert annotations.get(VERSION) == "1.2.3", f"on {tag}: {annotations}"


def test_an_explicit_annotation_overrides_the_generated_one(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """What the publisher typed beats what the environment happened to hold --
    a wrapper that already knows the canonical source URL must be obeyed."""
    make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        cascade=False,
        extra_push_args=[
            "--ci-annotations=gitlab",
            "--annotation",
            f"{SOURCE}={SOURCE_URL}",
        ],
        push_env=GITLAB_ENV,
    )

    annotations = index_annotations(ocx, unique_repo, "1.0.0")
    assert annotations.get(SOURCE) == SOURCE_URL, annotations
    # The keys the explicit flag did not name still come from the environment.
    assert annotations.get(REVISION) == GITLAB_ENV["CI_COMMIT_SHA"], annotations


def test_bare_ci_annotations_outside_ci_is_a_usage_error(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Exit 64 before any upload: the flag is resolved first, so an
    undetectable provider costs no registry round-trip -- which is why the
    bundle argument below names a file that does not exist."""
    result = ocx.plain(
        "package",
        "push",
        "--ci-annotations",
        "-p",
        current_platform(),
        "-i",
        f"{ocx.registry}/{unique_repo}:1.0.0",
        str(tmp_path / "never-read.tar.xz"),
        check=False,
    )

    assert result.returncode == 64, result.stderr
    assert "--ci-annotations" in result.stderr, result.stderr


def test_a_spaced_ci_annotations_value_is_a_usage_error(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """`--ci-annotations gitlab` (space, no `=`) is refused, naming the `=`.

    Run under the faked GitLab environment, which is the whole point: the
    grammar requires `=`, so the space form leaves the flag bare and hands
    `gitlab` to the layer positional. Autodetect then SUCCEEDS here and the
    value the user typed is consumed as a layer path -- a real runner would
    have annotated and pushed a bogus layer with nothing said. Exit 64 before
    any upload, which is why the bundle argument names a file that does not
    exist.
    """
    result = ocx.plain(
        "package",
        "push",
        "--ci-annotations",
        "gitlab",
        "-p",
        current_platform(),
        "-i",
        f"{ocx.registry}/{unique_repo}:1.0.0",
        str(tmp_path / "never-read.tar.xz"),
        env_overrides=GITLAB_ENV,
        check=False,
    )

    assert result.returncode == 64, result.stderr
    assert "--ci-annotations" in result.stderr, result.stderr
    # Not a bare `"gitlab" in stderr`: the advice clause below already names
    # both providers, so that would pass without the message ever echoing the
    # token. Anchor on the phrase that quotes what was actually given.
    assert "was given `gitlab`" in result.stderr, result.stderr
    assert "attached with `=`" in result.stderr, result.stderr


def test_a_spaced_build_timestamp_value_is_a_usage_error(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """`--build-timestamp none` (space, no `=`) is refused, naming the `=`.

    The sibling of the `--ci-annotations` row above, on the same command and
    the same layer positional, and the worse of the two: this flag carries
    `default_missing_value = "datetime"`, so the space form does not merely
    drop the value -- it substitutes the **opposite** of what was typed. Bare
    resolves to `datetime`, `none` falls through to the layer positional, and
    an operator who asked for no build metadata would publish
    `1.0.0+<timestamp>` plus a bogus layer.

    `none` rather than `date` or `datetime` on purpose: it is the spelling
    whose silent absorption inverts the request rather than merely restating
    it. Exit 64 before any upload, which is why the bundle argument names a
    file that does not exist.
    """
    result = ocx.plain(
        "package",
        "push",
        "--build-timestamp",
        "none",
        "-p",
        current_platform(),
        "-i",
        f"{ocx.registry}/{unique_repo}:1.0.0",
        str(tmp_path / "never-read.tar.xz"),
        check=False,
    )

    assert result.returncode == 64, result.stderr
    assert "--build-timestamp" in result.stderr, result.stderr
    # Anchored on the phrase that quotes the token: the advice clause lists
    # every spelling, so a bare `"none" in stderr` would pass on that alone.
    assert "was given `none`" in result.stderr, result.stderr
    assert "attached with `=`" in result.stderr, result.stderr


def test_an_attached_build_timestamp_beside_a_same_named_layer_is_accepted(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The control for the row above: `--build-timestamp=date none` is NOT refused.

    With the value attached, a layer literally named `none` is what the
    publisher meant, so the guard must not reach it -- and `Date` could not
    have come from `default_missing_value`, which is what lets the guard tell
    the two apart. Without that narrowing this invocation would exit 64.

    It still fails, on the missing layer file, which is the point: the run got
    past argv validation and into the push. The assertion is therefore that the
    refusal is NOT the guard's, checked on the guard's own phrase rather than
    on an exit code the push shares with it.
    """
    result = ocx.plain(
        "package",
        "push",
        "--build-timestamp=date",
        "-p",
        current_platform(),
        "-i",
        f"{ocx.registry}/{unique_repo}:1.0.0",
        "none",
        check=False,
    )

    assert "was given `none`" not in result.stderr, (
        f"the guard must not fire on an attached value: {result.stderr}"
    )
    assert "attached with `=`" not in result.stderr, (
        f"the guard must not fire on an attached value: {result.stderr}"
    )
    # The positive half: the run reached the layer read, which only happens
    # after argv validation passed. Without this a guard that refused with a
    # different message would still satisfy the two negatives above.
    assert "none" in result.stderr, (
        f"the push must have reached the layer named `none`: {result.stderr}"
    )


def test_the_report_lists_the_annotations_written(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """`--format json` carries what landed, so a pipeline can assert on it
    without reading the index back over HTTP.

    Pushes the fixture bundle a second time under a new tag: the report is only
    reachable through `ocx.json`, and `make_package` pushes plain.
    """
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False)
    bundle = tmp_path / f"bundle-{unique_repo.replace('/', '_')}-1.0.0.tar.xz"

    report = ocx.json(
        "package",
        "push",
        "--ci-annotations=gitlab",
        "-m",
        str(resolved_metadata_path(bundle)),
        "-i",
        f"{ocx.registry}/{unique_repo}:2.0.0",
        str(bundle),
        env_overrides=GITLAB_ENV,
    )

    rows = {row["key"]: row["value"] for row in report["annotations"]}
    assert rows[SOURCE] == GITLAB_ENV["CI_PROJECT_URL"], report
    assert rows[VERSION] == "2.0.0", report


def test_a_non_version_tag_writes_no_version_annotation(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A tag that is not a version carries no `.version`, while the rest of the
    CI set still lands - `.version` is the only key derived from the tag."""
    make_package(
        ocx,
        unique_repo,
        "nightly",
        tmp_path,
        cascade=False,
        extra_push_args=["--ci-annotations=gitlab"],
        push_env=GITLAB_ENV,
    )

    annotations = index_annotations(ocx, unique_repo, "nightly")
    assert annotations.get(SOURCE) == GITLAB_ENV["CI_PROJECT_URL"], annotations
    assert VERSION not in annotations, (
        f"a non-version tag must annotate no version: {annotations}"
    )


def test_ci_version_comes_from_the_build_receipt_when_identifier_is_omitted(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The reason `--ci-annotations` earns `.version` (#450): with `-i` omitted
    the pushed tag is resolved from the build receipt `create` wrote, and only
    the push knows it - so a pipeline cannot stamp `.version` for itself.
    """
    content = tmp_path / "pkg" / "bin"
    content.mkdir(parents=True)
    tool = content / "tool"
    tool.write_text("#!/bin/sh\necho ok\n")
    tool.chmod(0o755)
    metadata = tmp_path / "metadata.json"
    metadata.write_text('{"type": "bundle", "version": 1, "env": []}')
    bundle = tmp_path / "bundle.tar.xz"

    # `create -i` records the identifier in the build receipt beside the bundle.
    identifier = f"{ocx.registry}/{unique_repo}:2.5.0"
    ocx.plain(
        "package",
        "create",
        "-m",
        str(metadata),
        "-o",
        str(bundle),
        "-p",
        current_platform(),
        "-i",
        identifier,
        str(content.parent),
    )

    # Push with NO `-i`: the tag - and therefore the version - comes from the
    # receipt, which is exactly what the CI annotation must stamp.
    report = ocx.json(
        "package",
        "push",
        "-m",
        str(resolved_metadata_path(bundle)),
        "-p",
        current_platform(),
        "--ci-annotations=gitlab",
        str(bundle),
        env_overrides=GITLAB_ENV,
    )

    assert {row["key"]: row["value"] for row in report["annotations"]}[VERSION] == "2.5.0", report


# ---------------------------------------------------------------------------
# Default annotations on the platform manifest (ADR 7.10.4)
# ---------------------------------------------------------------------------

PLATFORMS = ("linux/amd64", "linux/arm64")


def platform_manifests(ocx: OcxRunner, repo: str, tag: str) -> dict[str, dict]:
    """Every platform manifest behind `tag`, read raw, keyed by its digest."""
    body, _ = fetch_manifest_raw(ocx.registry, repo, tag)
    index = json.loads(body)
    children: dict[str, dict] = {}
    for entry in index["manifests"]:
        child, _ = fetch_manifest_raw(ocx.registry, repo, entry["digest"])
        children[entry["digest"]] = json.loads(child)
    return children


def push_platforms(
    ocx: OcxRunner, repo: str, tag: str, tmp_path: Path, *push_args: str
) -> None:
    for platform in PLATFORMS:
        make_package(
            ocx,
            repo,
            tag,
            tmp_path / platform.replace("/", "_"),
            cascade=False,
            index=False,
            platform=platform,
            extra_push_args=list(push_args),
        )


def versions_of(children: dict[str, dict]) -> list[str | None]:
    return [(m.get("annotations") or {}).get(VERSION) for m in children.values()]


def test_push_writes_version_annotation_on_platform_manifest(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    push_platforms(ocx, unique_repo, "1.2.3", tmp_path)

    children = platform_manifests(ocx, unique_repo, "1.2.3")
    assert len(children) == len(PLATFORMS), children.keys()
    assert versions_of(children) == ["1.2.3"] * len(PLATFORMS), children


@pytest.mark.parametrize(
    ("tag", "expected"),
    [("debug-1.2.3", "1.2.3"), ("debug-1.2.3_4", "1.2.3_4"), ("1.2.3_4", "1.2.3_4")],
)
def test_push_variant_tag_strips_variant(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, tag: str, expected: str
) -> None:
    push_platforms(ocx, unique_repo, tag, tmp_path)

    assert versions_of(platform_manifests(ocx, unique_repo, tag)) == [expected] * len(
        PLATFORMS
    )


def test_push_build_timestamp_reaches_annotation(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The annotation carries the version after the build stamp is applied (ADR 7.10.4)."""
    tags_file = tmp_path / "tags.txt"
    make_package(
        ocx,
        unique_repo,
        "1.2.3",
        tmp_path,
        cascade=False,
        index=False,
        extra_push_args=[
            "--no-keep-tag",
            "--build-timestamp=datetime",
            "--tags-file",
            str(tags_file),
        ],
    )

    stamped = [t for t in tags_file.read_text().split() if t != "1.2.3"]
    assert len(stamped) == 1, stamped
    children = platform_manifests(ocx, unique_repo, stamped[0])
    (version,) = versions_of(children)
    assert version == stamped[0], "the annotation is the stamped tag's version"
    assert re.fullmatch(r"1\.2\.3_\d{14}", version), version


def test_push_non_version_tag_writes_no_version_annotation(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    push_platforms(ocx, unique_repo, "nightly", tmp_path)

    assert versions_of(platform_manifests(ocx, unique_repo, "nightly")) == [None] * len(
        PLATFORMS
    )


def test_push_no_default_annotations_opt_out(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    push_platforms(ocx, unique_repo, "1.2.3", tmp_path, "--no-default-annotations")

    children = platform_manifests(ocx, unique_repo, "1.2.3")
    assert versions_of(children) == [None] * len(PLATFORMS), children


def test_push_annotation_flag_reaches_platform_manifest_and_index(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    key, value = "org.example.team", "platform"
    push_platforms(
        ocx, unique_repo, "1.2.3", tmp_path, "--annotation", f"{key}={value}"
    )

    assert index_annotations(ocx, unique_repo, "1.2.3").get(key) == value
    children = platform_manifests(ocx, unique_repo, "1.2.3")
    for digest, manifest in children.items():
        annotations = manifest.get("annotations") or {}
        assert annotations.get(key) == value, (digest, annotations)
        assert annotations.get(VERSION) == "1.2.3", "the default still lands beside it"


def test_push_annotation_flag_survives_the_opt_out(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    key, value = "org.example.team", "platform"
    push_platforms(
        ocx,
        unique_repo,
        "1.2.3",
        tmp_path,
        "--no-default-annotations",
        "--annotation",
        f"{key}={value}",
    )

    for manifest in platform_manifests(ocx, unique_repo, "1.2.3").values():
        assert manifest.get("annotations") == {key: value}, manifest


def test_cascade_tags_share_the_annotated_platform_manifest(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(ocx, unique_repo, "1.2.3", tmp_path, cascade=True, index=False)

    primary = platform_manifests(ocx, unique_repo, "1.2.3")
    assert versions_of(primary) == ["1.2.3"]
    for rolling in ("1.2", "1", "latest"):
        assert platform_manifests(ocx, unique_repo, rolling) == primary, rolling


def test_repush_changes_platform_digest_and_opt_out_keeps_the_old_bytes(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 7.10.4 Consequence: a digest or signature made before stays on the old manifest."""
    make_package(
        ocx,
        unique_repo,
        "1.2.3",
        tmp_path,
        cascade=False,
        index=False,
        platform=current_platform(),
        extra_push_args=["--no-default-annotations"],
    )
    bundle = tmp_path / f"bundle-{unique_repo.replace('/', '_')}-1.2.3.tar.xz"
    target = f"{ocx.registry}/{unique_repo}:1.2.3"

    def push_again(*flags: str) -> str:
        ocx.plain(
            "package",
            "push",
            "-p",
            current_platform(),
            "-m",
            str(resolved_metadata_path(bundle)),
            *flags,
            "-i",
            target,
            str(bundle),
            env_overrides={"OCX_FROZEN": "1"},
        )
        (digest,) = platform_manifests(ocx, unique_repo, "1.2.3")
        return digest

    (old,) = platform_manifests(ocx, unique_repo, "1.2.3")
    annotated = push_again()
    assert annotated != old, "the default annotation changes the platform digest"
    assert fetch_manifest_raw(ocx.registry, unique_repo, old)[1] == old, (
        "the old manifest stays addressable"
    )
    assert push_again("--no-default-annotations") == old, (
        "the opt-out reproduces the old bytes"
    )


def repush(
    ocx: OcxRunner,
    repo: str,
    tag: str,
    tmp_path: Path,
    *flags: str,
    check: bool = True,
    env: dict[str, str] | None = None,
):
    """Push the bundle `make_package` left for `tag` again, with only `flags`."""
    bundle = tmp_path / f"bundle-{repo.replace('/', '_')}-{tag}.tar.xz"
    return ocx.plain(
        "package",
        "push",
        "-p",
        current_platform(),
        "-m",
        str(resolved_metadata_path(bundle)),
        *flags,
        "-i",
        f"{ocx.registry}/{repo}:{tag}",
        str(bundle),
        env_overrides={"OCX_FROZEN": "1", **(env or {})},
        check=check,
    )


def test_a_plain_repush_rewrites_platform_annotations_and_the_index_keeps_its_own(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The rule for a re-push: the platform manifest is exactly the default plus
    this push's `--annotation` pairs; the index merges into what it holds."""
    flavor = "com.corp.flavor"
    make_package(
        ocx,
        unique_repo,
        "5.0.0",
        tmp_path,
        cascade=False,
        index=False,
        platform=current_platform(),
        extra_push_args=["--annotation", f"{flavor}=x"],
    )
    repush(ocx, unique_repo, "5.0.0", tmp_path)

    (manifest,) = platform_manifests(ocx, unique_repo, "5.0.0").values()
    assert manifest["annotations"] == {VERSION: "5.0.0"}
    assert index_annotations(ocx, unique_repo, "5.0.0").get(flavor) == "x"


def test_push_help_says_a_platform_manifest_is_written_anew(ocx: OcxRunner) -> None:
    help_text = " ".join(ocx.plain("package", "push", "--help").stdout.split())
    assert "written anew on every push" in help_text
    assert "leaves any the registry already holds untouched" not in help_text


def test_pushing_a_non_version_tag_warns_that_no_version_is_annotated(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(
        ocx,
        unique_repo,
        "v1.2.3",
        tmp_path,
        cascade=False,
        index=False,
        platform=current_platform(),
    )
    warned = repush(ocx, unique_repo, "v1.2.3", tmp_path)
    assert "not an OCX version" in warned.stderr, warned.stderr

    quiet = repush(ocx, unique_repo, "v1.2.3", tmp_path, "--no-default-annotations")
    assert "not an OCX version" not in quiet.stderr, quiet.stderr


def test_an_empty_version_annotation_is_refused(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        cascade=False,
        index=False,
        platform=current_platform(),
    )
    result = repush(
        ocx, unique_repo, "1.0.0", tmp_path, "--annotation", f"{VERSION}=", check=False
    )
    assert result.returncode == 64, result.stderr
    assert "non-empty" in result.stderr, result.stderr


# ---------------------------------------------------------------------------
# Documents are not packages (ADR 7.10.3, 9.7)
# ---------------------------------------------------------------------------

DOCUMENTS = {
    "config": "api = 1\n",
    "rule_set": "api = 1\n",
}


def push_document(ocx: OcxRunner, repo: str, kind: str, tag: str = "1.0.0") -> str:
    documents.push_raw_document(
        ocx.registry, repo, DOCUMENTS[kind], tag=tag, kind=kind, version=tag
    )
    return f"{repo}:{tag}"


def refused(result) -> dict:
    assert result.returncode == 65, (
        f"exit {result.returncode}\n{result.stdout}\n{result.stderr}"
    )
    error = json.loads(result.stdout)["error"]
    assert error["detail"] == "artifact_not_a_package", error
    return error


@pytest.mark.parametrize("kind", ["config", "rule_set"])
def test_package_copy_refuses_document(
    ocx: OcxRunner, target_registry: str, unique_repo: str, kind: str
) -> None:
    short = push_document(ocx, unique_repo, kind)

    result = ocx.run(
        "package",
        "copy",
        "--to",
        target_registry,
        short,
        check=False,
        env_overlay={"OCX_INSECURE_REGISTRIES": f"{ocx.registry},{target_registry}"},
    )

    refused(result)
    with pytest.raises(ValueError):
        fetch_manifest_from_registry(target_registry, unique_repo, "1.0.0")


@pytest.mark.parametrize("command", ["install", "pull"])
@pytest.mark.parametrize("kind", ["config", "rule_set"])
def test_install_refuses_document_artifact(
    ocx: OcxRunner, unique_repo: str, kind: str, command: str
) -> None:
    short = push_document(ocx, unique_repo, kind)

    refused(ocx.run("package", command, short, check=False))


def test_patch_push_warns_for_unresolvable_companion(
    ocx: OcxRunner, rule_set_repo
) -> None:
    ghost = f"{ocx.registry}/{rule_set_repo.repo}_ghost:1.0.0"
    toml = documents.rule_set(
        documents.rule(
            "r", [ghost], [documents.condition("package:identifier", "glob", "*")]
        )
    )

    result = documents.push_rule_set(
        ocx, rule_set_repo.ref(), toml, rule_set_repo.directory
    )

    assert result.returncode == 0, result.stderr
    assert f"{rule_set_repo.repo}_ghost" in result.stderr, (
        "the warning names the companion"
    )
    assert fetch_manifest_digest(ocx.registry, rule_set_repo.repo, "1.0.0")


def test_patch_push_resolves_a_companion_behind_a_host_mirror(
    ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path
) -> None:
    """The check reads the way a pull on this host does: a mirrored companion resolves, a missing one still warns."""
    companion = make_package(ocx, f"{unique_repo}_comp", "1.0.0", tmp_path, index=False)
    config_path = Path(ocx.env["OCX_HOME"]) / "config.toml"
    config_path.write_text(f'[mirrors]\n"registry.corp" = "http://{ocx.registry}"\n')
    ocx.env["OCX_INSECURE_REGISTRIES"] = ocx.registry

    def push(name: str, tag: str):
        toml = documents.rule_set(
            documents.rule(
                "r",
                [f"registry.corp/{name}:1.0.0"],
                [documents.condition("package:identifier", "glob", "*")],
            )
        )
        return documents.push_rule_set(
            ocx, rule_set_repo.ref(tag), toml, rule_set_repo.directory
        )

    reachable = push(companion.repo, "1.0.0")
    missing = push(f"{unique_repo}_ghost", "2.0.0")

    assert reachable.returncode == 0, reachable.stderr
    assert "does not resolve" not in reachable.stderr, reachable.stderr
    assert missing.returncode == 0, missing.stderr
    assert "does not resolve" in missing.stderr, missing.stderr


@pytest.mark.parametrize("layers", ["none", "empty"])
@pytest.mark.parametrize("target", ["zot", "registry:2"])
def test_zero_layer_and_empty_descriptor_documents_both_read(
    ocx: OcxRunner,
    unique_repo: str,
    request: pytest.FixtureRequest,
    layers: str,
    target: str,
) -> None:
    """The registry check of ADR 7.1.2: both layer shapes read back from zot and from `registry:2`."""
    registry = (
        ocx.registry if target == "zot" else request.getfixturevalue("mirror_registry")
    )
    documents.push_raw_document(
        registry, unique_repo, "# empty\n", tag="1.0.0", version="1.0.0", layers=layers
    )
    reference = f"{registry}/{unique_repo}:1.0.0"
    ocx.env["OCX_MANAGED_CONFIG"] = reference

    result = ocx.run(
        "config",
        "update",
        check=False,
        env_overlay={"OCX_INSECURE_REGISTRIES": f"{ocx.registry},{registry}"},
    )

    assert result.returncode == 0, f"{result.stdout}\n{result.stderr}"
    assert (
        ocx.json(
            "config",
            "why",
            env_overlay={"OCX_INSECURE_REGISTRIES": f"{ocx.registry},{registry}"},
        )["source_kind"]
        == "chain"
    )


@pytest.mark.parametrize("cap", ["manifest_bytes", "annotation_count"])
def test_document_manifest_over_cap_refused(
    ocx: OcxRunner, unique_repo: str, cap: str
) -> None:
    """ADR 13.2: a manifest over 64 KiB, or with over 64 annotations, is refused 65 `document_too_large`."""
    annotations = (
        {"test.big": "x" * (64 * 1024 + 1)}
        if cap == "manifest_bytes"
        else documents.many_annotations(65)
    )
    documents.push_raw_document(
        ocx.registry, unique_repo, "# over cap\n", tag="1.0.0", annotations=annotations
    )
    ocx.env["OCX_MANAGED_CONFIG"] = f"{ocx.registry}/{unique_repo}:1.0.0"

    result = ocx.run("config", "update", check=False)

    assert result.returncode == 65, f"{result.stdout}\n{result.stderr}"
    assert json.loads(result.stdout)["error"]["detail"] == "document_too_large"


def test_repush_that_leaves_a_signed_digest_warns(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A tag that moves off a signed digest points at an unsigned one until it is signed again."""
    make_package(
        ocx,
        unique_repo,
        "6.0.0",
        tmp_path,
        cascade=False,
        index=False,
        platform=current_platform(),
    )
    key = make_key(tmp_path / "keys")
    ocx.plain(
        "package",
        "sign",
        "--platform",
        current_platform(),
        "--key",
        str(key.private),
        f"{ocx.registry}/{unique_repo}:6.0.0",
        env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
    )

    moved = repush(
        ocx, unique_repo, "6.0.0", tmp_path, "--annotation", "com.corp.flavor=b"
    )

    assert "carries a signature or attestation" in moved.stderr, moved.stderr
    assert moved.stderr.count("carries a signature or attestation") == 1, moved.stderr


def test_cascade_on_a_tag_immutable_registry_is_81_naming_written_and_unwritten_tags(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(ocx, unique_repo, "1.2.3", tmp_path, cascade=True)
    ocx.env["OCX_INSECURE_REGISTRIES"] = ocx.registry
    with forward_proxy.running({}) as proxy:
        proxy.immutable_tags = True
        proxied = {"HTTP_PROXY": proxy.url, "HTTPS_PROXY": proxy.url, "NO_PROXY": ""}
        with pytest.raises(AssertionError) as refused:
            make_package(
                ocx, unique_repo, "1.2.4", tmp_path, cascade=True, push_env=proxied
            )

    message = str(refused.value)
    assert "rc=81" in message, message
    assert "TAG_INVALID" not in message, message
    assert "not written: [1.2, 1, latest]" in message, message
    assert "move the rolling tags" in message, message


def test_retry_of_a_cascade_cut_short_by_immutable_tags_counts_the_version_tag_as_written(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(ocx, unique_repo, "1.2.3", tmp_path, cascade=True)
    ocx.env["OCX_INSECURE_REGISTRIES"] = ocx.registry
    with forward_proxy.running({}) as proxy:
        proxy.immutable_tags = True
        proxied = {"HTTP_PROXY": proxy.url, "HTTPS_PROXY": proxy.url, "NO_PROXY": ""}
        with pytest.raises(AssertionError):
            make_package(
                ocx, unique_repo, "1.2.4", tmp_path, cascade=True, push_env=proxied
            )

        retry = repush(
            ocx, unique_repo, "1.2.4", tmp_path, "--cascade", env=proxied, check=False
        )

    assert retry.returncode == 81, f"{retry.stdout}\n{retry.stderr}"
    assert "written: [1.2.4]" in retry.stderr, retry.stderr
    assert "not written: [1.2, 1, latest]" in retry.stderr, retry.stderr
    assert "already exists" not in retry.stderr, retry.stderr


def test_identical_cascade_retry_on_a_tag_immutable_registry_counts_the_keep_tag_as_written(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    make_package(ocx, unique_repo, "1.2.3", tmp_path, cascade=True)
    ocx.env["OCX_INSECURE_REGISTRIES"] = ocx.registry
    with forward_proxy.running({}) as proxy:
        proxy.immutable_tags = True
        proxied = {"HTTP_PROXY": proxy.url, "HTTPS_PROXY": proxy.url, "NO_PROXY": ""}
        retry = repush(
            ocx, unique_repo, "1.2.3", tmp_path, "--cascade", env=proxied, check=False
        )

    assert retry.returncode == 0, f"{retry.stdout}\n{retry.stderr}"
    assert "TAG_INVALID" not in retry.stderr, retry.stderr
