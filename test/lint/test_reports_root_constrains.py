"""The published `reports` schema constrains a bare instance.

The document root once held only `$defs`, so `null`, `{}` and a string all validated. The root
now states `type: object` and `required: [schema_version]`; never `anyOf`.
"""

from __future__ import annotations

import json
from pathlib import Path

import jsonschema
import pytest

GOLDEN = (
    Path(__file__).resolve().parents[2]
    / "crates"
    / "ocx_schema"
    / "tests"
    / "golden"
    / "reports.json"
)


@pytest.fixture(scope="module")
def validator() -> jsonschema.Draft202012Validator:
    return jsonschema.Draft202012Validator(
        json.loads(GOLDEN.read_text(encoding="utf-8"))
    )


@pytest.mark.parametrize("instance", [None, {}, "x", []])
def test_a_bare_instance_is_rejected(validator, instance) -> None:
    assert not validator.is_valid(instance)


def test_a_versioned_instance_is_accepted(validator) -> None:
    assert validator.is_valid({"schema_version": 1})


def test_root_is_not_a_union() -> None:
    assert "anyOf" not in json.loads(GOLDEN.read_text(encoding="utf-8"))
