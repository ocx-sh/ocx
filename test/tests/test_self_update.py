# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx self update` and `ocx self update --check`.

These tests exercise both the `ocx --format json version` contract that
`query_installed_version` depends on, and the end-to-end self-update install
path via the private `__OCX_TESTING_SELF_IMAGE` test-only seam (URI-1).

The seam is gated behind the `__testing` Cargo feature in `ocx_lib` and
`ocx_cli`. The test binary is built with that feature enabled (see
`test/taskfile.yml::build`). The seam carries a runtime loopback-only
assertion so even with the feature compiled in, only `localhost` /
`127.0.0.1` / `[::1]` registries are accepted.

In release builds the seam is compile-gated out entirely — the code path is
not present in shipped binaries.
"""

from __future__ import annotations

import hashlib
import json
import shlex
import subprocess
import sys
from pathlib import Path
from typing import Literal

import pytest

from src import (
    OcxRunner,
    assert_not_exists,
    assert_symlink_exists,
    current_platform,
    make_package,
    registry_dir,
)
from src.conformance import GOLDEN, observe
from src.registry import fetch_platform_manifest_digest
from src.toolchain_fixtures import (
    STAMP_V1,
    active_shell,
    generated_shells,
    read_render_stamp,
    render_stamp_path,
    run_previous_in,
)

pytestmark = pytest.mark.command("version", "status")

pytestmark = [pytestmark, pytest.mark.requires_testing_build]

# ---------------------------------------------------------------------------
# `ocx version` JSON contract
# ---------------------------------------------------------------------------


def test_version_json_format(ocx: OcxRunner) -> None:
    """``ocx --format json version`` must return valid JSON with a ``version``
    field whose value matches the plain ``ocx version`` output.

    This is the contract that `query_installed_version` in
    `crates/ocx_package_manager/src/tasks/update_check.rs` relies on when
    it invokes the installed binary to determine the running version.
    """
    # JSON form via OcxRunner.json (prepends --format json).
    json_result = ocx.json("version")

    assert "version" in json_result, (
        f"`ocx --format json version` must return an object with a 'version' key; got: {json_result!r}"
    )
    version_from_json = json_result["version"]
    assert isinstance(version_from_json, str), (
        f"version field must be a string; got: {type(version_from_json).__name__!r}"
    )
    assert version_from_json, "version field must not be empty"

    # Plain form — strip trailing whitespace so the comparison is exact.
    plain_result = ocx.plain("version")
    version_from_plain = plain_result.stdout.strip()

    assert version_from_json == version_from_plain, (
        f"`ocx --format json version` and `ocx version` must report the same version string; "
        f"json={version_from_json!r}, plain={version_from_plain!r}"
    )

    # GAP-4: `ocx version` plain output is a single-line bare semver string.
    # Scripts and piped consumers (`VERSION=$(ocx version)`) rely on this; a
    # multi-line plain output would silently break those consumers.
    plain_lines = [line for line in plain_result.stdout.splitlines() if line.strip()]
    assert len(plain_lines) == 1, (
        f"`ocx version` plain output must be exactly one line (script-consumer contract); "
        f"got {len(plain_lines)} lines: {plain_result.stdout!r}"
    )


def test_version_json_shape(ocx: OcxRunner) -> None:
    """``ocx --format json version`` must always carry a parseable
    ``version`` field whose value is a non-empty semver-shaped string.

    Pins the wire-format invariant the subprocess consumer
    (`query_installed_version`, in
    `crates/ocx_package_manager/src/tasks/update_check.rs`) relies
    on: it parses ``.get("version")`` and feeds the value to
    ``semver::Version::parse``. Any additional top-level keys
    (``cargo_pkg_version``, ``channel``, ``commit``, ``build``, ``ci``)
    are additive build provenance that this test deliberately tolerates
    — they appear in dev-deploy / CI builds but never in local
    ``cargo build`` runs without git.
    """
    json_result = ocx.json("version")

    assert "version" in json_result, (
        f"JSON version output must always contain a 'version' key; got keys: {set(json_result.keys())!r}"
    )
    version = json_result["version"]
    assert isinstance(version, str) and version, (
        f"'version' must be a non-empty string; got: {version!r}"
    )
    # Enriched fields, when present, must keep their declared shape — a
    # regression that emits a string where an object is expected would
    # break downstream bug-report tooling.
    for nested_key in ("commit", "build", "ci"):
        if nested_key in json_result:
            assert isinstance(json_result[nested_key], dict), (
                f"'{nested_key}' must be a JSON object when present; got: {type(json_result[nested_key]).__name__}"
            )


def test_version_json_under_env_clear(ocx: OcxRunner) -> None:
    """``ocx --format json version`` must succeed and emit a populated
    ``version`` field when the process environment is fully cleared.

    Simulates the exact subprocess invocation shape used by
    ``query_installed_version`` in
    ``crates/ocx_package_manager/src/tasks/update_check.rs``,
    which calls ``Command::env_clear()`` before spawning the binary.
    The provenance fields (``commit``, ``build``, ``ci``) are baked at
    compile time via ``option_env!()`` (see
    ``crates/ocx_cli/src/app/build_info.rs:14-22``); this test pins the
    hermetic-subprocess invariant so a future regression that reads
    ``std::env`` at runtime breaks visibly.

    A minimal ``HOME`` is injected because some TLS backends on Linux
    probe ``$HOME/.netrc`` or the system certificate store via a path
    that may ultimately need a writable home; ``version`` itself is
    purely in-process but the binary init path on some platforms queries
    HOME for config-dir resolution before the command dispatch occurs.
    The HOME value points at a non-existent directory so no host
    configuration leaks in.
    """
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "version"],
        capture_output=True,
        text=True,
        env={"HOME": "/nonexistent"}, check=False,
    )
    assert result.returncode == 0, (
        f"`ocx --format json version` must succeed under env_clear(); "
        f"rc={result.returncode}, stderr={result.stderr!r}"
    )
    try:
        payload = json.loads(result.stdout)
    except json.JSONDecodeError as exc:
        raise AssertionError(
            f"`ocx --format json version` must emit valid JSON under env_clear(); "
            f"stdout={result.stdout!r}"
        ) from exc
    assert isinstance(payload.get("version"), str) and payload["version"], (
        f"version field must be a non-empty string under env_clear(); "
        f"got: {payload!r}"
    )


def test_version_json_reports_placeholder_provenance(ocx: OcxRunner) -> None:
    """C-003: the test binary reports the exact placeholder provenance, and the
    version report carries exactly the known keys.

    The exact key set is the point: a new key that the test build populates
    reds here until this expected set names it. `Provenance` omits an
    unpopulated key, so this case cannot see one the test build leaves empty;
    the early return in `build.rs` is what keeps real git/CI values out.
    `build.profile`, `build.target_triple` and `build.rustc` stay real — they are
    toolchain-derived and do not vary per commit.
    """
    # The fixed provenance `crates/ocx_cli/build.rs` bakes into every
    # `--features ocx/__testing` build (ADR C-PROV, plan C-002/C-003).
    zero_sha = "0" * 40
    epoch = "1970-01-01T00:00:00Z"
    placeholder_commit = {
        "sha": zero_sha,
        "short": zero_sha[:8],
        "describe": "placeholder-g00000000",
        "branch": "placeholder",
        "dirty": True,
        "committed_at": epoch,
    }
    placeholder_ci = {
        "provider": "github-actions",
        "run_url": "https://ci.invalid/placeholder/placeholder/actions/runs/0",
        "workflow": "placeholder",
        "ref": "refs/heads/placeholder",
        "sha": zero_sha,
    }

    payload = ocx.json("version")

    assert set(payload) == {"schema_version", "version", "channel", "commit", "build", "ci", "contract"}, (
        f"version report key set changed: {sorted(payload)!r}"
    )
    assert payload["channel"] == "test", f"channel: {payload['channel']!r}"
    assert payload["commit"] == placeholder_commit, f"commit: {payload['commit']!r}"
    assert payload["ci"] == placeholder_ci, f"ci: {payload['ci']!r}"
    assert set(payload["build"]) == {"built_at", "profile", "target_triple", "rustc"}, (
        f"build key set changed: {sorted(payload['build'])!r}"
    )
    assert payload["build"]["built_at"] == epoch, f"build: {payload['build']!r}"


def _golden(name: str) -> dict:
    return json.loads((GOLDEN / f"{name}.json").read_text(encoding="utf-8"))


def _command_versions(command: dict, out: dict[str, int]) -> dict[str, int]:
    """Every command that declares an output mode, i.e. every command with a contract entry."""
    if command["output"]:
        out[" ".join(command["path"])] = command["version"]
    for child in command.get("commands", []):
        _command_versions(child, out)
    return out


def test_version_json_reports_the_contract_versions(ocx: OcxRunner) -> None:
    """`contract` carries every gated document's version, so a caller can refuse a
    mismatched command before running it: the error document's version, each
    command's version from the grammar, and each report root's pinned
    `schema_version` — read here from the committed goldens, not from ocx.
    """
    reports = _golden("reports")
    expected_reports = {}
    for name, entry in reports["reports"].items():
        wrapper = reports["$defs"][entry["$ref"].removeprefix("#/$defs/")]
        expected_reports[name] = wrapper["properties"]["schema_version"]["const"]
    expected_commands = _command_versions(_golden("cli")["root"], {})
    # The error document's version is its `$id` major.
    expected_errors = int(_golden("errors")["$id"].rsplit("/v", 1)[1].removesuffix(".json"))
    assert len(expected_reports) >= 50 and len(expected_commands) >= 50, (
        f"the goldens read as {len(expected_reports)} roots and {len(expected_commands)} commands"
    )

    payload = ocx.json("version")

    assert next(iter(payload)) == "schema_version", f"first key: {next(iter(payload))!r}"
    assert payload["schema_version"] == expected_reports["VersionData"]
    contract = payload["contract"]
    assert contract["errors"] == expected_errors
    assert contract["commands"] == expected_commands
    assert contract["reports"] == expected_reports


def _assert_error_document(result: subprocess.CompletedProcess[str], exit_code: int, kind: str, detail: str) -> None:
    """A self update that could not run fails with the code of its cause and one error document, never a report."""
    assert result.returncode == exit_code, (
        f"expected exit {exit_code}; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    document = json.loads(result.stdout)
    assert "status" not in document and "skipped_reason" not in document, f"a report, not an error: {document!r}"
    assert document["command"] == "self update" and document["exit_code"] == exit_code, document
    assert document["error"]["kind"] == kind, document
    assert document["error"]["detail"] == detail, document


@pytest.mark.parametrize("check_flag", [["--check"], []], ids=["check", "update"])
def test_offline_self_update_fails_with_the_offline_refusal(ocx: OcxRunner, check_flag: list[str]) -> None:
    """Offline blocks the registry probe by policy: exit 81 and an error document, not a status report."""
    result = ocx.run("--offline", "self", "update", *check_flag, check=False)

    _assert_error_document(result, 81, "permission_denied", "offline_mode")


@pytest.mark.parametrize("check_flag", [["--check"], []], ids=["check", "update"])
def test_self_update_without_a_repository_fails_not_found(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str, check_flag: list[str]
) -> None:
    """A registry that holds no such repository is exit 79 through the registry error, for a check and an update alike."""
    result = _run_self_update_via_seam(ocx, unique_repo, home=tmp_path / "home", check=bool(check_flag))

    _assert_error_document(result, 79, "not_found", "repository_not_found")


@pytest.mark.parametrize("check_flag", [["--check"], []], ids=["check", "update"])
def test_self_update_without_a_release_tag_fails_not_found(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str, check_flag: list[str]
) -> None:
    """A repository whose tags are no release version is exit 79 with its own detail."""
    make_package(ocx, unique_repo, "nightly", tmp_path / "pkg", cascade=False)

    result = _run_self_update_via_seam(ocx, unique_repo, home=tmp_path / "home", check=bool(check_flag))

    _assert_error_document(result, 79, "not_found", "self_update_no_release")


# ---------------------------------------------------------------------------
# URI-1 — end-to-end self-update through the `__OCX_TESTING_SELF_IMAGE` seam: two stand-in "ocx"
# versions on the loopback registry, the older one pre-installed. `ocx self update` pulls without
# selecting and re-executes the new binary as `ocx self setup <tag>@<digest> --handoff`; the 0.0.2
# stand-in records what it was handed (`_stand_in_ocx`), and only that receipt tells the child's
# work from the parent's. POSIX only: the stand-in is a shell script.
# ---------------------------------------------------------------------------


# URI-1 is POSIX-only because the stand-in `ocx` package is a shell script.
# The seam itself is cross-platform; only the test harness is sh-bound.
_skip_on_windows = pytest.mark.skipif(
    sys.platform == "win32",
    reason="URI-1 stand-in package uses a POSIX shell script; Windows not covered here.",
)


# The five per-shell env shims `ocx self setup` writes into $OCX_HOME (mirrors
# `_ENV_SHIMS` in test_self_setup.py).
_ENV_SHIMS = ("env.sh", "env.fish", "env.ps1", "env.nu", "env.elv")

# Where each platform keeps its session-PATH store, spelled the way
# `ocx_setup::session_path::stores_for` spells it: the environment
# variable to root the path at, and the path relative to it.
#
# Presence of this file after an update is evidence *about the hand-off*. Only
# a full `setup::run` reaches phase 3.5 and writes it, and the code this WP
# replaced ran a two-phase subset (shims + profile heal) out of the OLD binary
# that had never heard of the session-PATH stores — which is exactly why a
# machine updated 0.6.0 -> 0.6.1 came out the other side with none.
_SESSION_PATH_STORES = {
    "linux": ("XDG_CONFIG_HOME", Path("environment.d") / "ocx.conf"),
    "darwin": ("HOME", Path("Library") / "LaunchAgents" / "sh.ocx.path.plist"),
}

# What the "refuse" stand-in exits with. Any non-zero value that is not one ocx
# assigns a meaning to: the point is that the parent reports it verbatim rather
# than recognising it.
_HANDOFF_REFUSAL_CODE = 70

# The POSIX fence body `ocx self setup` manages, byte-for-byte identical to
# `ocx_setup::POSIX_BODY`. Restated here rather than imported from
# test_self_setup.py: a test module that seeds a fence has to know what a real
# one looks like, and a cross-module import would make one suite's fixture a
# dependency of the other's.
_FENCE_BODY = (
    'if [ -f "${OCX_HOME:-$HOME/.ocx}/env.sh" ]; then\n'
    '    . "${OCX_HOME:-$HOME/.ocx}/env.sh"\n'
    "fi"
)

# The second line of `ocx_setup::shims::ENV_SH`. Enough to tell ocx's own
# shim body apart from whatever a drift test seeded, and short enough that a
# reformat of the shim does not silently stop matching.
_CANONICAL_SHIM_HEADER = "# Managed by ocx installer - do not edit."

# The parent's `HandoffAdvisory::Reload` wording, verbatim from
# `self_group/update.rs::emit_advisory`. Reachable ONLY from
# `Installed { handoff: None }` — every other outcome has its own wording — so
# it is the one stderr string that discriminates a completed hand-off. Never
# assert a bare "ocx self setup" instead: three different advisories say that.
_RELOAD_ADVISORY = "shell integration refreshed"


def _canonical_hash(body: str) -> str:
    """Mirror ``ocx_setup::rc_block::canonical_hash``.

    The opener marker is the low 4 bytes of the SHA-256 of the block body, hex
    encoded, after normalizing line endings to LF and stripping one trailing
    newline. Reproducing it is what lets a test seed a fence whose marker
    *matches* its body — the state machine then reads the extra line inside the
    fence as a user edit (dirty) rather than as drift (heal).
    """
    unix = body.replace("\r\n", "\n").replace("\r", "\n").removesuffix("\n")
    return hashlib.sha256(unix.encode()).digest()[:4].hex()


def _session_path_store(env: dict[str, str]) -> Path | None:
    """This platform's session-PATH store under ``env``, or ``None`` if unmodelled."""
    modelled = _SESSION_PATH_STORES.get(sys.platform)
    if modelled is None:
        return None
    root, relative = modelled
    return Path(env[root]) / relative


def _current_symlink(ocx: OcxRunner, repo: str) -> Path:
    """The ``current`` install symlink for ``repo`` under the runner's OCX_HOME."""
    return Path(ocx.env["OCX_HOME"]) / "symlinks" / registry_dir(ocx.registry) / repo / "current"


def _stand_in_ocx(
    version: str,
    *,
    receipt: Path,
    current: Path,
    delegate_to: Path | None,
) -> str:
    """The ``bin/ocx`` body of a stand-in ocx release.

    Two jobs, and the second is what makes the hand-off observable:

    * ``--format json version`` answers with ``version``, so
      ``query_installed_version`` can read the running version out of the
      installed package.
    * every other invocation is the hand-off ``ocx self update`` spawns
      (``self setup <tag>@<digest> --handoff``). It appends a **receipt** — the
      argv it was handed, and the package ``current`` named at the moment it
      started — and then either re-executes the real ocx binary, so the new
      version's own setup really runs (select included), or refuses.

    The receipt is the surface only the child can write. The parent never runs
    this script, so a receipt existing at all proves the hand-off happened; and
    its ``current=`` line proves the parent had *not* already performed the
    select, which is the half a "the store is there afterwards" assertion
    cannot tell apart.

    The delegated child's stdout is redirected to stderr. `run_handoff` inherits
    standard I/O, so a real child's plain setup table lands on the parent's
    stdout in front of the JSON document ``ocx --format json self update`` is
    asked for. That belongs to the product, not to this fixture — keeping the
    fixture's data stream clean is what lets these tests assert the parent's own
    wire shape at all.
    """
    tail = (
        f'exec {shlex.quote(str(delegate_to))} "$@" 1>&2'
        if delegate_to is not None
        else f"exit {_HANDOFF_REFUSAL_CODE}"
    )
    return (
        "#!/bin/sh\n"
        f"# Stand-in ocx {version} - see `_stand_in_ocx` in test_self_update.py.\n"
        'if [ "$1" = "--format" ] && [ "$2" = "json" ] && [ "$3" = "version" ]; then\n'
        f"""    printf '%s\\n' '{json.dumps({"version": version})}'\n"""
        "    exit 0\n"
        "fi\n"
        "{\n"
        """    printf 'argv=%s\\n' "$*"\n"""
        f"""    printf 'current=%s\\n' "$(cd -P {shlex.quote(str(current))} 2>/dev/null && pwd -P"""
        """ || printf '(absent)')"\n"""
        f"}} >> {shlex.quote(str(receipt))}\n"
        # Kept apart from the two-line receipt: the pin is what the hand-off's environment carried.
        f"""printf '%s\\n' "$OCX_BINARY_PIN" > {shlex.quote(str(receipt) + ".pin")}\n"""
        f"{tail}\n"
    )


def _publish_two_versions(
    ocx: OcxRunner,
    repo: str,
    tmp_path: Path,
    *,
    hand_off: Literal["delegate", "refuse"] = "delegate",
) -> Path:
    """Publish stand-in ``<repo>:0.0.1`` and ``<repo>:0.0.2``, index both, and
    return the path the 0.0.2 stand-in writes its hand-off receipt to.

    ``hand_off`` selects what the 0.0.2 stand-in does when it is handed the
    setup — ``"delegate"`` re-execs the real ocx so the select and every later
    phase happen for real, ``"refuse"`` records the receipt and exits
    :data:`_HANDOFF_REFUSAL_CODE` having selected nothing.

    ``0.0.1`` stays a plain trap script; it is only ever asked for its version.
    """
    receipt = tmp_path / "handoff-receipt.txt"
    make_package(
        ocx, repo, "0.0.1", tmp_path, cascade=False, bins=["ocx"],
        outputs={"ocx": {"--format json version": json.dumps({"version": "0.0.1"})}},
    )
    make_package(
        ocx, repo, "0.0.2", tmp_path, cascade=False, bins=["ocx"],
        bin_scripts={
            "ocx": _stand_in_ocx(
                "0.0.2",
                receipt=receipt,
                current=_current_symlink(ocx, repo),
                delegate_to=ocx.binary if hand_off == "delegate" else None,
            )
        },
    )
    ocx.plain("index", "update", repo)
    return receipt


def _hand_off_receipt(receipt: Path) -> dict[str, str]:
    """Parse the record the hand-off child wrote, naming its absence precisely.

    An absent receipt means the child never started. Every outcome assertion
    downstream would otherwise read that as some other cause — a select that
    did not happen, a store that was not written — so it is called out here.
    """
    assert receipt.is_file(), (
        f"the hand-off child never ran: no receipt at {receipt}. `self update` must "
        "re-execute the newly pulled binary as `ocx self setup <tag>@<digest> --handoff`"
    )
    lines = receipt.read_text().splitlines()
    assert len(lines) == 2, f"expected exactly one two-line hand-off record; got: {lines!r}"
    return dict(line.split("=", 1) for line in lines)


def _run_self_update_via_seam(
    ocx: OcxRunner, repo: str, *extra_flags: str, home: Path, check: bool = False
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx --format json [extra_flags] self update`` with the ``__OCX_TESTING_SELF_IMAGE`` seam.

    ``home`` is keyword-only and mandatory, and must be a directory this test
    owns. The hand-off child runs a real ``ocx self setup``, which auto-detects
    its profile targets under ``$HOME`` (``.profile``, ``.bashrc``,
    ``.zprofile``, ``.zshrc``) — a default would eventually aim a test at the
    developer's own shell profiles.
    """
    home.mkdir(parents=True, exist_ok=True)
    env = dict(ocx.env)
    env["__OCX_TESTING_SELF_IMAGE"] = f"{ocx.registry}/{repo}"
    env["HOME"] = str(home)
    argv = [str(ocx.binary), "--format", "json", *extra_flags, "self", "update", *(["--check"] if check else [])]
    result = subprocess.run(
        argv,
        capture_output=True,
        text=True,
        env=env,
        check=False,
        # `input=None` INHERITS fd 0. Same reason `OcxRunner.run` closes it:
        # a hand-off child reading the developer's terminal from a background
        # process group takes SIGTTIN and suspends the whole run.
        stdin=subprocess.DEVNULL,
    )
    observe(argv[1:], result.stdout, result.returncode)
    return result


def _curate_local_index_to_v1(custom_index: Path) -> None:
    """Drop the ``0.0.2`` tag from the local index so it blesses only ``0.0.1``.

    Diverges the local index from the registry (which still holds both tags) so
    a test can prove whether a code path consults the local index or the
    registry for tag discovery.

    Selects the root document by *shape*, not by position. This used to take
    ``next(custom_index.rglob("*.json"))`` — "the first JSON file under the
    index home" — which is not a defined thing: the home also holds
    ``c/index.json``, and directory iteration order is not a contract. It
    picked a root by luck until the catalog gained its ``format_version``
    envelope, then picked the catalog and died on ``KeyError: 'tags'``. The
    exact-one assertion is the point: a missing root fails loudly here instead
    of curating nothing and leaving the caller to conclude the local index was
    consulted when it never was.
    """
    roots = [
        path
        for path in sorted(custom_index.rglob("*.json"))
        if "tags" in json.loads(path.read_text())
    ]
    assert len(roots) == 1, f"expected exactly one root document under {custom_index}, found {roots}"
    idx_file = roots[0]
    data = json.loads(idx_file.read_text())
    data["tags"].pop("0.0.2", None)
    idx_file.write_text(json.dumps(data))


@_skip_on_windows
def test_self_update_default_mode_queries_registry(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """Default-mode ``ocx self update`` discovers the latest version live from
    the registry, not the (possibly stale) local index.

    Regression for the "self update reads the local index" bug: self update
    exists to reach the freshest upstream release, so its version discovery uses
    ``TagProbe::Remote`` (matching the sibling ``ocx self setup`` bootstrap and
    the background auto-check that recommends running it), *not* the local index
    that a stale ``ocx index update`` snapshot would echo. With the local index
    blessing only ``0.0.1`` while the registry also holds ``0.0.2``, plain
    ``ocx self update`` (no ``--remote``) must find and install ``0.0.2``.

    Before the fix this reported ``up_to_date`` and forced the user onto the
    awkward ``ocx --remote self update``.
    """
    repo = unique_repo
    custom_index = tmp_path / "custom_index"
    custom_index.mkdir()
    ocx.env["OCX_INDEX"] = str(custom_index)

    _publish_two_versions(ocx, repo, tmp_path)  # indexes BOTH tags into custom_index
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    _curate_local_index_to_v1(custom_index)

    result = _run_self_update_via_seam(ocx, repo, home=tmp_path / "home")
    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    payload = json.loads(result.stdout)
    assert payload.get("status") == "installed" and payload.get("to") == "0.0.2", (
        f"default-mode self update must query the registry and install the registry-only 0.0.2, "
        f"not echo the curated local index (only 0.0.1 blessed); got: {payload!r}"
    )


@_skip_on_windows
def test_self_update_remote_flag_is_redundant(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """``ocx --remote self update`` behaves identically to the default: both
    query the registry live.

    Self update queries the registry by default now, so ``--remote`` is a no-op
    for it (still accepted for consistency with every other command). With the
    local index blessing only ``0.0.1`` but the registry holding ``0.0.2``,
    ``--remote`` must install ``0.0.2`` — same outcome as the default-mode test.
    """
    repo = unique_repo
    custom_index = tmp_path / "custom_index"
    custom_index.mkdir()
    ocx.env["OCX_INDEX"] = str(custom_index)

    _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    _curate_local_index_to_v1(custom_index)

    result = _run_self_update_via_seam(ocx, repo, "--remote", home=tmp_path / "home")
    assert result.returncode == 0, (
        f"--remote self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    payload = json.loads(result.stdout)
    assert payload.get("status") == "installed" and payload.get("to") == "0.0.2", (
        f"--remote self update must query the registry and install 0.0.2; got: {payload!r}"
    )


@_skip_on_windows
def test_self_update_refreshes_env_shims(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """After ``self update``, the five ``$OCX_HOME/env.*`` shims exist — written
    by the CHILD, not by the parent.

    The parent enumerates no setup phases any more: ``setup::shims::refresh_shims``
    and the whole Decision 4C post-swap hook are deleted. Phase 2 of the spawned
    ``ocx self setup <tag>@<digest> --handoff`` writes the loaders, using the
    newly pulled version's own copy of their bodies.

    The hand-off receipt is asserted first and on purpose. Without it a green
    here says only "five files exist", which a parent that wrote them itself
    would satisfy just as well — the presence of the files is evidence about
    the machine, the receipt is evidence about *who* put them there.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    ocx_home = Path(ocx.env["OCX_HOME"])
    for shim in _ENV_SHIMS:
        assert not (ocx_home / shim).exists(), f"{shim} must not exist before the update"

    result = _run_self_update_via_seam(ocx, repo, home=tmp_path / "home")
    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert json.loads(result.stdout).get("status") == "installed", (
        f"self update must report status='installed'; got: {result.stdout!r}"
    )

    _hand_off_receipt(receipt)
    for shim in _ENV_SHIMS:
        assert (ocx_home / shim).is_file(), (
            f"the hand-off child's phase 2 must write {shim} after the binary swap"
        )


@_skip_on_windows
def test_self_update_heals_a_drifted_shim_and_hints_at_a_reload(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """A drifted ``env.sh`` is rewritten by the child, and the parent says so once.

    Pre-seed an ``$OCX_HOME/env.sh`` whose bytes differ from the canonical body.
    Phase 2 of the hand-off child is diff-gated, so it must notice the drift and
    rewrite the file with the newly pulled version's own shim.

    Two facts are asserted, and each rules out what the other cannot:

    * the seeded marker is **gone** and the canonical ``Managed by ocx installer``
      header is there instead — the child reached phase 2 and healed the file;
    * stderr carries the parent's ``Reload`` advisory verbatim. That line is
      reachable only from ``Installed { handoff: None }`` (``advisory_for`` in
      ``self_group/update.rs``), so it separates a completed hand-off from every
      failure wording. Non-interactively the advisory routes to ``log::info!``,
      hence the explicit ``--log-level info``.

    This test used to assert the bare substring ``"ocx self setup"`` on stderr.
    Do not put that back: the ``Pulled`` advisory ("the new ocx was downloaded
    but not activated (...); run 'ocx self setup'") and the child's own
    conflicting-ocx warning both contain it, so the assertion passed on a run
    that did the opposite of what this test is named for, and on a host with an
    ambient ``ocx`` on ``PATH`` it passed without any drift at all.
    """
    repo = unique_repo
    _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    ocx_home = Path(ocx.env["OCX_HOME"])
    ocx_home.mkdir(parents=True, exist_ok=True)
    drift_marker = "# stale shim content that will be rewritten"
    (ocx_home / "env.sh").write_text(f"{drift_marker}\n")

    result = _run_self_update_via_seam(
        ocx, repo, "--log-level", "info", home=tmp_path / "home"
    )
    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert json.loads(result.stdout).get("status") == "installed", (
        f"self update must report status='installed'; got: {result.stdout!r}"
    )

    healed = (ocx_home / "env.sh").read_text()
    assert drift_marker not in healed, (
        f"the child's diff-gated phase 2 must rewrite a drifted env.sh; it still reads:\n{healed}"
    )
    assert _CANONICAL_SHIM_HEADER in healed, (
        f"the healed env.sh must carry ocx's own shim body; got:\n{healed}"
    )
    assert _RELOAD_ADVISORY in result.stderr, (
        f"a completed hand-off must emit the Reload advisory ({_RELOAD_ADVISORY!r}) on stderr; "
        f"got:\n{result.stderr}"
    )


@_skip_on_windows
def test_self_update_does_not_touch_user_rc(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """``self update`` never introduces a managed block into a user shell profile.

    ``--handoff`` is passed unconditionally and threads to ``apply_target``'s
    ``heal_only``: the child rewrites a drifted block and migrates a legacy
    footprint, but must never *put a block into a profile that has none*. An
    update is not the moment to start managing someone's shell.

    The profile is seeded at ``$HOME/.profile`` — one of the targets
    ``detect_targets`` actually scans — and carries no ocx footprint, so
    "byte-identical" is the whole of the contract here and nothing about the
    legacy-migration branch is in scope. It used to be written to a path
    outside ``$HOME``, where the child could not have touched it whatever
    ``heal_only`` said, and the assertion held for that reason alone.
    """
    repo = unique_repo
    _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    home = tmp_path / "home"
    home.mkdir(parents=True, exist_ok=True)
    profile = home / ".profile"
    original = "# user content\nexport KEEP=1\n"
    profile.write_text(original)

    result = _run_self_update_via_seam(ocx, repo, home=home)
    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )

    assert profile.read_text() == original, "self update must leave the user RC profile byte-identical"


@_skip_on_windows
def test_self_update_installs_newer_version(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """End-to-end: ``ocx self update`` upgrades by running the NEW binary's own
    setup, and the machine ends up with every surface that setup owns.

    This is the regression the hand-off exists for. Updating 0.6.0 -> 0.6.1
    left machines needing a manual ``ocx self setup``: the swap ran a hardcoded
    two-phase subset of ``setup::run`` **inside the old binary**, so an update
    to version N always applied version N-1's setup contract — and 0.6.1's new
    surface, the session-PATH stores, was one the subset had never heard of.

    Four things are asserted, and the last two are what make the first two
    mean something:

    1. the JSON wire shape (``installed`` / ``0.0.1`` -> ``0.0.2``) and exit 0;
    2. ``current`` names the 0.0.2 package, with no ``candidates/0.0.2``
       (self-update sets ``candidate=false``);
    3. the **hand-off receipt** — a surface only the child can write, so it
       proves the parent re-executed the newly pulled binary rather than
       finishing the job itself; and its ``current=`` line, which records the
       package ``current`` named *at the moment the child started*, still the
       0.0.1 one. That is the half a bare "the store is there" assertion
       cannot see: the select belongs to the child's first phase, and a
       regression to ``select = true`` in the parent leaves every other
       observable in this test unchanged;
    4. the session-PATH store, written only by a full ``setup::run`` — the
       surface whose absence was the original bug report.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)

    # Pre-install 0.0.1 with --select so `current` points at it and
    # `query_installed_version` can read the running version back out.
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    current_symlink = _current_symlink(ocx, repo)
    assert_symlink_exists(current_symlink)
    before = current_symlink.resolve()

    home = tmp_path / "home"
    result = _run_self_update_via_seam(ocx, repo, home=home)

    assert result.returncode == 0, (
        f"`ocx self update` must exit 0 when a newer version is installed; "
        f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )

    try:
        payload = json.loads(result.stdout)
    except json.JSONDecodeError as e:
        raise AssertionError(
            f"`ocx --format json self update` must produce one JSON document on stdout; "
            f"got stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        ) from e
    assert payload.get("status") == "installed", (
        f"status must be 'installed' once `current` names the new package; got: {payload!r}"
    )
    assert payload.get("from") == "0.0.1", (
        f"JSON payload must report from='0.0.1'; got: {payload!r}\n"
        "If this is None, query_installed_version returned None — the 0.0.1 stand-in "
        "`bin/ocx` did not answer `--format json version`."
    )
    assert payload.get("to") == "0.0.2", f"JSON payload must report to='0.0.2'; got: {payload!r}"
    assert "handoff" not in payload, (
        f"a clean hand-off must report no failure detail; got: {payload!r}"
    )

    # `current` now resolves to the 0.0.2 package root (the post-install
    # symlink targets the root, not the content tree).
    resolved = current_symlink.resolve()
    assert resolved != before, (
        f"`current` must move off the 0.0.1 package; it still resolves to {before}"
    )
    probe = subprocess.run(
        [str(resolved / "content" / "bin" / "ocx"), "--format", "json", "version"],
        capture_output=True,
        text=True,
        env={"PATH": "/usr/bin:/bin"}, check=False,
    )
    assert probe.returncode == 0, (
        f"the binary `current` resolves to must run; rc={probe.returncode}, stderr={probe.stderr!r}"
    )
    assert json.loads(probe.stdout).get("version") == "0.0.2", (
        f"`current` must resolve to the 0.0.2 package; its binary reported {probe.stdout!r}"
    )

    # candidate=false: self-update never creates a candidate symlink.
    assert_not_exists(
        Path(ocx.env["OCX_HOME"]) / "symlinks" / registry_dir(ocx.registry) / repo / "candidates" / "0.0.2"
    )

    # The child ran, and it ran BEFORE the select.
    #
    # The digest is the tag's PLATFORM manifest, read back from the registry
    # rather than from anything this update wrote: the hand-off pins the exact
    # artifact the pull staged for this host, not the image index the tag names
    # (which is rewritten on every platform push).
    record = _hand_off_receipt(receipt)
    pinned = fetch_platform_manifest_digest(ocx.registry, repo, "0.0.2", platform=current_platform())
    assert record["argv"].split() == ["self", "setup", f"0.0.2@{pinned}", "--handoff"], (
        "the hand-off must invoke the new binary as `self setup <tag>@<digest> --handoff`, "
        f"pinned to the artifact just pulled ({pinned}); got: {record['argv']!r}"
    )
    assert record["current"] == str(before), (
        "the select belongs to the child's first phase: `current` must still name the OLD "
        f"package when the child starts. Expected {before}, the child saw {record['current']!r} — "
        "which is what a regression to `select = true` in the parent looks like"
    )

    # The surface the pre-hand-off subset never wrote.
    store = _session_path_store({**ocx.env, "HOME": str(home)})
    assert store is not None, f"no session-PATH store is modelled for {sys.platform!r}"
    assert store.is_file(), (
        f"the new binary's own setup must reach phase 3.5 and write {store}; "
        "an update that leaves it absent is the 0.6.0 -> 0.6.1 regression"
    )


@_skip_on_windows
def test_self_update_renders_the_global_toolchain_into_a_new_directory(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """phase 1.6 of the hand-off's setup renders the global
    home: afterwards `active` names a new `shells/default-<16 hex>` directory.

    The older render here is an older `ocx`'s (``active -> shells/default``, a v1
    stamp, ``$OCX_HOME/ocx.lock`` present). The hand-off child is the build
    under test, so the blob does not change between the two; the contract still
    holds because the old render carries no v2 stamp. A render failure that
    warns and lets setup succeed (its second half) cannot be provoked
    through the CLI without a new seam, so it stays a unit test.

    RED: no phase 1.6 -- `active` still names `shells/default`.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    tool = f"{repo}_gtool"
    package = make_package(ocx, tool, "1.0.0", tmp_path, cascade=False, bins=["gtool"])
    added = run_previous_in(ocx, tmp_path, "--global", "add", package.fq)
    assert added.returncode == 0, f"the older ocx adds a global tool:\n{added.stderr}"
    pulled = run_previous_in(ocx, tmp_path, "--global", "pull")
    assert pulled.returncode == 0, (
        f"the older ocx renders the global home:\n{pulled.stderr}"
    )

    ocx_home = Path(ocx.env["OCX_HOME"])
    home = ocx_home / "toolchain"
    assert (ocx_home / "ocx.lock").is_file(), "precondition: the global lock exists"
    assert active_shell(home) == "default", (
        "precondition: the older render is `shells/default`"
    )
    assert render_stamp_path(ocx, home, 1) is not None, (
        f"precondition: the older ocx wrote {STAMP_V1}"
    )
    assert generated_shells(home) == [], "precondition: no generated directory yet"

    result = _run_self_update_via_seam(ocx, repo, home=tmp_path / "home")
    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    _hand_off_receipt(receipt)

    shells = generated_shells(home)
    assert len(shells) == 1, (
        f"V-L42 -- phase 1.6 publishes one new directory; shells/ holds {shells}"
    )
    assert active_shell(home) == shells[0], (
        f"V-L42 -- `active` names the new directory; it names {active_shell(home)!r}"
    )
    stamp = read_render_stamp(ocx, home)
    assert stamp is not None and stamp["render_dir_name"] == shells[0], (
        f"C-136 -- the v2 stamp names the new directory; {stamp}"
    )
    assert (home / "shells" / "default").is_dir(), "C-132 -- the older directory stays"


@_skip_on_windows
def test_self_update_handoff_does_not_inherit_the_old_binary_pin(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """The hand-off child's ``OCX_BINARY_PIN`` names the freshly pulled binary.

    The updater runs in an environment whose ``OCX_BINARY_PIN`` names the binary being replaced
    (a launcher in a pre-existing env). The child must not inherit it, or the new build's own
    launchers would re-enter the old one.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    stale_pin = tmp_path / "stale" / "ocx"

    home = tmp_path / "home"
    home.mkdir()
    env = {**ocx.env, "__OCX_TESTING_SELF_IMAGE": f"{ocx.registry}/{repo}", "HOME": str(home)}
    env["OCX_BINARY_PIN"] = str(stale_pin)
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "self", "update"],
        capture_output=True,
        text=True,
        env=env,
        check=False,
        stdin=subprocess.DEVNULL,
    )
    assert result.returncode == 0, f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    _hand_off_receipt(receipt)

    seen = Path(str(receipt) + ".pin").read_text().strip()
    assert seen != str(stale_pin), "the hand-off child inherited the old binary pin"
    new_binary = _current_symlink(ocx, repo).resolve() / "content" / "bin" / "ocx"
    assert Path(seen).resolve() == new_binary.resolve(), (
        f"the hand-off child's pin must be the new binary {new_binary}; got {seen!r}"
    )


@_skip_on_windows
def test_self_update_reports_pulled_and_exits_75_when_the_handoff_fails(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """A hand-off that never reaches its select leaves the machine unchanged:
    ``pulled``, exit 75, ``current`` where it was.

    The verdict is read off the ``current`` symlink, not off the child's exit
    status — so this is the case where both agree, and its value is the
    ``Pulled`` half of that contract: the release was downloaded, nothing was
    activated, and re-running is meaningful (``EX_TEMPFAIL``).
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path, hand_off="refuse")
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    current_symlink = _current_symlink(ocx, repo)
    before = current_symlink.resolve()

    result = _run_self_update_via_seam(ocx, repo, home=tmp_path / "home")

    assert result.returncode == 75, (
        f"a pulled-but-not-activated update must exit 75 (EX_TEMPFAIL); rc={result.returncode}\n"
        f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    payload = json.loads(result.stdout)
    assert payload.get("status") == "pulled", (
        f"status must be 'pulled' when `current` never moved; got: {payload!r}"
    )
    assert (payload.get("from"), payload.get("to")) == ("0.0.1", "0.0.2"), (
        f"a pulled outcome still reports both versions; got: {payload!r}"
    )
    assert payload.get("handoff") == {"type": "exited", "exit_code": _HANDOFF_REFUSAL_CODE}, (
        f"the child's exit must be carried verbatim; got: {payload!r}"
    )

    # The child did start — this is a refusal, not a spawn failure.
    _hand_off_receipt(receipt)

    assert current_symlink.resolve() == before, (
        "a hand-off that never selected must leave `current` byte-for-byte where it was; "
        f"it now resolves to {current_symlink.resolve()}"
    )
    assert "downloaded but not activated" in result.stderr, (
        f"the advisory must say nothing was activated; got:\n{result.stderr}"
    )


@_skip_on_windows
def test_self_update_reports_installed_when_the_child_exits_81(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """A child that selects and *then* exits 81 is a successful update.

    Exit 81 (``PolicyBlocked``) happens in the child's profile phase, which runs
    after its select — so the binary the user asked for is already the one
    ``current`` names. This is the case that separates a verdict keyed on the
    ``current`` symlink from one keyed on the child's exit status: the latter
    reports a completed update as a failure.

    The dirty block is real, not simulated: an isolated ``$HOME`` carries a
    ``.bashrc`` whose managed fence has a user edit inside it, which is exactly
    what the child's own ``rc_block`` state machine refuses to overwrite.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    current_symlink = _current_symlink(ocx, repo)
    before = current_symlink.resolve()

    home = tmp_path / "home"
    home.mkdir()
    bashrc = home / ".bashrc"
    tampered = f"# >>> ocx v1 {_canonical_hash(_FENCE_BODY)} >>>\n{_FENCE_BODY}\necho tampered\n# <<< ocx <<<\n"
    bashrc.write_text(tampered)

    result = _run_self_update_via_seam(ocx, repo, home=home)

    assert result.returncode == 0, (
        f"a swap that completed must exit 0 even when the child's setup ended 81; "
        f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    payload = json.loads(result.stdout)
    assert payload.get("status") == "installed", (
        f"the swap landed, so the status is 'installed' whatever the child exited with; got: {payload!r}"
    )
    assert payload.get("handoff") == {"type": "exited", "exit_code": 81}, (
        f"the completed update must still carry the child's 81; got: {payload!r}"
    )

    _hand_off_receipt(receipt)
    assert current_symlink.resolve() != before, (
        "the child performed its select before the profile phase failed, so `current` must "
        f"have moved off {before}"
    )
    assert "ocx self setup --force" in result.stderr, (
        f"a dirty profile must be advised with the flag that overrides it; got:\n{result.stderr}"
    )
    assert bashrc.read_text() == tampered, (
        "the dirty block must be left byte-identical — that is why the child exited 81"
    )


@_skip_on_windows
def test_self_update_handoff_introduces_no_block_on_a_never_setup_machine(
    ocx: OcxRunner,
    tmp_path: Path,
    unique_repo: str,
) -> None:
    """Decision 4C: an update heals blocks, it never introduces one.

    A machine with ocx installed but never set up carries no managed fence in
    any profile. The hand-off child runs a full ``ocx self setup`` — with
    ``--handoff``, which puts its profile phase in heal-only mode — so every
    profile must come out byte-identical and no ocx fence may appear anywhere
    under ``$HOME``. Otherwise ``self update`` would silently adopt a surface
    the user opted out of.

    Guarded against passing vacuously: the receipt proves the child ran, so a
    green here cannot mean the profile phase was simply never reached.
    """
    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")

    home = tmp_path / "home"
    home.mkdir()
    # Every POSIX target `profiles::detect_targets` names, pre-seeded so the
    # assertion is about content rather than about a file that never existed.
    originals = {
        name: f"# {name} owned by the user\nexport KEEP_{index}=1\n"
        for index, name in enumerate((".profile", ".bashrc", ".zprofile", ".zshrc"))
    }
    for name, content in originals.items():
        (home / name).write_text(content)

    result = _run_self_update_via_seam(ocx, repo, home=home)

    assert result.returncode == 0, (
        f"self update must exit 0; rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert json.loads(result.stdout).get("status") == "installed", (
        f"the swap must have completed, or the profile phase was never reached; got: {result.stdout!r}"
    )
    _hand_off_receipt(receipt)

    for name, content in originals.items():
        assert (home / name).read_text() == content, (
            f"a hand-off must not introduce a managed block into {name}; got:\n{(home / name).read_text()}"
        )
    fenced = sorted(path.name for path in home.iterdir() if path.is_file() and "# >>> ocx" in path.read_text())
    assert fenced == [], f"no profile may gain an ocx fence on a never-set-up machine; got: {fenced}"


# Background self-apply (`OCX_SELF_UPDATE=apply`). The helpers live in
# `tests/self_apply_support.py`. Each case that expects silence first shows, on the
# same fixture, a run in which the apply fires.


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_notify_prints_the_notice_and_installs_nothing(ocx: OcxRunner, tmp_path: Path, unique_repo: str) -> None:
    """The control for every apply case: `notify` finds the newer ocx and only says so.

    The notice names the new release and `ocx self update`; `current` stays on 0.0.1 and no hand-off child starts.
    """
    from tests.self_apply_support import (
        apply_env,
        assert_not_applied,
        plain,
        run_on_pty,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()

    env = apply_env(ocx, repo, home, {"OCX_SELF_UPDATE": "notify"})
    status, terminal, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))

    assert status == 0, terminal
    assert "ocx: updates available" in plain(terminal), f"the notice must print; got:\n{terminal}"
    assert "ocx 0.0.2 — run `ocx self update`" in plain(terminal), f"the notice must name the release; got:\n{terminal}"
    assert_not_applied(current, before, receipt, terminal)


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_apply_installs_after_the_command_and_leaves_its_stdout_alone(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """`apply` installs the newer ocx once the command is done.

    Control on the same fixture: a `notify` run first, which installs nothing.
    Then the `apply` run must print byte-identical stdout, exit the same, move
    `current` to 0.0.2 through the hand-off child (receipt, `current` still old
    when it started) and print exactly one apply line.
    """
    from tests.self_apply_support import (
        apply_env,
        apply_lines,
        assert_not_applied,
        current_is_new_stand_in,
        plain,
        run_on_pty,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()
    command = ("--format", "json", "clean", "--dry-run")

    control_env = apply_env(ocx, repo, home, {"OCX_SELF_UPDATE": "notify"})
    control_status, control_terminal, control_stdout = run_on_pty(ocx, tmp_path, control_env, command)
    assert control_status == 0, control_terminal
    assert control_stdout, "the command must write to stdout or byte-identity proves nothing"
    assert_not_applied(current, before, receipt, control_terminal)

    status, terminal, stdout = run_on_pty(ocx, tmp_path, apply_env(ocx, repo, home, {}), command)

    assert status == control_status, f"the apply must not change the exit code:\n{terminal}"
    assert stdout == control_stdout, "the apply must leave the command's stdout byte-identical"
    assert current.resolve() != before and current_is_new_stand_in(current), (
        f"`current` must name the 0.0.2 package after the apply; it resolves to {current.resolve()}"
    )
    lines = apply_lines(terminal)
    assert len(lines) == 1, f"exactly one apply line expected; got {lines!r}\n{terminal}"
    assert "ocx 0.0.2 installed; it takes effect on the next run." in lines[0], lines[0]
    assert "ocx: updates available" not in plain(terminal), "apply replaces the notify notice"

    record = _hand_off_receipt(receipt)
    pinned = fetch_platform_manifest_digest(ocx.registry, repo, "0.0.2", platform=current_platform())
    assert record["argv"].split() == ["self", "setup", f"0.0.2@{pinned}", "--handoff"], record["argv"]
    assert record["current"] == str(before), "the child, not the parent, performs the select"


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_apply_runs_after_a_failing_command_and_keeps_its_exit_code(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """The failing-command half: the apply still runs when the command errors.

    The failing command's exit code under `apply` equals its code under the
    `notify` control, and is non-zero, so the equality is not two zeros.
    """
    from tests.self_apply_support import (
        apply_env,
        apply_lines,
        assert_not_applied,
        current_is_new_stand_in,
        run_on_pty,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()
    command = ("package", "install", f"{repo}_absent:1.0.0")

    control_env = apply_env(ocx, repo, home, {"OCX_SELF_UPDATE": "notify"})
    control_status, control_terminal, _ = run_on_pty(ocx, tmp_path, control_env, command)
    assert control_status != 0, f"the command must fail for this case to mean anything:\n{control_terminal}"
    assert_not_applied(current, before, receipt, control_terminal)

    status, terminal, _ = run_on_pty(ocx, tmp_path, apply_env(ocx, repo, home, {}), command)

    assert status == control_status, f"the apply must not change a failing command's exit code:\n{terminal}"
    assert current_is_new_stand_in(current), "the apply must run after a failing command too"
    assert len(apply_lines(terminal)) == 1, f"exactly one apply line expected:\n{terminal}"


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_failed_apply_prints_one_failed_line_and_keeps_the_exit_code(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """A hand-off that never selects is one `failed` line, never a failed command.

    The 0.0.2 stand-in records its receipt and exits 70 without selecting, so
    the receipt proves the install was attempted. The `notify` control on the
    same fixture gives the exit code the apply run must equal.
    """
    from tests.self_apply_support import apply_env, apply_lines, run_on_pty

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path, hand_off="refuse")
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()

    control_env = apply_env(ocx, repo, home, {"OCX_SELF_UPDATE": "notify"})
    control_status, control_terminal, _ = run_on_pty(ocx, tmp_path, control_env, ("clean", "--dry-run"))
    assert control_status == 0, control_terminal

    status, terminal, _ = run_on_pty(ocx, tmp_path, apply_env(ocx, repo, home, {}), ("clean", "--dry-run"))

    assert status == control_status, f"a failed apply must not change the exit code:\n{terminal}"
    _hand_off_receipt(receipt)
    assert current.resolve() == before, "a refused hand-off leaves `current` where it was"
    lines = apply_lines(terminal)
    assert len(lines) == 1, f"exactly one apply line expected; got {lines!r}\n{terminal}"
    assert "Automatic ocx update to 0.0.2 failed:" in lines[0], lines[0]
    assert "Run `ocx self update` to retry." in lines[0], lines[0]


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_failed_apply_is_not_retried_inside_the_throttle_window(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """The throttle is touched before the outcome, so a failure is not retried at once.

    Interval 3600: the first run attempts and fails, the second prints no apply
    line and starts no second child. Control on the same fixture: interval 0
    attempts again, so the silence above is the throttle and not a dead apply.
    """
    from tests.self_apply_support import apply_env, apply_lines, run_on_pty

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path, hand_off="refuse")
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    windowed = apply_env(ocx, repo, home, {"OCX_UPDATE_CHECK_INTERVAL": "3600"})

    first_status, first, _ = run_on_pty(ocx, tmp_path, windowed, ("clean", "--dry-run"))
    assert first_status == 0, first
    assert len(apply_lines(first)) == 1, f"the first run must attempt and fail:\n{first}"
    _hand_off_receipt(receipt)

    second_status, second, _ = run_on_pty(ocx, tmp_path, windowed, ("clean", "--dry-run"))
    assert second_status == 0, second
    assert apply_lines(second) == [], f"inside the window nothing may be printed:\n{second}"
    assert receipt.read_text().count("argv=") == 1, "no second hand-off child may start inside the window"

    control_status, control, _ = run_on_pty(ocx, tmp_path, apply_env(ocx, repo, home, {}), ("clean", "--dry-run"))
    assert control_status == 0, control
    assert len(apply_lines(control)) == 1, f"control: interval 0 must attempt again:\n{control}"
    assert receipt.read_text().count("argv=") == 2, "control: the second attempt must start a child"


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_apply_with_no_current_install_is_silent_and_installs_nothing(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """An ocx not installed by ocx has no `current`, so there is nothing to update.

    Both versions are published and indexed but never installed. The run must
    print no apply line, create no `current` and start no child. Control on
    the same fixture: once 0.0.1 is installed selected, the same run applies.
    """
    from tests.self_apply_support import (
        apply_env,
        apply_lines,
        current_is_new_stand_in,
        run_on_pty,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    home = tmp_path / "home"
    home.mkdir()
    env = apply_env(ocx, repo, home, {})

    status, terminal, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))

    assert status == 0, terminal
    assert_not_exists(_current_symlink(ocx, repo))
    assert not receipt.exists(), "no hand-off child may start without a current install"
    assert apply_lines(terminal) == [], f"a bootstrap skip is silent; got:\n{terminal}"

    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    control_status, control, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))
    assert control_status == 0, control
    assert len(apply_lines(control)) == 1, f"control: with a current install the apply must fire:\n{control}"
    assert current_is_new_stand_in(_current_symlink(ocx, repo))


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
@pytest.mark.parametrize("variant", ["no-pty", "ci", "skip-list-command", "kill-switch", "offline"])
def test_apply_never_runs_where_the_background_check_is_gated(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str, variant: str
) -> None:
    """No apply without a terminal, under CI, on a skip-list command, killed or offline.

    `no-pty` captures stderr through a pipe, the others use a pty. Each gated run
    leaves `current` on 0.0.1, starts no child and prints no apply line. Control
    on the same fixture and env: the ungated run (pty, `clean --dry-run`)
    applies, so the gated silence is the gate and not an apply that never fires.
    """
    from tests.self_apply_support import (
        apply_env,
        apply_lines,
        assert_not_applied,
        current_is_new_stand_in,
        run_on_pty,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()
    env = apply_env(ocx, repo, home, {})

    if variant == "no-pty":
        gated_output = ocx.run("clean", "--dry-run", format=None, env_overrides=env).stderr
    else:
        if variant == "ci":
            gated_env, args = {**env, "CI": "1"}, ("clean", "--dry-run")
        elif variant == "kill-switch":
            gated_env, args = {**env, "OCX_NO_UPDATE_CHECK": "1"}, ("clean", "--dry-run")
        elif variant == "offline":
            gated_env, args = env, ("--offline", "clean", "--dry-run")
        else:
            gated_env, args = env, ("version",)
        status, gated_output, _ = run_on_pty(ocx, tmp_path, gated_env, args)
        assert status == 0, gated_output
    assert_not_applied(current, before, receipt, gated_output)

    status, terminal, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))
    assert status == 0, terminal
    assert len(apply_lines(terminal)) == 1, f"control: the ungated run must apply:\n{terminal}"
    assert current_is_new_stand_in(current)


@pytest.mark.skipif(sys.platform == "win32", reason="pty and POSIX shell stand-in are POSIX-only")
def test_apply_is_refused_by_a_trust_policy_with_the_wrong_identity(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str, sigstore_stack, identity_token
) -> None:
    """The unattended install runs under the operator's trust policy.

    The 0.0.2 stand-in is really signed. With a policy for the self repository
    naming another identity the apply is refused: `current` stays on 0.0.1, no
    hand-off child starts, one `failed` line prints and the command exits 0.
    Control on the same fixture: the policy naming the signer's own identity
    lets the same run install, so the refusal is the identity and not the setup.
    """
    from tests.self_apply_support import (
        apply_env,
        apply_lines,
        current_is_new_stand_in,
        run_on_pty,
        write_trust_policy,
    )

    repo = unique_repo
    receipt = _publish_two_versions(ocx, repo, tmp_path)
    ocx.json("package", "install", "-s", f"{repo}:0.0.1")
    home = tmp_path / "home"
    home.mkdir()
    current = _current_symlink(ocx, repo)
    before = current.resolve()
    ocx.run("package", "sign", *sigstore_stack.sign_args(identity_token), f"{repo}:0.0.2", format=None)
    scope = f"{ocx.registry}/{repo}"
    root = ocx.ocx_home / "sigstore" / "trusted-root.json"
    root.parent.mkdir(parents=True, exist_ok=True)
    root.write_bytes(sigstore_stack.trusted_root_json.read_bytes())
    env = apply_env(ocx, repo, home, {})

    write_trust_policy(ocx, scope, "someone-else@example.com", sigstore_stack.issuer)
    status, terminal, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))

    assert status == 0, f"a refused apply must not change the command's exit code:\n{terminal}"
    assert current.resolve() == before, "a refused apply leaves `current` where it was"
    assert not receipt.exists(), "a refused apply must stop before the hand-off child starts"
    lines = apply_lines(terminal)
    assert len(lines) == 1, f"exactly one apply line expected; got {lines!r}\n{terminal}"
    assert "Automatic ocx update to 0.0.2 failed:" in lines[0], lines[0]

    write_trust_policy(ocx, scope, sigstore_stack.identity, sigstore_stack.issuer)
    control_status, control, _ = run_on_pty(ocx, tmp_path, env, ("clean", "--dry-run"))
    assert control_status == 0, control
    assert current_is_new_stand_in(current), f"control: the matching identity must let the apply install:\n{control}"
