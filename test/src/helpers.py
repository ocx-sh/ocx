from __future__ import annotations

import contextlib
import functools
import io
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.error
import urllib.request
import zipfile
from collections.abc import Callable, Iterator
from pathlib import Path
from uuid import uuid4

import pytest

from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo, current_platform, registry_dir

# ---------------------------------------------------------------------------
# Paths
# ---------------------------------------------------------------------------

PROJECT_ROOT = Path(__file__).resolve().parent.parent.parent
COMPOSE_FILE = Path(__file__).resolve().parent.parent / "docker-compose.yml"


def msys_path(text: str) -> str:
    """Spell a native Windows path the way the MSYS layer of Git Bash does.

    Backslashes become `/`, a leading `X:` drive becomes `/x` and a `\\?\\`
    prefix is dropped — the same conversion as `list_element` in
    `crates/ocx_shell/src/shell/msys.rs`. Pure: it does not look at the host.
    """
    text = text.removeprefix("\\\\?\\").replace("\\", "/")
    return re.sub(r"^([A-Za-z]):(?=/|$)", lambda m: "/" + m.group(1).lower(), text)


def posix_shell_path(path: str | os.PathLike[str]) -> str:
    """The spelling a POSIX shell emission uses for `path` on this host.

    A POSIX shell on Windows is an MSYS shell (Git Bash), so `ocx` emits MSYS
    form there; everywhere else the path is unchanged.
    """
    text = os.fspath(path)
    return msys_path(text) if sys.platform == "win32" else text


def env_key(name: str) -> str:
    """Fold a package display name or repository into an env-var key fragment.

    Namespaced names (`kitware/cmake`) are the norm now, so the separator has to
    fold like any other: `PKG_KITWARE_CMAKE`, not the `PKG_KITWARE/CMAKE` that a
    shell cannot name. Callers that derive the runtime `$PKG_*` / `$REPO_*`
    namespace and the ones that render the *declared* namespace must agree
    exactly — DE6 compares them — so both go through here rather than repeating
    the fold.
    """
    return name.upper().replace("/", "_").replace("-", "_")

# Sentinel distinguishing "caller passed nothing" from "caller passed None" /
# an explicit list for `make_package(binaries=...)`. The wire format
# deliberately gives `Option<Binaries>` absent (undeclared) and `Some([])`
# (declared empty) different meanings (adr_declared_binaries_metadata.md §1),
# so the helper needs a third state beyond Python's `None`.


class _Unset:
    pass


_UNSET = _Unset()

# ---------------------------------------------------------------------------
# Docker-compose helpers (the registry:2 mirror and the Sigstore profile)
# ---------------------------------------------------------------------------


#: A job with no Docker declares it with this variable, and the fixtures that need Docker
#: skip with a `no docker:` reason. Never inferred: a missing CLI or a dead daemon is a red.
NO_DOCKER_ENV = "OCX_TEST_NO_DOCKER"


def skip_without_docker(what: str) -> None:
    """Skips the calling test or fixture when the job declares ``OCX_TEST_NO_DOCKER=1``."""
    if os.environ.get(NO_DOCKER_ENV) == "1":
        pytest.skip(f"no docker: {NO_DOCKER_ENV}=1, {what} is not started")


def registry_is_reachable(registry: str) -> bool:
    """Return True if the registry responds to ``GET /v2/``."""
    try:
        urllib.request.urlopen(f"http://{registry}/v2/", timeout=2)
        return True
    except (urllib.error.URLError, OSError):
        return False


def compose_up_service(service: str) -> None:
    """``docker compose up -d <service>`` under the host-wide compose lock.

    Two sessions creating one container at once race, and one loses outright; the
    lock is held across the call so the second finds the container already there.
    """
    with _compose_lock():
        subprocess.run(
            ["docker", "compose", "-f", str(COMPOSE_FILE), "up", "-d", service],
            check=True,
            capture_output=True,
        )


SIGSTORE_DIR = COMPOSE_FILE.parent / "sigstore"
_WAIT_FOR_STACK = SIGSTORE_DIR / "wait-for-stack.py"


_WORKING_DIR_LABEL = "com.docker.compose.project.working_dir"

#: Host-wide lock serializing compose bring-up across concurrent sessions.
#: Outside any worktree: two worktrees are exactly the case it exists for.
_COMPOSE_LOCK = Path.home() / ".cache" / "ocx-compose.lock"


@contextlib.contextmanager
def _compose_lock() -> Iterator[None]:
    try:
        import fcntl
    except ImportError:  # Windows: no flock, and no shared stack to contend for
        yield
        return
    _COMPOSE_LOCK.parent.mkdir(parents=True, exist_ok=True)
    with open(_COMPOSE_LOCK, "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)  # blocking: a peer's `up` is worth waiting for
        try:
            yield
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)


def _compose(*args: str, profile: bool = True) -> subprocess.CompletedProcess[str]:
    selector = ["--profile", "sigstore"] if profile else []
    return subprocess.run(
        ["docker", "compose", "-f", str(COMPOSE_FILE), *selector, *args],
        capture_output=True,
        text=True, check=False,
    )


def _profile_services() -> list[str] | None:
    """The services the `sigstore` profile adds, or None when compose cannot say.

    A bare `--profile sigstore up -d` also starts the profile-less
    `mirror-registry`, which a session that never asked for it must not create.
    """
    with_profile = _compose("config", "--services")
    without = _compose("config", "--services", profile=False)
    if with_profile.returncode != 0 or without.returncode != 0:
        return None
    return sorted(set(with_profile.stdout.split()) - set(without.stdout.split()))


def _stack_is_already_running() -> bool:
    """True when every service the profile declares is already running.

    The declared set comes from compose itself rather than a list here, so a
    service added to the profile is covered without a second edit. Other
    containers sharing the project name are ignored — this asks whether ours
    are up, not whether the daemon is idle.
    """
    declared = _profile_services()
    running = _compose("ps", "--services", "--filter", "status=running")
    if declared is None or running.returncode != 0:
        return False  # cannot prove it is up, so fall through to `up -d`
    return set(declared) <= set(running.stdout.split())


def _stack_is_current(inspect_json: str, exists: Callable[[str], bool]) -> bool:
    """True unless a container's compose working dir or a bind source is gone.

    ``inspect_json`` is the output of ``docker inspect`` over the stack's
    containers. A stack started from a since-deleted worktree still reports
    ``running`` with dead mounts, so liveness alone cannot tell it from ours.
    A stack from another worktree that still exists is live and shared, so it
    is left alone: recreating it would cut that session off mid-run.
    """
    containers = json.loads(inspect_json)
    if not containers:
        return False
    for container in containers:
        labels = container.get("Config", {}).get("Labels") or {}
        working_dir = labels.get(_WORKING_DIR_LABEL)
        if working_dir is None or not exists(working_dir):
            return False
        for mount in container.get("Mounts") or []:
            if mount.get("Type") == "bind" and not exists(mount["Source"]):
                return False
    return True


def _stack_container_ids() -> list[str]:
    """Ids of the profile's containers in any state; empty when compose cannot say."""
    listed = _compose("ps", "-a", "-q", *(_profile_services() or []))
    return listed.stdout.split() if listed.returncode == 0 else []


def _existing_stack_is_current() -> bool:
    ids = _stack_container_ids()
    if not ids:
        return True  # nothing exists to be stale
    inspected = subprocess.run(
        ["docker", "inspect", *ids], capture_output=True, text=True, check=False
    )
    if inspected.returncode != 0:
        return True  # inconclusive: the readiness probe decides, `down` would not
    return _stack_is_current(inspected.stdout, os.path.exists)


def start_sigstore_stack(timeout: float = 300.0) -> None:
    """Bring up the `sigstore` compose profile and block until it answers.

    Readiness is delegated to ``sigstore/wait-for-stack.py``, which is also what
    the self-hosting documentation hands an operator; a second copy of the
    endpoint list would be the one that goes stale.

    Three guards make this safe to call from concurrent sessions:

    * **Skip when it is already up.** Every worktree resolves the same compose
      project name (``test``) with different bind-mount paths, so an ``up -d``
      from one worktree *recreates* the other's containers mid-suite, as
      connection-refused on every port. The lock alone cannot prevent that.
    * **Recreate a dead one.** A stack whose compose working directory, or
      whose bind sources, are gone, is brought down and up again.
    * **Serialize the rest.** Two simultaneous ``up -d`` calls race on creating
      the same container and one loses outright (``dex exited (2)``).

    The readiness wait stays outside the lock: it is a read-only poll.
    """
    skip_without_docker("the Sigstore stack")
    _bring_up_serialized()
    done = subprocess.run(
        [sys.executable, str(_WAIT_FOR_STACK), "--timeout", str(timeout)],
        capture_output=True,
        text=True, check=False,
    )
    if done.returncode != 0:
        raise RuntimeError(
            "the sigstore compose profile did not come up:\n"
            + done.stdout
            + done.stderr
        )


def _bring_up_serialized() -> None:
    """Check-then-``up`` under an exclusive host lock, so the two are atomic."""
    with _compose_lock():
        current = _existing_stack_is_current()
        if not current:
            _compose("down", "--remove-orphans", *(_profile_services() or []))
        if not (current and _stack_is_already_running()):
            _require_up(_compose("up", "-d", *(_profile_services() or [])))


def _require_up(result: subprocess.CompletedProcess[str]) -> None:
    if result.returncode != 0:
        raise RuntimeError(
            "`docker compose up -d` failed for the sigstore profile:\n"
            + result.stdout
            + result.stderr
        )


#: The dex identity the local stack mints, and the `iss` claim it writes.
#: In-network issuer URL: the host fetches over localhost, but the claim names
#: the address Fulcio resolves. ocx never dials the issuer, it compares strings.
SIGSTORE_IDENTITY = "ocx-test@example.com"
SIGSTORE_ISSUER = "http://dex:5556/dex"


def mint_identity_token(target: Path) -> Path:
    """Write a fresh dex OIDC token to ``target`` and return it.

    `ocx package sign` has no `--identity-token <VALUE>` flag by design — a
    token in argv is world-readable in /proc — so the token reaches it as a
    file, and the file must not be group- or world-readable or sign refuses it.
    """
    token = subprocess.run(
        [
            sys.executable,
            str(SIGSTORE_DIR / "get-token.py"),
            "--port",
            os.environ.get("OCX_TEST_DEX_PORT", "5556"),
        ],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    if token.count(".") != 2:
        raise RuntimeError(f"dex did not return a JWT: {token[:80]!r}")
    target.write_text(token)
    target.chmod(0o600)
    return target


# ---------------------------------------------------------------------------
# Package publishing
# ---------------------------------------------------------------------------

# Mirrors `conventions::infer_metadata_file` in the Rust CLI: extensions
# checked after one suffix is already stripped by `Path.stem` (Python) /
# `Path::file_stem` (Rust).
_KNOWN_ARCHIVE_EXTENSIONS = (".tar", ".tar.gz", ".tgz", ".zip")


def resolved_metadata_path(bundle: Path) -> Path:
    """Path `ocx package create -o <bundle>` writes the canonicalized sidecar to.

    `ocx package create` never writes back to its `-m` input file — it always
    writes next to `-o` (see `conventions::infer_metadata_file`). Fields
    `create` resolves and records (dependency pins) only exist in *this*
    file; `push`/`package test` must read metadata from here, not from the
    pre-`create` input. The platform `create` resolved against is recorded
    separately, in the sibling build receipt — see `resolved_receipt_path`.
    """
    stem = bundle.stem
    for ext in _KNOWN_ARCHIVE_EXTENSIONS:
        if stem.endswith(ext):
            stem = stem[: -len(ext)]
            break
    return bundle.parent / f"{stem}-metadata.json"


def resolved_receipt_path(bundle: Path) -> Path:
    """Path `ocx package create -o <bundle>` writes the build receipt to.

    Same stem-stripping as `resolved_metadata_path`, `-receipt.json` suffix
    instead of `-metadata.json`. `create` writes it whenever it was told
    anything worth recording — `-p`, `-i`, or both, with or without `-m`:
    `{"version": 1, "platform": "<canonical>", "identifier": "<canonical>"}`,
    each of the two optional. The metadata sidecar itself carries no
    `platform` key (published wire shape). `push`/`package test` read it only
    for what their own flags did not supply.
    """
    stem = bundle.stem
    for ext in _KNOWN_ARCHIVE_EXTENSIONS:
        if stem.endswith(ext):
            stem = stem[: -len(ext)]
            break
    return bundle.parent / f"{stem}-receipt.json"


def _build_trap_script(outputs: dict[str, str], marker: str) -> str:
    """Build an argument-aware trap shell script.

    ``outputs`` maps argument strings to the exact output the binary should
    produce (e.g. ``{"--version": "uv 0.10.10"}``).  All values are emitted
    via single-quoted heredocs so JSON output containing ``"`` characters
    (e.g. ``{"version": "0.0.1"}``) survives untouched — embedding such
    values in a double-quoted ``echo`` argument would let the inner ``"``
    terminate the string and corrupt the payload.
    """
    lines = ["#!/bin/sh", 'case "$*" in']
    for args, output in outputs.items():
        lines.append(f'  "{args}")')
        lines.append("    cat <<'TRAP_EOF'")
        lines.append(output)
        lines.append("TRAP_EOF")
        lines.append("    ;;")
    # Fallback: emit marker for acceptance tests (also via heredoc so any
    # marker shape — currently ASCII-only, but defensive for future changes —
    # is byte-exact preserved).
    lines.append("  *)")
    lines.append("    cat <<'TRAP_EOF'")
    lines.append(marker)
    lines.append("TRAP_EOF")
    lines.append("    ;;")
    lines.append("esac")
    return "\n".join(lines) + "\n"


def inspect_entry(payload: dict, name: str) -> dict:
    """Pick one entry out of an inspect report's ``packages`` array by ``name``.

    Both inspect commands emit ``{platform, packages: [...], env: [...]}`` where
    each entry names itself: the raw request string for ``ocx package inspect``,
    the ``ocx.toml`` binding for ``ocx inspect``. The array preserves order
    (input order / selection order), which a JSON object keyed by request string
    could not promise.
    """
    matches = [entry for entry in payload["packages"] if entry["name"] == name]
    assert matches, (
        f"no inspect entry named {name!r}; "
        f"got {[entry['name'] for entry in payload['packages']]}"
    )
    assert len(matches) == 1, f"inspect entry {name!r} appears {len(matches)} times"
    return matches[0]


def inspect_names(payload: dict) -> list[str]:
    """The ``name`` of every entry in an inspect report, in emitted order."""
    return [entry["name"] for entry in payload["packages"]]


# ---------------------------------------------------------------------------
# Project files
# ---------------------------------------------------------------------------


def write_ocx_toml(project_dir: Path, body: str) -> Path:
    """Write ``body`` to ``project_dir/ocx.toml`` and return the file's path."""
    path = project_dir / "ocx.toml"
    path.write_text(body, encoding="utf-8")
    return path


def dep_entry(
    ocx: OcxRunner,
    pkg: PackageInfo,
    *,
    visibility: str | None = None,
    name: str | None = None,
) -> dict:
    """Build a dependency descriptor from a published PackageInfo.

    ``visibility`` and ``name`` are added to the entry only when given.
    """
    digest = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    entry: dict = {"identifier": f"{pkg.fq}@{digest}"}
    if visibility is not None:
        entry["visibility"] = visibility
    if name is not None:
        entry["name"] = name
    return entry


def write_home_config(ocx: OcxRunner, content: str) -> Path:
    """Write ``$OCX_HOME/config.toml`` — the machine tier — and return its path."""
    path = Path(ocx.env["OCX_HOME"]) / "config.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)
    return path


# ---------------------------------------------------------------------------
# Archive fixtures
# ---------------------------------------------------------------------------

#: Suffix -> ``tarfile`` write mode. ``.tar.zst`` is absent on purpose: no
#: ``tarfile`` mode compresses with zstd, so it goes through ``compression.zstd``
#: (stdlib from Python 3.14) wrapped around an uncompressed stream instead.
_TAR_WRITE_MODES = {
    ".tar": "w",
    ".tar.gz": "w:gz",
    ".tgz": "w:gz",
    ".tar.xz": "w:xz",
    ".tar.bz2": "w:bz2",
}


def build_archive(
    target: Path,
    files: dict[str, tuple[str, int]],
    *,
    hard_links: dict[str, str] | None = None,
    symlinks: dict[str, str] | None = None,
) -> Path:
    """Write an archive at ``target`` holding exactly the entries described.

    ``files`` maps an archive entry name — slash-separated, so
    ``"hello-1.2.3/bin/hello"`` is what ``--strip-components 1`` turns into
    ``bin/hello`` — to a ``(text, unix mode)`` pair. The mode is recorded
    verbatim, which is the point for the world-writable case: a real
    ``0o777`` entry cannot be produced by archiving a file the test wrote,
    because the process umask clips it. An entry name may traverse the root
    (``"../evil"``, ``"/etc/evil"``); the archive records it verbatim, which is
    how a containment test feeds the extractor a hostile path.

    ``hard_links`` maps an entry name to the name of an earlier entry it hard
    links to. ``symlinks`` maps an entry name to its raw symlink target, which
    may point outside the root (``"../../../../etc"``) — the containment guard
    is what a test asserts on. Both are tar only: the zip format has no
    hard-link entry type here, so asking for either raises rather than silently
    writing a copy.

    The format comes from ``target``'s suffix: ``.zip``, ``.tar``, and ``.tar``
    with ``gz``/``xz``/``bz2``/``zst`` compression.
    """
    name = target.name
    if name.endswith(".zip"):
        if hard_links or symlinks:
            raise ValueError("zip link entries are not supported by this helper; use a tar archive")
        return _build_zip(target, files)
    return _build_tar(target, files, hard_links or {}, symlinks or {})


def _build_zip(target: Path, files: dict[str, tuple[str, int]]) -> Path:
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        for arcname, (text, mode) in files.items():
            info = zipfile.ZipInfo(arcname)
            # The unix mode lives in the high 16 bits of the external
            # attributes; 0o100000 is S_IFREG, which readers expect beside it.
            info.external_attr = ((0o100000 | mode) & 0xFFFF) << 16
            archive.writestr(info, text)
    return target


def _build_tar(
    target: Path,
    files: dict[str, tuple[str, int]],
    hard_links: dict[str, str],
    symlinks: dict[str, str],
) -> Path:
    def write_entries(archive: tarfile.TarFile) -> None:
        # Symlinks first, so a later file entry can be authored to traverse
        # through one (the B1 chain: symlink lands in-root, file walks `..`
        # through it).
        for arcname, link_target in symlinks.items():
            info = tarfile.TarInfo(arcname)
            info.type = tarfile.SYMTYPE
            info.linkname = link_target
            info.size = 0
            archive.addfile(info)
        for arcname, (text, mode) in files.items():
            payload = text.encode()
            info = tarfile.TarInfo(arcname)
            info.size = len(payload)
            info.mode = mode
            archive.addfile(info, io.BytesIO(payload))
        for arcname, link_target in hard_links.items():
            info = tarfile.TarInfo(arcname)
            info.type = tarfile.LNKTYPE
            info.linkname = link_target
            info.size = 0
            archive.addfile(info)

    name = target.name
    if name.endswith(".tar.zst"):
        # Stdlib from Python 3.14, which `pyproject.toml` declares as the
        # `requires-python` floor — so this import cannot fail on a supported
        # interpreter, and needs no caller-side guard.
        from compression import zstd

        with zstd.ZstdFile(target, "wb") as raw, tarfile.open(fileobj=raw, mode="w|") as archive:
            write_entries(archive)
        return target

    for suffix, mode in _TAR_WRITE_MODES.items():
        if name.endswith(suffix):
            with tarfile.open(target, mode) as archive:
                write_entries(archive)
            return target
    raise ValueError(f"unsupported archive suffix: {name}")


def bundle_members(bundle: Path) -> dict[str, tarfile.TarInfo]:
    """Every regular-file member of an ``ocx package create`` bundle, by name.

    The bundle is the ``.tar.xz`` `create` wrote; reading it back is how a test
    asserts on what actually got packaged (contents, unix mode) rather than on
    the temporary tree that produced it.
    """
    with tarfile.open(bundle, "r:xz") as archive:
        return {member.name: member for member in archive.getmembers() if member.isfile()}


def bundle_text(bundle: Path, name: str) -> str:
    """The decoded contents of one file member of a bundle."""
    with tarfile.open(bundle, "r:xz") as archive:
        extracted = archive.extractfile(name)
        assert extracted is not None, f"{name} is not a readable file member of {bundle}"
        return extracted.read().decode()


# ---------------------------------------------------------------------------
# Deferred (lazy) tools — the shim store
# ---------------------------------------------------------------------------


def copy_tree_keeping_links(src: Path, dst: Path) -> None:
    """``shutil.copytree(symlinks=True)`` that also keeps NTFS junctions as links.

    Every store link OCX writes on Windows is a directory junction, which ``copytree`` follows
    by design; the ``refs/`` junctions point back into the tree they sit in, so the copy
    recurses until the path overflows.
    """
    if sys.platform != "win32":
        shutil.copytree(src, dst, symlinks=True)
        return
    import _winapi

    dst.mkdir()
    for entry in os.scandir(src):
        target = dst / entry.name
        if entry.is_junction() or entry.is_symlink():
            _winapi.CreateJunction(os.readlink(entry.path).removeprefix("\\\\?\\"), str(target))
        elif entry.is_dir():
            copy_tree_keeping_links(Path(entry.path), target)
        else:
            shutil.copy2(entry.path, target)


def rglob_no_links(root: Path, pattern: str) -> Iterator[Path]:
    """``root.rglob(pattern)`` that yields links but never descends one, NTFS junctions included.

    Every store link OCX writes on Windows is a junction, and ``rglob`` follows junctions
    (``is_symlink()`` is false for one); the ``refs/`` and ``symlinks/`` junctions point back
    into the store, so a plain ``rglob`` over ``$OCX_HOME`` spins forever instead of failing.
    """
    # A missing root yields nothing, as rglob does; several callers walk a dir a test may have removed.
    if not root.is_dir():
        return
    for entry in os.scandir(root):
        path = Path(entry.path)
        if path.match(pattern):
            yield path
        if entry.is_dir(follow_symlinks=False) and not entry.is_junction():
            yield from rglob_no_links(path, pattern)


def walk_dirs_no_links(root: Path) -> Iterator[str]:
    """``root`` and every directory below it, entering no symlink or NTFS junction.

    ``os.walk`` descends junctions, and the store's junctions form cycles on Windows.
    """
    for directory, directories, _ in os.walk(root):
        directories[:] = [d for d in directories if not os.path.isjunction(os.path.join(directory, d))]
        yield directory


@functools.cache
def _symlink_privilege_error() -> str | None:
    """The reason this host cannot create symlinks, or None when it can.

    Only Windows withholds the right (WinError 1314, no developer mode or elevation);
    any other failure is a real error and propagates.
    """
    with tempfile.TemporaryDirectory() as scratch:
        try:
            os.symlink(Path(scratch) / "target", Path(scratch) / "link")
        except OSError as error:
            if getattr(error, "winerror", None) == 1314:
                return str(error)
            raise
    return None


def require_symlink_privilege() -> None:
    """Skip the calling test when the host lacks the privilege to create symlinks."""
    reason = _symlink_privilege_error()
    if reason is not None:
        pytest.skip(f"symlink privilege not held: {reason}")


def shim_bin_dirs(ocx: OcxRunner, repo: str) -> list[Path]:
    """Every published deferred launcher directory belonging to ``repo``.

    A deferred tree lives at
    ``$OCX_HOME/deferred/<G>/<registry-slug>/<repo-path>/<algo>/<2hex>/<30hex>/``
    and is complete exactly when its ``l/`` child exists, the marker the
    producer writes last and the GC walker classifies on. The generation ``G``
    is globbed, so a launcher published under any generation is found. ``ocx
    clean`` removes the tree but leaves its now-empty CAS ancestors, so absence
    must be read off ``l/``, never off the repository subtree.
    """
    root = ocx.ocx_home / "deferred"
    if not root.is_dir():
        return []
    pattern = f"*/{registry_dir(ocx.registry)}/{repo}/*/*/*/l"
    return sorted(path for path in root.glob(pattern) if path.is_dir())


def assert_shim_dir_exists(ocx: OcxRunner, repo: str, why: str) -> Path:
    """Assert ``repo`` owns exactly one deferred launcher directory, and return its ``l/``.

    Exactly one, not "at least one": a test publishes a single version per
    repository, so a second tree means a stale digest was left behind rather
    than converged on.
    """
    found = shim_bin_dirs(ocx, repo)
    assert len(found) == 1, (
        f"{why}: expected exactly one `deferred/<G>/…/l` for {repo} under "
        f"{ocx.ocx_home / 'deferred'}; found {[str(p) for p in found]}"
    )
    return found[0]


def assert_shim_dir_absent(ocx: OcxRunner, repo: str, why: str) -> None:
    """Assert ``repo`` owns no deferred launcher directory.

    Only meaningful when the same test has already seen
    :func:`assert_shim_dir_exists` succeed for ``repo`` — otherwise an empty
    result is indistinguishable from a probe looking in the wrong place.
    """
    found = shim_bin_dirs(ocx, repo)
    assert found == [], (
        f"{why}: {repo} must own no `deferred/…/l`; found {[str(p) for p in found]}"
    )


def _scans_a_directory(env: list[dict]) -> bool:
    """Whether `ocx package create` scans a directory for `env`: an interface-visible `PATH` entry
    whose whole value is `${installPath}` (the content root), `${installPath}/<dir>`, or the
    `${self.installPath}` alias of either, as `scan_scope` in `ocx_package`'s `bin_scan.rs` reads it."""
    roots = ("${installPath}/", "${self.installPath}/")
    bare = ("${installPath}", "${self.installPath}")
    return any(
        entry.get("type") == "path"
        and entry.get("key") == "PATH"
        and entry.get("visibility", "private") in ("public", "interface")
        and (
            (value := str(entry.get("value", ""))) in bare
            or (
                value.startswith(roots)
                and "${" not in (rest := value.partition("}/")[2])
                and ".." not in rest.split("/")
            )
        )
        for entry in env
    )


def _writes_windows_binary(plat: str, host: str = sys.platform) -> bool:
    """A Windows host writes a batch/exe leaf for a target it runs itself, `windows/*` or `any`; a wasm or Unix leaf keeps its name."""
    return host == "win32" and (plat == "any" or plat.startswith("windows/"))


def make_package(
    ocx: OcxRunner,
    repo: str,
    tag: str,
    tmp_path: Path,
    *,
    cascade: bool = True,
    index: bool = True,
    size_mb: int = 0,
    layers: int = 1,
    platform: str | None = None,
    bins: list[str] | None = None,
    env: list[dict] | None = None,
    outputs: dict[str, dict[str, str]] | None = None,
    bin_scripts: dict[str, str] | None = None,
    dependencies: list[dict] | None = None,
    binaries: list[str] | _Unset = _UNSET,
    bin_exec: dict[str, bool] | None = None,
    no_bin_scan: bool = False,
    extra_push_args: list[str] | None = None,
    push_env: dict[str, str] | None = None,
    integrations: dict[str, object] | None = None,
) -> PackageInfo:
    """Create, bundle, push, and index a test package.

    Parameters
    ----------
    index:
        ``False`` publishes to the registry only and pushes with ``OCX_FROZEN=1``,
        since ``ocx package push`` otherwise refreshes the local pin of every
        tag it wrote.
    size_mb:
        Approximate size in MB of random padding data.  Useful for making
        downloads large enough to show progress bars.  When ``layers > 1``
        the total padding is divided across the layers (``size_mb // layers``
        MB per layer).
    layers:
        Number of OCI layers to split the package into.  Defaults to 1
        (single-bundle push, existing behaviour).  When > 1, N separate
        ``tar.xz`` archives are built, each with a distinct content path
        (``layer_N/data.bin``) so the blobs are never identical, then all
        are passed to ``ocx package push`` as positional layer arguments.
        Binaries and metadata always reside in layer 0 (``bundle-...-L0``).
    platform:
        OCI platform string (e.g. ``linux/amd64``).  Defaults to the
        current host platform.
    bins:
        List of binary names to create.  Each gets a shell script that
        echoes a unique marker.  Defaults to ``["hello"]``.
    env:
        Custom metadata env entries.  Defaults to PATH + ``{REPO}_HOME``
        (derived from the repo name, e.g. ``cmake`` → ``CMAKE_HOME``).

        Each item is a dict accepting arbitrary keys; the v2 schema field
        ``"visibility"`` (one of ``"private"`` (default) | ``"public"`` |
        ``"interface"``) controls which ``--mode`` includes the entry. See
        ``adr_visibility_two_axis_and_exec_modes.md`` Tension 1 + 3.
    outputs:
        Maps binary name to ``{args: output}`` pairs.  When provided, the
        trap binary uses a ``case`` block to reproduce exact command output
        for specific argument patterns.  Multi-line output uses heredocs.
    bin_scripts:
        Maps binary name to a literal shell script body.  When provided for
        a name, the exact content is written verbatim (and made executable)
        instead of the generated trap script.  Takes precedence over
        ``outputs`` for the same name.  Ignored on Windows (``outputs``
        behaviour is Windows-incompatible anyway).
    binaries:
        Sets the metadata sidecar's ``binaries`` claim field.  Omit entirely
        (default) to leave the field undeclared; pass a list (including
        ``[]``) to declare it explicitly — the two are distinct wire states
        (``adr_declared_binaries_metadata.md`` §1).  Passed straight through
        to ``ocx package create``, so scan/verify behaviour follows whatever
        ``--bin-scan``/``--no-bin-scan`` semantics are in effect (default
        Auto: a declared field is never scanned or verified, only an absent
        one is filled).
    bin_exec:
        Maps binary name to whether that bundled file gets the executable
        bit (``0o755``).  Defaults to executable for every name in ``bins``
        when omitted.  Ignored on Windows (no exec-bit concept — scan there
        uses an extension allowlist instead).
    no_bin_scan:
        Passes ``--no-bin-scan`` to ``ocx package create``, so the default
        Auto-mode scan never fills a ``binaries`` claim even when ``bin/``
        holds an interface-visible executable.  Use this to build a
        genuinely claim-less (pre-ADR / legacy-shaped) fixture package.
    extra_push_args:
        Extra flags appended to the ``ocx package push`` invocation (e.g.
        ``["--no-keep-tag"]``), after ``-n``/``--cascade`` and before
        ``-i``.
    push_env:
        Environment entries added to the ``ocx package push`` invocation
        alone -- ``create`` and ``index update`` still run in the runner's
        isolated environment.  The runner strips ambient environment, so
        this is how a test fakes the CI variables ``--ci-annotations``
        reads.  Wins over the ``OCX_FROZEN=1`` that ``index=False`` sets, so
        ``{"OCX_FROZEN": "0"}`` lets such a push refresh the local index.
    integrations:
        Sets the metadata sidecar's ``integrations`` map (namespace ->
        opaque JSON payload, `adr_package_integrations.md`). Omit entirely
        (default) to leave the field undeclared — absent and empty are the
        same wire state (D13), unlike ``binaries``. Passed straight through
        to ``ocx package create``, unresolved (interpolation tokens survive
        verbatim until composed).
    """
    plat = platform or current_platform()
    marker = f"marker-{uuid4().hex[:12]}"
    bin_names = bins or ["hello"]
    # Sanitize repo for use in filesystem paths: replace `/` and other
    # path-separator characters so pathlib does not treat the segment as
    # a subdirectory. The repo value is still passed unchanged to ocx
    # package commands (OCI identifier semantics).
    fname_slug = repo.replace("/", "_")

    # Build content
    pkg_dir = tmp_path / f"pkg-{fname_slug}-{tag}"
    bin_dir = pkg_dir / "bin"
    bin_dir.mkdir(parents=True)

    for name in bin_names:
        script = bin_dir / name
        bin_outputs = (outputs or {}).get(name)
        bin_body = (bin_scripts or {}).get(name)
        executable = (bin_exec or {}).get(name, True)
        # A name already spelled `<name>.exe` keeps it: vendoring takes a Windows binary to be `<name>.exe`.
        if _writes_windows_binary(plat) and script.suffix != ".exe":
            script = script.with_suffix(".bat")
            script.write_text(f"@echo {marker}\n")
        elif _writes_windows_binary(plat):
            script.write_text(f"@echo {marker}\n")
        elif bin_body is not None:
            script.write_text(bin_body)
            if executable:
                script.chmod(script.stat().st_mode | stat.S_IEXEC)
        elif bin_outputs:
            script.write_text(_build_trap_script(bin_outputs, marker))
            if executable:
                script.chmod(script.stat().st_mode | stat.S_IEXEC)
        else:
            script.write_text(f"#!/bin/sh\necho {marker}\n")
            if executable:
                script.chmod(script.stat().st_mode | stat.S_IEXEC)

    # Add random padding for realistic download sizes.
    # For single-layer packages all padding lives in pkg_dir/lib/data.bin.
    # For multi-layer packages the padding is omitted from pkg_dir — it goes
    # into the extra layer directories built below.
    n_layers = max(1, layers)
    if size_mb > 0 and n_layers == 1:
        lib_dir = pkg_dir / "lib"
        lib_dir.mkdir(parents=True)
        data_file = lib_dir / "data.bin"
        data_file.write_bytes(os.urandom(size_mb * 1024 * 1024))

    # Write metadata
    metadata_path = tmp_path / f"metadata-{fname_slug}-{tag}.json"
    home_key = env_key(repo) + "_HOME"
    # Default env is tagged ``"visibility": "public"`` so the per-entry
    # filter under ``ExecMode::Consumer`` (the default since the v2 flip)
    # admits PATH and {REPO}_HOME — matching the in-tree bare-binary mirror
    # convention (`mirrors/uv`, `mirrors/cpython`, etc.). Tests that want
    # to exercise default-`private` behaviour pass an explicit ``env=[...]``
    # without ``visibility`` keys.
    metadata_env = env or [
        {
            "key": "PATH",
            "type": "path",
            "required": True,
            "value": "${installPath}/bin",
            "visibility": "public",
        },
        {
            "key": home_key,
            "type": "constant",
            "value": "${installPath}",
            "visibility": "public",
        },
    ]
    # `create` refuses to fill an absent `binaries` claim for an OS whose executable convention
    # the host cannot read (a Windows host and any non-Windows target) once the scan scope is
    # non-empty, so only such a fixture is published claim-less; the rest let `create` run.
    host_cannot_scan = sys.platform == "win32" and not plat.startswith(("windows/", "wasip"))
    refused = host_cannot_scan and binaries is _UNSET and _scans_a_directory(metadata_env)
    scan_args = ["--no-bin-scan"] if no_bin_scan or refused else []
    metadata_obj: dict = {
        "type": "bundle",
        "version": 1,
        "env": metadata_env,
    }
    if dependencies:
        metadata_obj["dependencies"] = dependencies
    if binaries is not _UNSET:
        metadata_obj["binaries"] = binaries
    if integrations is not None:
        metadata_obj["integrations"] = integrations
    metadata_path.write_text(json.dumps(metadata_obj))

    # Create bundles.  For multi-layer packages, build one bundle per layer:
    # layer 0 contains the binaries+metadata tree (pkg_dir), extra layers
    # contain only a synthetic padding blob at a unique path so no two layers
    # share an identical blob.
    layer_per_mb = (size_mb // n_layers) if n_layers > 1 and size_mb > 0 else 0

    # Single-layer keeps the historical bundle filename — fixtures outside
    # this helper (e.g. test_package_test_script.py) construct that path by
    # convention; the -L0 suffix exists only when extra layers are built.
    bundle_l0 = tmp_path / (
        f"bundle-{fname_slug}-{tag}.tar.xz"
        if n_layers == 1
        else f"bundle-{fname_slug}-{tag}-L0.tar.xz"
    )
    ocx.plain(
        "package",
        "create",
        "-m",
        str(metadata_path),
        "-o",
        str(bundle_l0),
        "-p",
        plat,
        *scan_args,
        str(pkg_dir),
    )

    all_bundles: list[Path] = [bundle_l0]
    for li in range(1, n_layers):
        layer_dir = tmp_path / f"layer-{fname_slug}-{tag}-L{li}"
        layer_dir.mkdir(parents=True)
        blob = layer_dir / f"layer_{li}" / "data.bin"
        blob.parent.mkdir(parents=True)
        blob.write_bytes(os.urandom(max(1, layer_per_mb) * 1024 * 1024))
        bundle_ln = tmp_path / f"bundle-{fname_slug}-{tag}-L{li}.tar.xz"
        ocx.plain(
            "package",
            "create",
            "-m",
            str(metadata_path),
            "-o",
            str(bundle_ln),
            "-p",
            plat,
            *scan_args,
            str(layer_dir),
        )
        all_bundles.append(bundle_ln)

    # Push — pass all layer bundles as positional args to `ocx package push`.
    # `-m` points at the sidecar `create` actually wrote (next to bundle_l0),
    # not the pre-`create` input — that's the file carrying `create`'s
    # resolved dependency pins.
    fq = f"{ocx.registry}/{repo}:{tag}"
    push_args = ["package", "push", "-p", plat, "-m", str(resolved_metadata_path(bundle_l0))]
    if cascade:
        push_args.append("--cascade")
    if extra_push_args:
        push_args += extra_push_args
    push_args += ["-i", fq] + [str(b) for b in all_bundles]
    ocx.plain(*push_args, env_overrides=push_env if index else {"OCX_FROZEN": "1", **(push_env or {})})

    # Update the local index so install/find can discover the package: the bare repo
    # name indexes every cascaded tag, a tagged identifier only the one tag.
    # `index=False` skips this and freezes the push above, for a replace-mirror that
    # does not carry this repo (the tag-refresh read would 404 and `ocx index update`
    # propagates it); callers that only read the registry over HTTP must opt out.
    short = f"{repo}:{tag}"
    if index:
        index_target = repo if cascade else short
        ocx.plain("index", "update", index_target)

    return PackageInfo(
        repo=repo,
        tag=tag,
        short=short,
        fq=fq,
        content_dir=pkg_dir,
        marker=marker,
        platform=plat,
    )


def push_managed_config(
    ocx: OcxRunner,
    repo: str,
    tag: str,
    config_toml: str,
    tmp_path: Path,
    *,
    cascade: bool = False,
) -> str:
    """Publishes a managed-config payload via the real ``ocx config push``
    (the product path — prefer this over ``src.registry.push_raw_config_package``
    unless the test needs a malformed wire shape).

    Returns the pushed package's index digest (``sha256:<hex>``).
    """
    payload = tmp_path / f"managed-config-{uuid4().hex[:8]}.toml"
    payload.write_text(config_toml)
    # The default push is a `config.v2` document; these callers prove the legacy package form.
    args = ["config", "push", "-i", f"{ocx.registry}/{repo}:{tag}", "--legacy-package"]
    if cascade:
        args.append("--cascade")
    args.append(str(payload))
    report = ocx.json(*args)
    return report["digest"]


def make_package_with_entrypoints(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    entrypoints: list[str] | dict[str, dict],
    bins: list[str] | None = None,
    tag: str = "1.0.0",
    *,
    file_prefix: str = "ep",
    dependencies: list[dict] | None = None,
    env: list[dict] | None = None,
    extra_files: dict[str, str] | None = None,
    bin_exec: dict[str, bool] | None = None,
    integrations: dict[str, object] | None = None,
) -> PackageInfo:
    """Publish a test package whose metadata declares ``entrypoints``.

    Shared by ``test_entrypoints*`` modules so the suite has one construction
    path. ``file_prefix`` keeps temp filenames distinct when a single
    ``tmp_path`` hosts multiple packages.

    Parameters
    ----------
    entrypoints:
        Either a list of entrypoint names (each materializes as an empty
        value object) or a pre-built map of name -> value object. The on-wire
        shape is a JSON object keyed by name.  When passing a dict, per-entry
        value objects may carry any supported fields — including ``args`` for
        baked leading arguments (``{"args": ["${installPath}/script.py"]}``).
    dependencies:
        Optional list of dependency descriptors to embed in metadata.  Each
        entry must be a dict with at least an ``identifier`` key (same shape
        as ``make_package``'s ``dependencies`` parameter).
    env:
        Optional override for the metadata env entries. Defaults to a single
        ``PATH = ${installPath}/bin`` entry (no visibility — picks up the
        v2 default `private`). Pass an explicit list when a test needs
        consumer-visible PATH or other env shapes.
    extra_files:
        Optional mapping of POSIX-relative paths (from the package content
        root) to text content.  Each entry creates the file at
        ``pkg_dir/<rel_path>`` before bundling, so the file is present in the
        package's installed ``content/`` tree and reachable via
        ``${installPath}/<rel_path>`` at runtime.  Parent directories are
        created automatically.  Defaults to ``None`` (no extra files).
    bin_exec:
        Maps a binary name to whether it gets the executable bit (default:
        every name in ``bins`` does).  A ``False`` entry builds the shadow-rule
        fixture at the launcher hop: an entrypoint whose dispatch target the
        package ships but cannot run.  POSIX only — Windows has no exec bit.
    integrations:
        Sets the metadata sidecar's ``integrations`` map. See
        ``make_package``'s parameter of the same name.
    """
    if isinstance(entrypoints, list):
        for n in entrypoints:
            if not isinstance(n, str):
                raise TypeError(
                    "entrypoints list must contain plain command-name strings "
                    f"(got element of type {type(n).__name__}); pass a dict[str, dict] "
                    "if per-entry value objects are needed"
                )
        entrypoints_obj: dict[str, dict] = {name: {} for name in entrypoints}
    else:
        entrypoints_obj = dict(entrypoints)
    bin_names = bins or ["hello"]
    if env is None:
        env = [
            {
                "key": "PATH",
                "type": "path",
                "required": True,
                "value": "${installPath}/bin",
            },
        ]
    pkg_dir = tmp_path / f"pkg-{file_prefix}-{unique_repo}-{tag}"
    bin_dir = pkg_dir / "bin"
    bin_dir.mkdir(parents=True)
    marker = f"marker-{uuid4().hex[:12]}"
    for name in bin_names:
        script = bin_dir / name
        if sys.platform == "win32":
            script = script.with_suffix(".bat")
            script.write_text(f"@echo entry-point-{name} {marker} %*\n")
        else:
            script.write_text(f'#!/bin/sh\necho "entry-point-{name} {marker} $@"\n')
            if (bin_exec or {}).get(name, True):
                script.chmod(script.stat().st_mode | stat.S_IEXEC)

    if extra_files:
        for rel_path, content in extra_files.items():
            dest = pkg_dir / rel_path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(content)

    metadata_path = tmp_path / f"metadata-{file_prefix}-{unique_repo}-{tag}.json"
    metadata_obj: dict = {
        "type": "bundle",
        "version": 1,
        "env": env,
        "entrypoints": entrypoints_obj,
    }
    if dependencies:
        metadata_obj["dependencies"] = dependencies
    if integrations is not None:
        metadata_obj["integrations"] = integrations
    metadata_path.write_text(json.dumps(metadata_obj))

    bundle = tmp_path / f"bundle-{file_prefix}-{unique_repo}-{tag}.tar.xz"
    plat = current_platform()
    ocx.plain(
        "package", "create", "-m", str(metadata_path), "-o", str(bundle), "-p", plat, str(pkg_dir)
    )

    fq = f"{ocx.registry}/{unique_repo}:{tag}"
    ocx.plain(
        "package",
        "push",
        "-p",
        plat,
        "-m",
        str(resolved_metadata_path(bundle)),
        "--cascade",
        "-i",
        fq,
        str(bundle),
    )
    short = f"{unique_repo}:{tag}"
    ocx.plain("index", "update", unique_repo)

    return PackageInfo(
        repo=unique_repo,
        tag=tag,
        short=short,
        fq=fq,
        content_dir=pkg_dir,
        marker=marker,
        platform=plat,
    )


def bash_executable() -> str | None:
    """The bash to spawn, or ``None``; on Windows Git for Windows' bash, never the WSL launcher.

    A bare ``"bash"`` reaches ``CreateProcess``, which searches System32 before ``PATH`` and finds
    ``C:\\Windows\\System32\\bash.exe``; on a distro-less runner that exits 1 with empty stderr
    and never runs its argument.
    """
    if sys.platform != "win32":
        return shutil.which("bash")
    for candidate in (
        r"C:\Program Files\Git\bin\bash.exe",
        r"C:\Program Files\Git\usr\bin\bash.exe",
        r"C:\Program Files (x86)\Git\bin\bash.exe",
    ):
        if os.path.isfile(candidate):
            return candidate
    found = shutil.which("bash")
    if found and "system32" not in found.lower():
        return found
    return None


def assert_identity_triple(row: dict) -> None:
    """A row that pins a package: `identifier` has no digest and the pin is exactly `identifier@digest`."""
    assert "@" not in row["identifier"], row
    assert row["digest"].startswith("sha256:"), row
    assert row["pinned_identifier"] == f"{row['identifier']}@{row['digest']}", row
