# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The generated `spawn.child_environment` builds the child environment of every shared spawn case."""

import json
import unittest

import harness  # registered by run.py
from ocx_sdk_golden import spawn


class SpawnConformance(unittest.TestCase):
    """Each case of `spawn/cases.json` is one subtest."""

    def test_child_environment_of_every_case(self) -> None:
        """Parent, caller pairs and pin go in; the child pairs come out, compared without regard to order."""
        document = json.loads(harness.SPAWN_CASES.read_text(encoding="utf-8"))
        self.assertGreaterEqual(len(document["cases"]), 8, "the spawn corpus shrank below its floor")
        for case in document["cases"]:
            with self.subTest(case=case["name"]):
                actual = spawn.child_environment(
                    [tuple(pair) for pair in case["parent"]],
                    [tuple(pair) for pair in case["caller"]],
                    case["binary"],
                )
                self.assertEqual(sorted(tuple(pair) for pair in actual), sorted(tuple(pair) for pair in case["child"]))


if __name__ == "__main__":
    unittest.main()
