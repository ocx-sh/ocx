# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""``ocx clean``, and one home that two builds of ``ocx`` share."""

from __future__ import annotations

import json
import os
import sys
from collections.abc import Mapping
from pathlib import Path

import pytest

from src.helpers import make_package_with_entrypoints, rglob_no_links
from src.launcher_fixtures import only_generation
from src.runner import OcxRunner, PackageInfo, registry_dir
from src.use_version import (
    SECOND_VERSION,
    SecondBuild,
    StartLog,
    install_version,
    ocx_image,
    program_files,
    run_limited,
    self_table,
    write_project,
    write_record,
    write_stand_in,
    write_starter,
)

pytestmark = [pytest.mark.command("clean"), pytest.mark.requires_testing_build]


def _run(
    program: Path,
    ocx: OcxRunner,
    *args: str | Path,
    cwd: Path,
    env: Mapping[str, str] | None = None,
) -> str:
    """Runs one build of ``ocx`` in the home of ``ocx`` under a time limit."""
    result = run_limited([program, *args], env={**ocx.env, **(env or {})}, cwd=cwd, limit=120)
    assert result.returncode == 0, f"{program} {[str(arg) for arg in args]} failed:\n{result.stderr}"
    return result.stdout


def test_clean_keeps_the_locked_ocx(ocx: OcxRunner, ocx_home: Path, tmp_path: Path) -> None:
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        programs: dict[str, Path] = {}
        records: dict[str, Path] = {}
        digests: dict[str, str] = {}
        for number in ("0.8.1", "0.9.5", "0.8.2", "0.7.0"):
            if number == "0.7.0":
                # The build under test, so that the version that runs `clean` is one without a link.
                files = program_files(ocx.binary)
            else:
                files = program_files(write_stand_in(tmp_path / f"stand-in-{number}", version=number)[0])
            published = image.publish(number, files)
            programs[number] = install_version(ocx, image.ref(number))
            # No link stays, as after a version that was fetched for one call.
            _run(ocx.binary, ocx, "package", "uninstall", image.ref(number), cwd=tmp_path)
            records[number] = write_record(ocx_home, published.digest, published.leaf, number)
            digests[number] = published.digest

        write_project(ocx, tmp_path / "older", lock_self=self_table("0.8", "0.8.1", digests["0.8.1"]))
        # A later ocx wrote this lock: a higher number, and a field that this build does not know.
        write_project(
            ocx, tmp_path / "newer", lock_self=self_table("0.9", "0.9.5", digests["0.9.5"], extra="later = true\n")
        )

        _run(programs["0.7.0"], ocx, "clean", cwd=tmp_path)

        for number in ("0.8.1", "0.9.5"):
            assert programs[number].is_file(), f"a project locks {number}"
            assert records[number].is_file()
        assert programs["0.7.0"].is_file(), "the ocx that runs keeps itself"
        assert not programs["0.8.2"].exists(), "nothing locks the version from one call"
        assert not records["0.8.2"].exists(), "its record goes with it"

        # Without the record the stored image index still leads to the package.
        records["0.8.1"].unlink()
        _run(ocx.binary, ocx, "clean", cwd=tmp_path)
        assert programs["0.8.1"].is_file()
        assert programs["0.9.5"].is_file()
        assert not programs["0.7.0"].exists(), "it was kept only while it ran"


def test_clean_keeps_launchers_while_current_is_another_program(
    ocx: OcxRunner, ocx_home: Path, tmp_path: Path
) -> None:
    """No version has a record: the installed OCX in the home, another program than the one that runs, is enough."""
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        stand_in, _ = write_stand_in(tmp_path / "stand-in", version="0.9.1")
        image.publish("0.9.1", program_files(stand_in))
        install_version(ocx, image.ref("0.9.1"), select=True)
        current = ocx_home / "symlinks" / registry_dir(image.namespace) / image.repository / "current"
        newer = ocx_home / "deferred" / ("f" * 16)
        newer.mkdir(parents=True)

        _run(ocx.binary, ocx, "clean", cwd=tmp_path)
        assert current.exists()
        assert not (ocx_home / "state" / "ocx").exists(), "no version has a record"
        assert newer.is_dir()

        # The control: without `current` the home holds one version, so the directory goes.
        _run(ocx.binary, ocx, "package", "deselect", image.ref("0.9.1"), cwd=tmp_path)
        _run(ocx.binary, ocx, "clean", cwd=tmp_path)
        assert not newer.exists()


def _store_directory(package: str, program: Path, ocx: OcxRunner, cwd: Path) -> Path:
    """The store directory of an installed package."""
    report = json.loads(_run(program, ocx, "--format", "json", "package", "which", package, cwd=cwd))
    return Path(report["items"][0]["path"])


def _write_as_a_later_ocx_does(package_root: Path) -> None:
    """Adds a field that this build does not know to the dependency file of a package."""
    path = package_root / "resolve.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    path.chmod(0o644)
    path.write_text(json.dumps({**document, "later_field": True}), encoding="utf-8")


def _entries(*roots: Path) -> set[str]:
    """Every file, link and directory below ``roots``, no link entered, temporary files and locks left out."""
    return {
        str(path)
        for root in roots
        for path in rglob_no_links(root, "*")
        if path.relative_to(root).parts[0] not in ("temp", "locks")
    }


def test_two_versions_share_one_home(
    ocx: OcxRunner, ocx_home: Path, tmp_path: Path, unique_repo: str, second_build: SecondBuild
) -> None:
    builds = {"a": ocx.binary, "b": second_build.program}
    other = {"a": "b", "b": "a"}
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        packages: dict[str, PackageInfo] = {}
        projects: dict[str, Path] = {}
        for name, program in builds.items():
            packages[name] = make_package_with_entrypoints(
                ocx, f"{unique_repo}_{name}", tmp_path, [f"tool-{name}"], [f"tool-{name}"], file_prefix=name
            )
            projects[name] = write_project(
                ocx, tmp_path / f"project-{name}", body=f'[tools]\ntool = "{packages[name].fq}"\n'
            )
            _run(program, ocx, "package", "install", "--select", packages[name].short, cwd=tmp_path)
            _run(program, ocx, "--project", projects[name], "pull", cwd=tmp_path)

        # The later build installs itself as a version of its own, and keeps launchers of a newer kind.
        stand_in, _ = write_stand_in(tmp_path / "stand-in", version=SECOND_VERSION)
        published = image.publish(SECOND_VERSION, program_files(stand_in))
        _run(builds["b"], ocx, "package", "install", "--select", image.ref(SECOND_VERSION), cwd=tmp_path)
        write_record(ocx_home, published.digest, published.leaf, SECOND_VERSION)
        root_b = _store_directory(packages["b"].short, builds["b"], ocx, tmp_path)
        newer = [root_b / "launchers" / ("f" * 16), ocx_home / "deferred" / ("f" * 16)]
        for directory in newer:
            directory.mkdir(parents=True)

        roots = (ocx_home, *(project.parent for project in projects.values()))
        for name in ("a", "b", "a"):
            before = _entries(*roots)
            _run(builds[name], ocx, "clean", cwd=projects[name].parent)
            gone = sorted(before - _entries(*roots))
            assert not gone, f"`clean` of build {name} removed what the other build needs: {gone}"

        # A field of the later build in a file of the package it installed.
        _write_as_a_later_ocx_does(root_b)
        for name, program in builds.items():
            theirs = other[name]
            _run(program, ocx, "package", "select", packages[theirs].short, cwd=tmp_path)
            _run(program, ocx, "--project", projects[theirs], "pull", cwd=tmp_path)
            said = _run(program, ocx, "--project", projects[theirs], "exec", "--", f"tool-{theirs}", cwd=tmp_path)
            assert f"entry-point-tool-{theirs} {packages[theirs].marker}" in said
            said = _run(program, ocx, "package", "exec", packages[theirs].short, "--", f"tool-{theirs}", cwd=tmp_path)
            assert f"entry-point-tool-{theirs} {packages[theirs].marker}" in said
            _run(program, ocx, "clean", cwd=projects[theirs].parent)
        for directory in newer:
            assert directory.is_dir()


def test_launchers_of_a_newer_version_start(
    ocx: OcxRunner, ocx_home: Path, tmp_path: Path, unique_repo: str, second_build: SecondBuild
) -> None:
    newer = second_build.program
    log = StartLog(tmp_path / "starts.log")
    # Without the test's name: the path of a deferred launcher holds the repository, and Windows starts no program
    # whose path has 260 characters.
    repo = unique_repo[:10]
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        # The installed OCX is the build under test, behind a starter that notes each start of it.
        starter = write_starter(tmp_path / "starter", ocx.binary, version="installed", log=log)
        image.publish("0.7.0", program_files(starter))
        install_version(ocx, image.ref("0.7.0"), select=True)
        installed = ocx_home / "symlinks" / registry_dir(image.namespace) / image.repository / "current"

        eager = make_package_with_entrypoints(ocx, repo, tmp_path, ["hello-later"], ["hello-later"])
        lazy = make_package_with_entrypoints(
            ocx, f"{repo}_lazy", tmp_path, ["hello-lazy"], ["hello-lazy"], file_prefix="lazy"
        )
        project = write_project(ocx, tmp_path / "project", body=f'[tools]\nhello = "{eager.fq}"\n')
        deferring = write_project(
            ocx, tmp_path / "deferring", body=f'lazy-mode = "always"\n\n[tools]\nhello = "{lazy.fq}"\n'
        )
        # Everything below is written by the later build.
        _run(newer, ocx, "package", "install", "--select", eager.short, cwd=tmp_path)
        _run(newer, ocx, "--project", project, "pull", cwd=tmp_path)
        _run(newer, ocx, "--global", "add", eager.fq, cwd=tmp_path)
        _run(newer, ocx, "--project", deferring, "env", cwd=tmp_path)
        _run(newer, ocx, "--project", project, "vendor", "-o", tmp_path / "vendored", cwd=tmp_path)
        root = _store_directory(eager.short, newer, ocx, tmp_path)

    deferred = [path for path in rglob_no_links(ocx_home / "deferred", "hello-lazy*") if path.suffix != ".launch"]
    assert len(deferred) == 1, deferred
    suffix = ".exe" if sys.platform == "win32" else ""
    launchers = {
        "package": only_generation(root / "launchers") / f"hello-later{suffix}",
        "toolchain": project.parent / ".ocx" / "toolchain" / "active" / "bin" / f"hello-later{suffix}",
        "global": ocx_home / "toolchain" / "active" / "bin" / f"hello-later{suffix}",
        "deferred": deferred[0],
        "direct": tmp_path / "vendored" / "l" / f"hello-later{suffix}",
    }
    _write_as_a_later_ocx_does(root)

    # What a login shell after `ocx self setup` holds: the installed OCX on PATH, and no other variable of it.
    plain = {
        "OCX_HOME": str(ocx_home),
        "HOME": str(tmp_path),
        "PATH": os.pathsep.join([str(installed / "content" / "bin"), os.defpath]),
        "OCX_DEFAULT_REGISTRY": ocx.registry,
        "OCX_INSECURE_REGISTRIES": ocx.env["OCX_INSECURE_REGISTRIES"],
        # Windows opens no socket in a program without SYSTEMROOT, and the deferred launcher downloads its package.
        **{key: os.environ[key] for key in ("SYSTEMROOT", "TEMP", "TMP", "PATHEXT") if key in os.environ},
    }
    for kind, launcher in launchers.items():
        package, name = (lazy, "hello-lazy") if kind == "deferred" else (eager, "hello-later")
        starts = len(log.starts())
        result = run_limited([launcher, "word"], env=plain, cwd=tmp_path, limit=120)
        assert result.returncode == 0, f"the {kind} launcher:\n{result.stderr}"
        assert f"entry-point-{name} {package.marker} word" in result.stdout, kind
        # A vendored launcher starts no OCX; every other one starts the installed one.
        assert (len(log.starts()) > starts) == (kind != "direct"), kind


def test_launchers_survive_update_and_clean(
    ocx: OcxRunner, ocx_home: Path, tmp_path: Path, unique_repo: str, second_build: SecondBuild
) -> None:
    # No project above the test's own directory may take part.
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        tool = make_package_with_entrypoints(ocx, unique_repo, tmp_path, ["hello-later"], ["hello-later"])
        project = write_project(
            ocx, tmp_path / "project", use_version="0.9", body=f'[tools]\nhello = "{tool.fq}"\n'
        )
        directory = project.parent
        # The installed OCX is the build under test, outside this home; the project's version renders.
        first = image.publish("0.9", program_files(second_build.program))
        _run(ocx.binary, ocx, "lock", cwd=directory)
        _run(ocx.binary, ocx, "pull", cwd=directory)
        old = _store_directory(image.ref(first.digest), ocx.binary, ocx, tmp_path) / "content"
        assert old.is_dir(), "the project's version is in the store"
        root = _store_directory(tool.short, ocx.binary, ocx, tmp_path)
        suffix = ".exe" if sys.platform == "win32" else ""
        active = directory / ".ocx" / "toolchain" / "active" / "bin" / f"hello-later{suffix}"
        # The directory the earlier version rendered, as a tool that resolved `active` still holds it.
        earlier = Path(os.path.realpath(active))

        image.publish("0.9", program_files(second_build.program))
        _run(ocx.binary, ocx, "update", "--self", cwd=directory)
        _run(ocx.binary, ocx, "clean", cwd=directory)
        assert not old.exists(), "nothing locks the earlier version any more"

    launchers = {
        "package": only_generation(root / "launchers") / f"hello-later{suffix}",
        "toolchain": active,
        "earlier toolchain": earlier,
    }
    # A toolchain launcher holds the path of an OCX and gets none on PATH. A package launcher holds
    # none and takes the installed one from PATH.
    paths = {"package": str(ocx.binary.parent), "toolchain": os.defpath, "earlier toolchain": os.defpath}
    plain = {
        "OCX_HOME": str(ocx_home),
        "HOME": str(tmp_path),
        "OCX_DEFAULT_REGISTRY": ocx.registry,
        "OCX_INSECURE_REGISTRIES": ocx.env["OCX_INSECURE_REGISTRIES"],
        "__OCX_TESTING_SELF_IMAGE": image.identifier,
    }
    for kind, launcher in launchers.items():
        result = run_limited([launcher, "word"], env={**plain, "PATH": paths[kind]}, cwd=tmp_path, limit=120)
        assert result.returncode == 0, f"the {kind} launcher:\n{result.stderr}"
        assert f"entry-point-hello-later {tool.marker} word" in result.stdout, kind
