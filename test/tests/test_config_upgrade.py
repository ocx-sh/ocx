# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the successor offer, ``ocx config upgrade``, ``ocx config history undo`` and the config publish guards.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` sections 7.8 (successor,
gate, move), 7.10.1 (``config push``), 7.14 (CLI surface), 9.7 (slugs and exit
codes) and 15.4 (test list).

Every assertion targets the ADR, never what a binary prints. A host moved by
``config upgrade`` carries the move in ``state/config-chain/current.toml``; the seed
(the ``[managed]`` fence in ``config.toml`` or ``OCX_MANAGED_CONFIG``) is never rewritten.
"""

from __future__ import annotations

import json
import subprocess
import tomllib
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

from src import chains, documents
from src.registry import push_raw_config_package
from src.runner import OcxRunner

pytestmark = pytest.mark.command("config_upgrade", "config_history_undo")

#: A range no released binary meets, for "the chain needs a newer ocx".
UNMET = ">=99.0.0"
REQUIRES_UNMET = f'requires = {{ ocx = "{UNMET}" }}\n'

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _chain_dir(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "state" / "config-chain"


def _pointer(ocx: OcxRunner) -> dict[str, Any]:
    return tomllib.loads((_chain_dir(ocx) / "current.toml").read_text(encoding="utf-8"))


def _legacy_snapshot(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "state" / "managed-config" / "config.toml"


def _home_config(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "config.toml"


def _payload(result: subprocess.CompletedProcess[str]) -> dict[str, Any]:
    return json.loads(result.stdout)


def _detail(result: subprocess.CompletedProcess[str]) -> str:
    return _payload(result)["error"]["detail"]


def _successors(*sources: str) -> str:
    return "".join(f'\n[[successor]]\nsource = "{s}"\n' for s in sources)


def _default_registry(host: str) -> str:
    """A legacy or v2 body that makes the active config observable through `_effective_default`."""
    return f'[registry]\ndefault = "{host}"\n'


def _effective_default(ocx: OcxRunner) -> str:
    """Combined output of a failing install with `OCX_DEFAULT_REGISTRY` dropped: names the configured default."""
    env = {k: v for k, v in ocx.env.items() if k != "OCX_DEFAULT_REGISTRY"}
    result = subprocess.run(
        [str(ocx.binary), "package", "install", "nonexistent_pkg_ocx_test:0"],
        capture_output=True,
        encoding="utf-8",
        env=env,
        stdin=subprocess.DEVNULL,
        check=False,
    )
    return result.stdout + result.stderr


class Line:
    """A legacy package line plus the `config.v2` lines it can name as successors."""

    def __init__(self, ocx: OcxRunner, repo: str, tmp_path: Path) -> None:
        self.ocx = ocx
        self.repo = repo
        self.dir = tmp_path / "lines"
        self.dir.mkdir()

    def ref(self, name: str, tag: str = "1.0.0") -> str:
        return f"{self.ocx.registry}/{self.repo}_{name}:{tag}"

    def v2(self, name: str, body: str = "", tag: str = "1.0.0", **kwargs: Any) -> str:
        ref = self.ref(name, tag)
        documents.push_config_v2(
            self.ocx, ref, body, self.dir / f"{name}-{tag}", **kwargs
        )
        return ref

    def legacy(
        self, name: str, successors: list[str], extra: str = "", tag: str = "1"
    ) -> str:
        ref = self.ref(name, tag)
        body = (extra + _successors(*successors)) or "# legacy managed config\n"
        documents.push_config_v2(
            self.ocx, ref, body, self.dir / f"{name}-{tag}", legacy=True
        )
        return ref


@pytest.fixture()
def line(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> Line:
    return Line(ocx, unique_repo, tmp_path)


def _seed_env(ocx: OcxRunner, ref: str) -> None:
    chains.seed_managed(ocx, ref)


def _seed_fence(ocx: OcxRunner, ref: str, extra: str = "") -> bytes:
    """Seed through the `[managed]` fence in `$OCX_HOME/config.toml`; returns the file's bytes."""
    path = chains.write_home_config(ocx, f'[managed]\nsource = "{ref}"\n{extra}')
    return path.read_bytes()


def _poison_requires(ocx: OcxRunner) -> None:
    """Make the stored chain need a newer ocx: swap one stored document for a copy with an unmet `requires`.

    The document keeps its digest-named file and the pointer is rewritten to name it, so the
    only reason the chain stops being usable is the gate (ADR 7.8.4), not a torn file.
    """
    pointer = _chain_dir(ocx) / "current.toml"
    # Bytes, not text: `write_text` would turn every LF into CRLF on Windows, which breaks the pointer's
    # end marker and the document's digest, so the chain would read as torn instead of too new.
    text = pointer.read_bytes().decode("utf-8")
    layer = tomllib.loads(text)["config_layer"][-1]
    old = layer["config_digest"]
    docs = _chain_dir(ocx) / "documents"
    body = (docs / (old.replace(":", "-") + ".toml")).read_bytes().decode("utf-8")
    new_body = REQUIRES_UNMET + body
    new = documents.digest_of(new_body.encode())
    (docs / (new.replace(":", "-") + ".toml")).write_bytes(new_body.encode())
    pointer.write_bytes(text.replace(old, new).encode())


def _tree(path: Path) -> dict[str, bytes]:
    if not path.exists():
        return {}
    return {
        str(p.relative_to(path)): p.read_bytes()
        for p in sorted(path.rglob("*"))
        if p.is_file()
    }


# ---------------------------------------------------------------------------
# the offer at `config update`
# ---------------------------------------------------------------------------


def test_update_prints_successor_notice_and_json_status(
    ocx: OcxRunner, line: Line
) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    _seed_env(ocx, line.legacy("flat", [successor]))

    human = ocx.plain("config", "update")
    assert human.returncode == 0, human.stderr
    assert (
        f"A successor configuration is available: {successor}. Run 'ocx config upgrade' to move."
        in human.stderr
    )

    report = ocx.json("config", "update")
    assert report["successor"]["status"] == "offered"
    assert report["successor"]["source"] == successor
    # An offer is not a move: nothing is recorded until `config upgrade`.
    assert not (_chain_dir(ocx) / "current.toml").exists()


def test_update_below_gate_prints_nothing_json_blocked(
    ocx: OcxRunner, line: Line
) -> None:
    successor = line.v2("next", REQUIRES_UNMET)
    _seed_env(ocx, line.legacy("flat", [successor]))

    human = ocx.plain("config", "update")
    assert human.returncode == 0, human.stderr
    assert "successor" not in human.stderr.lower(), human.stderr

    report = ocx.json("config", "update")
    assert report["successor"]["status"] == "blocked"
    assert UNMET.lstrip(">=") in report["successor"]["message"]  # "needs ocx >=99.0.0"


def test_update_skips_legacy_package_candidate(ocx: OcxRunner, line: Line) -> None:
    older_legacy = line.legacy("other", [], tag="9")
    good = line.v2("next", _default_registry("next.example"))
    _seed_env(ocx, line.legacy("flat", [older_legacy, good]))

    report = ocx.json("config", "update")
    assert report["successor"]["status"] == "offered"
    assert report["successor"]["source"] == good, (
        "the legacy package candidate is skipped, the next is offered"
    )


def test_update_skips_unknown_kind_candidate(ocx: OcxRunner, line: Line) -> None:
    unknown_ref = line.ref("future")
    documents.push_raw_document(
        ocx.registry,
        f"{line.repo}_future",
        "# a document kind this ocx does not know\n",
        tag="1.0.0",
        artifact_type="application/vnd.sh.ocx.config.v9",
        config_media_type="application/vnd.sh.ocx.config.v9+toml",
    )
    good = line.v2("next", _default_registry("next.example"))
    _seed_env(ocx, line.legacy("flat", [unknown_ref, good]))

    report = ocx.json("config", "update")
    assert report["successor"]["status"] == "offered"
    assert report["successor"]["source"] == good


# ---------------------------------------------------------------------------
# check, upgrade, undo
# ---------------------------------------------------------------------------


def test_upgrade_check_never_persists(ocx: OcxRunner, line: Line) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    ref = line.legacy("flat", [successor])
    _seed_env(ocx, ref)
    assert ocx.run("config", "update").returncode == 0
    before = _tree(ocx.ocx_home / "state")

    check = ocx.run("config", "upgrade", "--check", check=False)
    report = _payload(check)

    assert check.returncode == 88, check.stderr
    assert report["status"] == "would_move"
    assert report["to"] == successor
    assert "signer_identities" not in report, "an unsigned candidate has no signer to report"
    assert _tree(ocx.ocx_home / "state") == before, "--check must not write host state"
    assert not (_chain_dir(ocx) / "current.toml").exists()


def test_upgrade_check_unreachable_successor_fails_with_the_cause_like_the_plain_run(
    ocx: OcxRunner, line: Line
) -> None:
    down = "localhost:1/down/next:1"  # port 1 refuses connections
    _seed_env(ocx, line.legacy("flat", [down]))

    check = ocx.run("config", "upgrade", "--check", check=False)
    plain = ocx.run("config", "upgrade", check=False)
    for name, result in (("--check", check), ("plain", plain)):
        assert result.returncode == 75, f"{name}: {result.stderr}"
        assert "status" not in _payload(result), name
    assert _detail(check) == _detail(plain)

    _seed_env(ocx, "localhost:1/down/root:1")
    unreachable_root = ocx.run("config", "upgrade", "--check", check=False)
    assert unreachable_root.returncode == 75, unreachable_root.stderr


def test_update_with_an_unreachable_successor_fails_with_the_cause_in_both_modes(
    ocx: OcxRunner, line: Line
) -> None:
    _seed_env(ocx, line.legacy("flat", ["localhost:1/down/next:1"]))

    check = ocx.run("config", "update", "--check", check=False)
    plain = ocx.run("config", "update", check=False)
    for name, result in (("--check", check), ("plain", plain)):
        assert result.returncode == 75, f"{name}: {result.stderr}"
        assert "status" not in _payload(result), name
        message = _payload(result)["error"]["message"]
        assert "the successor 'localhost:1/down/next:1' could not be read" in message, name
    assert _detail(check) == _detail(plain)


def test_update_check_fails_with_the_layer_error_before_an_unreadable_successor(
    ocx: OcxRunner, line: Line
) -> None:
    """A stored layer the registry no longer serves decides the check's error, not the unreadable successor."""
    base = line.v2("base")
    leaf = line.v2(
        "leaf", f'extends = ["{base}"]\n' + _successors("localhost:1/down/next:1")
    )
    _seed_env(ocx, leaf)
    # The refresh publishes the chain, then fails by the successor's cause (port 1 refuses connections).
    plain = ocx.run("config", "update", check=False)
    assert plain.returncode == 75, plain.stderr

    pointer = _chain_dir(ocx) / "current.toml"
    text = pointer.read_bytes().decode("utf-8")
    gone = line.ref("gone")
    assert f'reference = "{base}"' in text, text
    pointer.write_bytes(text.replace(f'reference = "{base}"', f'reference = "{gone}"').encode())

    check = ocx.run("config", "update", "--check", check=False)
    assert check.returncode == 79, check.stderr
    assert _detail(check) == "document_not_found"
    assert gone in _payload(check)["error"]["message"]


def test_upgrade_fails_with_the_cause_of_an_unreadable_legacy_root_payload(
    ocx: OcxRunner, line: Line
) -> None:
    """A root whose payload cannot be read ends all three commands with its cause."""
    # The package carries no `config.toml`: the payload the root exists to deliver is absent.
    push_raw_config_package(
        ocx.registry, f"{line.repo}_noconfig", "1", b"", entry_name="other.txt"
    )
    _seed_env(ocx, f"{ocx.registry}/{line.repo}_noconfig:1")

    results = {
        "upgrade": ocx.run("config", "upgrade", check=False),
        "upgrade --check": ocx.run("config", "upgrade", "--check", check=False),
        "update": ocx.run("config", "update", check=False),
    }
    for name, result in results.items():
        assert result.returncode == 65, f"{name}: {result.stderr}"
        assert _detail(result) == "managed_config_missing_config_toml", name
    assert (
        _detail(results["upgrade"])
        == _detail(results["upgrade --check"])
        == _detail(results["update"])
    )


_UNUSABLE_POINTERS = {
    "torn": b'schema_version = 1\nseed = "exa',
    "newer_format": b"schema_version = 99\nsomething_new = [1, 2]\n# ocx-chain-end\n",
}


@pytest.mark.parametrize("damage", _UNUSABLE_POINTERS)
def test_upgrade_check_agrees_with_upgrade_on_an_unusable_pointer(
    ocx: OcxRunner, line: Line, damage: str
) -> None:
    """A pointer this binary cannot use reads as no pointer: the check offers the move the plain run makes."""
    successor = line.v2("next", _default_registry("next.example"))
    _seed_env(ocx, line.legacy("flat", [successor]))
    _chain_dir(ocx).mkdir(parents=True)
    (_chain_dir(ocx) / "current.toml").write_bytes(_UNUSABLE_POINTERS[damage])

    check = ocx.run("config", "upgrade", "--check", check=False)
    assert check.returncode == 88, check.stderr
    assert _payload(check)["status"] == "would_move"
    assert _payload(check)["to"] == successor

    plain = ocx.run("config", "upgrade")
    assert plain.returncode == 0, plain.stderr
    assert _payload(plain)["status"] == "moved"
    assert _payload(plain)["to"] == successor


def test_upgrade_check_on_an_unusable_pointer_without_a_successor_is_quiet(
    ocx: OcxRunner, line: Line
) -> None:
    _seed_env(ocx, line.legacy("flat", []))
    _chain_dir(ocx).mkdir(parents=True)
    (_chain_dir(ocx) / "current.toml").write_bytes(_UNUSABLE_POINTERS["torn"])

    check = ocx.run("config", "upgrade", "--check")
    assert check.returncode == 0, check.stderr
    assert _payload(check)["status"] == "no_successor"
    plain = ocx.run("config", "upgrade")
    assert plain.returncode == 0, plain.stderr
    assert _payload(plain)["status"] == "no_successor"


def test_upgrade_check_on_an_unusable_pointer_fails_offline_like_upgrade(
    ocx: OcxRunner, line: Line
) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    _seed_env(ocx, line.legacy("flat", [successor]))
    _chain_dir(ocx).mkdir(parents=True)
    (_chain_dir(ocx) / "current.toml").write_bytes(_UNUSABLE_POINTERS["torn"])

    check = ocx.run("--offline", "config", "upgrade", "--check", check=False)
    plain = ocx.run("--offline", "config", "upgrade", check=False)
    assert check.returncode == plain.returncode == 81, (check.stderr, plain.stderr)
    assert _detail(check) == _detail(plain)


def test_upgrade_moves_without_rewriting_seed(ocx: OcxRunner, line: Line) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    ref = line.legacy("flat", [successor])
    seed_bytes = _seed_fence(ocx, ref)
    assert ocx.run("config", "update").returncode == 0
    snapshot = _legacy_snapshot(ocx).read_bytes()

    result = ocx.run("config", "upgrade")
    report = _payload(result)

    assert result.returncode == 0, result.stderr
    assert report["status"] == "moved"
    assert report["to"] == successor
    pointer = _pointer(ocx)
    assert pointer["moved"] is True
    assert pointer["root"] == successor
    assert pointer["seed"] == ref
    assert _home_config(ocx).read_bytes() == seed_bytes, (
        "the seed fence is never rewritten"
    )
    assert _legacy_snapshot(ocx).read_bytes() == snapshot, (
        "the legacy snapshot stays for a 0.6.x binary and config history undo"
    )
    assert "next.example" in _effective_default(ocx), (
        "the moved root is the applied configuration"
    )

    again = ocx.run("config", "upgrade")
    assert _payload(again)["status"] == "no_successor", (
        "a moved host with nothing further reports no_successor"
    )
    assert again.returncode == 0


@pytest.mark.smoke
def test_undo_returns_to_flat_line(ocx: OcxRunner, line: Line) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    ref = line.legacy("flat", [successor], extra=_default_registry("flat.example"))
    _seed_env(ocx, ref)
    assert ocx.run("config", "update").returncode == 0
    assert ocx.run("config", "upgrade").returncode == 0
    assert "next.example" in _effective_default(ocx)

    result = ocx.run("config", "history", "undo")

    assert result.returncode == 0, result.stderr
    assert _payload(result)["status"] == "undone"
    assert not (_chain_dir(ocx) / "current.toml").exists(), "the pointer goes first"
    assert not (_chain_dir(ocx) / "documents").exists()
    assert _legacy_snapshot(ocx).exists()
    effective = _effective_default(ocx)
    assert "flat.example" in effective and "next.example" not in effective

    again = ocx.run("config", "history", "undo")
    assert _payload(again)["status"] == "unchanged"
    assert again.returncode == 0


def test_undo_after_two_moves_returns_to_the_seed(ocx: OcxRunner, line: Line) -> None:
    """Undo has one level: it goes back to the seed, not to the move before the last."""
    newest = line.v2("newest", _default_registry("newest.example"))
    newer = line.v2("newer", _default_registry("newer.example") + _successors(newest))
    _seed_env(ocx, line.legacy("flat", [newer], extra=_default_registry("flat.example")))
    assert ocx.run("config", "update").returncode == 0
    for root in (newer, newest):
        assert _payload(ocx.run("config", "upgrade"))["to"] == root

    assert _payload(ocx.run("config", "history", "undo"))["status"] == "undone"

    assert "flat.example" in _effective_default(ocx)
    assert _payload(ocx.run("config", "history", "undo"))["status"] == "unchanged"


def test_undo_on_directly_seeded_host_refreshes_seed_chain(
    ocx: OcxRunner, line: Line
) -> None:
    newer = line.v2("newer", _default_registry("newer.example"))
    seed = line.v2("seed", _default_registry("seed.example") + _successors(newer))
    _seed_env(ocx, seed)
    assert ocx.run("config", "update").returncode == 0
    assert "seed.example" in _effective_default(ocx)

    moved = ocx.run("config", "upgrade")
    assert _payload(moved)["status"] == "moved"
    assert _pointer(ocx)["root"] == newer
    assert "newer.example" in _effective_default(ocx)

    undone = ocx.run("config", "history", "undo")

    assert undone.returncode == 0, undone.stderr
    assert _payload(undone)["status"] == "undone"
    pointer = _pointer(
        ocx
    )  # the pointer is replaced, not removed: the seed's own chain is live again
    assert pointer["root"] == seed
    assert not pointer.get("moved", False)
    assert "seed.example" in _effective_default(ocx)
    assert ocx.env["OCX_MANAGED_CONFIG"] == seed, "undo never reseeds"


def test_offer_and_move_agree_when_the_original_seed_no_longer_loads(
    ocx: OcxRunner, line: Line
) -> None:
    """A moved, directly seeded host reads its own seed document again on every move."""
    newer = line.v2("newer", _default_registry("newer.example"))
    seed = line.v2("seed", _successors(newer))
    _seed_env(ocx, seed)
    assert ocx.run("config", "update").returncode == 0
    assert _payload(ocx.run("config", "upgrade"))["status"] == "moved"

    # The moved root now names a further successor, but the seed needs a newer ocx.
    newest = line.v2("newest", _default_registry("newest.example"))
    line.v2("newer", _default_registry("newer.example") + _successors(newest))
    line.v2("seed", REQUIRES_UNMET + _successors(newer))

    check = ocx.run("config", "upgrade", "--check", check=False)
    move = ocx.run("config", "upgrade", check=False)

    # The refused load leaves no successor to read: both commands fail with the same cause, exit 65.
    assert check.returncode == move.returncode == 65, (check.stderr, move.stderr)
    assert "status" not in _payload(check)
    assert _detail(check) == _detail(move) == "document_artifact_unexpected"
    assert _pointer(ocx)["root"] == newer


def test_config_setup_on_a_v2_reference_seeds_the_chain(
    ocx: OcxRunner, line: Line
) -> None:
    seed = line.v2("seed", _default_registry("seed.example"))

    result = ocx.run("config", "setup", "--managed-config", seed)

    assert result.returncode == 0, result.stderr
    assert _payload(result)["managed_config"]["status"] == "adopted"
    assert _pointer(ocx)["root"] == seed
    assert f'source = "{seed}"' in _home_config(ocx).read_text(encoding="utf-8")
    assert not _legacy_snapshot(ocx).exists()
    assert "seed.example" in _effective_default(ocx)


def test_config_setup_on_a_legacy_reference_keeps_the_legacy_fetch(
    ocx: OcxRunner, line: Line
) -> None:
    legacy = line.legacy("flat", [], extra=_default_registry("flat.example"))

    result = ocx.run("config", "setup", "--managed-config", legacy)

    assert result.returncode == 0, result.stderr
    assert _legacy_snapshot(ocx).exists()
    assert not (_chain_dir(ocx) / "current.toml").exists()


def test_upgrade_env_seed_ci_flow(ocx: OcxRunner, line: Line) -> None:
    """The CI recipe: seed from `OCX_MANAGED_CONFIG` only, no `[managed]` fence is ever written."""
    successor = line.v2("next", _default_registry("next.example"))
    ref = line.legacy("flat", [successor])
    _seed_env(ocx, ref)

    assert ocx.json("config", "update")["successor"]["status"] == "offered"
    assert _payload(ocx.run("config", "upgrade"))["status"] == "moved"

    follow = ocx.json(
        "config", "update"
    )  # a later refresh follows the chain, not the flat line
    assert follow["config_layers"][-1]["reference"] == successor
    assert not _home_config(ocx).exists() or "[managed]" not in _home_config(
        ocx
    ).read_text(encoding="utf-8")
    assert _payload(ocx.run("config", "history", "undo"))["status"] == "undone"
    assert ocx.env["OCX_MANAGED_CONFIG"] == ref


def test_upgrade_only_blocked_candidates_exits_82(ocx: OcxRunner, line: Line) -> None:
    successor = line.v2("next", REQUIRES_UNMET)
    _seed_env(ocx, line.legacy("flat", [successor]))

    check = ocx.run("config", "upgrade", "--check", check=False)
    assert check.returncode == 82, check.stderr
    assert _payload(check)["status"] == "blocked"
    assert "error" not in _payload(check), "the report is the one document"

    result = ocx.run("config", "upgrade", check=False)
    assert result.returncode == 82, result.stderr
    assert _detail(result) == "config_requires_newer_ocx"
    assert not (_chain_dir(ocx) / "current.toml").exists()


def test_upgrade_with_no_successor_reports_none(ocx: OcxRunner, line: Line) -> None:
    _seed_env(ocx, line.legacy("flat", []))

    for args in (("upgrade",), ("upgrade", "--check")):
        result = ocx.run("config", *args)
        assert result.returncode == 0, result.stderr
        assert _payload(result)["status"] == "no_successor"
    undo = ocx.run("config", "history", "undo")
    assert undo.returncode == 0 and _payload(undo)["status"] == "unchanged"


def test_upgrade_without_managed_seed_reports_none(ocx: OcxRunner) -> None:
    for args, status in (
        (("upgrade",), "no_successor"),
        (("upgrade", "--check"), "no_successor"),
        (("history", "undo"), "unchanged"),
    ):
        result = ocx.run("config", *args)
        assert result.returncode == 0, result.stderr
        assert _payload(result)["status"] == status


# ---------------------------------------------------------------------------
# the gate at load
# ---------------------------------------------------------------------------


def test_moved_host_falls_back_to_legacy_snapshot_with_one_warning(
    ocx: OcxRunner, line: Line
) -> None:
    successor = line.v2("next", _default_registry("next.example"))
    ref = line.legacy("flat", [successor], extra=_default_registry("flat.example"))
    _seed_env(ocx, ref)
    assert ocx.run("config", "update").returncode == 0
    assert ocx.run("config", "upgrade").returncode == 0
    _poison_requires(ocx)

    env = {k: v for k, v in ocx.env.items() if k != "OCX_DEFAULT_REGISTRY"}
    result = subprocess.run(
        [str(ocx.binary), "package", "install", "nonexistent_pkg_ocx_test:0"],
        capture_output=True,
        encoding="utf-8",
        env=env,
        stdin=subprocess.DEVNULL,
        check=False,
    )
    output = result.stdout + result.stderr

    assert "flat.example" in output and "next.example" not in output, (
        "the legacy snapshot applies"
    )
    assert result.stderr.count("using the legacy configuration") == 1, result.stderr


def test_directly_seeded_required_host_exits_82_when_chain_needs_newer_ocx(
    ocx: OcxRunner, line: Line
) -> None:
    seed = line.v2("seed", _default_registry("seed.example"))
    _seed_fence(ocx, seed, "required = true\n")
    assert ocx.run("config", "update").returncode == 0
    _poison_requires(ocx)

    result = ocx.run("package", "install", "nonexistent_pkg_ocx_test:0", check=False)

    assert result.returncode == 82, result.stderr
    assert _detail(result) == "config_requires_newer_ocx"


def test_config_why_on_a_torn_required_chain_says_the_chain_is_unusable(
    ocx: OcxRunner, line: Line
) -> None:
    seed = line.v2("seed", _default_registry("seed.example"))
    _seed_fence(ocx, seed, "required = true\n")
    assert ocx.run("config", "update").returncode == 0
    for stored in (_chain_dir(ocx) / "documents").glob("sha256-*.toml"):
        stored.unlink()

    report = ocx.json("config", "why")
    assert report["source_kind"] == "unusable", report
    assert report.get("message"), "the report names why the chain does not apply"


def test_directly_seeded_optional_host_warns_and_runs_without_managed_tier(
    ocx: OcxRunner, line: Line
) -> None:
    seed = line.v2("seed", _default_registry("seed.example"))
    _seed_fence(ocx, seed)
    assert ocx.run("config", "update").returncode == 0
    _poison_requires(ocx)

    result = ocx.run("--offline", "about", check=False)

    assert result.returncode == 0, result.stderr
    assert result.stderr.strip(), "the fallback is never silent"


# ---------------------------------------------------------------------------
# The publish guards (ADR 7.10.1, 7.8.5)
# ---------------------------------------------------------------------------

_KEYLESS_SIGNER = '{ kind = "keyless", identity = "ci@corp.example", oidc_issuer = "https://token.corp.example" }'


def _policy(scope: str, signer: str) -> str:
    return f'\n[[trust.policy]]\nscope = "{scope}"\nsigners = [{signer}]\n'


def test_config_push_legacy_package_with_successor_and_policy_is_applied_by_a_previous_release(
    ocx: OcxRunner, line: Line, previous_ocx: Callable[[str | None], OcxRunner]
) -> None:
    successor = line.v2("next")
    body = _successors(successor) + _policy(
        f"{ocx.registry}/{line.repo}_next", _KEYLESS_SIGNER
    )
    ref = line.ref("flat", "1")

    pushed = documents.push_config_v2(ocx, ref, body, line.dir / "flat", legacy=True)
    assert pushed.returncode == 0, pushed.stderr
    assert _payload(pushed).get("kind", "package") == "package", (
        "a flat payload is a package push"
    )

    old = previous_ocx(
        None
    )  # 0.6.x: the unknown [[successor]] is ignored, the policy parses
    old.env["OCX_MANAGED_CONFIG"] = ref
    # The 0.6.x report is judged by its own schema, not by this tree's, so it stays plain.
    applied = old.run("config", "update", check=False, format=None)
    assert applied.returncode == 0, applied.stderr


def test_config_push_legacy_policy_signer_without_kind_is_refused_78(
    ocx: OcxRunner, line: Line
) -> None:
    body = _successors(line.v2("next")) + _policy(
        f"{ocx.registry}/{line.repo}_next",
        '{ identity = "ci@corp.example", oidc_issuer = "https://token.corp.example" }',
    )

    result = documents.push_config_v2(
        ocx, line.ref("flat", "1"), body, line.dir / "flat", legacy=True, check=False
    )

    assert result.returncode == 78, result.stderr


def test_config_push_platform_flag_only_with_legacy_package(
    ocx: OcxRunner, line: Line
) -> None:
    file = documents.write_document(line.dir, "p.toml", "# payload\n")

    without = ocx.run(
        "config",
        "push",
        "-i",
        line.ref("a", "1"),
        "-p",
        "linux/amd64",
        str(file),
        check=False,
    )
    assert without.returncode == 64, without.stderr

    legacy = ocx.run(
        "config",
        "push",
        "-i",
        line.ref("b", "1"),
        "--legacy",
        "-p",
        "any",
        str(file),
        check=False,
    )
    assert legacy.returncode == 0, legacy.stderr


@pytest.mark.parametrize(
    "header",
    [
        'extends = ["registry.example/org:1"]\n',
        'requires = { ocx = ">=0.7.0" }\n',
        '[facts]\nsite = "lab"\n',
        '[patches]\nsources = ["registry.example/rules:1"]\n',
    ],
    ids=["extends", "requires", "facts", "patches_sources"],
)
def test_config_push_legacy_package_refuses_extends(
    ocx: OcxRunner, line: Line, header: str
) -> None:
    result = documents.push_config_v2(
        ocx, line.ref("flat", "1"), header, line.dir / "flat", legacy=True, check=False
    )

    assert result.returncode == 65, result.stderr
    assert _detail(result) == "config_document_invalid"


def test_config_push_kind_guard_refuses_legacy_tag(ocx: OcxRunner, line: Line) -> None:
    ref = line.legacy("flat", [], tag="1")

    result = documents.push_config_v2(ocx, ref, "", line.dir / "again", check=False)

    assert result.returncode == 81, result.stderr
    assert _detail(result) == "document_push_tag_kind_conflict"
    assert "--legacy" in _payload(result)["error"]["message"], (
        "the refusal names the flag"
    )


def test_config_push_notices_and_deny_notices_flag(ocx: OcxRunner, line: Line) -> None:
    newer_base = line.v2("newbase")
    old_base = line.v2("oldbase", _successors(newer_base))
    extends = f'extends = ["{old_base}"]\n'

    superseded = documents.push_config_v2(
        ocx, line.ref("leaf", "1.0.0"), extends, line.dir / "leaf1"
    )
    assert superseded.returncode == 0, "a notice never fails the push by default"
    notices = _payload(superseded)["superseded_bases"]
    assert notices == [{"base": old_base, "successor": newer_base}]

    denied = documents.push_config_v2(
        ocx, line.ref("leaf", "1.0.1"), extends, line.dir / "leaf2", check=False
    )
    assert denied.returncode == 0  # control: without the flag the same push is accepted
    strict = ocx.run(
        "config",
        "push",
        "-i",
        line.ref("leaf", "1.0.2"),
        "--deny-notices",
        str(documents.write_document(line.dir, "leaf3.toml", extends)),
        check=False,
    )
    assert strict.returncode == 81, strict.stderr
    assert _detail(strict) == "config_push_notice_denied"

    # requires drift at the rolling tag the push moves
    ref = line.ref("drift", "1.0.0")
    documents.push_config_v2(
        ocx, ref, 'requires = { ocx = ">=0.7.0" }\n', line.dir / "d1", cascade=True
    )
    drift = documents.push_config_v2(
        ocx,
        line.ref("drift", "1.0.1"),
        'requires = { ocx = ">=0.8.0" }\n',
        line.dir / "d2",
        cascade=True,
    )
    assert drift.returncode == 0, drift.stderr
    assert _payload(drift)["requires_change"] == {"from": ">=0.7.0", "to": ">=0.8.0"}


# ---------------------------------------------------------------------------
# Refresh across registries, and a failing rule source
# ---------------------------------------------------------------------------

_RULES = documents.rule_set(
    documents.rule(
        "r1",
        ["registry.example/companions/c:1"],
        [documents.condition("package:identifier", "glob", "*/tool")],
        mode="optional",
    )
)


def test_base_and_rule_source_on_a_second_registry_resolve(
    ocx: OcxRunner, line: Line, mirror_registry: str, tmp_path: Path
) -> None:
    both = f"{ocx.registry},{mirror_registry}"
    ocx.env["OCX_INSECURE_REGISTRIES"] = both  # zot and registry:2 side by side
    scratch = tmp_path / "second"
    scratch.mkdir()
    base = f"{mirror_registry}/{line.repo}_base:1.0.0"
    rules = f"{mirror_registry}/{line.repo}_rules:1.0.0"
    documents.push_config_v2(
        ocx, base, _default_registry("base.example"), scratch / "base"
    )
    documents.push_rule_set(ocx, rules, _RULES, scratch / "rules")
    seed = line.v2("leaf", f'extends = ["{base}"]\n[patches]\nsources = ["{rules}"]\n')
    _seed_env(ocx, seed)

    report = ocx.json("config", "update")

    assert [layer["reference"] for layer in report["config_layers"]] == [base, seed]
    assert [(r["source"], r["status"]) for r in report["rule_sets"]] == [
        (rules, "pinned")
    ]
    assert "base.example" in _effective_default(ocx)


def test_update_with_unreachable_rule_source_keeps_chain_and_last_pin_and_warns(
    ocx: OcxRunner, line: Line, rule_set_repo: Any
) -> None:
    rules = rule_set_repo.push(_RULES)
    dead = "localhost:1/never/rules:1"  # connection refused
    first = line.v2("leaf", f'[patches]\nsources = ["{rules}"]\n')
    _seed_env(ocx, first)
    assert ocx.run("config", "update").returncode == 0
    pins = ocx.ocx_home / "state" / "patch-rule-sets" / "pins"
    pinned = _tree(pins)
    assert pinned, "the reachable source is pinned by the first refresh"

    second = line.v2(
        "leaf", f'[patches]\nsources = ["{rules}", "{dead}"]\n', tag="1.0.1"
    )
    _seed_env(ocx, second)
    result = ocx.plain("config", "update")
    report = ocx.json("config", "update")

    assert result.returncode == 0, result.stderr
    assert dead.split("/")[0] in result.stderr, "the unreachable source is warned about"
    assert _pointer(ocx)["root"] == second, (
        "the chain refresh committed; a source failure never rolls it back"
    )
    assert _tree(pins) == pinned, "the last pin is untouched"
    failed = [r for r in report["rule_sets"] if r["source"] == dead]
    assert failed and failed[0]["status"] == "failed"
