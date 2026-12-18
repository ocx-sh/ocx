# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The generated package decodes every case of the shared conformance corpus to its `expect.json`.

Reference semantics: `tests/conformance.rs`. A report root maps to `types.<root>`; an unpublished root is a failure.
"""

import json
import unittest
from pathlib import Path
from typing import Any

import harness  # registered by run.py
from ocx_sdk_golden import CommandError, ContractMismatchError, Failed, Raw, Success, contract, types
from ocx_sdk_golden import exit as sdk_exit


def pointer(document: Any, path: str) -> tuple[bool, Any]:
    """Resolve a JSON pointer; return whether it exists and its value."""
    node = document
    for part in path.split("/")[1:]:
        part = part.replace("~1", "/").replace("~0", "~")
        if isinstance(node, dict) and part in node:
            node = node[part]
        elif isinstance(node, list) and part.isdigit() and int(part) < len(node):
            node = node[int(part)]
        else:
            return False, None
    return True, node


class DecodeConformance(unittest.TestCase):
    """One subtest per case directory that holds an `expect.json`."""

    def test_every_case(self) -> None:
        """Run the five checks of the corpus README over each case."""
        expect_paths = sorted(harness.CORPUS.glob("*/expect.json"))
        self.assertGreaterEqual(len(expect_paths), 35, "the corpus shrank below its floor")
        for expect_path in expect_paths:
            with self.subTest(case=expect_path.parent.name):
                self.check(expect_path.parent)

    def check(self, case: Path) -> None:
        """Check one case: refusal, decode, unknowns, fields, absent, then the outcome path."""
        instance_bytes = (case / "instance.json").read_bytes()
        instance = json.loads(instance_bytes)
        expect = json.loads((case / "expect.json").read_text(encoding="utf-8"))
        root = expect["root"]
        code = types.ExitCode.from_value(expect["exit_code"])
        raw = Raw(exit_code=code, stdout=instance_bytes, stderr=b"", command="conformance")
        root_type = getattr(types, root)

        if expect["decode"] == "refused":
            self.assertEqual(expect["error"], "contract_mismatch")
            with self.assertRaises(ContractMismatchError):
                contract.decode_root(root, instance)
            with self.assertRaises(ContractMismatchError):
                raw.outcome(root_type)
            return

        decoded = contract.decode_root(root, instance)
        self.assertIsNotNone(decoded, f"decode_root did not publish the root {root}")
        assert decoded is not None
        self.assertEqual(decoded.unknowns(), expect.get("unknown", []))
        again = decoded.to_json()
        for path, value in expect.get("fields", {}).items():
            self.assertEqual(pointer(again, path), (True, value), path)
        for path in expect.get("absent", []):
            self.assertFalse(pointer(again, path)[0], f"{path} is set; an unset optional must stay absent")

        match expect["outcome"]:
            case "success":
                outcome = raw.outcome(root_type)
                self.assertIsInstance(outcome, Success)
            case "failed_with_report":
                outcome = raw.outcome(root_type)
                assert isinstance(outcome, Failed)
                self.assertEqual(outcome.exit_code, code)
            case "error_document":
                self.check_error_document(raw, root_type, code, instance, expect)
            case other:
                self.fail(f"unknown outcome {other}")

    def check_error_document(
        self,
        raw: Raw,
        root_type: type,
        code: types.ExitCode | types.Unknown[int],
        instance: Any,
        expect: dict[str, Any],
    ) -> None:
        """Raise the class `error_class` selects; an unknown slug stays `Unknown[str]`."""
        with self.assertRaises(CommandError) as caught:
            raw.outcome(root_type)
        error = caught.exception
        self.assertIsInstance(error, sdk_exit.error_class(code))
        self.assertEqual(error.exit_code, code)
        if "/error/detail" in expect.get("unknown", []):
            assert isinstance(error.detail, types.Unknown)
            self.assertEqual(error.detail.value, instance["error"]["detail"])


if __name__ == "__main__":
    unittest.main()
