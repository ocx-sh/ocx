# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The committed compat baseline, judged against the release tags.

The contract's `baseline/` directory holds the previous release's goldens and a
`RELEASE` file naming it (`task contract:rotate` writes both). Red when `RELEASE`
is not a `vX.Y.Z` tag on an ancestor of `HEAD`, a baseline file differs from that
tag's golden, or a newer ancestor release tag exists (rotation pending). Before
the first release whose tree has `cli.json` no baseline exists; from it on an
absent one is a pending rotation unless `HEAD` is that release commit.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tomllib
from pathlib import Path
from typing import ClassVar

import pytest
import yaml

PROJECT_ROOT = Path(__file__).resolve().parents[2]

RELEASE_TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+")
GOLDEN_DIR = "crates/ocx_schema/tests/golden"
CONTRACT_DIR = "crates/ocx_schema/contract"
BASELINE_DIR = f"{CONTRACT_DIR}/baseline"
REQUIRED_FILES = ("cli.json", "errors.json", "reports.json")
# Read by the compat gate (`crates/ocx_sdkgen/src/lib.rs`): an absent copy is read as "all additions",
# so a baseline must hold each one its release tag carries.
COMPAT_READ_FILES = (*REQUIRED_FILES, "vendor-manifest.json")
CLASS_TABLE = f"{CONTRACT_DIR}/contract.toml"
# `surface` is a golden-only kind: it has no contract class and no baseline copy until the rotation.
UNCLASSED = {"cli", "cli-schema", "surface"}
DIRECTIONS = {"input", "output", "both"}
CLASSES = {"input-fleet", "input-strict", "output", "lock", "wire"}
BOOTSTRAP_MARKER = f"{GOLDEN_DIR}/cli.json"
FETCH_TAGS = "git fetch --no-tags origin '+refs/tags/v*:refs/tags/v*'"

# Set inside git hooks; they would point `git -C <tmp>` at the outer repository.
_GIT_REDIRECTS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
)


def git(
    repo: Path, *args: str, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[bytes]:
    clean = {k: v for k, v in (env or os.environ).items() if k not in _GIT_REDIRECTS}
    return subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, env=clean, check=False
    )


def rev(repo: Path, spec: str) -> str | None:
    done = git(repo, "rev-parse", "--verify", "--quiet", "--end-of-options", spec)
    return done.stdout.decode().strip() if done.returncode == 0 else None


def blob_at(repo: Path, tag: str, path: str) -> bytes | None:
    done = git(repo, "cat-file", "blob", f"refs/tags/{tag}:{path}")
    return done.stdout if done.returncode == 0 else None


def golden_names(repo: Path, tag: str) -> list[str]:
    """Every `*.json` golden the tag carries, by file name."""
    done = git(repo, "ls-tree", "--name-only", f"refs/tags/{tag}", f"{GOLDEN_DIR}/")
    if done.returncode != 0:
        return []
    return sorted(
        Path(line).name
        for line in done.stdout.decode().splitlines()
        if line.endswith(".json")
    )


def tag_commit(repo: Path, tag: str) -> str | None:
    return rev(repo, f"refs/tags/{tag}^{{commit}}")


def newest_release_tag(repo: Path) -> str | None:
    """`git describe`'s nearest `v*` tag from HEAD, skipping every one that is not `vX.Y.Z`."""
    excluded: list[str] = []
    while True:
        done = git(
            repo,
            "describe",
            "--tags",
            "--abbrev=0",
            "--match=v[0-9]*",
            *excluded,
            "HEAD",
        )
        if done.returncode != 0:
            return None
        tag = done.stdout.decode().strip()
        if RELEASE_TAG.fullmatch(tag):
            return tag
        # `--exclude` takes a glob; escaped so `v1.0-[x]` excludes itself, not a family.
        excluded.append("--exclude=" + re.sub(r"([*?\[\\])", r"\\\1", tag))


def bootstrap_tag(repo: Path) -> str | None:
    # ponytail: the goldens are never deleted once shipped, so only the newest release tag is asked.
    tag = newest_release_tag(repo)
    return (
        tag
        if tag is not None and blob_at(repo, tag, BOOTSTRAP_MARKER) is not None
        else None
    )


def baseline_problems(repo: Path) -> list[str]:
    head = rev(repo, "HEAD")
    newest = newest_release_tag(repo)
    baseline = repo / BASELINE_DIR
    if not baseline.exists():
        bootstrap = bootstrap_tag(repo)
        if bootstrap is None or tag_commit(repo, bootstrap) == head:
            return []
        return [
            (
                f"rotation pending: release {bootstrap} carries {BOOTSTRAP_MARKER} but {BASELINE_DIR}/ is absent; "
                f"run `task contract:rotate TAG={bootstrap}`"
            )
        ]

    marker = baseline / "RELEASE"
    release = (
        marker.read_text(encoding="utf-8").removesuffix("\n")
        if marker.is_file()
        else ""
    )
    problems = []
    present = sorted(entry.name for entry in baseline.iterdir())
    tag_goldens = golden_names(repo, release) if RELEASE_TAG.fullmatch(release) else []
    # The documents the compat gate reads are required whenever the tag carries them; the rest
    # of the tag's goldens may be absent, which nothing reads.
    allowed = sorted({"RELEASE", *REQUIRED_FILES, *tag_goldens})
    required = sorted(
        {"RELEASE", *REQUIRED_FILES, *set(COMPAT_READ_FILES) & set(tag_goldens)}
    )
    if not set(required) <= set(present) or not set(present) <= set(allowed):
        problems.append(
            f"{BASELINE_DIR}/ holds {present}, expected {required} plus any of {allowed}"
        )

    if not RELEASE_TAG.fullmatch(release):
        return [*problems, f"RELEASE {release!r} is not a vX.Y.Z tag name"]
    commit = tag_commit(repo, release)
    if commit is None:
        return [*problems, f"RELEASE {release} names no tag"]
    ancestor = git(repo, "merge-base", "--is-ancestor", commit, "HEAD").returncode == 0
    if not ancestor:
        problems.append(f"RELEASE {release} is not an ancestor of HEAD")

    for name in sorted({*REQUIRED_FILES, *tag_goldens} & {*REQUIRED_FILES, *present}):
        golden = blob_at(repo, release, f"{GOLDEN_DIR}/{name}")
        copy = baseline / name
        if golden is None:
            problems.append(f"{release} has no {GOLDEN_DIR}/{name}")
        elif copy.is_file() and copy.read_bytes() != golden:
            problems.append(f"{BASELINE_DIR}/{name} differs from {release}'s golden")

    if (
        ancestor
        and newest is not None
        and newest != release
        and tag_commit(repo, newest) != head
    ):
        problems.append(
            f"rotation pending: {newest} is newer than RELEASE {release}; run `task contract:rotate TAG={newest}`"
        )
    return problems


# --- the repository itself --------------------------------------------------


@pytest.mark.deep
def test_the_checkout_reaches_a_release_tag() -> None:
    """Reader floor: with no tags every rule above reads "no bootstrap" and passes."""
    assert newest_release_tag(PROJECT_ROOT) is not None, (
        f"no vX.Y.Z tag reachable from HEAD; run `{FETCH_TAGS}` (add `--unshallow` on a shallow clone)"
    )


@pytest.mark.deep
def test_the_repository_baseline_matches_the_release_tags() -> None:
    assert baseline_problems(PROJECT_ROOT) == []


# --- a scratch repository ---------------------------------------------------


class Repo:
    """A throwaway git repository with deterministic commits."""

    ENV: ClassVar[dict[str, str]] = {
        **os.environ,
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_AUTHOR_NAME": "lint",
        "GIT_AUTHOR_EMAIL": "lint@example.invalid",
        "GIT_COMMITTER_NAME": "lint",
        "GIT_COMMITTER_EMAIL": "lint@example.invalid",
    }

    def __init__(self, path: Path) -> None:
        self.path = path
        self.run("init", "--quiet", "--template=", "--initial-branch=main")

    def run(self, *args: str) -> str:
        done = git(self.path, *args, env=self.ENV)
        assert done.returncode == 0, f"git {' '.join(args)}: {done.stderr.decode()}"
        return done.stdout.decode().strip()

    def commit(
        self, files: dict[str, str | bytes | None], message: str = "change"
    ) -> str:
        for name, content in files.items():
            target = self.path / name
            if content is None:
                target.unlink()
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(
                content.encode() if isinstance(content, str) else content
            )
        self.run("add", "--all")
        self.run("commit", "--quiet", "--allow-empty", "-m", message)
        return self.run("rev-parse", "HEAD")

    def tag(self, name: str, *, annotated: bool = False) -> None:
        self.run("tag", *(["-a", "-m", name] if annotated else []), name)


GOLDENS = {
    f"{GOLDEN_DIR}/{name}": f'{{"doc": "{name}", "release": 1}}\n'
    for name in REQUIRED_FILES
}
VENDOR_GOLDEN = {
    f"{GOLDEN_DIR}/vendor-manifest.json": '{"doc": "vendor-manifest.json", "release": 1}\n'
}


def rotate(repo: Repo, tag: str) -> None:
    """What `task contract:rotate TAG=<tag>` writes, committed."""
    files: dict[str, str | bytes | None] = {
        f"{BASELINE_DIR}/{name}": golden.stdout
        for name in golden_names(repo.path, tag)
        if (
            golden := git(repo.path, "show", f"refs/tags/{tag}:{GOLDEN_DIR}/{name}")
        ).returncode
        == 0
    }
    files[f"{BASELINE_DIR}/RELEASE"] = f"{tag}\n"
    repo.commit(files, f"chore(contract): rotate the baseline to {tag}")


def released(tmp_path: Path, tag: str = "v1.0.0") -> Repo:
    """A repository whose release `tag` carries the goldens, rotated, one commit on."""
    repo = Repo(tmp_path)
    repo.commit(GOLDENS, "release")
    repo.tag(tag, annotated=True)
    rotate(repo, tag)
    repo.commit({"README": "work\n"})
    return repo


def test_no_release_tag_and_no_baseline_is_green(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit({"README": "x\n"})
    assert baseline_problems(repo.path) == []


def test_a_release_before_the_goldens_needs_no_baseline(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit({"README": "x\n"})
    repo.tag("v0.6.4")
    repo.commit(GOLDENS)
    assert baseline_problems(repo.path) == []


def test_bootstrap_tag_without_baseline_is_rotation_pending(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit(GOLDENS)
    repo.tag("v0.7.0")
    repo.commit({"README": "x\n"})
    assert baseline_problems(repo.path) == [
        (
            f"rotation pending: release v0.7.0 carries {BOOTSTRAP_MARKER} but {BASELINE_DIR}/ is absent; "
            "run `task contract:rotate TAG=v0.7.0`"
        )
    ]


def test_the_bootstrap_release_commit_itself_is_green(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit(GOLDENS)
    repo.tag("v0.7.0")
    assert baseline_problems(repo.path) == []


def test_a_fresh_rotation_is_green(tmp_path: Path) -> None:
    assert baseline_problems(released(tmp_path).path) == []


def test_a_release_with_a_vendor_manifest_golden_rotates_it_in(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, **VENDOR_GOLDEN}, "release")
    repo.tag("v1.0.0", annotated=True)
    rotate(repo, "v1.0.0")
    assert (repo.path / BASELINE_DIR / "vendor-manifest.json").is_file()
    assert baseline_problems(repo.path) == []


def test_a_baseline_lacking_a_compat_read_golden_of_its_release_is_red(
    tmp_path: Path,
) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, **VENDOR_GOLDEN}, "release")
    repo.tag("v1.0.0", annotated=True)
    rotate(repo, "v1.0.0")
    repo.commit({f"{BASELINE_DIR}/vendor-manifest.json": None})
    problems = baseline_problems(repo.path)
    assert len(problems) == 1 and "holds" in problems[0]


def test_a_baseline_lacking_a_golden_the_gate_does_not_read_is_green(
    tmp_path: Path,
) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, f"{GOLDEN_DIR}/config.json": "{}\n"}, "release")
    repo.tag("v1.0.0", annotated=True)
    rotate(repo, "v1.0.0")
    repo.commit({f"{BASELINE_DIR}/config.json": None})
    assert baseline_problems(repo.path) == []


def test_a_baseline_lacking_a_required_golden_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.commit({f"{BASELINE_DIR}/errors.json": None})
    problems = baseline_problems(repo.path)
    assert len(problems) == 1 and "holds" in problems[0]


def test_a_differing_vendor_manifest_baseline_golden_is_red(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, **VENDOR_GOLDEN}, "release")
    repo.tag("v1.0.0", annotated=True)
    rotate(repo, "v1.0.0")
    repo.commit({f"{BASELINE_DIR}/vendor-manifest.json": "{}\n"})
    assert baseline_problems(repo.path) == [
        f"{BASELINE_DIR}/vendor-manifest.json differs from v1.0.0's golden"
    ]


def test_a_byte_flip_in_the_baseline_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    target = repo.path / BASELINE_DIR / "errors.json"
    flipped = target.read_bytes().replace(b'"release": 1', b'"release": 2')
    assert flipped != target.read_bytes(), "mutation did not land"
    target.write_bytes(flipped)
    assert baseline_problems(repo.path) == [
        f"{BASELINE_DIR}/errors.json differs from v1.0.0's golden"
    ]


def test_release_naming_a_branch_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.run("branch", "v1.0.1")
    repo.commit({f"{BASELINE_DIR}/RELEASE": "v1.0.1\n"})
    assert baseline_problems(repo.path) == ["RELEASE v1.0.1 names no tag"]


def test_a_malformed_release_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.tag("v1.0")
    repo.commit({f"{BASELINE_DIR}/RELEASE": "v1.0\n"})
    assert baseline_problems(repo.path) == ["RELEASE 'v1.0' is not a vX.Y.Z tag name"]


def test_a_release_off_the_ancestry_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.run("checkout", "--quiet", "-b", "side")
    repo.commit({"SIDE": "x\n"})
    repo.tag("v9.0.0")
    repo.run("checkout", "--quiet", "main")
    repo.commit({f"{BASELINE_DIR}/RELEASE": "v9.0.0\n"})
    assert baseline_problems(repo.path) == ["RELEASE v9.0.0 is not an ancestor of HEAD"]


def test_an_extra_baseline_file_is_red(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.commit({f"{BASELINE_DIR}/ledger.toml": ""})
    assert baseline_problems(repo.path) == [
        (
            f"{BASELINE_DIR}/ holds ['RELEASE', 'cli.json', 'errors.json', 'ledger.toml', 'reports.json'], "
            "expected ['RELEASE', 'cli.json', 'errors.json', 'reports.json'] plus any of "
            "['RELEASE', 'cli.json', 'errors.json', 'reports.json']"
        )
    ]


def test_a_newer_release_tag_is_rotation_pending(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.tag("v1.1.0")
    repo.commit({"README": "more\n"})
    assert baseline_problems(repo.path) == [
        "rotation pending: v1.1.0 is newer than RELEASE v1.0.0; run `task contract:rotate TAG=v1.1.0`"
    ]


def test_the_newer_release_commit_itself_is_green(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.tag("v1.1.0")
    assert baseline_problems(repo.path) == []


def test_rotating_to_the_newer_release_is_green(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.commit({f"{GOLDEN_DIR}/cli.json": '{"doc": "cli.json", "release": 2}\n'})
    repo.tag("v1.1.0")
    rotate(repo, "v1.1.0")
    assert baseline_problems(repo.path) == []


def test_non_release_tags_never_count(tmp_path: Path) -> None:
    repo = released(tmp_path)
    repo.tag("backup/main-pre-finalize")
    repo.tag("v2.0.0-rc.1")
    repo.tag("0.3.1")
    repo.commit({"README": "more\n"})
    assert baseline_problems(repo.path) == []


# --- the `contract:rotate` task body itself ------------------------------------

TASKFILE = PROJECT_ROOT / "taskfiles" / "contract.taskfile.yml"
LEDGER = f"{CONTRACT_DIR}/ledger.toml"


def rotation_script() -> str:
    """The rotation step of `contract:rotate`, its template variables resolved as the taskfile declares them."""
    document = yaml.safe_load(TASKFILE.read_text(encoding="utf-8"))
    variables: dict[str, str] = {}
    for name, value in document["vars"].items():
        for known, resolved in variables.items():
            value = value.replace(f"{{{{.{known}}}}}", resolved)
        variables[name] = value
    script = document["tasks"]["rotate"]["cmds"][0]
    for name, value in variables.items():
        script = script.replace(f"{{{{.{name}}}}}", value)
    assert "{{" not in script and "refs/tags/$TAG" in script, (
        "the rotation body was not read whole"
    )
    return script


def run_rotation(
    repo: Repo, tag: str, extra_env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    env = {k: v for k, v in Repo.ENV.items() if k not in _GIT_REDIRECTS} | {"TAG": tag}
    env |= extra_env or {}
    return subprocess.run(
        ["bash", "-c", rotation_script()],
        cwd=repo.path,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )


def test_the_rotation_task_body_parses() -> None:
    parsed = subprocess.run(
        ["bash", "-n", "-c", rotation_script()],
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    assert parsed.returncode == 0, parsed.stderr


def test_the_rotation_task_writes_release_and_every_golden_of_the_tag(
    tmp_path: Path,
) -> None:
    repo = Repo(tmp_path)
    repo.commit(
        {**GOLDENS, **VENDOR_GOLDEN, LEDGER: "# format\n\n[[break]]\nroot = 1\n"},
        "release",
    )
    repo.tag("v1.0.0", annotated=True)
    done = run_rotation(repo, "v1.0.0")
    assert done.returncode == 0, done.stderr
    baseline = repo.path / BASELINE_DIR
    assert (baseline / "RELEASE").read_text(encoding="utf-8") == "v1.0.0\n"
    for name in golden_names(repo.path, "v1.0.0"):
        assert (baseline / name).read_bytes() == blob_at(
            repo.path, "v1.0.0", f"{GOLDEN_DIR}/{name}"
        ), name
    assert (repo.path / LEDGER).read_text(encoding="utf-8") == "# format\n\n"
    repo.commit({}, "chore(contract): rotate the baseline to v1.0.0")
    assert baseline_problems(repo.path) == []


def test_the_rotation_task_writes_a_golden_it_has_no_name_for(tmp_path: Path) -> None:
    repo = Repo(tmp_path)
    extra = {f"{GOLDEN_DIR}/config.json": '{"doc": "config.json"}\n'}
    repo.commit({**GOLDENS, **extra, LEDGER: "# format\n"}, "release")
    repo.tag("v1.0.0", annotated=True)
    done = run_rotation(repo, "v1.0.0")
    assert done.returncode == 0, done.stderr
    assert (repo.path / BASELINE_DIR / "config.json").is_file()
    repo.commit({}, "chore(contract): rotate the baseline to v1.0.0")
    assert baseline_problems(repo.path) == []


def test_rotating_to_a_tag_without_the_vendor_manifest_drops_the_old_copy(
    tmp_path: Path,
) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, **VENDOR_GOLDEN, LEDGER: "# format\n"}, "release")
    repo.tag("v1.0.0", annotated=True)
    assert run_rotation(repo, "v1.0.0").returncode == 0
    repo.commit({f"{GOLDEN_DIR}/vendor-manifest.json": None}, "drop the golden")
    repo.tag("v1.1.0", annotated=True)
    done = run_rotation(repo, "v1.1.0")
    assert done.returncode == 0, done.stderr
    assert not (repo.path / BASELINE_DIR / "vendor-manifest.json").exists()
    repo.commit({}, "chore(contract): rotate the baseline to v1.1.0")
    assert baseline_problems(repo.path) == []


def snapshot(repo: Repo) -> dict[str, bytes]:
    """Every file under the contract directory with its bytes: what a failed rotation must not change."""
    root = repo.path / CONTRACT_DIR
    return {
        str(path.relative_to(root)): path.read_bytes()
        for path in sorted(root.rglob("*"))
        if path.is_file()
    }


def test_rotating_to_a_tag_without_a_required_golden_changes_nothing(
    tmp_path: Path,
) -> None:
    repo = Repo(tmp_path)
    repo.commit({**GOLDENS, LEDGER: "# format\n\n[[break]]\nroot = 1\n"}, "release")
    repo.tag("v1.0.0", annotated=True)
    assert run_rotation(repo, "v1.0.0").returncode == 0
    repo.commit({f"{GOLDEN_DIR}/errors.json": None}, "drop the golden")
    repo.tag("v1.1.0", annotated=True)
    before = snapshot(repo)
    done = run_rotation(repo, "v1.1.0")
    assert done.returncode == 1 and "nothing written" in done.stderr
    assert snapshot(repo) == before


def test_a_copy_that_fails_midway_leaves_the_old_baseline_whole(
    tmp_path: Path,
) -> None:
    (tmp_path / "repo").mkdir()
    repo = Repo(tmp_path / "repo")
    repo.commit(
        {**GOLDENS, **VENDOR_GOLDEN, LEDGER: "# format\n\n[[break]]\nroot = 1\n"},
        "release",
    )
    repo.tag("v1.0.0", annotated=True)
    assert run_rotation(repo, "v1.0.0").returncode == 0
    repo.commit({f"{GOLDEN_DIR}/cli.json": '{"doc": "cli.json", "release": 2}\n'})
    repo.tag("v1.1.0", annotated=True)
    # A `git` that fails on the last golden, after the first ones were copied.
    shim = tmp_path / "bin" / "git"
    shim.parent.mkdir()
    shim.write_text(
        '#!/bin/sh\ncase "$*" in "cat-file blob "*vendor-manifest.json) echo boom >&2; exit 1;; esac\n'
        f'exec "{shutil.which("git")}" "$@"\n',
        encoding="utf-8",
    )
    shim.chmod(0o755)
    before = snapshot(repo)
    done = run_rotation(
        repo, "v1.1.0", {"PATH": f"{shim.parent}{os.pathsep}{os.environ['PATH']}"}
    )
    assert done.returncode != 0 and "boom" in done.stderr
    assert snapshot(repo) == before
    assert sorted(p.name for p in (repo.path / CONTRACT_DIR).iterdir()) == [
        "baseline",
        "ledger.toml",
    ]


def class_problems(repo: Path) -> list[str]:
    table = repo / CLASS_TABLE
    if not table.is_file():
        return [f"{CLASS_TABLE} is missing"]
    rows = tomllib.loads(table.read_text(encoding="utf-8")).get("schema", [])
    problems = []
    classed = set()
    for row in rows:
        path = row.get("path", "")
        classed.add(Path(path).name)
        if not (table.parent / path).is_file():
            problems.append(f"{CLASS_TABLE}: row path {path} does not exist")
        if row.get("direction") not in DIRECTIONS:
            problems.append(
                f"{CLASS_TABLE}: {path} has direction {row.get('direction')!r}"
            )
        if row.get("class") not in CLASSES:
            problems.append(f"{CLASS_TABLE}: {path} has class {row.get('class')!r}")
    for golden in sorted((repo / GOLDEN_DIR).glob("*.json")):
        if golden.stem not in UNCLASSED and golden.name not in classed:
            problems.append(
                f"{golden.name} has no [[schema]] row: add one to {CLASS_TABLE}"
            )
    return problems


def test_every_golden_has_a_class_row() -> None:
    assert class_problems(PROJECT_ROOT) == []


def test_a_golden_without_a_class_row_is_red(tmp_path: Path) -> None:
    contract = tmp_path / CONTRACT_DIR
    golden = tmp_path / GOLDEN_DIR
    contract.mkdir(parents=True)
    golden.mkdir(parents=True)
    (contract / "contract.toml").write_bytes((PROJECT_ROOT / CLASS_TABLE).read_bytes())
    for source in (PROJECT_ROOT / GOLDEN_DIR).glob("*.json"):
        (golden / source.name).write_bytes(source.read_bytes())
    assert class_problems(tmp_path) == []
    (golden / "unclassed.json").write_text("{}\n", encoding="utf-8")
    problems = class_problems(tmp_path)
    assert len(problems) == 1
    assert "unclassed.json" in problems[0] and "contract.toml" in problems[0]


def test_the_class_table_parses_and_carries_no_state_class() -> None:
    doc = tomllib.loads((PROJECT_ROOT / CLASS_TABLE).read_text(encoding="utf-8"))
    rows = doc["schema"]
    assert len({row["path"] for row in rows}) == len(rows)
    assert not [row for row in rows if "state" in (row["class"], row["document"])]
    assert not {Path(row["path"]).stem for row in rows} & UNCLASSED


def test_the_ledger_merges_by_union() -> None:
    done = git(PROJECT_ROOT, "check-attr", "merge", f"{CONTRACT_DIR}/ledger.toml")
    assert done.stdout.decode().strip().endswith("merge: union")


def test_a_failed_publish_that_cannot_restore_keeps_the_old_baseline(
    tmp_path: Path,
) -> None:
    (tmp_path / "repo").mkdir()
    repo = Repo(tmp_path / "repo")
    repo.commit({**GOLDENS, LEDGER: "# format\n\n[[break]]\nroot = 1\n"}, "release")
    repo.tag("v1.0.0", annotated=True)
    assert run_rotation(repo, "v1.0.0").returncode == 0
    old_files = snapshot(repo)
    repo.commit({f"{GOLDEN_DIR}/cli.json": '{"doc": "cli.json", "release": 2}\n'})
    repo.tag("v1.1.0", annotated=True)
    # An `mv` that refuses every move onto the baseline: the publish rename and the restore.
    shim = tmp_path / "bin" / "mv"
    shim.parent.mkdir()
    shim.write_text(
        '#!/bin/sh\nfor last; do :; done\ncase "$last" in */baseline) exit 1;; esac\n'
        f'exec "{shutil.which("mv")}" "$@"\n',
        encoding="utf-8",
    )
    shim.chmod(0o755)
    done = run_rotation(
        repo, "v1.1.0", {"PATH": f"{shim.parent}{os.pathsep}{os.environ['PATH']}"}
    )
    kept = repo.path / CONTRACT_DIR / ".baseline-old"
    assert done.returncode == 1
    assert not (repo.path / CONTRACT_DIR / "baseline").exists()
    old_baseline = {
        name.removeprefix("baseline/"): data
        for name, data in old_files.items()
        if name.startswith("baseline/")
    }
    assert old_baseline
    assert {
        str(p.relative_to(kept)): p.read_bytes() for p in kept.rglob("*") if p.is_file()
    } == old_baseline
