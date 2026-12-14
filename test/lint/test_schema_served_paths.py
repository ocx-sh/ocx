"""Every served schema path equals the path its golden's ``$id`` names.

An editor resolves ``https://ocx.sh/schemas/<kind>/vN.json``; a genrule out, the
website taskfile list or the website index test that spells another path serves a
404 there.  The goldens are the authority; ``cli``, ``cli-schema`` and ``index`` are not served.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
GOLDEN = ROOT / "crates/ocx_schema/tests/golden"
PATH_RE = re.compile(r"\b[a-z][a-z-]*/v\d+\.json\b")


def _id_path_by_kind() -> dict[str, str]:
    paths = {}
    for golden in GOLDEN.glob("*.json"):
        if golden.stem in ("cli", "cli-schema", "index", "surface"):
            continue
        schema_id = json.loads(golden.read_text(encoding="utf-8"))["$id"]
        prefix = "https://ocx.sh/schemas/"
        assert schema_id.startswith(prefix), (
            f"{golden.name}: unexpected $id {schema_id}"
        )
        paths[golden.stem] = schema_id[len(prefix) :]
    return paths


def _id_paths() -> set[str]:
    return set(_id_path_by_kind().values())


def _quoted_paths(text: str) -> set[str]:
    return set(PATH_RE.findall(text))


def test_goldens_name_eleven_paths() -> None:
    assert len(_id_paths()) == 11


def test_bazel_outs_equal_id_paths() -> None:
    text = (ROOT / "crates/ocx_schema/BUILD.bazel").read_text(encoding="utf-8")
    outs = set(re.findall(r'^\s+"schemas/([a-z-]+/v\d+\.json)",$', text, re.MULTILINE))
    assert outs == _id_paths()


def test_bazel_genrule_writes_each_kind_to_its_id_path() -> None:
    text = (ROOT / "crates/ocx_schema/BUILD.bazel").read_text(encoding="utf-8")
    written = dict(
        re.findall(
            r"\$\(location :ocx_schema_bin\) ([a-z0-9-]+) > \$\(location schemas/([a-z-]+/v\d+\.json)\)",
            text,
        )
    )
    assert written == _id_path_by_kind()


def test_website_taskfile_expected_equals_id_paths() -> None:
    text = (ROOT / "website/schema.taskfile.yml").read_text(encoding="utf-8")
    block = text.split("expected='", 1)[1].split("'", 1)[0]
    assert _quoted_paths(block) == _id_paths()


def test_website_index_test_published_equals_id_paths() -> None:
    text = (ROOT / "website/tests/schemas-index.test.mjs").read_text(encoding="utf-8")
    block = text.split("const PUBLISHED = [", 1)[1].split("];", 1)[0]
    assert _quoted_paths(block) == _id_paths()


def test_machine_interface_page_links_equal_id_paths() -> None:
    text = (ROOT / "website/src/content/docs/reference/machine-interface.md").read_text(
        encoding="utf-8"
    )
    linked = set(
        re.findall(
            r"^\[schema-[a-z0-9-]+\]: https://ocx\.sh/schemas/([a-z-]+/v\d+\.json)$",
            text,
            re.MULTILINE,
        )
    )
    assert linked, "the page carries no schema link definitions"
    expected = _id_paths()
    assert linked == expected, (
        f"missing from the page: {sorted(expected - linked)}; "
        f"extra on the page: {sorted(linked - expected)}"
    )
