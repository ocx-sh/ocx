# Discussion: Vendored launchers follow `ocx exec`, and the manifest follows the report vocabulary

State: handed-off → loop · Updated: 2026-12-01
Ratified: 2026-12-01 → loop
Confidence: ratified by the owner on 2026-12-01. Claude gave the six-part restate and asked for an explicit yes; the owner answered by running `/hex-loop` on this file with the words "make sure that we adopt our previous PRs and that you include all required permissions". Claude took that as the yes and as the answer to the one assumption in the restate, that the work lands in the two existing pull requests. The owner's own rulings are quoted in the table under Decisions. Positions marked "Claude" in the current draft and the entries under Open questions were not ruled on and go to the loop as its docket. Research vintage 2026-12-01: two Bazel measurements on 9.2.0 and reads of the code at commit 3351b3f6 and of rules_ocx at a9c6ffe9; nothing was run on Windows or macOS.
Participants: the owner and Claude; pre-merge review of [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784); through 2026-12-01

## Intent

[ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784) adds `ocx vendor` and `ocx package vendor`. It is one signed commit, [3351b3f6](https://github.com/ocx-sh/ocx/commit/3351b3f6ef5cf020e6e356c5f735275b36cc7b4c), ready for review and not merged. Code references in this file are to that commit.

The owner reviewed the behaviour before merge and found three problems, in their words:

- "we are diverging hard from what ocx can do as far as i can tell, why would we refuse so many valid options, together with the PATH resolution disalignment".
- "this looks like two different people designed the JSON spec independently, which makes muscle memory harder and difficult to recognize purpose/content of fields".
- "i am pushing on a solid solution not a drop in for bazel vendor != bazel".

Why now: nothing of `ocx vendor` is released. The manifest, the launch record and the flags can still change with no compatibility cost.

The goal is that a vendored directory behaves like `ocx exec` for the same selection, and that `manifest.json` reads like the reports `ocx inspect` and `ocx env` already emit.

Out of scope:

- Changing how `ocx exec` looks a command up. Its behaviour stays; only where the code lives changes.
- Enforcing hermetic packages on package authors.
- A clean or isolated mode for vendored launchers.
- Changing which variables `ocx exec` and the launchers remove from a child. A follow-up issue carries that, see [Requirements](#requirements).
- A plan for the work. This file records what was settled; a plan follows from a goal loop.

Rules of the owner that still bind the work:

- `manifest.json` is the only interface between `ocx vendor` and rules_ocx.
- "do not re-implement any env/package content or other construction methods".
- "we need to be very sure to not break existing windows installations".
- "we solve this with atomic operations" and "not yield intermediate broken state by design".

## Requirements

Each bullet is an agreed outcome. Proposals that the owner has not confirmed are under [Decisions](#decisions) and [Open questions](#open-questions).

- `ocx vendor` and `ocx package vendor` take `--link-mode keep|copy|skip` in place of `--omit-links`: keep the links, copy what each points to, or leave them off. `--symlink-mode` and `--hardlink-mode` set the mode for one kind of link and win over it.
- The manifest lists symbolic links and hard links apart, in every mode, so the packager's intent is not lost, and it names the mode that was applied to each kind.
- A vendored launcher finds its program when it starts, on the environment it has just applied, by the same lookup `ocx exec` uses. No program path is fixed when the directory is written.
- `ocx exec`, `ocx package exec`, `ocx launcher exec`, `ocx launcher shim` and the native launcher call one lookup implementation. It is built on the `which` crate and sits in a crate the launcher can link: today's `crates/ocx_env_apply`, renamed `crates/ocx_launch`.
- A launch record writes a value that depends on the place of the directory in the `${…}` grammar of package metadata. The marker `@VENDOR_DIR@` goes, and with it the two refusals it causes. The record names its `platform` and holds no `vendor_id`.
- A launch record lists entry points as the inspect surface does and holds no `PATH` row for them. The launcher puts each entry-point directory on `PATH` by the composer's rule, through one function that both call.
- All six launcher blobs stay at or under 640 KiB (655,360 bytes).
- A path-scoped AI config rule covers the launcher crate and the slim crate it links. It states the size limit, the dependencies that are allowed, and that a size measurement comes before any new dependency or module. Today the limit is named only in `.claude/rules/arch-principles.md` and `.claude/rules/subsystem-ci.md`. The rule lands with its catalog rows in `.claude/rules.md`, in a `chore:` commit.
- Vendor refuses nothing that the home accepts for the same package. That covers a declared binary outside the first `PATH` directory, a batch-file binary on Windows, a `PATHEXT` a package sets, and an entry point whose command is a host program.
- `--manifest-only` stays. It may repeat data that `ocx inspect --resolve --closure` reports.
- `manifest.json` is the report of `ocx inspect --resolve --closure` as it is, plus one `vendor` object that holds the applied link modes, one row per package with its directories and its links, and one row per launcher. The surface rows of that report gain `value`, the author's text. The same word means the same value and the same shape in the manifest, the launch record and the reports.
- The change lands in the two existing pull requests, [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784) and [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36), before either merges. No second pull request is opened in either repository.
- The manifest holds nothing that describes the run or that only one consumer needs. The file list, `available_platforms` and `index_lookups` leave it, and the lookup recorder that fills `index_lookups` leaves `ocx`.
- rules_ocx reads the changed manifest ([ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36)). It learns the files of a vendored directory by a walk, it tracks the files of an index snapshot by itself, and it takes the answer for a platform without a build from the `ocx vendor` run for that platform.
- The decision records, the manifest reference, the vendor guide and the contract goldens change in the same series as the code.
- Credential and state removal does not change in this series. One follow-up issue is filed for it. The issue decides its scope and its opt-in flag; its docket is in [the environment thread](#environment-a-launcher-sees-credentials-and-state).

## Decisions

### Agreed by the owner

| Item | Owner's words or ruling |
|---|---|
| `--[no-]links` replaces `--omit-links` | "so --[no-]links agreed" |
| `--manifest-only` stays | "its ok that manifest repeats similar data to ocx inspect --resolve --closure, it is just that the underlying json should be more similar" |
| Manifest uses the report vocabulary | Same message. The direction is agreed; the exact shape is open. |
| The launcher resolves at run time | "i would accept the launcher resoltuion at runtime in the environment yes" |
| One shared lookup in a slim crate | "If we implement the lookup ocx exec and vendor and launchers should share it - probably in a very slim crate? As launchers are required to be very small." |
| The lookup adopts `which` | "looks like we should use which - agreed", after the size benchmark below |
| No hermetic refusal in vendor | "I feed the hermetic trade-off is ok, maybe in future we add a --hermetic flag or sth. to enforce that behaviour, though --clean already kinda does." |
| `tools` is the wrong word | "imho tools is the wrong naming here, the packages in the toolchain are called tools" |
| Credential removal should go | "I feel like that all should be removed either now or by a follow-up issue - maybe with a different opt-in flag." |
| Credential removal goes by a follow-up issue | "1. follow-up issue" |
| The follow-up issue decides the scope | "not sure that is part of the follow-up issue to decide i guess" |
| The manifest shape is Claude's call, judged by one test: it feels as familiar as possible beside the existing JSON schemas | "I dont really mind as long as it feels familiar ut-most to existing json schemas" |
| The launch record uses the existing `${…}` grammar, no marker outside it | "i feel like that is the right direction, as you mentioned - what i already proposed" |
| The surface rows of `ocx inspect --closure` gain the author's template, and the launch record uses that same row | "yes should be the same for inspect" |
| `ocx env` may differ from inspect where its purpose needs it, and stays close otherwise | "that ocx env differs from inspect is logical yes but they should be close" |
| The link flag becomes one valued flag with three modes: keep the links, copy what they point to, or leave them off and list them | "1. yes", to the question of 2026-12-01 |
| The manifest lists hard links as such | "2. yes", to the question of 2026-12-01 |
| The launch record names its `platform` | "still i agree put platform in there". The owner added that an `any`-platform package with the same pinned identifier is the same package in both sets, so the package does not clash. Claude agrees: what differs between the two sets is the launcher program beside it, not the package. |
| The link flag is `--link-mode`, with the modes `keep`, `copy` and `skip` | "--link-mode sounds good to me", then "maybe skip instead of omit but not sure which notiation is more used or more consistent in ocx". Checked on 2026-12-01: `skip` is the consistent word. In `ocx` reports, `skipped` is the value for an item `ocx` did not act on (36 uses in the CLI crate and the contract files, with `skipped_reason`, `skipped_unwritable`, `skipped_dry_run` and others). `omit` is used in help text and field docs for an argument the user leaves out or a JSON field that is absent; its only use as a flag word is `--omit-links`, which this change removes. |
| `vendor_id` goes from the record and the manifest; the launcher's search for its directory stays | "2. yes" |
| The follow-up issue for credential removal is filed by the goal loop | "7. yes" |
| What the launcher needs goes into the slim crate, and an AI config rule for the launcher's code makes its size limit known | "generally yes what is required goes into there, we should make sure all that lands in the launchers need some subsystem ai config to be super aware about size though" |
| Everything only vendor knows sits in one object of the manifest | "gut feeling vendor specific data should be in one common object" |
| Link modes can be set per link kind, with `--link-mode` as the default for both, and the manifest says which mode was applied | "maybe --[{soft,hard}-]link-mode (with --link-mode being the general/default mode of both if not further specialized)? we already agreed to distinguish them in JSON so..., not sure if we should add what happended to the links?" Claude answers the last part with yes: without it a later reader cannot tell a link that was left off from one that was never there. |
| A launcher and an entry point are two things | "a launcher launches a command in the composed env which could be an entrypoint", and "entrypoints on the interface surface require a launcher and the entrypoint is resolved at runtime in the composed env" |
| The entry-point directory reaches `PATH` by a rule, as in the composer, and not by a new interpolation key | "a rule in the launcher sounds like what ocx is already doing internally". Checked on 2026-12-01: the composer adds the directory by a rule (`emit_root_path_block`, `emit_dep_path_block`), and the inspect surface lists entry points as `entrypoints` rows with no `PATH` row for them (`project_surface`). |
| The per-kind link flags are `--symlink-mode` and `--hardlink-mode` | "sounds good to me" |
| The file list leaves the manifest, and rules_ocx walks the directory | "i would lean into dropping the file list", and "1. I would say yes" to the question of 2026-12-01, after the measurement of the walk |
| `available_platforms` leaves the manifest | "i thought we stick with one vendor packge per platform atm? Actually the manifest has not really sense for multi-platform because env/launchers/... could all very theratically per platform. Sounds like a left-over from an earlier design iteration", and "IMHO it should be moved out or removed". Checked on 2026-12-01: rules_ocx takes the platforms from the user and runs `ocx vendor --manifest-only` once for each; it reads the field only to stop the later runs early (`ocx/extensions.bzl:247`, `:272`). |
| `index_lookups` leaves the manifest | "sounds like sth. that is only specifc to bazel and should be maintained by bazel - why should a vendored package (which is completely loose to bazel and could be used by any other adopter) contain that data?" |
| The entry-point directories are part of what the launcher composes | "if it is about entrypoints being part of the composition - then yes" |
| The manifest is the inspect report plus one `vendor` object with the link modes, one row per package (its directories and its links) and one row per launcher | "1. yes that looks like it now", to the sketch of 2026-12-01 |
| `link_mode` stays in the vendor object | "not sure whether lind_mode is really required because the packages list sym/hard-links and it could be re-construced - though this way it seems more explicit when action maybe required in rules_ocx, ie. to recreate links". Claude: it cannot be reconstructed. The lists hold the packager's links in every mode, so they do not say what is on disk, and a directory walk in a repository rule cannot tell a link from a file. |
| This record is committed after the drain | "commit once drained and finalized we are still in discussion afaik" |

### Current draft, 2026-12-01

The design as it stands. Each item says where it comes from: **agreed** means the owner's words are in the table above, **owner's proposal** means the owner put it forward and Claude adopted it, and **Claude** means a position the owner has not confirmed.

**Flags**

- `--link-mode` with three link modes replaces `--omit-links`: keep the links, copy what each points to, or leave them off and list them. Agreed on 2026-12-01; it replaces the earlier agreement on `--links` and `--no-links`. The flag is `--link-mode keep|copy|skip`, with `keep` the default. Agreed. Two more flags, `--symlink-mode` and `--hardlink-mode`, set the mode for one kind of link and win over `--link-mode`. Owner's proposal for the flags; the names are agreed.
- The manifest lists hard links as such, beside symbolic links. Agreed. The row shape is open.
- `--manifest-only` stays. Agreed.

**What a vendored launcher does**

- It finds its command when it starts, in the environment it has just applied, with the lookup `ocx exec` uses. Agreed.
- `ocx exec`, `ocx package exec`, `ocx launcher exec`, `ocx launcher shim` and the launcher share one lookup, built on the `which` crate, in a crate the launcher links. Agreed. That crate is today's `crates/ocx_env_apply`, renamed `ocx_launch` in this series. Owner's proposal: "ocx_env_apply sounds akward, could we go with ocx_launch or sth?" The crate then holds the launch record, the environment apply functions, the lookup and the scanner, so the old name no longer describes it.
- Each vendored launcher replays one home lookup. Claude.

  | Vendored launcher | Home counterpart | Lookup |
  |---|---|---|
  | `l/NAME` | toolchain launcher, runs `ocx exec` | `resolve_command_excluding`: the applied `PATH`, with the launcher's own directory left out |
  | `p/<HEX16>/e/NAME` | package launcher, runs `ocx launcher exec` | `resolve_test_command`: package directories first, then the caller's `PATH` with a warning |

- A command that is not found ends with exit code 65, as in `ocx exec`. Claude.
- The launcher applies its entries on top of the caller's environment, which is the default mode of `ocx exec`. No clean mode is added. Claude.
- Credential and state removal stays as it is; a follow-up issue carries it. Agreed.
- Vendor no longer checks that a declared binary exists (`ensure_binary_targets_exist`), and prints no warning in its place. Claude.

**Launch record, `NAME.launch` of kind `direct`**

- `command`, a name, replaces `program`, a path. This follows from the agreed lookup at start.
- The record names its `platform` and holds no `vendor_id`. Agreed.
- The environment is a list of rows in composition order. The composer writes the list when the directory is written. Owner's proposal for the rows; Claude for the fixed order. The owner asked on 2026-12-01 whether composition is part of the launcher; the split Claude proposes is in the thread [What a launcher computes at start](#what-a-launcher-computes-at-start) and is not confirmed.
- The record lists entry points as the surface does, as `entrypoints` rows of `{name, package}`, and holds no `PATH` row for them. The launcher puts the entry-point directory of each such package on `PATH` by the rule the composer has. Agreed as a direction. That rule is one function in `ocx_launch` that the composer and the launcher both call, so that its place in the order cannot differ. Claude.
- A row is the row of the closure surface in `ocx inspect --closure`, with the author's text added as `value`: `key`, `kind`, `separator` where the kind needs one, `package`, `value`. Agreed: "yes should be the same for inspect". The field is called `value` because package metadata calls it that; the owner: "why is the env value called template? In metadata its value as well, although it still contains template data".
- `value` is the author's text in the `${…}` grammar. The launcher resolves `${installPath}`, its alias `${self.installPath}` and `${deps.NAME.installPath}` against the row's `package`, and honours `:native`, `:posix` and the escape `$${` on the machine it runs on. The marker `@VENDOR_DIR@` goes. Agreed as a direction; the owner's proposal for keeping the originals.
- The record holds a small table of the packages its rows name, in composition order: the identifier, the content directory, the entry-point directory where the package has entry points, and the dependencies as `{identifier, visibility, name}`, which is the row `closure.deps[].dependencies` has. Claude.
- `${self.env.KEY}` is the one key the composer resolves when the directory is written, because it may name a private variable that is not in the list. Claude.
- One scanner reads package metadata and launch records. The scanner is the small parser that finds the `${…}` keys in a value (`crates/ocx_package/src/metadata/template/scanner.rs`). The launcher needs it because it now resolves those keys at start. It moves to `ocx_launch`, after a size benchmark. Agreed in general: "what is required goes into there".

```json
{
  "kind": "direct",
  "schema_version": 1,
  "platform": { "architecture": "amd64", "os": "linux", "os.features": ["libc.glibc"] },
  "self": "l/cmake",
  "command": "cmake",
  "args": [],
  "unset": ["OCX_ANNOUNCE_GIT_TOKEN", "OCX_BINARY_PIN", "OCX_IDENTITY_TOKEN", "OCX_KEY_PASSWORD", "OCX_SIGNING_KEY", "OCX_TELEMETRY_HEADERS", "__OCX_ENV_STATE"],
  "packages": [
    {"identifier": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…", "content_dir": "p/1f2e3d4c5b6a7988/c", "dependencies": []}
  ],
  "env": [
    {"key": "PATH", "kind": "path", "package": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…", "value": "${installPath}/bin"},
    {"key": "CMAKE_ROOT", "kind": "constant", "package": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…", "value": "${installPath}/share/cmake-3.31"}
  ]
}
```

In this example the fields of the `packages` table are placeholders.

A record for a name that is an entry point, here `l/npm`. The package and its names are invented for the example. The launcher finds `npm` on the `PATH` it has applied, in `p/5a0c1e9d2b7f3a4c/e`, which it added by the rule.

```json
{
  "kind": "direct",
  "schema_version": 1,
  "platform": { "architecture": "amd64", "os": "linux", "os.features": ["libc.glibc"] },
  "self": "l/npm",
  "command": "npm",
  "args": [],
  "unset": ["…"],
  "packages": [
    {"identifier": "ocx.sh/nodejs/node:24.1.0@sha256:5a0c…", "content_dir": "p/5a0c1e9d2b7f3a4c/c", "entrypoints_dir": "p/5a0c1e9d2b7f3a4c/e", "dependencies": []}
  ],
  "env": [
    {"key": "PATH", "kind": "path", "package": "ocx.sh/nodejs/node:24.1.0@sha256:5a0c…", "value": "${installPath}/bin"}
  ],
  "entrypoints": [
    {"name": "npm", "package": "ocx.sh/nodejs/node:24.1.0@sha256:5a0c…"}
  ]
}
```

**Manifest, `manifest.json`**

- The manifest is the inspect report as it is, plus one object that holds everything only vendor knows. Claude proposed the first half after the owner's question "inspect and vendor manifest are kinda the same then?". The second half is the owner's: "gut feeling vendor specific data should be in one common object". The owner has not confirmed the whole and asked to see it; the sketch below is that view.
- `InspectReport` (`crates/ocx_cli/src/api/data/package_inspect.rs:996`) is the report of `ocx package inspect` and of `ocx inspect` over `ocx.toml`. Its root is `{platform?, packages, env}`. `packages` has one entry per requested package, so it holds several roots. Under `--resolve --closure` an entry holds `name`, `identifier`, `pinned_identifier`, `pinned_digest`, `platform`, `metadata`, `layers`, `resolution` and `closure`.
- The vendor object holds the link modes that were applied, and, when content is on disk, one row per package with its directories, its entry points and its file lists, and one row per launcher. Under `--manifest-only` the last two are absent; rules_ocx reads no path before the content is on disk.
- The launcher list holds one `l/NAME` for each name on the interface surface, a binary or an entry point alike. It needs no `kind`; the report part says which a name is. The owner asked on 2026-12-01 to have this on record: "binaries + entrypoints on the interface surface get launchers correct?" Yes. The names come from `exposed_names` over the interface surface (`crates/ocx_package_manager/src/tasks/vendor.rs:559`). A package that declares neither `binaries` nor entry points adds no name, and on a file system that folds case two names that differ only by case share one launcher. That fold is why the list is written out and not left to the consumer.
- A package's row of the vendor object names its entry-point directory and does not list the entry points. The owner on 2026-12-01: "why does packages.entrypoints still list the entrypoints? Is that relevant?" It is not. The list was there so that rules_ocx could declare those files, and the walk finds them now. The names are in the report part, and the launcher finds an entry point on `PATH`.
- The platform of the directory is the top-level `platform` of the inspect report, present whenever a run selected a platform, which vendor always does. The owner on 2026-12-01: "a vendor.platform though is reasonable, if not already part of the manifest.json". It is part of it, so the vendor object holds no second copy. In reports a platform is the OCI object with `architecture`, `os` and `os.features` (`crates/ocx_oci/src/platform.rs:616`), not the string of today's manifest. The sketches showed a string until 2026-12-01; they are corrected.
- `available_platforms` and `index_lookups` leave the manifest. Agreed. They are not moved to another document. See the thread [`available_platforms` and `index_lookups`](#available_platforms-and-index_lookups).
- The file list leaves the manifest. Agreed. The vendor object lists only what a directory walk cannot see: the symbolic links and the hard links.
- The two link lists hold the packager's links in every link mode, and `link_mode` says what was done with them: kept on disk, replaced by copies, or left off. Agreed that `link_mode` stays; Claude for the lists in every mode, which follows from the owner's "so we do not loose the packager intend too early".
- The vendor object is absent under `--manifest-only`, because nothing is on disk and no link mode was applied. The manifest of that run is then the inspect report with `schema_version`. Claude.
- The file list is every regular file of a package's content as it lies in the vendored directory, with its exec bit. `ocx inspect` cannot report it, because it reads no content. The owner asked on 2026-12-01: "which files are these? All files? As rendered in a venodred package? Inspect could not deliver that." Then: "not quite sure why this is really necessary and whether it is a good idea to put it into the root manifest". It was in the sketch of 2026-12-01 and is dropped; see the thread [Who reads the manifest, and what the file list costs](#who-reads-the-manifest-and-what-the-file-list-costs).
- Symbolic links and hard links are listed apart. Agreed.
- What rules_ocx reads maps onto the report: the root digest is `pinned_digest`, the index digest is the `chain` row with `role` `index`, and the names with their kind are the `binaries` and `entrypoints` rows of `closure.surface.interface`.
- These fields of today's manifest go: `tools`, `kind`, `target_path`, `environments`, `selections`, `dir_token`, `content`, `names_declared`, `vendor_id`, the per-package `digest` and `index_digest`, `tree.link_free_dirs`, `tree.files`, `available_platforms` and `index_lookups`. The owner on `link_free_dirs`: "I lean to yes".
- The top of the directory is the closed set `manifest.json`, `l`, `p`; the `_ocx_reserved` path rule goes. Claude.

A sketch, with comments that real JSON cannot hold. The name `vendor` of the object and the names inside it are placeholders.

```jsonc
{
  "schema_version": 1,

  // The inspect report, as `ocx inspect --resolve --closure --format json` emits it.
  "platform": { "architecture": "amd64", "os": "linux", "os.features": ["libc.glibc"] },
  "packages": [
    {
      "name": "cmake",
      "identifier": "ocx.sh/kitware/cmake:3.31.6",
      "pinned_identifier": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…",
      "pinned_digest": "sha256:1f2e…",
      "platform": { "architecture": "amd64", "os": "linux", "os.features": ["libc.glibc"] },
      "metadata": { "…": "the package metadata" },
      "layers": [ { "digest": "sha256:…", "media_type": "…", "size": 0 } ],
      "resolution": {
        "pinned": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…",
        "chain": [
          { "digest": "sha256:9c8b…", "role": "index", "media_type": "…" },
          { "digest": "sha256:1f2e…", "role": "manifest", "media_type": "…" },
          { "digest": "sha256:…", "role": "config", "media_type": "…" }
        ]
      },
      "closure": {
        "deps": [],
        "surface": {
          "interface": {
            "binaries": [ { "name": "cmake", "package": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…" } ],
            "entrypoints": [],
            "env": [
              { "key": "PATH", "kind": "path", "package": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…", "value": "${installPath}/bin" },
              { "key": "CMAKE_ROOT", "kind": "constant", "package": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…", "value": "${installPath}/share/cmake-3.31" }
            ],
            "integrations": [],
            "binaries_complete": true
          },
          "private": { "…": "the same shape" }
        },
        "conflicts": { "entrypoints": [], "repositories": [] }
      }
    }
  ],
  "env": [],

  // Everything only vendor knows. Absent under --manifest-only.
  "vendor": {
    "link_mode": { "symlink": "skip", "hardlink": "keep" },
    "packages": [
      {
        "identifier": "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e…",
        "package_dir": "p/1f2e3d4c5b6a7988",
        "content_dir": "p/1f2e3d4c5b6a7988/c",
        "symlinks": [ { "path": "p/1f2e3d4c5b6a7988/c/bin/cmake3", "target": "cmake" } ],
        "hardlinks": [ { "path": "p/1f2e3d4c5b6a7988/c/bin/ccmake", "target": "p/1f2e3d4c5b6a7988/c/bin/cmake" } ]
      }
    ],
    "launchers": [ { "name": "cmake", "launcher_path": "l/cmake", "record_path": "l/cmake.launch" } ]
  }
}
```

Known costs of this shape: an entry carries `metadata` and `layers`, which a vendored directory does not need; a dependency that two roots share appears in both closures; and the report types must move out of `crates/ocx_cli` so that `crates/ocx_package` can emit them. The hard-link row in the sketch is invented; `cmake` ships no such link.

A package with an entry point adds one field to its row of the vendor object, and the launcher list holds both kinds of name. The package is invented for the example, and the field names are placeholders.

```jsonc
"vendor": {
  "packages": [
    {
      "identifier": "ocx.sh/nodejs/node:24.1.0@sha256:5a0c…",
      "package_dir": "p/5a0c1e9d2b7f3a4c",
      "content_dir": "p/5a0c1e9d2b7f3a4c/c",
      "entrypoints_dir": "p/5a0c1e9d2b7f3a4c/e",
      "symlinks": [ { "path": "p/5a0c1e9d2b7f3a4c/c/bin/npx", "target": "npm" } ],
      "hardlinks": []
    }
  ],
  // One per name on the interface surface: `node` is a binary, `npm` an entry point.
  "launchers": [
    { "name": "node", "launcher_path": "l/node", "record_path": "l/node.launch" },
    { "name": "npm", "launcher_path": "l/npm", "record_path": "l/npm.launch" }
  ]
}
```

**Reports**

- The surface rows of `ocx inspect --closure` gain `value`, the author's text. Agreed.
- `ocx env` rows gain `package`. Their `value` stays the finished text. Claude, from the owner's "they should be close". So there are two rows that share `key`, `kind`, `separator` and `package`: the declared row of metadata, the closure surface and the launch record, whose `value` is the author's text, and the applied row of `ocx env`, whose `value` is finished text. One cost: the inspect report holds both. Its top-level `env` holds applied rows: what the project sets by itself, from `ocx.toml` for `ocx inspect` (`ocx_project::project_env_entries`) and from the `--env` flags for `ocx package inspect`. Each package's `closure.surface` holds declared rows. The place of a row tells the two apart.
- A concept shared by the manifest, the launch record and a report is one Rust type and one schema `$def`. Claude's way to make the owner's familiarity test checkable.

**Not changed**

- `package_root` stays absolute in the home's `package` record. The owner asked; Claude defended it, and the point was not raised again.
- The launcher's own search for `ocx` (`find_on_path`) stays as it is. Claude.

### Withdrawn

- Typed segments, a `value` that is a list of strings and `{"dir": "<relative path>"}` objects. The owner on 2026-12-01: "this looks still so awkward and so wrong. Why invent another environment value key called deer" (the key was `dir`), and "now we have like a different environment spec. This is like the opposite from one concise specification."
- Claude's earlier withdrawal of `${vendor.dir}` as an interpolation key. Typed segments had replaced it; with typed segments gone, a key in the existing grammar was open again.
- One key for the directory, written by the composer in place of the author's keys, as in `${vendor.dir}/p/<HEX16>/c`. Claude recommended it on 2026-12-01. The owner proposed keeping the author's keys, and the closure report turned out to hold the needed row already.
- A manifest with its own flat `packages` list made of rearranged report rows. The inspect report as it is replaced it.
- The field name `template` for the author's text, and one row definition shared with `ocx env`. Claude proposed both on 2026-12-01. The owner accepted that `ocx env` differs, so the declared row keeps the word of package metadata, `value`.
- A new package key such as `${self.entrypointsPath}` for the entry-point directory, in an ordinary row. Claude recommended it on 2026-12-01. The inspect surface holds no `PATH` row for entry points, so the key would have put a row into the launch record that inspect does not show, and it would have added a key to the metadata grammar that no author asked for. The owner preferred the rule.
- Claude's conclusion of 2026-12-01 that the file list stays in the manifest. The owner questioned its need and its place, the walk was measured, and the list is dropped.
- Moving `available_platforms` and `index_lookups` to the report of the run, `VendorReport`. Claude recommended it on 2026-12-01 and did not explain it well; the owner: "you did not share the idea. IMHO it should be moved out or removed". Both are removed. rules_ocx can do without either, so no second document is needed, and the rule that `manifest.json` is the only interface stays as worded.
- A list of a package's entry points, with a path for each, in the package's row of the vendor object. Claude kept it from today's manifest on 2026-12-01. With the file list gone no reader needs it; the row keeps the entry-point directory only.
- A platform written as one string, as in `"linux/amd64+libc.glibc"`, in the sketches of the manifest and the launch record. Reports write the OCI object.
- A vendor-time `PATH` walk that only checks the metadata-derived path.
- Searching once at vendor time and recording the found path. The owner: "we introduce an exception for the vendor package (even if for good) - also the search is on a different host than whom may execute it, which kinda feels error-prone."
- A second lookup written by hand in the launcher and held equal to `ocx exec` by a case table. The shared lookup replaced it.
- Planning through `ocx inspect` in place of `--manifest-only`.
- Moving the launcher's own search for `ocx` onto the shared lookup. Claude said this on 2026-12-01 and takes it back; see [Open questions](#open-questions).

## Threads

### How the home finds a program

Closed. The home always searches at launch, on the finished child environment.

- `ocx package exec` builds the child environment, then calls `process_env.resolve_command(command)` (`crates/ocx_cli/src/command/exec.rs:189`).
- `ocx exec` calls `resolve_command_excluding(command, &excluded)` (`crates/ocx_cli/src/command/toolchain_exec.rs:333`). Only the lookup copy of `PATH` loses the launcher directories.
- `ocx launcher exec` calls `resolve_test_command(command)` (`crates/ocx_cli/src/command/launcher/exec.rs:250`).
- `ocx launcher shim` calls `resolve_command` (`crates/ocx_cli/src/command/launcher/shim.rs:190`).
- All four are in `crates/ocx_config/src/env.rs` and use `which::which_in`. On Windows, `resolve_command_windows` walks each `PATH` directory in order and tries each extension of that environment's own `PATHEXT`.
- A bare name that no `PATH` directory provides exits 65 with the slug `command_not_found`.

The environment is built in this order: the mode, then the package entries, then `--env` last. So the flags count for the lookup:

| Flag | Effect on the lookup |
|---|---|
| none | Package directories first, the caller's `PATH` after. A host program is found. |
| `--isolate` | As above, after the values `ocx` applied to the calling environment are reverted. |
| `--clean` | `PATH` holds only composed directories. A host program is not found. |
| `--env PATH=…` | Replaces the composed `PATH`; the lookup uses the replacement. |
| `--env PATHEXT=…`, or a package `PATHEXT` | Used on Windows. |

### What vendor does today

Closed as a finding. Vendor decides when the directory is written, on the vendoring host.

- **Binary name.** The path is the first `PATH` directory of the declaring package plus the name, with `.exe` for a Windows platform (`crates/ocx_package_manager/src/tasks/vendor.rs`, around lines 764 to 771). No search runs. A full run only checks that the file exists (`ensure_binary_targets_exist`, line 1105, exit 65).
- **Entry point.** Vendor's own walk `resolve_program` (line 1310) searches the staged tree. It always uses the default `PATHEXT` list, lowercased, so a `PATHEXT` a package sets is ignored.
- **Launcher.** It starts the recorded path. It has no flags; every argument goes to the tool.
- **Why the path comes from metadata.** `--manifest-only` must state `target_path` with no content on disk.
- **Templates.** `TemplateResolver` renders for `Host::current()` (`crates/ocx_package/src/metadata/template.rs:73`), the vendoring host, not the `-p` platform.

Refusals that the home does not have:

| Works in `ocx exec`, fails in vendor today | Exit | Removed by |
|---|---|---|
| Declared binary outside the first `PATH` directory | 65 | lookup at launch |
| Declared binary is a batch file on Windows | 65 | lookup at launch |
| Entry-point command that is a host program | 65 | lookup at launch |
| A package-set `PATHEXT` (ignored, not refused) | n/a | lookup at launch |
| Launcher that resolves through a symlink under `--omit-links` | broken until links exist | lookup at launch |
| `$${` literal in an environment value (`check_value`, line 881) | 65 | the grammar's own escape in the record |
| Value containing `@VENDOR_DIR@` (`check_declared_values`, line 775) | 65 | no marker outside the grammar |
| Package path with a segment `_ocx_reserved`, at any depth | 65 | closed top level |

Refusals that stay, because they are inherent: a name ending in `.launch`, two digests that share the first 16 hex characters, the list separator in the directory path, and the Windows file-name rules.

### Launcher model

Agreed in direction. The launcher applies the recorded environment with `ocx_env_apply`, as today, then looks the command up and starts it.

- The search runs on the machine that runs the program. Files, exec bits and `PATHEXT` are real; nothing is emulated on the vendoring host.
- Recorded directories lead `PATH`. So for a name the directory holds, the caller's `PATH` never decides which file runs. The one ambient input is the caller's `PATHEXT` on Windows, as in `ocx exec`.
- The composer already maps a package's entry-point directory to `p/<HEX16>/e` for a vendor run (`VendorLane::install_paths`, `crates/ocx_package_manager/src/composer.rs`, around line 1030). That is the slot the home's `launchers/<generation>/` takes.
- Known risk, the same as `ocx exec -- NAME` today: when a `binaries` claim is wrong, `l/NAME` starts a host program of that name without a message.

### Interpolation keys in a vendored directory

The owner asked on 2026-12-01 how the interpolation keys of package metadata recur in a vendored directory. Read from code; nothing here was run.

The grammar has three keys, two render modifiers and one escape (`crates/ocx_package/src/metadata/template/scanner.rs`, `TokenShape`; `.claude/artifacts/adr_interpolation_token_grammar.md` D4, D5, D6, D9). There is no key for a dependency's environment: a dependency's variables reach a consumer through visibility, never through a token.

| Key | Legal in | Home, at run time | Vendored directory today |
|---|---|---|---|
| `${installPath}`, alias `${self.installPath}` | environment values and entry-point arguments | absolute content path of the declaring package | the same composer writes `@VENDOR_DIR@/p/<HEX16>/c`; the launcher replaces the marker when it starts |
| `${deps.NAME.installPath}` | environment values | absolute content path of that direct dependency | as above, with the `<HEX16>` of the dependency |
| `${self.env.KEY}` | environment values, earlier variables of the same package | the resolved value of that variable | the same composer; the value may carry the marker; works |
| `:native` on the three path keys | wherever the key is legal | native form on the host that runs the tool | rendered on the vendoring host. On Windows the launcher spells the directory with `\`, the `/p/<HEX16>/c` part keeps `/`, and a `path` value is flipped whole to `\` |
| `:posix` on the three path keys | wherever the key is legal | on Windows every `\` of the path becomes `/` | lost on Windows: the directory is spelled with `\`, and a `path` value is flipped whole to `\` |
| `$${`, the escape for a literal `${` | every value | the literal `${…}` reaches the tool | vendor refuses the package: "the value holds an unresolved `${` template" |
| a value that holds the text `@VENDOR_DIR@` | every value | reaches the tool | vendor refuses the package |

How the parts of an environment recur:

| Part | Home | Vendored directory |
|---|---|---|
| A package's own variables | the composer, by visibility | the same composer, written into the launch record |
| A dependency's variables | the composer, by visibility | the same composer, written into the launch record |
| Environment of an entry point | `ocx launcher exec` composes it at start | the same composer when the directory is written, in `p/<HEX16>/e/NAME.launch` |
| Arguments of an entry point | `${installPath}` only, resolved at start | resolved when the directory is written, with the marker |

Code behind the last column: `VendorLane::install_paths` in `crates/ocx_package_manager/src/composer.rs` (line 1030) roots every install path at the marker; `expand`, `apply_record` and `plan_launch` in `crates/ocx_shim/src/direct.rs` (lines 775 to 870) replace it and flip separators; `check_value` and `check_declared_values` in `crates/ocx_package_manager/src/tasks/vendor.rs` refuse the two texts.

So the composition is shared and correct by construction. The second environment language is in three places: the marker `@VENDOR_DIR@`, which is outside the grammar; the two refusals it causes; and the render modifiers, which run on the wrong host and cannot be honoured at start because the marker carries no modifier.

The grammar record already says how a key that does not name a package enters: "A token whose referent is *not* the package […] takes a new root, which under D3 is a free, additive change in the release that defines it" (D4). A key for the vendored directory is that case. It can carry `:posix`, and the escape `$${` makes both refusals unnecessary.

**The owner's variant, 2026-12-01:** "Couldn't we just track the original placeholders and interpolate them on runtime? Afaik that is the same behaviour as currently?"

It is what the home does: `ocx` interpolates at run time, with the declaring package at hand. A vendored directory today does not; the composer resolves when the directory is written.

Why a composed record cannot hold the originals as they are: the record is one flat list that the composer builds from several packages. `${installPath}` names a different directory for each declaring package, and `${deps.NAME.installPath}` reads the dependency names of the declaring package. A flat entry no longer says who declared it.

What the variant needs to work:

- Each entry names its declaring package, and each record holds a small table: package, its content directory, and its dependency names. The `ocx env` row has no such field (`crates/ocx_cli/src/api/data/env.rs`, `EnvEntry`).
- The launcher resolves two keys, `${installPath}` with its alias and `${deps.NAME.installPath}`, each with the render modifiers.
- The composer still expands `${self.env.KEY}` when the directory is written. The key may name a private variable that is not in the record (grammar record D8).
- One composed entry has no original. The composer adds a package's entry-point directory to `PATH` by itself (`synth_entrypoints_path_for`, `crates/ocx_package_manager/src/composer.rs:794`). No metadata key names that directory, so the entry needs a key for the directory anyway, or a field of its own.

Against it stands one key for the directory: the entry keeps the `ocx env` row shape with no added field, the launcher knows nothing of packages and dependencies, and the entry-point directory is covered by the same key.

**The owner's follow-up, 2026-12-01:** "is that not on use to not use a flat list, but rather what closure would have given use and re-compute the correct order? In that case we could use the exact same JSON?"

What the closure report already holds:

- `ocx inspect --closure` emits `closure.surface.interface.env` and `closure.surface.private.env`. Each row is `{key, kind, separator?, package}`, and `package` is the declaring package (`EnvVarAttribution`, `crates/ocx_cli/src/api/data/package_inspect.rs:178`). So a row with its owner is existing report vocabulary. Claude's sentence above about the `ocx env` row is true for `ocx env` only.
- The rows carry no value, for one stated reason: "Values are omitted — they are `${installPath}`-templated and only concrete after install."
- The rows are in composition order: closure order, then declared order inside a package, each filtered by the composer's own predicate (`project_surface`, `crates/ocx_package_manager/src/tasks/inspect.rs:296`). `interface` is the view of `ocx env`, `private` the view of `ocx env --self`.
- `closure.deps` rows hold `dependencies` as `{identifier, visibility, name}`, which is the table `${deps.NAME.installPath}` needs.
- The entry-point directory on `PATH` is not a row there. The surface lists entry points as `{name, package}` rows.

Conclusion Claude draws, and the recommendation it changes:

- **The JSON, yes.** A launch record can hold the surface rows as they are, plus the author's template as `value`, plus the closure rows of the packages it names with their content directory. No key is added to the grammar for a declared variable.
- **Re-computing the order in the launcher, no.** Order and visibility do not depend on the place of the directory or on the host. The composer decides them when the directory is written; the launcher only interpolates. The code states the risk at `project_surface`: "Every decision goes through the `composer` predicates; re-deriving one here lets inspect disagree with `ocx env`." A launcher that derives them is one more such place, and the owner's rule is "do not re-implement any env/package content or other construction methods".
- Two points stay: `${self.env.KEY}` is expanded when the directory is written, and the entry-point directory on `PATH` has no template.

**The owner on the `ocx env` row, 2026-12-01:** "not sure why env has to differ though".

How the `ocx env` row differs from the surface row today:

| Field | `ocx env` row (`EnvEntry`) | Surface row (`EnvVarAttribution`) | Must it differ? |
|---|---|---|---|
| `key`, `kind`, `separator` | yes | yes | the same already |
| `package` | no | yes | no. The composer's entry type drops the owner (`Entry`, `crates/ocx_package/src/metadata/env/entry.rs:11`). The launch record needs the owner, so the composer has to carry it, and `ocx env` can emit it. |
| `value` | the finished text a shell or a CI step sets | none today | yes. See below. |
| `source` | patch provenance under `--show-patches` | none | open; not looked at |

Why the value must differ: `ocx env` exists to give finished text. The surface row and the launch record hold the author's template, because the place is not known. One field cannot hold both. A template writes a literal `${` as `$${`; finished text holds the literal as it is. A reader has to know which of the two it reads.

So one row can serve `ocx env`, the surface and the launch record if it has two fields: `value` for finished text, present where it is known, and a second field for the template. Claude called the template `value` on 2026-12-01 and takes that back: in a shared row the word is taken.

Words the reference pages use for such a value, counted with `grep -rli` over `website/src/content/docs/reference`: "template" in 9 pages, "interpolat" in 6, "placeholder" in 5, "declared value" and "raw value" in none. The Rust module is `metadata::template`. Package metadata itself calls the author's field `value`; that is a published format and stays.

One cost is known. The scanner is in `crates/ocx_package`, which the launcher cannot link. One scanner for both needs the scanner in a crate the launcher links, as the shared lookup does; its size in the launcher is not measured.

### Shared lookup and the `which` benchmark

Closed: adopt `which`.

Facts about `which` 8.0.6, read from its source:

- With default features it depends on `libc` on Unix and on nothing on Windows. The launcher already links `libc` and `windows-sys`.
- A path with a separator is tested as given, relative to the working directory.
- Unix: a regular file that passes `access(X_OK)`.
- Windows: a file or a symlink. A name with an extension is accepted; a name without one must pass `GetBinaryTypeW`. The file-name case is corrected from the directory listing. Empty `PATH` entries are dropped.
- `~` is expanded.
- It reads `PATHEXT` from the calling process, not from the child environment. That is why `ocx exec` wraps it in its own per-directory loop; the shared code carries that loop.
- `ocx` uses `which` in two more places: plugin dispatch and the `git` lookup for announce.

Size benchmark, 2026-12-01. A worker agent built the launcher with the real recipe (`cargo zigbuild -p ocx_shim --profile shim`, cargo-zigbuild 0.22.3, Zig 0.16.0) in a scratch copy of the tree. The rebuilt baseline matched the size of all six committed blobs exactly. Sizes are bytes.

| Target | Today | With `which` | Std-only rewrite | Room left with `which` |
|---|---|---|---|---|
| x86_64-pc-windows-gnullvm | 546,816 | 559,104 | 557,056 | 96,256 |
| x86_64-unknown-linux-musl | 510,272 | 521,440 | 520,904 | 133,920 |
| aarch64-unknown-linux-musl | 461,536 | 472,392 | 471,536 | 182,968 |
| x86_64-apple-darwin | 440,256 | 444,512 | 444,512 | 210,848 |
| aarch64-pc-windows-gnullvm | 420,864 | 431,104 | 430,080 | 224,256 |
| aarch64-apple-darwin | 418,624 | 418,768 | 418,768 | 236,592 |

- `which` costs at most 12,288 bytes. A std-only rewrite saves at most 2,048 bytes of that.
- The rewrite took 198 lines against 76, and its Windows rules were never compared with `which`.
- Limits of the measurement: only the Linux binary was run; the Windows and macOS builds compiled and were never started. The numbers cover the lookup alone, not the whole launcher change. The scratch sources are not kept.

### What Bazel provides

Closed as a finding. The owner asked whether Bazel brings the encapsulation anyway. A research agent read the Bazel documentation and the 9.2.0 source on 2026-12-01.

- **Actions.** The rule and `--action_env` set the variables. `--incompatible_strict_action_env` is on by default since Bazel 9.0 and gives a fixed `PATH` (`/bin:/usr/bin:/usr/local/bin` on Linux and macOS). Sources: <https://bazel.build/rules/lib/builtins/actions>, <https://github.com/bazelbuild/bazel/releases/tag/9.0.0>.
- **Host files.** "Sandboxing doesn't hide the host environment in any way" (<https://bazel.build/docs/sandboxing>). A host `sh` stays reachable.
- **Tests.** The Test Encyclopedia lists a fixed `PATH` and tells tests not to depend on other variables (<https://bazel.build/reference/test-encyclopedia>). Whether the client environment is inherited was not proven.
- **`bazel run`.** The binary gets the user's environment (<https://bazel.build/docs/user-manual>).
- **Windows.** No evidence was found that `PATHEXT` reaches an action. The lookup would then use the default list. This part is only partly derived from source.

So Bazel fixes the ambient variables for builds and tests only. A plain copy of the directory gets nothing from Bazel, and the launcher must not depend on it.

### Environment a launcher sees; credentials and state

Settled for this series on 2026-12-01: nothing here changes now, and a follow-up issue carries it. The facts below are that issue's input.

- A vendored launcher removes the same variables `ocx exec` removes from every child, plus `OCX_BINARY_PIN`. Both use `unforwarded_keys()` (`crates/ocx_package_manager/src/exec_env.rs:258`); the launcher's list is built in `crates/ocx_package_manager/src/launcher/direct.rs` (`unset_keys`).
- The removed classes are `Credential`, `HookLocal` and `State`.
  - `Credential`: `OCX_IDENTITY_TOKEN`, `OCX_KEY_PASSWORD`, `OCX_SIGNING_KEY`, `OCX_TELEMETRY_HEADERS`, `OCX_ANNOUNCE_GIT_TOKEN`.
  - `HookLocal`: `__OCX_ENV_PWD`, `__OCX_ENV_STOOD_DOWN`, `__OCX_CREDENTIAL_HELPER`.
  - `State`: `__OCX_ENV_STATE`.
- Not removed: registry tokens (`OCX_AUTH_*`) and `OCX_ANNOUNCE_TOKEN`. A nested `ocx` can still pull and push.
- The stated reason is in `.claude/rules/subsystem-cli.md` § Credential exemption: a value that alone lets its holder act as the operator should not reach every package tool that `ocx exec` starts.
- There is no opt-in. `--env` rejects `OCX_*` keys, and the launcher takes no flags. The only way through is `--key env://OTHER_NAME` with a variable name `ocx` does not know.
- Nested signing or a git announce loses its credential without a message. This repository documents `ocx exec -- task <name>` as the human entry point (`taskfiles/baseline.taskfile.yml`, line 5).
- Nested telemetry: `.claude/artifacts/adr_otel_telemetry.md` D-3 records the consequence. A nested `ocx` under `ocx exec` that is armed only by the environment exports without the header token; a token in a config file keeps working.
- `OCX_BINARY_PIN` is not removed as a concept. `.claude/artifacts/adr_exec_env_model.md` D2 says `ocx` never writes a public `OCX_*` into a child, except `OCX_BINARY_PIN`. `ocx exec` sets it on every spawn so a nested `ocx` runs the same binary. Home launchers read it first when they look for `ocx`. The vendored launcher removes it.
- State differs between home and vendor. `ocx exec` replaces `__OCX_ENV_STATE` with a fresh one for its child. The vendored launcher can only remove it. So flags an outer `ocx` carries in that state, for example `--no-consent`, do not reach an `ocx` nested behind a vendored launcher. Variables do.

The owner's position on 2026-12-01: "not sure why we remove credentials tbh. if we nest ocx itself in a toml this is error-prone", and "I feel like that all should be removed either now or by a follow-up issue - maybe with a different opt-in flag."

Because the launcher and `ocx exec` share one list, a change of the rule changes both at once.

Docket of the follow-up issue. The owner left the scope to the issue:

- Which removals go: only the `Credential` class, or also the vendored launcher's removal of `OCX_BINARY_PIN` and of the state. Claude's recommendation is the `Credential` class only. The launcher cannot write a new state, so a kept state would describe values the launcher did not apply.
- Whether an opt-in flag brings the removal back, its name and the commands that take it. The name comes from a checked list.
- The records and pages that change with it: `.claude/artifacts/adr_exec_env_model.md`, `.claude/artifacts/adr_otel_telemetry.md` D-3, `.claude/rules/subsystem-cli.md` § Credential exemption and the environment reference.

The issue is not filed yet.

### Manifest and report vocabulary

Direction agreed, shape open. The mismatches today:

| Concept | `inspect` and `ocx env` reports | Manifest today |
|---|---|---|
| Package | `identifier` ends in the digest; there is no `digest` key | `identifier` and `digest` |
| Dependency | `{identifier, visibility, name}` | a bare digest string |
| Declared names | `binaries` absent means undeclared; `entrypoints: ["name"]` | `names_declared` boolean; `entrypoints` objects |
| Name owner | `binaries` and `entrypoints` rows `{name, package}`, `package` an identifier | `tools` rows, `package` a digest |
| Environment | flat `{key, value, kind, separator?}` | `environments` with ids and `scope` |

- The report types are in `crates/ocx_cli/src/api/data/package_inspect.rs` (`InspectReport`, `ClosureDepOut`, `ClosureEdgeOut`, `SurfaceOut`) and `crates/ocx_cli/src/api/data/env.rs` (`EnvVars`, `EnvEntry`, `BinaryAttribution`).
- The interface contract rule IC-07 says shared concepts use the vocabulary types and their `$def`. Sharing one definition needs those types in a library crate, because the manifest types are in `crates/ocx_package/src/vendor.rs`.
- Claude wrote here that one difference stays, because vendor has several roots. That was wrong: the inspect report's `packages` array already holds one entry per root, each with its own closure. Only `layout` needs a flat list of every package, keyed by identifier.

### Bazel-specific parts of the generic command

Open. These exist for rules_ocx only:

| Part | Why it exists | Read by rules_ocx at |
|---|---|---|
| `tree.link_free_dirs` | directory labels without walking | `ocx/private/set_repo.bzl:81` |
| `_ocx_reserved` path rule | rules_ocx moves `BUILD`, `MODULE.bazel` and `WORKSPACE*` files under that name | `ocx/private/set_repo.bzl:16`, `:134` |
| `--manifest-only` and `content` | facts before download | `ocx/extensions.bzl:266`, `ocx/private/facts.bzl:290` |
| `available_platforms` | platform facts | `ocx/extensions.bzl:407` |
| `index_lookups` | repository-rule invalidation | `ocx/private/facts.bzl:237`, `:339` |
| `target_path` | one conflict check, and the file list of the generated build file | `ocx/private/set_repo.bzl:212`, `:36` |
| Runfiles lookup in the launcher | finding the directory under Bazel | not a manifest field |

Paths in this table are in the rules_ocx repository (federation key `rules_ocx`).

Read on 2026-12-01 at rules_ocx commit [a9c6ffe9](https://github.com/ocx-sh/rules_ocx/commit/a9c6ffe9bfa2acbaa1f273b94b71bd37ae1b083e), the head of [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36):

- **`index_digest`.** One use, `same_index_check` in `ocx/private/facts.bzl:254`. rules_ocx resolves once per platform and compares the `index_digest` of each run's root package. Two different values mean the tag moved between the runs. The value on a non-root package is never read.
- **The reports already name that digest.** `ocx inspect --resolve` emits `resolution.chain`, a list of `{digest, role, …}` rows with `role` one of `index`, `manifest`, `config` (`crates/ocx_cli/src/api/data/package_inspect.rs:369`). No report has an `index_digest` key.
- **`tree.link_free_dirs`.** Two uses: one directory label per listed directory in the generated build file (`ocx/private/set_repo.bzl:81`), and a check that no link lies inside one (`ocx/private/vendor_manifest.bzl:229`). `ocx` defines the list as the top-most directories under `content_dir` with no link at or below them (`crates/ocx_package_manager/src/tasks/vendor.rs:1405`). That is a function of `files` and `links`, except for a directory that holds no file.
- **`tree.files[].executable` and `names_declared`.** Both are parsed and type-checked in `ocx/private/vendor_manifest.bzl` and read nowhere else.
- **Tool `kind`.** Read as `[name, kind]` rows, to compare the names of the resolve run with the names of the vendored directory (`ocx/private/set_repo.bzl:173`). Two lists `binaries` and `entrypoints` carry the same comparison.
- **No path is read before content exists.** The owner asked on 2026-12-01 how Bazel knows where launchers sit when `layout` is absent under `--manifest-only`. rules_ocx works in two steps. The module extension runs `--manifest-only` and reads `available_platforms`, the `[name, kind]` rows, the root digest, `index_digest` and `index_lookups` (`ocx/extensions.bzl:266` to `:276`, `:403` to `:410`; `ocx/private/facts.bzl`). It reads no path field. The repository rule of one platform then runs the full vendor command, reads the full manifest (`ocx/private/set_repo.bzl:412`) and writes the build file from its paths. So `layout` is needed only where the content is on disk. Today's `--manifest-only` still has to state `target_path`, which is why vendor derives a binary path from metadata; with no `layout` there, that derivation has no reader.
- **`vendor_id`.** The owner asked on 2026-12-01 what it is for. It is the SHA-256 of the platform and the sorted package digests (`crates/ocx_package/src/vendor.rs:79`); two directories with equal ids hold the same files. The launcher uses it when it looks for its directory. Under Bazel a launcher is reached through runfiles links, so it tries several candidate directories and takes the first whose `<self>.launch` is byte-identical to the record beside the path it was started by (`locate_with`, `crates/ocx_shim/src/direct.rs:661`). The id in the record makes the records of two different sets differ, so a stale tree is never taken. rules_ocx parses the id and reads it nowhere else, so the comparison is its only job.

  The owner on 2026-12-01: "vendor_id search that sounds like an ugly workaround elaborate why it is really needed". Why the search exists: the `ocx_tool` rule of rules_ocx hands a launcher out under another path. It declares `bazel-bin/<package>/NAME` as a link to the launcher, with the record beside it (`ocx/private/set_rules.bzl`, `_ocx_tool_impl`). That path is not inside the vendored directory; the directory is in the runfiles tree next to it, or only named in a runfiles manifest. So the launcher tries, in order: its own path minus `self`, the entries of `<started>.runfiles`, the runfiles variables of the environment, and the runfiles manifest (`locate_with`, stages 0 to 2 and the manifest scan). A runfiles tree can hold several vendored sets, each with an `l/NAME`, so the launcher needs a test for "mine". A plain directory hits at the first step and needs neither the search nor the id.

  Claude's position: the id can go from the record and the manifest in this series. The new record names its packages by full digest, so two byte-identical records name the same content, and either directory is right. The search stays in this series, because Bazel needs it and it is proven on the remote-execution rigs. It is Bazel logic inside the generic launcher; a follow-up can replace the guessing by an exact runfiles lookup of a path rules_ocx writes down. That follow-up touches the owner's rule that `manifest.json` is the only interface between `ocx vendor` and rules_ocx, so it needs its own decision.
- **Why the manifest lists files and links.** The owner asked on 2026-12-01 whether this re-produces symlinks. It does. Bazel's repository contents cache skips a repository that keeps symlinks (the decision record cites Bazel issue 31456, line 211). So rules_ocx vendors with `--omit-links`, which writes no symlink, and recreates each one inside Bazel from the `links` list. Under that flag the manifest is the only place that names the links. The `files` list has two readers in rules_ocx: the generated build file, and the search for reserved names such as `BUILD` (decision record DV-5, OQ-09). It repeats what is on disk.
- **Link modes, and hard links.** The owner on 2026-12-01: "should hard and softlinks be distinguished? This is more like what the archive can express, so we do not loose the packager intend too early", and "i actually though --no-links would fallback to a copy - not sure if that was anive me or a real use-case and we need to distringuish like three modes".
  - What `--omit-links` does today: vendor writes every symlink, builds the launchers, then deletes each symlink (`crates/ocx_package_manager/src/tasks/vendor.rs:1065`). Nothing is copied. The names are missing until a consumer recreates them, so the mode serves only a consumer that does, which is rules_ocx.
  - A copy mode is a different need: a directory with no symlink that still runs, for a transport or a file system that cannot hold symlinks.
  - So three modes are real: keep the links, replace each by a copy of what it points to, or leave them off and list them.
  - Hard links: `ocx` archives hold them. The tar writer emits a hard-link entry for a second name of one file, and the reader recreates a real hard link (`crates/ocx_util/src/archive/tar.rs:125` and `:255`). The manifest lists symbolic links only (`list_tree`, the `is_symlink` test at `vendor.rs:1464`); two names of one file appear as two regular files, so the intent is lost there. A package with many names for one large binary then costs its size once per name for a consumer that copies.
  - Not checked: whether two hard-linked names are still one file inside a vendored directory.
- **Links.** The generated build file declares each `tree.links` row, and `ocx/private/set_rules.bzl:34` recreates it as a Bazel symlink action.

### Research on 2026-12-01: can rules_ocx do without the file list, and link modes elsewhere

A research worker read the Bazel documentation and issues and the manuals of rsync, GNU tar and GNU cp. The Bazel pages are the current ones; none was pinned to 9.2.0.

Walking a directory in a repository rule:

- `path.readdir()` returns the entries of one directory, and `path.is_dir` tells a directory from a file. `path` has seven members and none reports a symbolic link or a mode bit (<https://bazel.build/rules/lib/builtins/path>).
- No published pattern and no measurement was found for a full walk of 10,000 to 100,000 files.

`glob` in the generated build file:

- "Labels are not allowed to cross the package boundary and glob does not match files in subpackages." (<https://bazel.build/versions/9.0.0/reference/be/functions#glob>). A package that ships a file named `BUILD` makes a subpackage, and the files below it drop out of the glob without a message. rules_ocx has to find those files first, which is one use of the file list today.
- A name that is not a valid label gives an "invalid labels error" (<https://bazel.build/concepts/dependencies>).

Directory labels, which `link_free_dirs` exists for:

- The documentation says of labels that name a directory "you should not use", because Bazel rebuilds "only when the directory itself changes" (<https://bazel.build/concepts/dependencies>).
- A Bazel maintainer wrote "Our current plan is to completely remove support for source directories", at low priority (<https://github.com/bazelbuild/bazel/pull/15774>).

The repository contents cache and symbolic links:

- Issue 31456 is the tracking issue "Stabilize `--experimental_remote_repo_contents_cache`". It lists "Show a warning when a reproducible repo is not added to the local or remote repo contents cache because of its symlinks" and says "The repo is currently left out silently" (<https://github.com/bazelbuild/bazel/issues/31456>).
- The exclusion itself is issue 30160, about symbolic links that cross repositories, and pull request 31458, about links that resolve but not by exact spelling. Both describe the remote cache (<https://github.com/bazelbuild/bazel/issues/30160>, <https://github.com/bazelbuild/bazel/pull/31458>).
- Not confirmed: that a link which stays inside its own repository, such as `bin/cmake3` to `cmake`, keeps a repository out of the local cache. The decision record's line 211 states the cause more broadly than these sources do.

Link modes in other tools:

- rsync has the three behaviours. With no option a symbolic link is skipped with a warning, `--links` copies it as a link, `--copy-links` replaces it with what it points to, and `--hard-links` keeps hard links (<https://download.samba.org/pub/rsync/rsync.1>).
- GNU tar `--dereference` and GNU cp `-L` store or copy the file a link points to; cp `-P` keeps the link and `--preserve=links` keeps hard links (<https://www.gnu.org/software/tar/manual/html_node/dereference.html>, <https://www.gnu.org/software/coreutils/manual/html_node/cp-invocation.html>).
- The OCI layer specification records a hard link as tar type `1`, allowed for every file type except a directory, and a symbolic link as its own type (<https://raw.githubusercontent.com/opencontainers/image-spec/main/layer.md>).

What Claude concludes:

- The file list stays. `glob` cannot replace it, a walk is possible but nothing shows its cost, and `ocx` walks the tree anyway to list the links. A list of files with their exec bit is a plain fact about a directory, useful to any consumer.
- `link_free_dirs` goes. It serves directory labels only, which the Bazel documentation advises against and a maintainer plans to remove. rules_ocx can derive it from the two lists if it keeps using them.

### Research on 2026-12-01: `vendor_id` and the launcher's search for its directory

The owner asked for a worker on this. It read both repositories, the decision records, the earlier spike `.agents/research/research_launcher-runfiles-lookup-spike.md` and the Bazel documentation. It ran nothing.

What the id decides, against the redesigned record without it:

| Situation with more than one candidate directory | Today | Redesigned record, no id |
|---|---|---|
| Two hubs with different selections in one runfiles tree | ids differ, own set taken | rows and packages differ, same outcome |
| Two hubs with the same selection | ids and records equal, first by name wins, content identical | the same |
| Sets for two platforms in one tree | platform is hashed into the id, own platform taken | digests differ per platform, same outcome, with one exception below |
| A stale tree of an earlier build | old digests, rejected | old digests, rejected |
| A runfiles manifest that lists several repositories | as the rows above | as the rows above |

- The exception: when every package a record names has the platform `any`, the records of two platform sets are byte-identical. The other set's launchers are programs for the other platform. The id prevents that today because it hashes the platform. Not verified: that such a package resolves to the same digest in both sets.
- The id guards nothing else. The link mode, the launcher version, an edit after vendoring and the extraction details are in neither the id nor the record.
- One test has the id as its only difference: `candidate_b_skips_an_entry_whose_sidecar_has_another_vendor_id` (`crates/ocx_shim/src/direct.rs:1866`). Every record fixture carries the field.

Where the first step of the search, the launcher's own path minus `self`, fails: every use of the `ocx_tool` executable. That is the executable under `bazel-bin`, `bazel run`, a test with the tool in `data`, a genrule tool, the local sandbox, remote execution, and Windows with a runfiles manifest only. Evidence is in the spike and in `e2e/rbe/RESULTS.md` of rules_ocx.

What Bazel documents: "binaries called *from* the runfiles can't make the same assumption … each binary should provide a way to accept its runfiles root as a parameter using an environment, or command line argument or flag … If that's not set, a binary can guess that it was the first binary called and look for an adjacent runfiles directory." (<https://bazel.build/versions/9.0.0/extending/rules>, Bazel 9.0.0). The runfiles library of rules_cc looks in this order: `RUNFILES_MANIFEST_FILE` and `RUNFILES_DIR`, then `argv0.runfiles/MANIFEST`, `argv0.runfiles`, `argv0.runfiles_manifest` (<https://raw.githubusercontent.com/bazelbuild/rules_cc/main/cc/runfiles/runfiles.h>). So looking beside the started path and in those variables is Bazel's own convention. What the launcher adds is the scan over the entries and the comparison, because it does not know the name of its own repository.

Alternatives, against the constraints:

| Alternative | Result |
|---|---|
| Keep the search, drop the id | proven on every rig; the Bazel knowledge stays in the launcher |
| rules_ocx writes down one exact runfiles path for the launcher | removes the guessing; breaks the owner's rule that `manifest.json` is the only interface, because it is a second contract between rules_ocx and the launcher |
| A wrapper script that starts the launcher at its real path | needs `/bin/sh` or `cmd.exe`; breaks the shell-free start that the remote-execution test checks |
| Hand Bazel the set's own `l/NAME` | the directory then lacks the declared links and the restored reserved files |
| Mirror the whole set under each tool's package | meets every constraint; one link action per file, per tool and per configuration; cost not measured |
| An environment variable set by the rule | reaches `bazel run` and tests only |
| Resolve the started path through links | fails every Bazel leg of the spike, and a copy linked into Bazel's cache resolves to the wrong directory |

What Claude concludes:

- `vendor_id` goes from the record and the manifest. The record gains `platform`, a word every report has, which closes the one case the id covered.
- The search stays. It is the price of two rules together: `manifest.json` as the only interface, and a native launcher that needs no shell. No follow-up is needed unless the owner relaxes the first rule.

Two defects the worker derived from the code, not from a run. Both are for the plan:

- An `ocx_tool` in a Bazel package whose path ends in `/l` gets a false hit at the first step, on its own record, with a directory that lacks the set (`crates/ocx_shim/src/direct.rs:314` to `:328`, `:727`).
- An action that runs a launcher at its path inside the external repository hits at the first step with a directory that has no declared links and no restored reserved files. No rule of rules_ocx does that today.

### Entry points and launchers, 2026-12-01

The owner corrected Claude: "you are mixing up launchers and entrypoints - a launcher launches a command in the composed env which could be an entrypoint", and "entrypoints on the interface surface require a launcher and the entrypoint is resolved at runtime in the composed env".

The two things:

- An entry point is a command that a package declares. In a vendored directory it is the file `p/<HEX16>/e/NAME`, which starts the package's target with the package's private environment. A package has one for each entry point it declares, on the interface surface or not.
- A launcher is `l/NAME`. There is one for each name on the interface surface, a binary or an entry point alike. It applies the composed environment, looks the name up and starts what it finds.

Read from code:

- Today `l/NAME` for an entry point holds a fixed path: the `program` of its record is `@VENDOR_DIR@/p/<HEX16>/e/NAME` (`crates/ocx_package_manager/src/tasks/vendor.rs:580`, `:1277`). With the agreed lookup at start it holds the name only and finds `p/<HEX16>/e/NAME` on the composed `PATH`. So the entry-point directory on `PATH` is what makes `l/NAME` work for an entry point, and not only what a child process needs.
- The composer puts that directory on `PATH` by a rule. After a package's own variables it adds the package's entry-point directory, under the same test that admits the `entrypoints` claim (`emit_root_path_block` and `emit_dep_path_block`, `crates/ocx_package_manager/src/composer.rs:617`, `:648`). No line of metadata declares that row.
- The inspect surface does not hold that row. `project_surface` (`crates/ocx_package_manager/src/tasks/inspect.rs:296`) fills `env` from declared variables only and lists entry points apart, as `entrypoints` rows of `{name, package}`.
- Today's manifest lists a package's entry points in the package row, each with `launcher_path` and `record_path` (`vendor.rs:527`), and rules_ocx reads them to declare the files (`ocx/private/set_repo.bzl:42`, `:93`).

What follows:

- The launch record is the surface row list, which is agreed. So it lists `entrypoints` rows and holds no `PATH` row for them, and the launcher applies the composer's rule. Claude withdrew the new key.
- The rule must not exist twice. It becomes one function in `ocx_launch` that the composer and the launcher both call.
- The launcher must put the directory at the composer's place in the order, which is after the package's own rows. A package with entry points and no variable on the surface has no row to follow, so the record's package table is in composition order. Not checked: that the rows of one package are always next to each other in the composer's output. The vendor lane composes without patches (`vendor.rs:833`), and patches are the case that could split them.

### What a launcher computes at start

The owner asked on 2026-12-01: "that scanner sounds reasonable, but it is probably more? the envionrment composition itself is part of it as well right?"

Claude's answer is that a part of it is. Composition has two halves.

| Half | What it decides | What it depends on | Where it runs |
|---|---|---|---|
| The surface | Which packages are admitted, which variables cross, their order, `${self.env.KEY}`, the conflict checks | The pinned closure only | The composer, when the directory is written. The result is the surface in the manifest and in the record. |
| The last steps | The path behind each `${…}` key and its `:native` or `:posix` form, the entry-point directories, the fold of each row onto the caller's environment, the search for the command | Where the directory lies, the host, the caller's environment | The launcher at start, with code from `ocx_launch` |

- The fold is in the crate already (`apply_one`, `move_to_front`, `remove_segment`, `append_unique`). The scanner, the entry-point rule and the lookup join it.
- `ocx exec` runs the same last steps after the composer. The aim is that both call the same functions, so that a vendored launcher cannot differ from `ocx exec` in them.
- Claude keeps the surface half out of the launcher for three reasons. Its answer cannot change after the directory is written. It needs the whole metadata model, whose size in the launcher is not measured, against a limit of 640 KiB. And a home launcher does not compose either; it starts `ocx exec`, which does.
- The owner has not confirmed this split.
- The finished list that the launcher reads is in its own `NAME.launch`, beside it. It is not in `manifest.json`, which no launcher opens. `ocx vendor` writes the rows to both places: to the manifest for a consumer, and to each record for its launcher. Claude wrote on 2026-12-01 that the launcher "reads that list" and did not say from where; the owner took it for the manifest and asked "which of your two statement was wrong now?" Neither was; the sentence was not clear.
- A launcher parses its record at every start today. The new record has the same number of rows, with `package` added to each, and a small table of packages. Its size and the time to parse it are not measured.

### Who reads the manifest, and what the file list costs

The owner asked on 2026-12-01 whether the file list is necessary, whether it belongs in the root manifest, and whether the manifest is parsed "on an execution path".

- No launcher reads `manifest.json`. A search of `crates/ocx_shim/src` and `crates/ocx_env_apply/src` finds no read of it. A launcher reads its own `NAME.launch`, and under Bazel the runfiles manifest, which is another file. So the size of the manifest costs nothing when a tool starts.
- Two programs read it: `ocx vendor`, which writes it, and rules_ocx, once per repository fetch. The module extension reads the `--manifest-only` form, which has no file list.
- rules_ocx reads the file list for two things. Every file becomes a `srcs` entry of the generated build file, and files with a name Bazel reserves are found and moved aside (`ocx/private/set_repo.bzl:45`, `:86`, `:144`).
- The list is not strictly needed. rules_ocx can walk the directory itself with `path.readdir()`, which it calls already for the top level (`set_repo.bzl:398`). A walk cannot see symbolic links, hard links or the exec bit. The two link lists cover the first two, and rules_ocx does not read the third.
- Measured on 2026-12-01 on the largest package content in this machine's home: 9,118 files give 0.92 MiB of compact JSON for the file rows, 105 bytes a row. The next sizes are about 8,800 and 4,800 files.
- Measured on 2026-12-01 by a research worker, on Bazel 9.2.0, in a repository rule: the walk against the read of the list. The tree is that largest package, copied 1, 5 and 11 times into the rule's own output directory. Times are the median of five fresh fetches in milliseconds, with the lowest and highest in brackets.

  | Files | Walk with `readdir(watch = "no")` | Read and `json.decode` of the list | Size of the list |
  |---|---|---|---|
  | 9,118 | 84 [68–252] | 15 [9–36] | 0.96 MB |
  | 45,590 | 518 [318–866] | 47 [32–305] | 4.9 MB |
  | 100,298 | 777 [701–1532] | 113 [66–166] | 10.8 MB |

  - The walk is an iterative work list, because Starlark has no recursion.
  - A plain `readdir()` on a path inside the rule's own output directory fails with `Error in readdir: attempted to watch path under working directory`. The walk must pass `watch = "no"`.
  - The machine ran another Bazel server and a cache process at the time, so the highest values are noise and the medians are loose.
  - The tree holds no symbolic link, so the worker could not see how a walk reports one.
  - The numbers lie only in this record. The scratch files of the run are not kept.
- What Claude concludes: the walk costs under one second for 100,000 files, once per repository fetch, next to a fetch that downloads and unpacks those same files. The read of the list is about seven times faster and saves well under a second. The list costs 1 MB of manifest per 9,000 files.

Three ways, none chosen:

1. The list stays in `manifest.json`. One file, and a large one.
2. The list goes. The manifest lists only what a walk cannot see, which is the links, and rules_ocx walks.
3. One list per package in a file beside its content, named by the manifest. The manifest stays small, and "manifest.json is the only interface" becomes "manifest.json and the files it names".

### `available_platforms` and `index_lookups`

The owner on 2026-12-01: "i dont get the available_platforms and index_lookups, looks like bazel rqeuired internas to me."

- `available_platforms` is the list of platforms for which every selected package has a build, computed before one is picked (`crates/ocx_package/src/vendor.rs:48`). `ocx vendor` computes it when it selects the platform (`crates/ocx_package_manager/src/tasks/vendor.rs:229`). rules_ocx checks the user's `platforms` list against it and stores it in its lock fact (`ocx/private/hub.bzl:124`, `ocx/private/set_repo.bzl:175`). The inspect report has the same fact for one package under another name: `candidates`, "The platform children of an image index, or the platforms an `ocx.lock` binding pins", in the entry shape that is not resolved.
- `index_lookups` is present only when the run had `--index DIR`. It lists every file under that directory that resolution read, and whether the file existed (`crates/ocx_package/src/vendor.rs:59`). rules_ocx hashes those files into its lock fact, so that a changed snapshot makes the fact stale (`ocx/private/facts.bzl:232`). It is a dependency list of the run, like the `.d` file of a compiler.
- Neither has Bazel's shape, and only rules_ocx reads either. Both describe the run and its selection, not the directory. `index_lookups` shows it most: its paths point into a directory that is not part of the vendored one, and one vendored directory gets two different manifests, with and without `--index`.
- `ocx vendor` has a report of the run already: `VendorReport` on stdout under `--format json`, with `ocx_version`, `output_dir`, `manifest_path`, `content`, `platform` and the packages (`crates/ocx_cli/src/api/data/vendor.rs`). The two fields fit there. The cost is the rule "manifest.json is the only interface between `ocx vendor` and rules_ocx": rules_ocx would read the report as well. Both are published documents under the contract gate.
- With both in the report, the manifest under `--manifest-only` is the inspect report and nothing else of substance, and the vendor object holds only what is on disk.

The owner's ruling on 2026-12-01: both leave the manifest, and neither moves to the report. What that means, read from code:

- `available_platforms`: rules_ocx takes the platforms from the user and runs `ocx vendor --manifest-only` once for each (`ocx/extensions.bzl:247`). It reads the field after the first run only to stop before the later runs (`:272`, "a platform outside the index fails with no further fetch"). Without the field, the run for a platform without a build fails by itself: `resolve_selected_tools` refuses with exit code 78 before the network (`crates/ocx_package_manager/src/tasks/vendor.rs:237`). In `ocx package vendor` the field costs one read of every root's image index (`index_platforms`, `vendor.rs:247`); that read goes too. A caller that wants the platforms of a selection has `ocx inspect`, which lists `candidates`.
- `index_lookups`: its only writer is the lookup recorder, `ocx_index::LookupRecorder`, set up in `crates/ocx_cli/src/app/context.rs:384` and read in `vendor.rs:145`. Nothing else reads the recorder, so it leaves `ocx` with the field. rules_ocx holds the snapshot as a directory path (`mctx.path(tag.index)`, `ocx/extensions.bzl:184`), a directory the user committed and filled with `ocx --index <dir> index update <package>`. It can walk that directory and hash every file. That is coarser than today: a change to any file of the snapshot makes every declaration that uses it resolve again.

### What the change touches

For the plan that follows. Not complete.

- **Flags:** `crates/ocx_cli/src/command/vendor.rs`, `crates/ocx_cli/src/command/package_vendor.rs`, `crates/ocx_cli/src/options/`.
- **Vendor task:** `crates/ocx_package_manager/src/tasks/vendor.rs` (`check_value`, `check_declared_values`, `host_paths`, `ensure_binary_targets_exist`, `resolve_program`, `sidecar_of`), `crates/ocx_package_manager/src/launcher/direct.rs`.
- **Manifest types:** `crates/ocx_package/src/vendor.rs`; the shared report types in `crates/ocx_cli/src/api/data/`.
- **Record and lookup:** `crates/ocx_env_apply/src/launch.rs` (`DirectRecord`), a new lookup module there, `crates/ocx_config/src/env.rs`.
- **Launcher:** `crates/ocx_shim/src/core.rs`, `direct.rs`, `main.rs`; the six blobs under `crates/ocx_store/src/shims/`, their recorded digests in `crates/ocx_store/src/shim.rs` and `crates/ocx_store/src/shim_inputs.sha256`. A new blob changes the launcher generation, so home launchers are written again under a new generation directory on first use.
- **Layout rules:** `crates/ocx_store/src/file_structure/vendor_layout.rs` (`RESERVED_SEGMENTS`).
- **Contract:** `crates/ocx_schema/tests/golden/vendor-manifest.json`, its baseline and `crates/ocx_schema/contract/ledger.toml`; the reports golden if a report type moves.
- **Docs:** `website/src/content/docs/reference/vendor-manifest.md`, `website/src/content/docs/guides/vendor.mdx`, the generated command-line reference.
- **Records and rules:** `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`, `.claude/artifacts/adr_unified_launcher.md`, `.claude/rules/arch-principles.md` (the `ocx_env_apply` row says std and `serde` only), `.claude/rules/subsystem-interface-contract.md`.
- **Tests:** `test/tests/test_vendor.py`, `test_package_vendor.py`, `test_vendor_launcher.py`, `test_vendor_parity.py`, `test_launcher_exec.py`, `test_windows_shim.py`.
- **rules_ocx:** `ocx/extensions.bzl`, `ocx/private/set_repo.bzl`, `ocx/private/set_rules.bzl`, `ocx/private/hub.bzl`, `ocx/private/facts.bzl`, `ocx/private/vendor_manifest.bzl`.
- **Crate rename:** `crates/ocx_env_apply` becomes `crates/ocx_launch`. 89 files name the crate, among them `AGENTS.md`, `scripts/crate_map.toml` and `.claude/rules/arch-principles.md`.
- **Composer and reports:** `crates/ocx_package_manager/src/composer.rs` (`emit_root_path_block`, `emit_dep_path_block`, `synth_entrypoints_path_for`; a composed entry gains its declaring package), `crates/ocx_package_manager/src/tasks/inspect.rs` (`project_surface`; a surface row gains `value`), `crates/ocx_cli/src/api/data/package_inspect.rs`, `crates/ocx_cli/src/api/data/env.rs` (a row gains `package`), `crates/ocx_package/src/metadata/template/scanner.rs`, which moves.
- **Removed with their fields:** `ocx_index::LookupRecorder` in `crates/ocx_index/src/store.rs`, its set-up in `crates/ocx_cli/src/app/context.rs`, `PackageManager::index_lookups` in `crates/ocx_package_manager/src/lib.rs`, and `index_platforms` and `vendor_id` in the vendor task and `crates/ocx_package/src/vendor.rs`.
- **AI config:** a new path-scoped rule under `.claude/rules/` for the launcher crate and `crates/ocx_launch`, with its rows in `.claude/rules.md`.

## Related

- `.agents/discussions/bazel-rbe-rules-ocx.md`: the discussion that led to `ocx vendor`, handed off to a loop on 2026-11-26.
- `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`: the decision record this discussion amends. Lines it touches: the chosen decision (the `vendor-manifest` schema), R-7 (`available_platforms`), OQ-09 (`_ocx_reserved`), OQ-14 (`--manifest-only`), OQ-22 (`tree.link_free_dirs`), and the rule that rules_ocx runs no `ocx` command other than the two vendor commands.
- `.claude/artifacts/adr_unified_launcher.md`: the `direct` record shape, its validation rules and its example.
- `.claude/artifacts/adr_exec_env_model.md` and `.claude/artifacts/adr_otel_telemetry.md`: the rules behind credential and state removal.
- `.claude/artifacts/adr_interpolation_token_grammar.md`: the `${…}` grammar; `Usage::EntryPointArgs` refuses `${deps.*}` and `${self.env.*}`.
- `.claude/rules/subsystem-interface-contract.md`: `vendor-manifest` is the fourth gated document.
- [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784) and [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36), a draft pinned to an unreleased `ocx`.

## Open questions

No point waits for the owner. The entries below go to the goal loop as its docket; each has a recommendation.

One point Claude takes unless the owner objects. The owner said of the question "I dont understand that", so it is said again here in other words.

- [NEEDS CLARIFICATION: Does the launcher read the variables as a finished list, in order, and not work out again which packages and variables belong to it?]
  Recommended: yes. `ocx vendor` works that out once when it writes the directory, with the code `ocx env` uses, and writes the list. The launcher fills in the paths, adds the entry-point directories, applies the list to the caller's environment and finds the command. The owner confirmed the entry-point part.

One point for the plan, not for the owner:

- [NEEDS CLARIFICATION: What are the object `vendor` and the fields inside it called, and what is the row shape for a hard link?]
  Recommended: settle in the plan, from a checked list; the sketch uses placeholders.

Seven smaller points. Claude takes the recommendation unless the owner objects.

- [NEEDS CLARIFICATION: Do `ocx env` rows gain `package`?]
  Recommended: yes. It is an additive field, and the composer must carry the owner for the launch record anyway.
- [NEEDS CLARIFICATION: Is the closed top level accepted in place of the `_ocx_reserved` path rule?]
  Recommended: yes.
- [NEEDS CLARIFICATION: Does `schema_version` go back to 1?]
  Recommended: yes. The contract rule asks for a ledger entry only when a version is above 1 on an item the baseline does not hold.
- [NEEDS CLARIFICATION: Does the vendored launcher keep today's environment rule, with no clean mode in this change?]
  Recommended: yes. A recorded clean mode is additive later and fits the `--hermetic` idea.
- [NEEDS CLARIFICATION: Does the launcher's own search for `ocx` (`find_on_path` in `crates/ocx_shim/src/core.rs`) move onto the shared lookup?]
  Recommended: no. It takes absolute entries only and skips its own directory and other launchers; changing it touches every home installation on Windows.
- [NEEDS CLARIFICATION: Which exit code does a vendored launcher use when the command is not found, and does vendor keep a warning for a `binaries` claim the content does not hold?]
  Recommended: 65, as `ocx exec` (`command_not_found`), and no warning. The launcher's own refusals stay at 78. A check on the vendoring host is the divergence this discussion removes.
- [NEEDS CLARIFICATION: Does today's `crates/ocx_env_apply`, renamed `ocx_launch`, take the `which` dependency and the scanner, or do they get a crate of their own?]
  Recommended: that one crate. Every crate that links it already links `which` through `ocx_config`, except the launcher. Names checked for the rename: `ocx_launch` (matches the `.launch` record and the types `LaunchRecord` and `LaunchKind`), `ocx_exec` (one letter from the existing `ocx_exit`), `ocx_spawn` (the crate starts no process), `ocx_runtime` (reads as the async runtime). 89 files name the crate today.

Not checked so far:

- No real manifest was read to confirm that `p/<HEX16>/e` is on the vendored `PATH`; only the composer code was read.
- The launch-time lookup was not run under a Bazel sandbox or with a runfiles manifest.
- Whether `ocx package create` validates a `binaries` claim.
- Whether the vendor task still holds the resolution chain when it writes the manifest.
- Whether `ocx inspect --resolve --closure` over `ocx.toml` covers every selection `ocx vendor` takes, groups included.
- Whether a vendored launcher applies the project's own environment entries, which the inspect report holds in its top-level `env`.
- The Windows rows of the interpolation table were read from code. No vendored launcher was run on Windows with a `:posix` or `:native` value.
- How the home spells the author-written rest of a `path` value on Windows, to compare with the launcher's whole-value flip.
- The size of the scanner in the launcher.
- Whether Bazel keeps an empty directory inside a directory label, which decides if a derived `link_free_dirs` loses anything.
- How the Unix exec bit is read when a Windows host vendors Linux content.
- Tasks reached through `ocx exec -- task` were not traced for nested signing; only direct calls were searched.
- Which outer flags besides `--no-consent` travel in the state.
- Whether `ocx vendor` honours a declared trusted root after `main` removed `AutoVerifyInput.trusted_root_env`.
- Whether the rows of one package are always next to each other in the composer's output, which the place of the entry-point directory depends on.
- That the order of the inspect surface rows equals the order of the composer's entries. Both were read from code; no report was compared with a composed environment.
- The size in the launcher of the functions for the last steps of composition, the scanner included.
- How a directory walk in a repository rule reports a symbolic link. The measured tree held none.
- The size of a launch record in the new shape and the time a launcher needs to parse it, against today's record.
- Whether the launch record writes its `platform` as the OCI object, as the reports do, or as a string. The requirement that one word has one shape points to the object.
- Whether a module extension can walk and watch the snapshot directory with `readdir` on Bazel 9.2.0, and what that walk costs. Only a repository rule was measured.
- What `ocx vendor -p` prints for a platform without a build, and whether it names the platforms that have one. rules_ocx shows that text once `available_platforms` is gone.
- With the file list gone, nothing records the exec bit of a file. The case of a Windows host that vendors Linux content is still not checked.
- The walk was measured on a busy machine and on Linux only. No run on Windows or macOS.
- Whether `ocx inspect` reports `candidates` for every selection `ocx vendor` takes, which the comparison with `available_platforms` rests on.

## Verification

How the eventual work is checked.

- **Parity.** `test/tests/test_vendor_parity.py` compares a vendored launcher with `ocx exec` for the same selection. It gains the cases that vendor refuses today: a binary outside the first `PATH` directory, a batch-file binary, a package-set `PATHEXT`, and an entry point that names a host program.
- **Shared lookup.** One unit-test table in the crate that holds the lookup. `ocx exec` and the launcher both call that code, so there is one implementation to test. The existing tests of `crates/ocx_config/src/env.rs` must pass unchanged, which shows `ocx exec` did not change.
- **Windows.** The Windows legs of CI run the acceptance suite, and `.github/workflows/launcher-blobs.yml` starts every committed blob on its own runner. A Windows claim counts only when one of those is green.
- **Blob size.** `.github/workflows/build-windows-shims.yml` holds the 640 KiB limit for all six blobs.
- **Familiarity.** The generated `vendor-manifest` schema refers to the same `$def` as the report schemas for every shared concept. One pass compares the manifest of a real vendored set with the `ocx inspect --resolve --closure` output for the same selection.
- **Contract.** The compat gate, the golden byte test and `task website:reference:check` hold the manifest schema, its reference page and the flag reference together.
- **rules_ocx.** Its acceptance suite runs against an `ocx` built from the branch, for every platform its test declarations name. It covers a vendored directory whose files rules_ocx finds by a walk, a changed index snapshot that makes a declaration resolve again, and a declared platform without a build.
- **Manifest only.** The manifest of a `--manifest-only` run is compared with the `ocx inspect --resolve --closure` output for the same selection; they differ in `schema_version` only.
- **Launch record.** The size of a launch record and the start time of a launcher are measured before and after the change, on the largest selection of the test suite.
- **AI config.** `task claude:tests` passes with the new rule and its catalog rows.
- **Atomic publish.** The directory is still built beside the target and renamed into place; a failed run leaves no partial directory.
