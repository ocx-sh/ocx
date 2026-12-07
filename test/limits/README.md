# Acceptance limits per platform

Each profile directory holds `SUITE_FLOOR`, `SKIP_CEILING` and `XFAIL_CEILING`, one integer per file. A ceiling is
the count the merged acceptance job measured, so the file cannot carry the run it came from. This table does.

Read the numbers off the `accept floor:` line of the merged acceptance job of a `verify-deep.yml` run. A change to a
ceiling updates its row in the same commit.

| Profile | `SKIP_CEILING` | `XFAIL_CEILING` | Measured in |
|---|---|---|---|
| `macos` | 555 | 4 | `verify-deep.yml` run 47491753329, `Acceptance (macOS) / merged`: 5266 cases, 555 skipped, 3 xfailed |
| `windows` | 2099 | 2 | `verify-deep.yml` run 47733605998, `Acceptance (Windows) / merged`: 5372 cases, 2099 skipped, 2 xfailed |

The head of run 47491753329 is `4cb63afe`, the second push of the patch and config v2 branch. The head of run
47552276091 is `bd6a40fd`, the first push of the telemetry hardening branch: 11 new cases skip on `win32` (three
telemetry doc scripts, six trace-context cases driven through POSIX tools, two cases whose child is the POSIX
`true` command), and no case that ran before skips now.

The head of run 47733605998 is `8b4fe2de`, the second push of the fleet guides branch. It adds 45 cases, and 44 of
them skip on `win32` because their modules skip there as a whole: 25 doc scripts in `tests/test_doc_scripts.py`, 14
harness cases in `tests/test_doc_scripts_executor.py` and 5 cases of the new fixture state in
`tests/test_state_providers.py`. No case that ran before skips now.
