# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the signer list on installs that do not name a tag.

A digest, an `ocx.lock` pin and a dependency get the same check as a tag, also in
a home that never saw the package or lost its list. The check belongs to unpacking:
content the home already holds is never checked again.
Key signers only, so no Sigstore stack is needed; the tag rows are the control.
"""
from __future__ import annotations

import json
import subprocess
from collections.abc import Callable
from pathlib import Path

import pytest

from src import documents, index_signing, static_index
from src import registry_guard as registry_guard_mod
from src.helpers import make_package, rglob_no_links
from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner, current_platform
from src.static_index import StaticIndexServer
from src.toolchain_fixtures import remove_package_tree
from tests import test_publisher_trust as trust
from tests.test_publisher_trust import (
    Declared,
    Key,
    _locked_project,
    assert_installed,
    assert_nothing_installed,
    assert_refused,
    configure,
    publish,
    sign_key,
    write_root,
)

index_server, key_a, key_b = trust.index_server, trust.key_a, trust.key_b

# ──────────────────────────────────────────────────────────────────────────────
# Helpers
# ──────────────────────────────────────────────────────────────────────────────


def _home(ocx: OcxRunner, tmp_path: Path, server: StaticIndexServer, **config) -> OcxRunner:
    """A runner on its own empty `OCX_HOME`, pointed at the fixture index."""
    home = tmp_path / "consumer"
    home.mkdir()
    runner = OcxRunner(ocx.binary, home, ocx.registry)
    configure(runner, server, home=home, **config)
    return runner


def _go(runner: OcxRunner, *args: str, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(runner.binary), "--format", "json", *args], cwd=cwd, env=runner.env,
        capture_output=True, text=True, stdin=subprocess.DEVNULL, check=False, timeout=120,
    )


def _pin(d: Declared) -> str:
    return f"{d.logical.rsplit(':', 1)[0]}@{d.leaf_digest}"


def _download(
    entry: str, runner: OcxRunner, d: Declared, project: Path | None,
) -> subprocess.CompletedProcess[str]:
    """Bring `d` into `runner`'s home through one entry point."""
    if entry == "pull":
        return _go(runner, "pull", cwd=project)
    if entry == "exec":
        return _go(runner, "exec", "--", "hello", cwd=project)
    ref = d.logical if entry == "tag" else _pin(d)
    return _go(runner, "package", "install", "-p", current_platform(), ref)


def _root_requests(server: StaticIndexServer, d: Declared) -> int:
    return server.count(f"/p/{d.repository}.json")


def _saved_root(runner: OcxRunner, repository: str) -> dict:
    namespace, name = repository.rsplit("/", 1)
    roots = [p for p in (runner.ocx_home / "index").rglob(f"{name}.json") if p.parent.name == namespace]
    assert len(roots) == 1, f"expected one saved root for {repository}, got {roots}"
    return json.loads(roots[0].read_text())


def _layer_files(runner: OcxRunner) -> list[Path]:
    layers = runner.ocx_home / "layers"
    return [p for p in rglob_no_links(layers, "*") if p.is_file()] if layers.exists() else []


def _remove(path: Path) -> None:
    """Delete one `OCX_HOME` child; installed packages are read-only."""
    if path.is_symlink() or not path.is_dir():
        path.unlink()
        return
    remove_package_tree(path)


def _unknown_warnings(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [
        line for line in result.stderr.splitlines() if "warn" in line.lower() and "ocx package verify" in line
    ]


#: case -> (the root's `publishers`, who signs, exit code, error slug)
LISTS: dict[str, tuple[Callable[[Key], object], str | None, int, str | None]] = {
    "good": (lambda a: [a.entry], "a", 0, None),
    "wrong": (lambda a: [a.entry], "b", 77, "publisher_mismatch"),
    "unsigned": (lambda a: [a.entry], None, 79, "no_signatures_found"),
    "malformed": (lambda a: "keyless", None, 65, "publishers_invalid"),
    "newer-format": (lambda a: [{"kind": "future"}], None, 82, "publishers_unrecognized"),
}


def _publish_case(
    case: str, ocx: OcxRunner, repo: str, tmp_path: Path, server: StaticIndexServer, a: Key, b: Key,
) -> tuple[Declared, int, str | None]:
    publishers, signer, code, slug = LISTS[case]
    d = publish(ocx, repo, tmp_path, server, publishers(a))
    if signer is not None:
        sign_key(ocx, {"a": a, "b": b}[signer], d.pkg)
    return d, code, slug


# ──────────────────────────────────────────────────────────────────────────────
# A first install checks the list, whatever names the package
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("case", list(LISTS))
@pytest.mark.parametrize("entry", ["tag", "digest", "pull", "exec"])
def test_a_first_install_checks_the_listed_signers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    entry: str, case: str,
) -> None:
    """Fresh home; `tag` is the control row."""
    d, code, slug = _publish_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    project = _locked_project(ocx, tmp_path, d) if entry in ("pull", "exec") else None
    home = _home(ocx, tmp_path, index_server)
    index_server.requests.clear()

    result = _download(entry, home, d, project)

    if slug is None:
        assert result.returncode == code, result.stdout + result.stderr
        assert_installed(home)
        assert _layer_files(home), "positive control: the layer check below reads the right directory"
        assert _saved_root(home, d.repository).get("publishers") == [key_a.entry]
        assert _root_requests(index_server, d) == 1, index_server.paths()
    else:
        assert_refused(result, code, slug)
        assert_nothing_installed(home)
        assert not _layer_files(home), "a refused install must download no layer"


@pytest.mark.parametrize("signed", [False, True], ids=["unsigned", "signed"])
def test_a_listed_dependency_is_checked_like_a_tag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, signed: bool,
) -> None:
    """The app is signed; only the dependency's signature differs."""
    (tmp_path / "leaf").mkdir()
    (tmp_path / "app").mkdir()
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path / "leaf", index=False)
    configure(ocx, index_server)
    leaf_digest = fetch_platform_manifest_digest(ocx.registry, leaf.repo, leaf.tag)
    write_root(index_server, f"{unique_repo}/leaf", leaf, ocx, leaf_digest, [key_a.entry])
    app = make_package(
        ocx, f"{unique_repo}_app", "1.0.0", tmp_path / "app", index=False,
        dependencies=[{"identifier": f"ocx.sh/{unique_repo}/leaf:1.0.0@{leaf_digest}", "visibility": "public"}],
    )
    app_digest = fetch_platform_manifest_digest(ocx.registry, app.repo, app.tag)
    app_entry = write_root(index_server, f"{unique_repo}/app", app, ocx, app_digest, [key_a.entry])
    sign_key(ocx, key_a, app)
    if signed:
        sign_key(ocx, key_a, leaf)
    home = _home(ocx, tmp_path, index_server)

    result = _go(home, "package", "install", "-p", current_platform(), app_entry.logical_id)

    if signed:
        assert result.returncode == 0, result.stdout + result.stderr
        assert _saved_root(home, f"{unique_repo}/leaf").get("publishers") == [key_a.entry]
    else:
        assert_refused(result, 79, "no_signatures_found")
        assert f"{unique_repo}/leaf" in result.stdout + result.stderr, "the refusal names the dependency"


@pytest.mark.parametrize("listed", [True, False], ids=["good-signer", "no-list"])
def test_required_accepts_a_listed_signer_on_a_lock_pull(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, listed: bool,
) -> None:
    """`signatures = "required"` refuses only when the index has no list."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry] if listed else None)
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server, signatures="required")

    result = _go(home, "pull", cwd=project)

    if listed:
        assert result.returncode == 0, result.stdout + result.stderr
        assert_installed(home)
    else:
        assert_refused(result, 81, "publishers_required")
        assert_nothing_installed(home)
        assert f"ocx index update {d.repository}" in result.stdout + result.stderr


# ──────────────────────────────────────────────────────────────────────────────
# A home whose saved root has lost the list
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("case", ["good", "wrong", "unsigned"])
@pytest.mark.parametrize("entry", ["digest", "tag"])
def test_a_home_that_lost_the_list_gets_it_back_on_the_next_download(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    entry: str, case: str,
) -> None:
    """One root request, the list is saved, the check runs."""
    d, code, slug = _publish_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    home = _home(ocx, tmp_path, index_server)
    # The home saves a root without the list, as an ocx that dropped it did; the index lists it again after.
    # The pinned previous release keeps the list, so it cannot write this home.
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, None)
    written = _go(home, "package", "install", "-p", current_platform(), _pin(d))
    assert written.returncode == 0, written.stdout + written.stderr
    before = _saved_root(home, d.repository)
    assert "publishers" not in before, "positive control: the saved root has no list"
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    # Drop the content, keep the saved index: the next command downloads again.
    for child in home.ocx_home.iterdir():
        if child.name not in ("index", "config.toml"):
            _remove(child)
    index_server.requests.clear()

    result = _download(entry, home, d, None)

    if slug is None:
        assert result.returncode == code, result.stdout + result.stderr
    else:
        assert_refused(result, code, slug)
        assert_nothing_installed(home)
    assert _root_requests(index_server, d) == 1, index_server.paths()
    after = _saved_root(home, d.repository)
    assert after.get("publishers") == [key_a.entry]
    assert after["repository"] == before["repository"]


# ──────────────────────────────────────────────────────────────────────────────
# Installed content asks nothing
# ──────────────────────────────────────────────────────────────────────────────


def test_exec_of_installed_content_asks_the_index_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The second `ocx exec` runs with the index down."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    first = _go(home, "exec", "--", "hello", cwd=project)
    assert first.returncode == 0, first.stdout + first.stderr
    index_server.refusals.update({"/config.json": 503, f"/p/{d.repository}.json": 503})
    index_server.requests.clear()

    second = _go(home, "exec", "--", "hello", cwd=project)

    assert second.returncode == 0, second.stdout + second.stderr
    assert index_server.paths() == []


# ──────────────────────────────────────────────────────────────────────────────
# An unknown list is said aloud
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("signatures", [None, "required"])
def test_an_unknown_signer_list_warns_once_offline(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, signatures: str | None,
) -> None:
    """Two packages, content from a blob directory, one warning."""
    packages = []
    for suffix in ("one", "two"):
        (tmp_path / suffix).mkdir()
        d = publish(ocx, f"{unique_repo}_{suffix}", tmp_path / suffix, index_server, [key_a.entry])
        sign_key(ocx, key_a, d.pkg)
        packages.append(d)
    export = tmp_path / "export"
    exported = _go(ocx, "package", "export", "-o", str(export), *(d.logical for d in packages))
    assert exported.returncode == 0, exported.stdout + exported.stderr
    # An export without a list, as an older ocx writes it.
    for path in (export / "index").rglob("pkg.json"):
        root = json.loads(path.read_text())
        root.pop("publishers", None)
        path.write_text(json.dumps(root))
    home = _home(ocx, tmp_path, index_server, signatures=signatures)
    registry_guard.deny(home)
    index_server.requests.clear()

    result = _go(
        home, "--offline", "--index", str(export / "index"), "--blob-dir", str(export / "blobs"),
        "package", "install", "-p", current_platform(), *(d.logical for d in packages),
    )

    if signatures == "required":
        assert_refused(result, 81, "publishers_required")
        assert_nothing_installed(home)
        assert any(f"ocx index update {d.repository}" in result.stdout + result.stderr for d in packages), result.stderr
    else:
        assert result.returncode == 0, result.stdout + result.stderr
        warnings = _unknown_warnings(result)
        assert len(warnings) == 1, f"expected one warning, stderr:\n{result.stderr}"
        assert any(d.repository in warnings[0] for d in packages), warnings[0]
    assert index_server.paths() == []
    assert registry_guard.count == 0, registry_guard.requests


@pytest.mark.parametrize("entry", ["digest", "pull", "exec"])
def test_local_content_with_the_index_down_installs_and_warns_once(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, entry: str,
) -> None:
    """A blob directory holds the content, the saved entry has no list, the index answers 503."""
    d = publish(ocx, unique_repo, tmp_path, index_server)
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    export = tmp_path / "export"
    exported = _go(ocx, "package", "export", "-o", str(export), d.logical)
    assert exported.returncode == 0, exported.stdout + exported.stderr
    home = _home(ocx, tmp_path, index_server)
    updated = _go(home, "index", "update", f"ocx.sh/{d.repository}")
    assert updated.returncode == 0, updated.stdout + updated.stderr
    index_server.refusals[f"/p/{d.repository}.json"] = 503
    home.env["OCX_BLOB_DIR"] = str(export / "blobs")

    result = _download(entry, home, d, project)

    assert result.returncode == 0, result.stdout + result.stderr
    warnings = _unknown_warnings(result)
    assert len(warnings) == 1, f"expected one warning, stderr:\n{result.stderr}"
    assert d.repository in warnings[0]
    # The commands the warning names run the missed check once the index answers.
    index_server.refusals.clear()
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    named = [part.split("'", 1)[0].split() for part in warnings[0].split("'ocx ")[1:]]
    assert [args[:2] for args in named] == [["index", "update"], ["package", "verify"]], warnings[0]
    for args in named:
        checked = _go(home, *args)
        assert checked.returncode == 0, checked.stdout + checked.stderr


@pytest.mark.parametrize(
    ("status", "code", "slug"),
    [(404, 79, "not_in_index"), (503, 75, "index_http_transient")],
    ids=["not-listed", "unreachable"],
)
@pytest.mark.parametrize("entry", ["tag", "digest", "pull", "exec"])
def test_a_cold_download_is_refused_when_the_index_does_not_answer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, entry: str,
    status: int, code: int, slug: str,
) -> None:
    """An index that does not answer never leads to an unchecked download."""
    d = publish(ocx, unique_repo, tmp_path, index_server)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    updated = _go(home, "index", "update", f"ocx.sh/{d.repository}")
    assert updated.returncode == 0, updated.stdout + updated.stderr
    index_server.refusals[f"/p/{d.repository}.json"] = status

    result = _download(entry, home, d, project)

    assert_refused(result, code, slug)
    assert_nothing_installed(home)


def test_a_removed_signer_is_refused_by_the_next_download_and_the_installed_tool_still_runs(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    pull = ("package", "pull", "-p", current_platform(), _pin(d))
    first = _go(home, *pull)
    assert first.returncode == 0, first.stdout + first.stderr

    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_b.entry])
    updated = _go(home, "index", "update", f"ocx.sh/{d.repository}")
    assert updated.returncode == 0, updated.stdout + updated.stderr

    for held in (("exec", "--", "hello"), pull):
        result = _go(home, *held, cwd=project)
        assert result.returncode == 0, result.stdout + result.stderr
    _remove(home.ocx_home / "packages")
    assert_refused(_go(home, *pull), 77, "publisher_mismatch")


# ──────────────────────────────────────────────────────────────────────────────
# Installed content is never checked again
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("status", [None, 503, 404], ids=["index-up", "index-down", "not-listed"])
@pytest.mark.parametrize("flags", [[], ["--frozen"], ["--offline"]], ids=["online", "frozen", "offline"])
@pytest.mark.parametrize("entry", ["exec", "shim"])
def test_running_held_content_checks_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    entry: str, flags: list[str], status: int | None,
) -> None:
    """Every setting that refuses this package on a download is on, and it runs without a request."""
    d, home, project = _held_and_refused(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    if status is not None:
        index_server.refusals.update({"/config.json": status, f"/p/{d.repository}.json": status})
    command = ("exec", "--", "hello") if entry == "exec" else ("launcher", "shim", _pin(d), "--", "hello")

    result = _go(home, *flags, *command, cwd=project)

    assert result.returncode == 0, result.stdout + result.stderr
    assert index_server.paths() == []
    assert not _unknown_warnings(result), result.stderr


@pytest.mark.parametrize("flags", [[], ["--frozen"], ["--offline"]], ids=["online", "frozen", "offline"])
@pytest.mark.parametrize("entry", ["digest", "pull"])
def test_installing_held_content_checks_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    entry: str, flags: list[str],
) -> None:
    """Nothing is unpacked, so nothing is checked; the same command refuses once the content is gone."""
    d, home, project = _held_and_refused(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    command = ("pull",) if entry == "pull" else ("package", "install", "-p", current_platform(), _pin(d))

    result = _go(home, *flags, *command, cwd=project)

    assert result.returncode == 0, result.stdout + result.stderr
    assert not _unknown_warnings(result), result.stderr
    if not flags:
        _remove(home.ocx_home / "packages")
        assert_refused(_go(home, *command, cwd=project), 77, "publisher_mismatch")


def _held_and_refused(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, server: StaticIndexServer, a: Key, b: Key,
) -> tuple[Declared, OcxRunner, Path]:
    """`d` lists `a` and `b` signed it; the home holds its content through a second name without signers, and
    then requires a list and a policy on top."""
    d = publish(ocx, unique_repo, tmp_path, server, [a.entry])
    sign_key(ocx, b, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    other = write_root(server, f"{unique_repo}/other", d.pkg, ocx, d.leaf_digest, None)
    home = _home(ocx, tmp_path, server)
    first = _go(
        home, "package", "install", "-p", current_platform(), f"{other.logical_id.rsplit(':', 1)[0]}@{d.leaf_digest}",
    )
    assert first.returncode == 0, first.stdout + first.stderr
    policy = f'[[trust.policy]]\nscope = "ocx.sh/*"\nsigners = [{{ kind = "key", key_pem = {json.dumps(a.pem)} }}]\n'
    configure(home, server, signatures="required", policy=policy, home=home.ocx_home)
    server.requests.clear()
    return d, home, project


@pytest.mark.parametrize("flags", [[], ["--frozen"]], ids=["pull", "frozen-pull"])
def test_exec_without_a_saved_index_is_silent_after_a_pull_that_asked(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, flags: list[str],
) -> None:
    """A home that lost its index, not its content, needs neither the index nor a record of it."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    pulled = _go(home, *flags, "pull", cwd=project)
    assert pulled.returncode == 0, pulled.stdout + pulled.stderr
    index = home.ocx_home / "index"
    if index.exists():
        _remove(index)
    index_server.refusals.update({"/config.json": 503, f"/p/{d.repository}.json": 503})
    index_server.requests.clear()

    result = _go(home, "--log-level", "info", "exec", "--", "hello", cwd=project)

    assert result.returncode == 0, result.stdout + result.stderr
    assert index_server.paths() == []
    assert not _unknown_warnings(result), result.stderr
    assert "without signature verification" not in result.stderr, result.stderr


# ──────────────────────────────────────────────────────────────────────────────
# `index_signature = "warn"`: a badly signed index and an unsigned one behave like a trusted one
# ──────────────────────────────────────────────────────────────────────────────


def _warn_about_the_index(
    ocx: OcxRunner, home: OcxRunner, server: StaticIndexServer, d: Declared, trusted: Key, *, refused: bool,
) -> None:
    """`index_signature = "warn"` trusting `trusted`, over an unsigned index or one another key signed."""
    if refused:
        static_index.write_catalog(server.root, {d.repository: d.entry.root_digest})
        index_signing.sign_index(ocx, server.root, key=index_signing.make_key(home.ocx_home.parent / "index-key"))
    config = home.ocx_home / "config.toml"
    text = config.read_text()
    assert text.count('index_signature = "off"') == 1, text
    signers = f'index_publishers = [{{ kind = "key", key_pem = {json.dumps(trusted.pem)} }}]'
    config.write_text(text.replace('index_signature = "off"', f'index_signature = "warn"\n{signers}'))


@pytest.mark.parametrize("refused", [False, True], ids=["unsigned", "badly-signed"])
@pytest.mark.parametrize("entry", ["pull", "exec", "shim", "tag"])
@pytest.mark.parametrize("before", [None, "lock", "env"])
def test_a_refused_signer_stays_refused_under_an_untrusted_index(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    before: str | None, entry: str, refused: bool,
) -> None:
    """Wrong signer: no earlier command turns the refusal into a silent pass."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_b, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    _warn_about_the_index(ocx, home, index_server, d, key_a, refused=refused)
    if before == "lock":
        (project / "ocx.lock").unlink()
        locked = _go(home, "lock", "--no-pull", cwd=project)
        assert locked.returncode == 0, locked.stdout + locked.stderr
    # A deferred tool runs only after a command composed it.
    if before == "env" or entry == "shim":
        composed = _go(home, "env", "--lazy-mode", "always", cwd=project)
        assert composed.returncode == 0, composed.stdout + composed.stderr
    command = {
        "pull": ("package", "pull", "-p", current_platform(), _pin(d)),
        "exec": ("exec", "--", "hello"),
        "shim": ("launcher", "shim", _pin(d), "--", "hello"),
        "tag": ("package", "install", "-p", current_platform(), d.logical),
    }[entry]

    for _ in range(2):
        assert_refused(_go(home, *command, cwd=project), 77, "publisher_mismatch")


@pytest.mark.parametrize("refused", [False, True], ids=["unsigned", "badly-signed"])
def test_a_good_package_runs_under_an_untrusted_index(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, refused: bool,
) -> None:
    """One ask on the download, then silence: offline and by tag too."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    _warn_about_the_index(ocx, home, index_server, d, key_a, refused=refused)

    installed = _go(home, "package", "install", "-s", "-p", current_platform(), d.logical)
    assert installed.returncode == 0, installed.stdout + installed.stderr
    index_server.requests.clear()
    again = _go(home, "exec", "--", "hello", cwd=project)
    assert again.returncode == 0, again.stdout + again.stderr
    assert _root_requests(index_server, d) == 0, index_server.paths()

    offline = _go(home, "--offline", "exec", "--", "hello", cwd=project)
    assert offline.returncode == 0, offline.stdout + offline.stderr
    assert not _unknown_warnings(offline), offline.stderr
    by_tag = _go(home, "--offline", "package", "exec", d.logical, "--", "hello")
    assert by_tag.returncode == 0, by_tag.stdout + by_tag.stderr


# ──────────────────────────────────────────────────────────────────────────────
# `ocx vendor` and patch companions
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("case", ["good", "wrong"])
def test_vendor_checks_a_held_package_whose_root_has_no_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, case: str,
) -> None:
    d, code, slug = _publish_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    project = _locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, None)
    pulled = _go(home, "pull", cwd=project)
    assert pulled.returncode == 0, pulled.stdout + pulled.stderr
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])

    result = _go(home, "vendor", "-o", str(tmp_path / "out"), cwd=project)

    if slug is None:
        assert result.returncode == code, result.stdout + result.stderr
    else:
        assert_refused(result, code, slug)


@pytest.mark.parametrize("case", ["good", "wrong"])
def test_a_patch_companion_is_checked_against_its_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, case: str,
) -> None:
    (tmp_path / "companion").mkdir()
    (tmp_path / "base").mkdir()
    patches = f'[patches]\nregistry = "{ocx.registry}/p_{unique_repo}"\nrequired = true\n'
    companion, code, slug = _publish_case(
        case, ocx, f"{unique_repo}_companion", tmp_path / "companion", index_server, key_a, key_b,
    )
    base = make_package(ocx, f"{unique_repo}_base", "1.0.0", tmp_path / "base")
    configure(ocx, index_server, policy=patches)
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(json.dumps({"version": 1, "rules": [{"match": "*", "packages": [_pin(companion)]}]}))
    published = ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)
    assert published.returncode == 0, published.stderr
    home = _home(ocx, tmp_path, index_server, policy=patches)

    result = _go(home, "package", "install", "-p", current_platform(), base.fq)

    if slug is None:
        assert result.returncode == code, result.stdout + result.stderr
    else:
        assert result.returncode == code, result.stdout + result.stderr
        assert slug in result.stdout, result.stdout


@pytest.mark.parametrize("case", ["good", "wrong"])
def test_patch_test_checks_the_base_it_unpacks(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, case: str,
) -> None:
    d, code, slug = _publish_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    home = _home(ocx, tmp_path, index_server)
    unmatched = documents.rule("unmatched", [d.logical], [documents.condition("fact:unset", "present")])
    rules = documents.write_document(tmp_path, "rules.toml", documents.rule_set(unmatched))

    result = _go(home, "patch", "test", "--base", d.logical, str(rules), "--", "hello")

    if slug is None:
        assert result.returncode == code, result.stdout + result.stderr
        assert d.pkg.marker in result.stdout, "positive control: the command ran"
    else:
        assert_refused(result, code, slug)
        assert d.pkg.marker not in result.stdout, "a refused base runs nothing"
