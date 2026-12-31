# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A chosen OCX version starts with a released ``ocx``, which has none of the testing seams.

The other modules about ``use-version`` point OCX at a test image, count its starts or start a second build,
all through testing seams, so the run against release binaries skips them. These rows need none of the three:
the local package index stands in for ``ocx.sh``, and what gets started records its own calls.

Expected values come from ``adr_ocx_version_selection.md``.
"""

from __future__ import annotations

import json
from collections.abc import Iterator, Mapping
from pathlib import Path

import pytest

from src import static_index
from src.runner import OcxRunner
from src.use_version import (
    Published,
    ServedImage,
    install_version,
    program_files,
    recorded,
    run_limited,
    self_table,
    write_project,
    write_stand_in,
)

pytestmark = pytest.mark.command("version")

_VERSION = "0.9.1"
_EXIT_CODE = 7
# Words that a careless forwarding changes: empty, with a space, with a quote, and OCX's own option behind the
# command, where it belongs to the command.
_LINE = ["new-command", "", "a b", 'q"q', "--use-version", "z", "--", "-l"]


class ReleasedImage(ServedImage):
    """Offered under the real name ``ocx.sh/ocx/cli``, which a release binary cannot be told to replace."""

    def __init__(
        self, ocx: OcxRunner, work: Path, server: static_index.StaticIndexServer
    ) -> None:
        super().__init__(ocx, work, server)
        self.namespace, self.identifier = "ocx.sh", "ocx.sh/ocx/cli"

    def write_index(self, root: Path, tags: Mapping[str, Published]) -> None:
        """The two-part name ``ocx/cli`` of the index and the one-part repository of the registry differ."""
        static_index.write_config(root)
        objects = root / "p" / "ocx" / "cli" / "o" / "sha256"
        objects.mkdir(parents=True, exist_ok=True)
        rows = {}
        for tag, published in tags.items():
            digest = published.digest.removeprefix("sha256:")
            (objects / f"{digest}.json").write_bytes(published.body)
            rows[tag] = {
                "content": published.digest,
                "observed": "2026-01-01T00:00:00Z",
            }
        document = {
            "repository": f"oci://{self.registry}/{self.repository}",
            "tags": rows,
        }
        (root / "p" / "ocx" / "cli.json").write_text(
            json.dumps(document), encoding="utf-8"
        )


@pytest.fixture()
def image(ocx: OcxRunner, tmp_path: Path) -> Iterator[ReleasedImage]:
    root = tmp_path / "index"
    root.mkdir()
    static_index.write_config(root)
    with static_index.running(root) as server:
        made = ReleasedImage(ocx, tmp_path / "image", server)
        made.apply(ocx)
        ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
        seams = [name for name in ocx.env if name.startswith("__OCX_TESTING")]
        assert not seams, "a release binary ignores these"
        yield made


@pytest.mark.parametrize("source", ["project", "option", "variable"])
def test_the_chosen_version_gets_the_line_as_typed(
    ocx: OcxRunner, tmp_path: Path, image: ReleasedImage, source: str
) -> None:
    """It starts once, gets every word unchanged, and its exit code comes back."""
    log = tmp_path / "calls.jsonl"
    program, _ = write_stand_in(
        tmp_path / "stand-in", version=_VERSION, exit_code=_EXIT_CODE, log=log
    )
    published = image.publish(_VERSION, program_files(program))
    directory = tmp_path / "app"
    env, words = dict(ocx.env), list(_LINE)
    if source == "project":
        table = self_table(_VERSION, _VERSION, published.digest)
        write_project(ocx, directory, use_version=_VERSION, lock_self=table)
    else:
        write_project(ocx, directory)
        if source == "option":
            words = ["--use-version", _VERSION, *words]
        else:
            env["OCX_USE_VERSION"] = _VERSION

    done = run_limited([ocx.binary, *words], env=env, cwd=directory)

    assert [call["argv"] for call in recorded(log)] == [_LINE], done.stderr
    assert done.returncode == _EXIT_CODE, done.stderr


def test_a_started_release_does_not_start_another(
    ocx: OcxRunner, tmp_path: Path, image: ReleasedImage
) -> None:
    """The copy in the store finds the same variable and runs the command itself."""
    published = image.publish("0.9.9", program_files(ocx.binary))
    install_version(ocx, image.ref(published.digest))

    done = run_limited(
        [ocx.binary, "--log-level", "debug", "--format", "json", "about"],
        env={**ocx.env, "OCX_USE_VERSION": published.digest},
        cwd=tmp_path,
    )

    assert done.returncode == 0, done.stderr
    assert json.loads(done.stdout)["ocx_home"], done.stdout
    starts = [line for line in done.stderr.splitlines() if "Starting OCX " in line]
    assert len(starts) == 1, done.stderr


def test_an_unknown_version_starts_nothing(
    ocx: OcxRunner, tmp_path: Path, image: ReleasedImage
) -> None:
    image.publish(_VERSION, program_files(ocx.binary))

    done = run_limited(
        [ocx.binary, "--use-version", "0.9.77", "version"], env=ocx.env, cwd=tmp_path
    )

    assert done.returncode == 79, done.stderr
    assert done.stdout == ""
    assert "0.9.77" in done.stderr
