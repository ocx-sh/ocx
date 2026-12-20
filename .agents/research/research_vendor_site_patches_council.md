# Research: what a patch freeze pins for a vendored tree, council of three seats

## Metadata

**Date:** 2026-12-20
**Domain:** packaging
**Triggered by:** [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), discussion `.agents/discussions/vendor-site-patches.md`
**Expires:** 2027-06-20

## Direct Answer

Question put to three blind seats (premortem, operability, simplicity): what must a freeze pin, and how do facts reach a vendor run, so a vendored tree is identical on every machine of one site while one repository builds at several sites.

Options: O1 the snapshot records the folded `[facts]`; O2 the snapshot records the applied patches per package and platform; O3 both; O4 the snapshot is unchanged and facts are a separate input per site.

| Seat | Ranking | Main reason |
|---|---|---|
| Premortem | O4, O1, O3, O2 | O4 alone stays correct across several sites and across platforms with no new committed file |
| Simplicity | O4, O1, O2, O3 | O4 has no format change and one code path shared with `ocx exec` |
| Operability | O2, O3, O1, O4 | Only a recorded outcome answers "why did this tool not get its license server" from a file |

Synthesis by the orchestrator: keep the snapshot format as it is (O4), and write the applied patches per package into the vendor manifest. The manifest is an output of the run, not a pin, so it answers the operability seat's inspection point without the cross-platform and several-site failures of O2.

## Agreements

- All four options share one base step: `compose_vendor` (`crates/ocx_package_manager/src/tasks/resolve.rs:605`) calls `build_site_patch_set` (`:734`) behind the opt-in.
- O2 and O3 fail when a developer freezes on macOS and the workers are Linux, because a freeze evaluates for the host platform only. They need a freeze per platform and a new replay path beside `build_site_patch_set_v2` (`resolve.rs:943`).
- O1, O2 and O3 make the snapshot specific to one site. A repository built at N sites then carries N snapshot files.
- O1, O2 and O3 put site values or internal hostnames into a committed file.

## Where the seats diverge

- Operability ranks O4 last: nothing detects a machine whose facts differ, and the failure shows only as a tool without its license server.
- Premortem names the same weakness and a safeguard: an opted-in vendor run writes a digest of the folded facts and the rule set digests into the vendor manifest, and rules_ocx can compare it against a declared value.
- Simplicity accepts the weakness and leaves detection to the ruleset's declared-input hash.

## negative

- No seat located the code that folds `[facts]` from config.
- Not checked: whether `SnapshotDocument::parse` (`crates/ocx_package_manager/src/patch/snapshot.rs:133`) rejects unknown fields; whether `ocx patch freeze` can take a platform; how rules_ocx would carry a second declared input; how strict and `required` failures surface in a vendor run.
- Sizes are estimates from reading, not measurements.
