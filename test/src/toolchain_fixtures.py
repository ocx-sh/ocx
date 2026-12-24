# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Shared construction and observation helpers for the rendered toolchain tree.

Design record: ``.claude/artifacts/adr_toolchain_activation.md``; imported by
``test/tests/test_toolchain_render.py`` and by the wave-6 suites that build on
it (WP-12b, WP-12d).

Two properties are load-bearing for every consumer, and both are enforced *by
construction* here rather than left to each call site to remember.

Identity, not spelling
----------------------
``render_toolchain`` keys ``bin/<name>`` on the **exposed binary name** and
``<group>/<entry>`` on the **``[tools]`` key**. Those are two different
namespaces, and a test that spells them the same cannot tell which one an
assertion actually observed. :func:`locked_project` therefore mints three
distinct, UUID-prefixed spellings per tool — the registry repository, the
``[tools]`` key and the declared binary name — so no assertion about one can be
satisfied by another. :func:`assert_key_and_binary_namespaces_stay_disjoint` is
the explicit negative.

Per-test isolation under xdist
------------------------------
``task test:parallel`` runs ``pytest -n auto --dist loadgroup``. Every helper
here builds its state under the **calling test's own** ``tmp_path``;
:func:`two_branch_checkout` in particular creates a fresh bare repository *and*
a fresh clone per call, never a shared working tree that two workers would
``git checkout`` in opposite directions.
"""

from __future__ import annotations

import contextlib
import dataclasses
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
from collections.abc import Callable, Iterator
from pathlib import Path
from uuid import uuid4

import pytest

from src import previous_release
from src.helpers import make_package, rglob_no_links, walk_dirs_no_links, write_ocx_toml
from src.runner import OcxRunner, PackageInfo, registry_dir

__all__ = [
    "ACTIVE_LINK",
    "DEFAULT_GROUP",
    "DEFAULT_SHELL",
    "EXIT_SUCCESS",
    "LINKS_DIR",
    "RENDER_MARKER",
    "SHELLS_DIR",
    "STAMP_V1",
    "ToolchainProject",
    "TwoBranchCheckout",
    "active_link",
    "active_shell",
    "active_target",
    "assert_key_and_binary_namespaces_stay_disjoint",
    "back_reference_entries",
    "bin_entries",
    "copy_tree",
    "entry_link",
    "expected_bin",
    "generated_shells",
    "git",
    "is_link",
    "link_entries",
    "links_group",
    "links_root",
    "locked_project",
    "make_link",
    "path_facing_bin",
    "read_link",
    "read_only_dir",
    "read_render_stamp",
    "remove_link",
    "render_stamp_path",
    "resolved_toolchain_bin",
    "resolved_toolchain_home",
    "run_in",
    "run_previous_in",
    "rust_debug",
    "sha256_of",
    "shell_bin",
    "snapshot_tree",
    "toolchain_home",
    "trampoline_body",
    "trampoline_files",
    "trampoline_name",
    "two_branch_checkout",
    "write_toolchain_dir_config",
]

EXIT_SUCCESS = 0

#: The reserved group whose entries ``bin/`` exposes (C-045).
DEFAULT_GROUP = "default"

#: The tree's own depth-1 names, mirrored from the grammar
#: (``file_structure/toolchain_store.rs`` ``LINKS_DIR``/``SHELLS_DIR``/
#: ``ACTIVE_LINK``/``DEFAULT_SHELL``). Every user-supplied name lives one level
#: *below* ``links/``, which is what retires the old depth-1 reservation.
LINKS_DIR = "links"
SHELLS_DIR = "shells"
ACTIVE_LINK = "active"
DEFAULT_SHELL = "default"

#: The two render-stamp files: v1 is what an older ``ocx`` writes and the new
#: one only reads; v2 is what the new ``ocx`` writes as ``render_marker.json`` (``adr_unified_launcher.md`` § 8.2).
STAMP_V1 = "render_stamp.json"
RENDER_MARKER = "render_marker.json"

#: A directory the new ``ocx`` publishes under ``shells/`` (``adr_unified_launcher.md`` § 6.4).
GENERATED_SHELL = re.compile(r"^default-[0-9a-f]{16}$")


def remove_package_tree(root: Path) -> None:
    """``rm -rf`` for a tree holding installed packages, whose directories are read-only.

    Only directories get owner write back, never a file (hard links share the
    inode), and no link is followed. Windows refuses to delete a read-only file,
    so a refused one gets write back there. A failed removal raises.
    """
    for directory in walk_dirs_no_links(root):
        os.chmod(directory, os.stat(directory).st_mode | stat.S_IWUSR)

    def retry_writable(remove: Callable[[str], object], path: str, error: BaseException) -> None:
        if sys.platform != "win32":
            raise error
        os.chmod(path, stat.S_IWRITE)
        remove(path)

    shutil.rmtree(root, onexc=retry_writable)


def is_link(path: Path) -> bool:
    """Whether ``path`` is a symlink or, on Windows, a directory junction.

    ``Path.is_symlink`` answers ``False`` for a junction, and the toolchain
    tree's entry links are junctions there; every link observation here goes
    through this so a Windows tree is not read as "no links".
    """
    return path.is_symlink() or os.path.isjunction(path)


def trampoline_name(name: str) -> str:
    """The file a user runs for exposed binary ``name``: ``<name>.exe`` on
    Windows, ``<name>`` elsewhere. A bare ``name`` resolves to it through
    ``PATH``/``PATHEXT``."""
    return f"{name}.exe" if sys.platform == "win32" else name


def trampoline_files(name: str) -> list[str]:
    """Every ``bin/`` entry exposed binary ``name`` occupies: the launcher
    program (``name`` on POSIX, ``name.exe`` on Windows) and its ``name.launch``
    record -- the same pair on every platform."""
    return [trampoline_name(name), f"{name}.launch"]


def expected_bin(*names: str) -> list[str]:
    """The sorted ``bin/`` entries exposed binaries ``names`` occupy, so a
    comparison with :func:`bin_entries` holds for the launcher plus record pair."""
    return sorted(file for name in names for file in trampoline_files(name))


def read_link(path: Path) -> str:
    """``os.readlink`` without the ``\\\\?\\`` prefix Windows adds to a junction's
    target, so a target compares equal to the path ocx wrote or reported."""
    target = os.readlink(path)
    return target.removeprefix("\\\\?\\") if sys.platform == "win32" else target


def make_link(target: str | Path, link: Path) -> None:
    """Plant a directory link at ``link``: a symlink on POSIX, a junction on
    Windows -- the kind ocx itself writes there, and one that needs no privilege.

    A junction holds an absolute target only, so a relative ``target`` is
    resolved against ``link``'s directory, as a symlink would resolve it.
    """
    if sys.platform != "win32":
        os.symlink(target, link)
        return
    absolute = Path(target)
    if not absolute.is_absolute():
        absolute = link.parent / absolute
    # ``_winapi.CreateJunction`` refuses a target that does not exist, which the
    # dangling and self-referential cases here need; ``mklink /J`` accepts it.
    subprocess.run(
        ["cmd", "/c", "mklink", "/J", str(link), os.path.normpath(absolute)],
        check=True,
        capture_output=True,
        encoding="utf-8",
    )


def trampoline_body(trampoline: Path) -> Path:
    """The ``<name>.launch`` record beside a launcher: the file that carries the
    baked project root. The launcher program itself is one shared blob with the
    same bytes in every project, on every platform."""
    name = trampoline.name
    if sys.platform == "win32":
        name = name.removesuffix(".exe")
    return trampoline.with_name(f"{name}.launch")


def active_target(home: Path, shell: str) -> str:
    """What ``read_link`` reports for an ``active`` that names ``shells/<shell>``:
    the relative ``shells/<shell>`` on POSIX, the absolute
    ``<home>\\shells\\<shell>`` a Windows junction can hold."""
    if sys.platform == "win32":
        return str(home / SHELLS_DIR / shell)
    return f"{SHELLS_DIR}/{shell}"


def active_shell(home: Path) -> str | None:
    """The directory name under ``shells/`` that ``active`` names, or ``None``
    when ``active`` is not a link. Read off the link, never derived: the name is
    16 random hex characters a test cannot compute."""
    link = home / ACTIVE_LINK
    if not is_link(link):
        return None
    return Path(read_link(link)).name


def generated_shells(home: Path) -> list[str]:
    """The sorted ``shells/default-<16 hex>`` children, nothing else (no
    ``default``, no ``.staging-*``)."""
    shells = home / SHELLS_DIR
    if not shells.is_dir():
        return []
    return sorted(p.name for p in shells.iterdir() if GENERATED_SHELL.match(p.name))


def remove_link(path: Path) -> None:
    """Remove the link at ``path`` itself, never what it points at. A Windows
    junction is a directory to ``unlink``, so it goes through ``rmdir``."""
    if sys.platform == "win32" and os.path.isjunction(path):
        os.rmdir(path)
    else:
        path.unlink()


def copy_tree(
    src: Path, dst: Path, *, dereference: bool = False, retarget: bool = True
) -> None:
    """``shutil.copytree`` for a tree that holds links, on every platform.

    ``shutil.copytree`` walks into a Windows junction and cannot copy the
    store's ``refs/blobs`` junctions, which point at files. With ``dereference``
    a link becomes a real copy of its target (``cp -rL``); one naming nothing
    readable is left out. Without it the link is recreated; with ``retarget`` a
    Windows junction (absolute target only) aimed inside ``src`` is aimed inside
    ``dst``, as a POSIX relative link moves with its tree.
    """
    dst.mkdir(parents=True)
    for entry in sorted(src.iterdir()):
        target = dst / entry.name
        if is_link(entry) and not dereference:
            aimed = read_link(entry)
            if retarget and sys.platform == "win32":
                with contextlib.suppress(ValueError):
                    aimed = str(dst / Path(aimed).relative_to(src))
            make_link(aimed, target)
        elif entry.is_dir():
            copy_tree(entry, target, dereference=dereference, retarget=retarget)
        elif entry.is_file():
            shutil.copy2(entry, target)


def rust_debug(text: str) -> str:
    """``text`` as ocx's CWE-117-safe warnings spell a path: ``{:?}``-escaped,
    which doubles every Windows backslash and is the identity on POSIX paths
    that hold no quote or control character."""
    return text.replace("\\", "\\\\")


@contextlib.contextmanager
def read_only_dir(path: Path) -> Iterator[None]:
    """``path`` made unwritable for the block, then restored.

    Skips -- on the observation, not an assumption -- when the mode bits do not
    stop a write here (root; Windows, where ``chmod`` only toggles the
    read-only attribute and a directory ignores it): a case about an
    unwritable directory has nothing to provoke then.
    """
    mode = path.stat().st_mode
    os.chmod(path, 0o555)
    probe = path / f".writable-probe-{uuid4().hex[:8]}"
    try:
        try:
            probe.write_bytes(b"")
        except OSError:
            pass
        else:
            probe.unlink()
            pytest.skip(f"directory mode bits do not stop a write on this host: {path}")
        yield
    finally:
        os.chmod(path, mode)


#: Every subprocess here is bounded. ``OcxRunner`` passes no ``timeout=`` and
#: the suite configures no ``pytest-timeout``, so a regression that reintroduced
#: the trampoline re-entry loop (D-V1) would hang the run instead of failing it.
_TIMEOUT = 180


# ---------------------------------------------------------------------------
# Running things
# ---------------------------------------------------------------------------


def run_in(
    ocx: OcxRunner,
    cwd: Path,
    *args: str,
    env_extra: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx`` from ``cwd`` so the ``ocx.toml`` CWD walk finds the project.

    ``OcxRunner`` exposes no ``cwd=``, and the project selector *is* the working
    directory for every command under test here — so this drops to
    ``subprocess.run`` rather than reaching for a runner method that does not
    exist. This is the one capability the shipped runner genuinely lacks; do not
    copy it a fourth time.
    """
    env = dict(ocx.env)
    if env_extra:
        env.update(env_extra)
    return subprocess.run(
        [str(ocx.binary), *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        env=env,
        # Detached, never inherited -- see `OcxRunner.run`, which states the
        # SIGTTIN failure this closes.
        stdin=subprocess.DEVNULL,
        check=False,
        timeout=_TIMEOUT,
    )


def packages_present_count(ocx: OcxRunner) -> int:
    """Count distinct ``content/`` directories under
    ``$OCX_HOME/packages/{registry_dir}/`` — the object-store observable for
    eager-vs-lazy materialization. Toolchain mutators (`add`/`lock`/`update`)
    pull blobs and assemble package content but never create candidate or
    `current` symlinks under the new model (see
    ``project_context.rs::materialize_lock``), so package count is the only
    public signal that distinguishes ``--pull`` from ``--no-pull``.
    An absent directory counts as 0.
    """
    base = Path(ocx.ocx_home) / "packages" / registry_dir(ocx.registry)
    if not base.exists():
        return 0
    return sum(1 for p in rglob_no_links(base, "content") if p.is_dir())


def published_tool(
    ocx: OcxRunner,
    tmp_path: Path,
    label: str,
    *,
    infix: str,
    bins: tuple[str, ...] = ("hello",),
    env: list[dict] | None = None,
) -> tuple[str, str]:
    """Publish a single test package (one tag) and return ``(repo, tag)``.

    ``infix`` and ``label`` are embedded in the repo name
    (``t_<uuid>_<infix>_<label>``) so failure messages map back to the test's
    role for the package.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_{infix}_{label}"
    tag = "1.0.0"
    make_package(ocx, repo, tag, tmp_path, cascade=False, bins=list(bins), env=env)
    return repo, tag


def run_previous_in(
    ocx: OcxRunner, cwd: Path, *args: str
) -> subprocess.CompletedProcess[str]:
    """Run the previous-release ``ocx`` from ``cwd`` against the runner's own home.

    The older binary renders the older layout (``shells/default``, a v1 stamp)
    into the same ``$OCX_HOME`` the new one uses -- the mixed-version home of
    ``adr_unified_launcher.md`` § 10.
    """
    return subprocess.run(
        [str(previous_release.resolve()), *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        env=dict(ocx.env),
        stdin=subprocess.DEVNULL,
        check=False,
        timeout=_TIMEOUT,
    )


def git(cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
    """Run ``git`` in ``cwd`` under a hermetic identity and no ambient config.

    ``GIT_CONFIG_GLOBAL``/``GIT_CONFIG_SYSTEM`` are pinned at ``/dev/null`` so a
    developer's ``~/.gitconfig`` — hooks, ``core.hooksPath``, a signing key, an
    ``init.defaultBranch`` — cannot change what a staleness row observes.
    """
    executable = shutil.which("git")
    assert executable, "git is required for the branch-switch staleness rows"
    return subprocess.run(
        [executable, *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        # Detached: git prompts for credentials on a terminal. These rows drive
        # a purely local repository, so a prompt could only ever be a hang.
        stdin=subprocess.DEVNULL,
        check=False,
        timeout=_TIMEOUT,
        env={
            **os.environ,
            "GIT_AUTHOR_NAME": "ocx tests",
            "GIT_AUTHOR_EMAIL": "tests@ocx.invalid",
            "GIT_COMMITTER_NAME": "ocx tests",
            "GIT_COMMITTER_EMAIL": "tests@ocx.invalid",
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_SYSTEM": "/dev/null",
        },
    )


def _git_ok(cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
    result = git(cwd, *args)
    assert result.returncode == EXIT_SUCCESS, (
        f"git {' '.join(args)} failed (rc={result.returncode})\n{result.stderr}"
    )
    return result


# ---------------------------------------------------------------------------
# Locating the home and its stamp
# ---------------------------------------------------------------------------


def toolchain_home(project: Path) -> Path:
    """The default, un-configured home (C-002): ``<project>/.ocx/toolchain``.

    Only correct when no ``toolchain_dir`` is in effect — use
    :func:`resolved_toolchain_home` whenever the test configures one.
    """
    return project / ".ocx" / "toolchain"


def resolved_toolchain_home(
    ocx: OcxRunner, cwd: Path, env_extra: dict[str, str] | None = None
) -> Path:
    """The home ``ocx`` itself resolves for ``cwd`` (C-056).

    Reads the ``toolchain_tree`` contract field of ``ocx --format json shell
    state``, which is the supported discovery path when ``toolchain_dir``
    relocates the tree — so a relocation case never has to re-derive a 16-hex
    project key by hand.
    """
    result = run_in(ocx, cwd, "--format", "json", "shell", "state", env_extra=env_extra)
    assert result.returncode == EXIT_SUCCESS, (
        f"`ocx shell state` must report the resolved home; rc={result.returncode}\n"
        f"{result.stderr}"
    )
    payload = json.loads(result.stdout)
    return Path(payload["toolchain_tree"])


def links_root(home: Path) -> Path:
    """``<home>/links`` — the one depth-1 directory holding group directories.

    Every ``<group>/<entry>`` question goes through this or through
    :func:`links_group` / :func:`entry_link`, never through a literal join onto
    the home root: a test that spells the layout itself keeps passing after the
    layout moves, because it moved its own expectation with it.
    """
    return home / LINKS_DIR


def links_group(home: Path, group: Path | str) -> Path:
    """``<home>/links/<group>`` — one group's directory of entry links."""
    return links_root(home) / str(group)


def entry_link(home: Path, group: Path | str, entry: Path | str) -> Path:
    """``<home>/links/<group>/<entry>`` — the link a ``[tools]`` key renders as.

    Built on :func:`links_group` rather than beside it, for the reason the
    grammar's own ``entry()`` is built on ``links_group()``: nothing but this
    construction makes ``entry_link(h, g, e).parent == links_group(h, g)`` true
    by definition.
    """
    return links_group(home, group) / str(entry)


def active_link(home: Path) -> Path:
    """``<home>/active`` — the depth-1 link every ``PATH`` route resolves
    through (C-078). A link, never a directory; its one legal target is
    ``shells/<shell>``."""
    return home / ACTIVE_LINK


def shell_bin(home: Path, shell: str | None = None) -> Path:
    """``<home>/shells/<shell>/bin`` -- the **physical** launcher directory.

    ``shell=None`` is the directory ``active`` names, read off the link (a
    render's name is random). With no ``active`` it is the older layout's
    ``shells/default``, the one a test plants by hand. Every observation of
    *what a render produced* uses this and never :func:`path_facing_bin`, so a
    repointed ``active`` cannot make a stale tree look freshly rendered.
    """
    return home / SHELLS_DIR / (shell or active_shell(home) or DEFAULT_SHELL) / "bin"


def path_facing_bin(home: Path) -> Path:
    """``<home>/active/bin`` — the spelling that goes on ``PATH`` (C-078).

    Equal to :func:`shell_bin` only *through* the link, never by string
    equality. Use it only where the property under test is the indirection
    itself.
    """
    return active_link(home) / "bin"


def resolved_toolchain_bin(
    ocx: OcxRunner, cwd: Path, env_extra: dict[str, str] | None = None
) -> Path:
    """The launcher directory ``ocx`` itself reports for ``cwd`` (G-1, S-004).

    Reads the ``toolchain_bin`` contract field of ``ocx --format json shell
    state`` — the supported discovery path for a consumer that needs the
    directory to put on ``PATH``. It is *not* ``toolchain_tree + "/bin"``: that
    concatenation names a directory which does not exist under this layout and
    still exits 0, which is the silent failure the field replaces.
    """
    result = run_in(ocx, cwd, "--format", "json", "shell", "state", env_extra=env_extra)
    assert result.returncode == EXIT_SUCCESS, (
        f"`ocx shell state` must report the launcher directory; "
        f"rc={result.returncode}\n{result.stderr}"
    )
    payload = json.loads(result.stdout)
    assert "toolchain_bin" in payload, (
        f"RUL-51 — `toolchain_bin` is present whenever `toolchain_tree` is; "
        f"got keys {sorted(payload)}"
    )
    return Path(payload["toolchain_bin"])


def render_stamp_path(ocx: OcxRunner, home: Path, version: int = 2) -> Path | None:
    """The render stamp describing ``home``, or ``None`` when none was written.

    ``version`` 2 is the file the new ``ocx`` writes (``render_marker.json``),
    1 the one an older ``ocx`` writes (``render_stamp.json``). Both tiers are
    searched, because the path differs by scope: a project's stamp lives at
    ``$OCX_HOME/state/projects/<key>/<file>`` and the global tree's at
    ``$OCX_HOME/state/<file>``. The match is on the stamp's own recorded
    ``toolchain_tree`` (``home`` in a v1 stamp), never on a key the test re-derives.
    """
    file = RENDER_MARKER if version == 2 else STAMP_V1
    state = Path(ocx.env["OCX_HOME"]) / "state"
    if not state.exists():
        return None
    candidates = [state / file, *sorted(state.rglob(file))]
    for candidate in candidates:
        if not candidate.exists():
            continue
        try:
            payload = json.loads(candidate.read_text(encoding="utf-8"))
        except json.JSONDecodeError:
            continue
        if payload.get("toolchain_tree" if version == 2 else "home") == str(home):
            return candidate
    return None


def read_render_stamp(ocx: OcxRunner, home: Path, version: int = 2) -> dict | None:
    """The parsed render stamp for ``home`` (see :func:`render_stamp_path`), or ``None``."""
    path = render_stamp_path(ocx, home, version)
    return json.loads(path.read_text(encoding="utf-8")) if path else None


def write_toolchain_dir_config(ocx: OcxRunner, value: str | Path) -> Path:
    """Declare ``toolchain_dir = <value>`` in the home-tier ``config.toml``.

    The tier a refusal names is ``config.toml `toolchain_dir```; the environment
    tier is reached instead by passing ``OCX_TOOLCHAIN_DIR`` through
    ``env_extra``.
    """
    path = Path(ocx.env["OCX_HOME"]) / "config.toml"
    text = value.as_posix() if isinstance(value, Path) else str(value)
    path.write_text(f'toolchain_dir = "{text}"\n', encoding="utf-8")
    return path


# ---------------------------------------------------------------------------
# Observing the tree
# ---------------------------------------------------------------------------


def sha256_of(path: Path) -> str:
    """Hex sha256 of a file's bytes — the digest the stamp's ``content_hash``
    carries for each ``bin/`` entry."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def snapshot_tree(root: Path) -> dict[str, tuple[str, str]]:
    """A recursive **byte-identity** snapshot: path → ``(kind, identity)``.

    ``kind`` is ``file``/``symlink``/``dir``; ``identity`` is the sha256 of a
    file's bytes, a symlink's raw target, or ``""`` for a directory. An absent
    root snapshots as ``{}`` — the state a render that wrote nothing leaves.

    ``lstat``-shaped throughout: a snapshot must record the link itself, never
    what it currently points at, because a repoint is a write. mtime and inode
    are deliberately **absent** — C-047's claim is byte-identity, and folding in
    a timestamp would make an untouched tree compare unequal for the exact
    reason C-003 refuses to stamp mtime.
    """
    out: dict[str, tuple[str, str]] = {}
    if not root.exists() and not is_link(root):
        return out
    for path in _walk(root):
        key = path.relative_to(root).as_posix()
        if is_link(path):
            out[key] = ("symlink", read_link(path))
        elif path.is_dir():
            out[key] = ("dir", "")
        else:
            out[key] = ("file", sha256_of(path))
    return out


def _walk(root: Path) -> Iterator[Path]:
    """Every path under ``root``, a link listed but never entered -- Windows's
    ``rglob`` walks into a junction, so a tree's snapshot would otherwise
    include (and lose, when a package is cleaned) what its links point at."""
    for path in sorted(root.iterdir()):
        yield path
        if path.is_dir() and not is_link(path):
            yield from _walk(path)


def bin_entries(home: Path, shell: str | None = None) -> list[str]:
    """The on-disk entry names under :func:`shell_bin` — the set
    :external+ocx:``RenderStamp::names`` claims to mirror.

    The **physical** directory, deliberately: reading through ``active`` would
    make "the render wrote these names" and "``active`` currently points at a
    tree holding these names" the same observation, and the second is true of a
    stale tree a repoint aimed at. :func:`path_facing_bin` is the other
    spelling, for the rows whose subject *is* the indirection.
    """
    directory = shell_bin(home, shell)
    return sorted(p.name for p in directory.iterdir()) if directory.is_dir() else []


def link_entries(home: Path) -> dict[str, str]:
    """Every ``links/<group>/<entry>`` link in ``home``, as
    ``"group/entry" → target``.

    Keys stay ``"<group>/<entry>"`` with no ``links/`` prefix — that is the
    shape the render stamp's ``link_fingerprint`` uses, and re-spelling it here
    would make a stamp assertion compare two things this helper wrote.

    Only ``links/`` is walked. The tree's other depth-1 names hold no entry
    links, and folding them in would let an assertion about one namespace be
    satisfied by another.
    """
    out: dict[str, str] = {}
    root = links_root(home)
    if not root.is_dir():
        return out
    for group in sorted(root.iterdir()):
        if not group.is_dir() or is_link(group):
            continue
        for entry in sorted(group.iterdir()):
            if is_link(entry):
                out[f"{group.name}/{entry.name}"] = read_link(entry)
    return out


def back_reference_entries(ocx: OcxRunner) -> list[str]:
    """Every install back-reference under ``$OCX_HOME/packages/**/refs/symlinks/``.

    C-052 forbids one for any toolchain link: a `<group>/<entry>` link is
    written with ``symlink::replace_atomic``, never through ``ReferenceManager``,
    because a back-reference would pin every rendered package forever. Returned
    as store-relative strings so a failure names *which* reference exists.
    """
    packages = Path(ocx.env["OCX_HOME"]) / "packages"
    if not packages.is_dir():
        return []
    return sorted(
        str(entry.relative_to(packages))
        for refs in rglob_no_links(packages, "refs/symlinks")
        if refs.is_dir()
        for entry in refs.iterdir()
    )


# ---------------------------------------------------------------------------
# Building a project
# ---------------------------------------------------------------------------


def _unique_label(label: str | None) -> str:
    """``<label>`` as a readable prefix on a fresh UUID — unique *per call*.

    Every name these builders mint reaches the shared registry: repositories
    ``t_<label>_tcpkg`` / ``t_<label>_tcgrp`` / ``t_<label>_branch``, all pushed
    at tag ``1.0.0``. A caller's label identifies the *row's intent*, so a
    parametrized test passes one constant label for all of its rows — and
    ``pytest -n auto`` runs those rows on different workers at the same time,
    pushing different bundle bytes to one ``repository:tag``. The loser reads
    back a manifest the winner has already replaced and fails in fixture setup
    with ``manifest not found`` (exit 79), a different row each run.

    Uniqueness therefore cannot be the caller's to remember: it is minted here,
    where every name is built. The label survives in the spelling so a failure
    still names which row wrote the tree.
    """
    return f"{label}{uuid4().hex[:8]}" if label else uuid4().hex[:8]


@dataclasses.dataclass(frozen=True)
class ToolchainProject:
    """A pulled project, and the three disjoint spellings of each of its tools.

    ``key`` is what ``<group>/<entry>`` is named after; ``binary`` is what
    ``bin/<name>`` is named after; ``package.repo`` is neither. Keeping the
    three apart is what makes an assertion about one of them discriminating —
    see the module docstring.
    """

    directory: Path
    home: Path
    group: str

    default_key: str
    default_binary: str
    default_package: PackageInfo

    group_key: str
    group_binary: str
    group_package: PackageInfo

    @property
    def default_link(self) -> Path:
        """``<home>/links/default/<[tools] key>`` — the default group's link."""
        return entry_link(self.home, DEFAULT_GROUP, self.default_key)

    @property
    def group_link(self) -> Path:
        """``<home>/links/<group>/<key>`` — the named group's link."""
        return entry_link(self.home, self.group, self.group_key)

    @property
    def default_trampoline(self) -> Path:
        """``<home>/shells/<active shell>/bin/<binary name>`` — keyed on the exposed
        name, never the ``[tools]`` key, and named by the **physical**
        spelling, not through ``active``. ``<name>.exe`` on Windows."""
        return shell_bin(self.home) / trampoline_name(self.default_binary)

    def config_body(
        self, *, pinned: bool | None = None, group: str | None = None
    ) -> str:
        """The project's ``ocx.toml`` text, optionally with a different group
        name (for the rename rows) or a ``pinned`` declaration."""
        header = "" if pinned is None else f"pinned = {str(pinned).lower()}\n\n"
        selected = group or self.group
        return (
            f"{header}[tools]\n"
            f'{self.default_key} = "{self.default_package.fq}"\n\n'
            f"[group.{selected}.tools]\n"
            f'{self.group_key} = "{self.group_package.fq}"\n'
        )


def locked_project(
    ocx: OcxRunner,
    tmp_path: Path,
    *,
    group: str = "ci",
    directory: Path | None = None,
    pull: bool = True,
    label: str | None = None,
    env_extra: dict[str, str] | None = None,
) -> ToolchainProject:
    """A locked (and by default pulled) project with one default-group tool and
    one tool in ``[group.<group>]``.

    The two tools exist together because most rows need a *second real digest
    root* to point a poisoned link at — a dangling target is a different arm of
    C-067 and would not discriminate the same mutation.

    Every namespace gets its own spelling: repository ``t_<label>_tcpkg``,
    ``[tools]`` key ``tckey<label>``, binary ``tcbin<label>``. Do not collapse
    them.

    ``label`` is a *readable prefix*, never the whole name — see
    :func:`_unique_label`.

    ``env_extra`` reaches ``ocx lock`` and ``ocx pull`` — pass it whenever the
    caller has configured a tier (``OCX_MANAGED_CONFIG``, ``OCX_TOOLCHAIN_DIR``)
    that must already be in effect while the first tree renders, or the project
    renders once at the un-relocated home first.
    """
    label = _unique_label(label)
    default_package = make_package(
        ocx,
        f"t_{label}_tcpkg",
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[f"tcbin{label}"],
    )
    group_package = make_package(
        ocx,
        f"t_{label}_tcgrp",
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[f"grpbin{label}"],
    )

    project_dir = directory or (tmp_path / f"proj-{label}")
    project_dir.mkdir(parents=True, exist_ok=True)

    project = ToolchainProject(
        directory=project_dir,
        home=toolchain_home(project_dir),
        group=group,
        default_key=f"tckey{label}",
        default_binary=f"tcbin{label}",
        default_package=default_package,
        group_key=f"grpkey{label}",
        group_binary=f"grpbin{label}",
        group_package=group_package,
    )
    write_ocx_toml(project_dir, project.config_body())

    lock = run_in(ocx, project_dir, "lock", env_extra=env_extra)
    assert lock.returncode == EXIT_SUCCESS, f"ocx lock failed:\n{lock.stderr}"
    if pull:
        pulled = run_in(ocx, project_dir, "pull", "-g", "all", env_extra=env_extra)
        assert pulled.returncode == EXIT_SUCCESS, f"ocx pull failed:\n{pulled.stderr}"
    return project


def assert_key_and_binary_namespaces_stay_disjoint(project: ToolchainProject) -> None:
    """The identity-not-spelling negative, asserted rather than assumed.

    ``bin/`` is keyed on exposed **binary names** and ``<group>/`` on
    ``[tools]`` **keys**. A renderer that confused the two would still produce a
    plausible-looking tree, and every "``bin/<X>`` exists" assertion in the suite
    would pass against the wrong namespace. This states the negative once, so
    every consumer inherits it.
    """
    names = bin_entries(project.home)
    links = link_entries(project.home)

    # Both helpers answer empty on a missing tree, so without these two lines
    # the whole negative is satisfied by a home that was never rendered — and
    # every consumer inherits that, which is the opposite of what the docstring
    # promises.
    assert names, (
        f"the negative is vacuous on an unrendered tree: no launchers under "
        f"{project.home}"
    )
    assert links, (
        f"the negative is vacuous on an unrendered tree: no links under {project.home}"
    )

    for key in (project.default_key, project.group_key):
        assert key not in names, (
            f"a `[tools]` key must never appear as a `bin/` entry; {key!r} did, "
            f"in {names}"
        )
    for binary in (project.default_binary, project.group_binary):
        assert not any(entry.endswith(f"/{binary}") for entry in links), (
            f"an exposed binary name must never appear as a `<group>/<entry>` "
            f"link; {binary!r} did, in {sorted(links)}"
        )


# ---------------------------------------------------------------------------
# The two-branch checkout (branch-switch staleness rows)
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class TwoBranchCheckout:
    """One test's private clone of a two-branch repository.

    The two branches differ in **three** independent ways, because a checkout
    that swaps ``ocx.toml`` and ``ocx.lock`` can change any of them and S-001
    asks that the rendered tree match the new lock *exactly*:

    ===================== ================================ ============================
    what differs          ``main``                         ``other``
    ===================== ================================ ============================
    a shared tool's digest ``key`` → ``package_main``       ``key`` → ``package_other``
    the default tool set   ``+ main_only_key``              ``+ other_only_key``
    the group set          ``[group.<main_group>]``         ``[group.<other_group>]``
    ===================== ================================ ============================

    The shared ``key`` is what makes a branch switch *stale* rather than merely
    different (S-006): same key, same exposed binary, two digests. The other two
    axes are what make a departed tool's trampoline and a departed group's
    directory observable at all — with only the shared key, both sets are
    identical on both branches and every prune assertion is vacuous.

    The two group tools point at ``package_main``/``package_other`` rather than
    at packages of their own: a group entry is a link and never a trampoline
    (C-045), so no exposed-binary collision is possible and two more registry
    pushes per call would buy nothing.
    """

    directory: Path
    home: Path

    key: str
    binary: str
    package_main: PackageInfo
    package_other: PackageInfo

    main_only_key: str
    main_only_binary: str
    main_only_package: PackageInfo

    other_only_key: str
    other_only_binary: str
    other_only_package: PackageInfo

    main_group: str
    main_group_key: str
    other_group: str
    other_group_key: str

    main_branch: str = "main"
    other_branch: str = "other"

    @property
    def link(self) -> Path:
        """``<home>/links/default/<key>`` — the link a branch switch makes
        stale."""
        return entry_link(self.home, DEFAULT_GROUP, self.key)

    @property
    def main_only_link(self) -> Path:
        """The default-group link that exists on ``main`` and nowhere else."""
        return entry_link(self.home, DEFAULT_GROUP, self.main_only_key)

    @property
    def other_only_link(self) -> Path:
        """The default-group link that exists on ``other`` and nowhere else."""
        return entry_link(self.home, DEFAULT_GROUP, self.other_only_key)

    @property
    def main_group_dir(self) -> Path:
        """``<home>/links/<main_group>`` — the group directory ``other`` does
        not declare."""
        return links_group(self.home, self.main_group)

    @property
    def other_group_dir(self) -> Path:
        """``<home>/links/<other_group>`` — the group directory ``main`` does
        not declare."""
        return links_group(self.home, self.other_group)

    def main_group_link_present(self) -> bool:
        """Whether ``main``'s group link is still on disk, as a **link**.

        ``exists()`` would follow it and answer about the digest root instead —
        and the digest root outlives the link, so that spelling is true in both
        states this predicate exists to tell apart.
        """
        return is_link(self.main_group_dir / self.main_group_key)

    def expected_links(self, branch: str) -> set[str]:
        """The ``"group/entry"`` keys ``branch``'s ``ocx.lock`` declares.

        Derived from what this fixture *wrote into* ``ocx.toml``, never from the
        tree — an expectation read back off the tree would be satisfied by any
        tree at all.
        """
        if branch == self.main_branch:
            return {
                f"{DEFAULT_GROUP}/{self.key}",
                f"{DEFAULT_GROUP}/{self.main_only_key}",
                f"{self.main_group}/{self.main_group_key}",
            }
        return {
            f"{DEFAULT_GROUP}/{self.key}",
            f"{DEFAULT_GROUP}/{self.other_only_key}",
            f"{self.other_group}/{self.other_group_key}",
        }

    def expected_bin(self, branch: str) -> list[str]:
        """The ``bin/`` entries ``branch`` puts in the trampoline directory.

        Default group only (C-045), so the group tool contributes nothing here —
        which is itself part of what the sync test pins.
        """
        only = (
            self.main_only_binary
            if branch == self.main_branch
            else self.other_only_binary
        )
        return sorted(f for name in (self.binary, only) for f in trampoline_files(name))


def two_branch_checkout(
    ocx: OcxRunner, tmp_path: Path, *, label: str | None = None
) -> TwoBranchCheckout:
    """Build a bare repository with two branches and hand back a fresh clone.

    **A bare repository plus a per-call clone, never a shared working tree.**
    ``task test:parallel`` runs ``pytest -n auto``; two workers driving different
    staleness rows against one checkout would ``git checkout`` opposite branches
    under each other. Both the bare repository and the clone live under the
    calling test's own ``tmp_path``.
    """
    label = _unique_label(label)
    key = f"brkey{label}"
    package_main = make_package(
        ocx,
        f"t_{label}_branch",
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[f"brbin{label}"],
    )
    package_other = make_package(
        ocx,
        f"t_{label}_branch",
        "2.0.0",
        tmp_path,
        cascade=False,
        bins=[f"brbin{label}"],
    )
    # One repository at two tags, not two repositories — and that is a
    # consent constraint, not an economy. `[shell.consent]` clause 1 grants a
    # stamped project only while its lock's source set stays a subset of the
    # stamped one, and a source is `<registry>/<first path segment>`
    # (`project/consent.rs`, `source_of`). Two repositories would make the
    # branch-only tool a *new source* on the far side of every checkout, so
    # the switch would answer with the consent refusal and no staleness row
    # would ever reach the question it is about. The tool set still differs
    # across the branches — different `[tools]` key, different exposed binary,
    # different digest — which is what S-001 asks of this fixture.
    main_only_package = make_package(
        ocx,
        f"t_{label}_only",
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[f"mobin{label}"],
    )
    other_only_package = make_package(
        ocx,
        f"t_{label}_only",
        "2.0.0",
        tmp_path,
        cascade=False,
        bins=[f"oobin{label}"],
    )

    checkout = TwoBranchCheckout(
        directory=tmp_path / f"checkout-{label}",
        home=toolchain_home(tmp_path / f"checkout-{label}"),
        key=key,
        binary=f"brbin{label}",
        package_main=package_main,
        package_other=package_other,
        main_only_key=f"mokey{label}",
        main_only_binary=f"mobin{label}",
        main_only_package=main_only_package,
        other_only_key=f"ookey{label}",
        other_only_binary=f"oobin{label}",
        other_only_package=other_only_package,
        main_group=f"mgrp{label}",
        main_group_key=f"mgkey{label}",
        other_group=f"ogrp{label}",
        other_group_key=f"ogkey{label}",
    )

    def body(
        shared: PackageInfo,
        only_key: str,
        only: PackageInfo,
        group: str,
        group_key: str,
    ) -> str:
        return (
            f"[tools]\n"
            f'{key} = "{shared.fq}"\n'
            f'{only_key} = "{only.fq}"\n\n'
            f"[group.{group}.tools]\n"
            f'{group_key} = "{shared.fq}"\n'
        )

    seed = tmp_path / f"seed-{label}"
    seed.mkdir()
    _git_ok(seed, "init", "-q", "-b", "main")
    branches = (
        (
            None,
            body(
                package_main,
                checkout.main_only_key,
                main_only_package,
                checkout.main_group,
                checkout.main_group_key,
            ),
            package_main.tag,
        ),
        (
            "other",
            body(
                package_other,
                checkout.other_only_key,
                other_only_package,
                checkout.other_group,
                checkout.other_group_key,
            ),
            package_other.tag,
        ),
    )
    for branch, config, tag in branches:
        if branch:
            _git_ok(seed, "checkout", "-q", "-b", branch)
        write_ocx_toml(seed, config)
        lock = run_in(ocx, seed, "lock")
        assert lock.returncode == EXIT_SUCCESS, (
            f"seeding `ocx lock` failed:\n{lock.stderr}"
        )
        _git_ok(seed, "add", "-A")
        _git_ok(seed, "commit", "-qm", f"lock {tag}")
    _git_ok(seed, "checkout", "-q", "main")

    bare = tmp_path / f"origin-{label}.git"
    _git_ok(tmp_path, "clone", "-q", "--bare", str(seed), str(bare))
    _git_ok(tmp_path, "clone", "-q", str(bare), str(checkout.directory))

    return checkout
