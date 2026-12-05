# Acceptance limits per platform

Each profile directory holds `SUITE_FLOOR`, `SKIP_CEILING` and `XFAIL_CEILING`, one integer per file. A ceiling is
the count the merged acceptance job measured, so the file cannot carry the run it came from. This table does.

Read the numbers off the `accept floor:` line of the merged acceptance job of a `verify-deep.yml` run. A change to a
ceiling updates its row in the same commit.

| Profile | `SKIP_CEILING` | `XFAIL_CEILING` | Measured in |
|---|---|---|---|
| `macos` | 555 | 4 | `verify-deep.yml` run 47491753329, `Acceptance (macOS) / merged`: 5266 cases, 555 skipped, 3 xfailed |
| `windows` | 2044 | 2 | `verify-deep.yml` run 47491753329, `Acceptance (Windows) / merged`: 5266 cases, 2044 skipped, 2 xfailed |

The run's head is `4cb63afe`, the second push of the patch and config v2 branch.
