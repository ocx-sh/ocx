# Acceptance limits per platform

Each profile directory holds `SUITE_FLOOR`, `SKIP_CEILING` and `XFAIL_CEILING`, one integer per file. A ceiling is
the count the merged acceptance job measured, so the file cannot carry the run it came from. This table does.

Read the numbers off the `accept floor:` line of the merged acceptance job of a `verify-deep.yml` run. A change to a
ceiling updates its row in the same commit.

| Profile | `SKIP_CEILING` | `XFAIL_CEILING` | Measured in |
|---|---|---|---|
| `macos` | 569 | 4 | `verify-deep.yml` run 47195953083, `Acceptance (macOS) / merged`: 4859 cases, 569 skipped, 3 xfailed |
| `windows` | 1983 | 2 | `verify-deep.yml` run 47195953083, `Acceptance (Windows) / merged`: 4859 cases, 1983 skipped, 2 xfailed |

The run's head, `c630c99a`, is the tree of `e43be9c5` before a rebase.
