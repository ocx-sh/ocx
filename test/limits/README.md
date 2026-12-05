# Acceptance limits per platform

Each profile directory holds `SUITE_FLOOR`, `SKIP_CEILING` and `XFAIL_CEILING`, one integer per file. A ceiling is
the count the merged acceptance job measured, so the file cannot carry the run it came from. This table does.

Read the numbers off the `accept floor:` line of the merged acceptance job of a `verify-deep.yml` run. A change to a
ceiling updates its row in the same commit.

| Profile | `SKIP_CEILING` | `XFAIL_CEILING` | Measured in |
|---|---|---|---|
| `macos` | 555 | 4 | `verify-deep.yml` run 47491753329, `Acceptance (macOS) / merged`: 5266 cases, 555 skipped, 3 xfailed |
| `windows` | 2055 | 2 | `verify-deep.yml` run 47552276091, `Acceptance (Windows) / merged`: 5327 cases, 2055 skipped, 2 xfailed |

The head of run 47491753329 is `4cb63afe`, the second push of the patch and config v2 branch. The head of run
47552276091 is `bd6a40fd`, the first push of the telemetry hardening branch: 11 new cases skip on `win32` (three
telemetry doc scripts, six trace-context cases driven through POSIX tools, two cases whose child is the POSIX
`true` command), and no case that ran before skips now.
