# Acceptance limits per platform

Each profile directory holds `SUITE_FLOOR`, `SKIP_CEILING` and `XFAIL_CEILING`, one integer per file. A ceiling is
the count the merged acceptance job measured, so the file cannot carry the run it came from. This table does.

The per-command success floor of `scripts/conformance_floor.py` fails a run on the default profile (`test/`) only; a
platform profile prints the report leaves it did not observe, since its host skips cases it cannot run.

Read the numbers off the `accept floor:` line of the merged acceptance job: of a `verify-deep.yml` run, or of a
`release-readiness.yml` run for a `*-release` profile. A change to a ceiling updates its row in the same commit.

| Profile | `SKIP_CEILING` | `XFAIL_CEILING` | Measured in |
|---|---|---|---|
| `macos` | 602 | 4 | `verify-deep.yml` run 53172088228, `Acceptance (macOS) / merged`: 597 skipped, plus 5 cases added since |
| `windows` | 2415 | 2 | `verify-deep.yml` run 53172088228, `Acceptance (Windows) / merged`: 2399 skipped, plus 16 cases added since |
| `linux-release` | 1313 | 5 | `release-readiness.yml` run 53295455252: 1312 skipped on x64, 1313 on arm64 |
| `macos-release` | 1611 | 4 | the same run: 1611 skipped on arm64, 1610 on x64 |
| `windows-release` | 3350 | 2 | the same run, x64 |
| `windows-arm64-release` | 3702 | 2 | the same run, arm64 |

The head of run 47491753329 is `4cb63afe`, the second push of the patch and config v2 branch. The head of run
47552276091 is `bd6a40fd`, the first push of the telemetry hardening branch: 11 new cases skip on `win32` (three
telemetry doc scripts, six trace-context cases driven through POSIX tools, two cases whose child is the POSIX
`true` command), and no case that ran before skips now.

The head of run 47733605998 is `8b4fe2de`, the second push of the fleet guides branch. It adds 45 cases, and 44 of
them skip on `win32` because their modules skip there as a whole: 25 doc scripts in `tests/test_doc_scripts.py`, 14
harness cases in `tests/test_doc_scripts_executor.py` and 5 cases of the new fixture state in
`tests/test_state_providers.py`. No case that ran before skips now.

The head of run 47758044937 is `f94b14af`, the first push of the verify trust fixes branch, which predates the fleet
guides cases. Nine new cases skip on both hosts: the runners have no Docker, and each case takes the `sigstore_stack`
fixture, which skips on `OCX_TEST_NO_DOCKER=1` (eight in `test_publisher_trust.py`,
`test_verify_names_the_offered_platforms_on_a_libc_mismatch` in `test_install_libc.py`). That run measured 2064 on
Windows, against 2055 before it. No case that ran before skips now.

The head of run 47802074899 is `aba61453`, the first push of the `default` env modifier branch, which predates the
verify trust fixes cases. It adds 39 cases, and 25 of them skip on `win32`: twenty in `test_exec_modes.py` probe
through POSIX `sh`, four shell hook cases drive bash, and one vendored-launcher case is marked `posix_only`. That run
measured 2124 on Windows, against 2099 before it. No case that ran before skips now. The `windows-release` ceiling
rose by the same 25 and is not measured by that run.

The five cases added to `test_sigstore_instances.py` for the Sigstore instance fallback take the `sigstore_stack`
fixture, so they skip on every Docker-less profile. The `macos`, `macos-release`, `windows` and `windows-release`
ceilings each rose by five for them.

`test_verify_reports_a_variant_mismatch_as_not_offered` in `test_install_libc.py` takes the same fixture. The same
four ceilings each rose by one for it.

The `flag-drive-relative` case in `test_exec_layering.py` runs on Windows only, so the `macos` and `macos-release`
ceilings rose by one more. The head of run 48155811313 is `04bac796`, the first push of the fix branch for issues
839, 840 and 837. It measured 571 on macOS and 2139 on Windows. The two release ceilings rose by the same seven and
six and are not measured by that run.

The head of run 49322079933 is `d678eec5`, the interface freeze series. It measured 579 on macOS and 2168 on Windows.
The nightly run 49141248671 on the commit below that series measured 573 and 2141, two over each ceiling: the commits
since run 48155811313 added cases that skip on a host without Docker.

Against that nightly, six new cases skip on both hosts because they take the `sigstore_stack` fixture: one in
`test_sbom.py`, two in `test_trust_policy.py` and three in `test_trust_policy_signers.py`. On `win32` 25 more new
cases skip: eight in `test_plugin_dispatch.py` and one in `test_exit_codes.py` drive a bash plugin script, six in
`test_login_deprecated_probe.py` isolate `DOCKER_CONFIG` with POSIX paths, five in `test_config_paths.py` set the
child's home through `HOME`, three in `test_self_setup.py` assume POSIX `sh`, and one each in
`test_shell_reconcile.py` and `test_update_config.py`. Four cases that skipped on `win32` are renamed or replaced by
four of those 25. No case that ran before skips now. The two release ceilings rose by the same 8 and 29 and are not
measured by that run.

The head of run 50813729260 is `104408cd`, the first push of the vendor site patches branch. It measured 2201 on
Windows and stayed at 579 on macOS. The branch adds 39 cases, and 33 of them skip on `win32`: they carry `posix_only`
in `tests/test_vendor_parity.py`. Most read a vendored launcher's environment through a POSIX shell probe. About a
third only assert that a vendor run is refused and share the probe's fixture package; those could run on `win32` and
have not been tried there. No case that ran before skips now. The Windows release ceiling rose by the same 33 and is not measured by that run.

`test_nushell_leaves_the_order_of_an_inherited_session_path_alone` in `test_shell_activation.py` skips on `win32`
because its module does. The `windows` and `windows-release` ceilings each rose by one for it.

`test_the_first_prompt_keeps_a_value_the_profile_sets_after_ocx` in `test_shell_activation.py` has five cases, one per
shell with a prompt hook. All five skip on `win32` because the module does, and
`test_a_nested_shell_that_resets_path_gets_the_global_toolchain_back` in `test_toolchain_activate.py` skips there too:
the `windows` and `windows-release` ceilings each rose by six. The macOS runners have no fish and no elvish, so the
`macos` and `macos-release` ceilings each rose by two.

`test_a_new_terminal_prints_nothing_before_the_first_keystroke` in `test_shell_activation.py` has six cases, one per
shell with a prompt hook, nushell included. All six skip on `win32` because the module does: the `windows` and
`windows-release` ceilings each rose by six. The macOS runners have no fish and no elvish, so the `macos` and
`macos-release` ceilings each rose by two. The two release ceilings are not measured by a run.

The runner cache branch adds 57 cases that skip on `win32`, because they check POSIX modes, links, signals or a shell
command: 24 in `test_package_test.py`, 14 in `test_read_only_removal.py`, eight in `test_blob_cache.py`, four in
`test_exec_clean_home.py`, two each in `test_patches.py` and `test_runner_cache.py`, and one each in `test_exec_rm.py`,
`test_vendor.py` and `test_package_vendor.py`. The `windows` and `windows-release` ceilings each rose by 57. One of them reads a macOS code signature and carries the smoke
marker, so the Linux and the `windows-smoke` ceilings rose by one.

Four cases of `test_package_test.py` check POSIX signals and skip on `win32`: three of
`test_a_signal_ends_the_command_a_script_runs` and one of `test_an_interrupt_on_a_terminal_reaches_the_command_once`.
The `windows` and `windows-release` ceilings each rose by four.

`test_a_signal_sent_to_ocx_reaches_the_plugin` checks a POSIX signal and skips on `win32`. The `windows` and
`windows-release` ceilings each rose by one.

The cache limits branch adds 71 cases, one of them a smoke case, so the smoke floors rose by one. 26 of the 71 skip
on `win32`, because they check POSIX permissions, run a Linux container, read `/proc` or name a file with control
characters. 11 skip on macOS: ten in `test_cache_read_only.py` run a container and one in `test_cache_processes.py`
reads `/proc`. The `windows` ceiling rose by 26 and the `macos` ceiling by 11. Release bytes also skip the 10 cases
of `test_cache_processes.py` that drive a testing seam. The `linux-release` ceiling rose by 10, the
`macos-release` ceiling by 21 and the `windows-release` ceiling by 36. None of these is measured by a run.

`test_a_directory_that_cannot_be_listed_does_not_stop_the_prune` checks a POSIX mode and skips on `win32`. The
`windows` and `windows-release` ceilings each rose by one.

The two cases of `test_a_kill_of_ocx_ends_the_command` need a Linux kernel setting and skip on `win32` and macOS. The
`macos`, `macos-release`, `windows` and `windows-release` ceilings each rose by two.

The branch that chooses the OCX version per project adds the `test_use_version*.py` modules. One case of
`test_streams_and_interrupts` checks what only Windows does and carries the smoke marker, so the Linux, `macos` and
both smoke ceilings each rose by one: its signal case skips on `win32` instead. The `windows` ceiling rose by four, for
that signal case, `test_a_named_project_counts_in_a_deleted_directory` and two cases that read a terminal:
`test_the_first_download_shows_progress` and `test_a_terminal_says_ocx_moved`. 607 cases start a second OCX through a
testing seam, so release bytes skip them, and the three release ceilings each rose by 607. The release numbers are
counted on Linux with `OCX_TEST_RELEASE_BINARY` set and are not measured by a run.

`test_shell_notices.py` drives a live shell, and all 90 of its cases that run on macOS skip on `win32`. One new case of
`test_use_version_hook.py` starts a second OCX through a testing seam, so release bytes skip it. The `windows` ceiling
rose by 90, the `windows-release` ceiling by 91 and the `macos-release` ceiling by one. The release numbers are not
measured by a run.

Nine more cases of `test_shell_notices.py` cover a state another ocx version wrote and a failing reconcile on nushell. All
nine skip on `win32` because the module does. Two of them drive elvish, which no runner has, and two drive zsh, which the
Linux runner lacks. The `windows` and `windows-release` ceilings each rose by nine, the `macos` and `macos-release`
ceilings by two, and the Linux and `linux-release` ceilings by four. The release numbers are not measured by a run.

`test_an_unreadable_local_place_is_not_the_reported_refusal` and
`test_a_read_only_home_without_a_kept_signature_still_runs` in `test_publisher_trust_offline.py` need permission bits
the host enforces, so they skip on `win32`. The `windows` and `windows-release` ceilings each rose by two.

`test_clean_deletes_nothing_while_a_list_cannot_be_read` and
`test_a_held_list_lock_warns_an_install_and_fails_an_import` in `test_referrer_storage.py` need permission bits or a
POSIX lock, so they skip on `win32`. The `windows` and `windows-release` ceilings each rose by two. Three cases of
`test_referrer_storage_mixed.py` run against a registry without the Referrers API, which needs Docker, so the same two
ceilings and the `macos` and `macos-release` ceilings each rose by three.

Windows arm64 has its own release profile, `windows-arm64-release`, because signing cases skip there: `cosign` has no build
for that platform.

`release-readiness.yml` run 53226155078 measured the four release ceilings. Its numbers replace the counted release numbers
above, except for the cases of `test_publisher_trust_offline.py`, `test_referrer_storage.py` and
`test_referrer_storage_mixed.py`, which are newer than the run. The head of that run is `11b201fb`. The `verify-deep.yml` run
53226152198 on the same commit skipped 599 cases on macOS and 2408 on Windows x64. The release run skipped the same cases,
plus 1007 and 933 that drive a testing seam, which release bytes lack. No case skips for another reason.

Two newer cases of `test_use_version.py` drive a testing seam, so the four release ceilings each rose by two. On Windows
arm64, 226 newer cases of the publisher trust, referrer storage and offline verify modules sign with a `cosign` key pair, so
they skip there. Seven of them are the cases that skip on every Windows host.

`release-readiness.yml` run 53295455252 then measured all four with those cases in. Its head is `880b908b`, the same tree as
`04047b20` on `main`. The counted numbers were right except for Windows arm64, which skipped one case more than counted. No
case that ran before skips there now.
