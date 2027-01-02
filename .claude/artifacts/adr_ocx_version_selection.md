# ADR: Select the OCX version per project and per call

## Metadata

**Status:** Proposed
**Date:** 2026-12-30
**Deciders:** the owner; architect
**Beads Issue:** N/A, tracked as [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897)
**Related PRD:** N/A, the ratified discussion is [`ocx-version-selection.md`](../../.agents/discussions/ocx-version-selection.md)
**Tech Strategy Alignment:**
- [x] Decision follows Golden Path in `.claude/rules/product-tech-strategy.md`
- [ ] OR deviation justified in Rationale section

**Domain Tags:** api, security, infrastructure
**Supersedes:** N/A. It amends [`adr_exec_env_model.md`](./adr_exec_env_model.md) (what OCX writes into a child), [`adr_unified_launcher.md`](./adr_unified_launcher.md) (which `ocx` a launcher records) and [`adr_self_update_handoff.md`](./adr_self_update_handoff.md) (how the new binary is started)
**Superseded By:** N/A

**Companion:** [`system_design_ocx_version_selection.md`](./system_design_ocx_version_selection.md) holds the flows, the decision function, the argument grammar, the termination proof and the inventories. This record holds the decisions, the contracts, the freeze list, the security part and the test design.

**Terms**, used with one meaning in both files:

| Term | Meaning |
|---|---|
| installed OCX | The first `ocx` that the user's shell or CI job starts |
| started version | The OCX that a handover starts |
| handover | One OCX process is replaced by another OCX version for the same command line |
| call choice | A version named by `--use-version` or `OCX_USE_VERSION` |
| project choice | A version named by `use-version` and `[self]` |
| drift | `ocx.toml` has `use-version`, but `[self]` is missing, is malformed or does not belong to that text. Also: `[self]` is left over after the key was deleted; no version is chosen then, and the lock is stale |
| marker | The variable `__OCX_HANDOVER`, which tells a process that OCX started exactly this file |
| exact start | OCX starts one known OCX file for its own work, with the marker set |
| record | The small file that keeps what is known about one checked OCX version |

## Context

A project pins every tool in `ocx.toml` and `ocx.lock`, except OCX itself. Two people can run different OCX versions on the same files and get different results. An OCX that is too old cannot read the files at all ([ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897)).

The owner ratified the user-visible behaviour on 2026-12-30. An installed OCX that cannot read the rest of the project files must still read one key and start the right version. This ADR turns the ratified points into contracts. It answers the points that were left open, and it corrects a few places where the code does not behave as assumed.

The hard part is time. OCX 0.7.0 is the first version that can hand over. Whatever it reads before the handover can never change, because an installed 0.7.0 meets project files and command lines of every later version.

## Decision Drivers

- An old installed OCX must start a newer version without understanding the newer files or the newer command line.
- A handover must never start another handover without end.
- The started version must receive the command line, environment, streams and signals as the user sent them.
- A cloned project must not be able to run a program that is not OCX.
- What is frozen from 0.7.0 on must be small enough to list on one page.
- A plain call may get slower only by about one OCX start.
- No new dependency and no second binary to publish.

## Industry Context & Research

**Research artifacts:** [codebase recon](./research_ocx_version_selection_codebase_recon.md), [prior art](./research_ocx_version_selection_prior_art.md), both of 2026-12-25.

**Trending approaches:** Go, rustup and Bazelisk choose the version before they parse arguments. Go reads its two lines by scanning raw bytes, before the real parse of `go.mod`. rustup counts nested calls in `RUST_RECURSION_COUNT`. Go sets an internal variable that names the version it switched to, and a counter with a limit of 100.

**Key insight:** The tools that have few loop problems name the target of the switch in a variable and keep a counter as a second net. Go fixed CVE-2026-94447 by always asking its checksum database for a toolchain. The matching rule here is that a digest in a project file is no proof of what the digest contains.

**Not promised anywhere:** the research found no tool that promises that its version key stays readable. OCX makes that promise in [Frozen from 0.7.0 on](#frozen-from-070-on).

## Considered Options

### How does a project get its OCX version

::::choice[How does a project get its OCX version?]{#q-mechanism}
:::option[Handover inside OCX before argument parsing]{#o-handover value=handover recommended=true effort=L door=one-way}
Every OCX from 0.7.0 on can start any other version, so nothing new has to be installed.

- Effect: `ocx` in a project runs the version of that project, and every option reaches it.
- Pro: One binary, one package, one release. It works for every way in which OCX is installed today.
- Con: The part before the handover is frozen from 0.7.0 on.
- Cost: The decision, the marker and two large acceptance lists.
- Risk: A wrong rule in 0.7.0 stays in every installed 0.7.0.

```console {title="one project, one call" hl=3}
~ $ ocx version                      0.9.1
~/app $ cat ocx.toml                 use-version = "0.8"
~/app $ ocx version                  0.8.3
~/app $ ocx --use-version none version   0.9.1
```
:::

:::option[A small front program that starts OCX versions]{#o-front value=front-program effort=L door=one-way}
A second small binary named ocx only chooses the version and starts the real program.

- Effect: Users see the same commands, but `ocx` on `PATH` is another program than today.
- Pro: The frozen part is a program of its own, and it can stay very small.
- Con: Every installer, package, launcher record and `OCX_BINARY_PIN` has to learn which of the two programs is meant.
- Cost: A second published binary for each platform, with signing and size budget.
- Risk: The front program needs registry, login and proxy code for the first download, so it does not stay small.

```tree {title="installed files" hl=2}
bin/
  ocx              front program, frozen
  ocx-main         the real OCX of this machine
```
:::

:::option[OCX as an ordinary tool of the project]{#o-tool value=ordinary-tool effort=S door=two-way}
The project lists the OCX package under its tools and calls it through the toolchain.

- Effect: `ocx exec -- ocx pull` runs the listed version, a plain `ocx pull` does not.
- Pro: It works today and needs no code.
- Con: The installed OCX still has to read the complete project files, which is the problem to solve.
- Cost: None in OCX. Every caller has to write the longer command.

```toml {title="ocx.toml" hl=2}
[tools]
ocx = "ocx.sh/ocx/cli:0.8"
node = "ocx.sh/nodejs/node:24"
```
:::

:::option[Refuse a wrong version and do nothing else]{#o-refuse value=refuse-only effort=S door=two-way}
OCX compares its own version with the project and stops with an error when they differ.

- Effect: The user reads which version is needed and installs it by hand.
- Pro: Very little code and nothing to download.
- Con: The owner ruled that a check that only refuses is not enough.
- Cost: One day.

```console {title="installed 0.9.1, project 0.8.3" hl=2}
~/app $ ocx pull
error: this project needs OCX 0.8.3, this is 0.9.1
help: install OCX 0.8.3 and run the command again
```
:::
::::

:::matrix[Mechanism, weighted]{#q-mechanism-matrix for=q-mechanism}
| Criterion | Weight | handover | front-program | ordinary-tool | refuse-only |
|---|---|---|---|---|---|
| An old installed OCX works in a newer project | 0.35 | 5 | 5 | 1 | 1 |
| Small frozen part | 0.20 | 3 | 4 | 5 | 5 |
| Works with every existing way to install OCX | 0.20 | 5 | 2 | 4 | 5 |
| Effort and later upkeep | 0.15 | 3 | 1 | 5 | 5 |
| Time added to a call | 0.10 | 4 | 4 | 4 | 5 |
:::

### How is an endless handover stopped

::::choice[How is an endless handover stopped?]{#q-loop}
:::option[A marker that names the started file]{#o-named-file value=named-file recommended=true effort=M door=one-way}
A process runs without a new decision only when the marker names its own file, and a counter limits what is left.

- Effect: One command line starts at most two OCX processes, and at most three for `ocx update`.
- Pro: A call into a second project still hands over, because the marker names another file there.
- Con: OCX must know the path of its own running file.
- Cost: One file identity check at each start with a marker.

```pseudo {title="what a started process checks" hl=2}
marker: 1 0.9.1 locked sha256:<index digest> <store>/content/bin/ocx
marker names my own file        -> run, no new decision
marker names another file       -> decide as if there were no marker
```
:::

:::option[A plain marker that forbids a second handover]{#o-plain-marker value=plain-marker effort=S door=one-way}
Any process that sees the marker runs without looking at the project.

- Effect: A tool that calls OCX in a second project gets the version of the first project.
- Pro: No path comparison.
- Con: It is wrong for nested projects, which the ratified rules exclude.
- Cost: Half a day.

```pseudo {title="what a started process checks" hl=2}
marker: 1
marker is set                   -> run, no new decision
marker is not set               -> decide
```
:::

:::option[A counter only]{#o-counter value=counter-only effort=S door=one-way}
Each handover raises a counter and OCX stops at a limit.

- Effect: A wrong decision starts many processes before the user reads an error.
- Pro: It stops every kind of loop.
- Con: It does not prevent a loop, it only ends it.
- Cost: Half a day.

```pseudo {title="what a started process checks" hl=3}
counter: 7
counter below the limit         -> decide
counter at the limit            -> error
```
:::
::::

:::matrix[Endless handover, weighted]{#q-loop-matrix for=q-loop}
| Criterion | Weight | named-file | plain-marker | counter-only |
|---|---|---|---|---|
| No loop in any combination | 0.40 | 5 | 5 | 3 |
| Right version in a second project | 0.35 | 5 | 1 | 5 |
| Clear to explain and to test | 0.15 | 4 | 5 | 3 |
| Works when the own path is unknown | 0.10 | 4 | 5 | 5 |
:::

### How are unknown root options read

The installed OCX looks for the command word. An option it does not know may or may not take the next token as its value.

::::choice[How does the installed OCX read a root option it does not know?]{#q-unknown}
:::option[As a switch, and new options take a value only with an equals sign]{#o-equals value=equals-rule recommended=true effort=S door=one-way}
A rule for all later versions makes the simple reading right for every one of them.

- Effect: Root options added after 0.7.0 that take a value are written as one token.
- Pro: The reading is right for every later version, not only probable. A unit test enforces the rule.
- Con: New root options are less convenient than `--project FILE`.
- Cost: One closed table and one test over the command tree.

```console {title="installed 0.7.0 does not know the option" hl=1}
$ ocx --new-flag=x --use-version 0.9.1 pull     0.9.1 runs, gets --new-flag=x pull
$ ocx --use-version 0.9.1 --new-flag=x pull     0.9.1 runs, gets --new-flag=x pull
$ ocx --new-flag x --use-version 0.9.1 pull     x is read as the command word
```
:::

:::option[Refuse the command line when unsure]{#o-refuse-unsure value=refuse-unsure effort=S door=two-way}
OCX stops when an unknown option stands ahead of the command word.

- Effect: A new switch such as `--new-switch` cannot be used at all with an older installed OCX.
- Pro: Never a wrong guess.
- Con: It breaks the ratified rule that commands and options unknown to the installed OCX reach the started version.
- Cost: Half a day.

```console {title="installed 0.7.0 does not know the option" hl=2}
$ ocx --new-switch pull
error: cannot tell whether --new-switch takes a value
$ ocx --new-flag=x pull                         runs, the value is attached
```
:::

:::option[Assume that an unknown option takes a value]{#o-assume-value value=assume-value effort=S door=one-way}
OCX skips the token after each unknown option.

- Effect: `ocx --new-switch self update` is read as a call of `update` and hands over.
- Pro: Options with a separate value work.
- Con: It is wrong for every new switch, and `self` is then missed.
- Cost: Half a day.

```console {title="installed 0.7.0 does not know the option" hl=1}
$ ocx --new-switch self update     read as value self, command word update
$ ocx --new-switch pull            read as value pull, no command word
$ ocx --new-flag x pull            read as value x, command word pull
```
:::

:::option[Let the started version decide again]{#o-decide-again value=decide-again effort=M door=one-way}
The started version reads the line with its own knowledge and may hand over once more.

- Effect: One command line can start several versions, one after the other.
- Pro: The version that knows the option has the last word.
- Con: The bound on handovers then depends on versions that do not exist yet.
- Cost: Two days, and no complete proof.

```pseudo {title="possible chain" hl=3}
0.7.0 reads the line, starts 0.8.3
0.8.3 reads the line again, knows more options, starts 0.9.1
0.9.1 reads the line again, and may start one more
```
:::
::::

:::matrix[Unknown root option, weighted]{#q-unknown-matrix for=q-unknown}
| Criterion | Weight | equals-rule | refuse-unsure | assume-value | decide-again |
|---|---|---|---|---|---|
| Right reading in every later version | 0.40 | 5 | 3 | 1 | 4 |
| New options and commands reach the started version | 0.30 | 5 | 1 | 3 | 5 |
| Bound on handovers stays proven | 0.20 | 5 | 5 | 4 | 1 |
| Freedom for later root options | 0.10 | 3 | 3 | 4 | 5 |
:::

### When is this already the chosen version

::::choice[How does the running OCX know that it already is the chosen version?]{#q-same}
:::option[File first, version number only outside the store]{#o-file-number value=file-then-number recommended=true effort=S door=two-way}
The same file is the strongest proof, and a number is used only where no digest exists.

- Effect: An OCX from Homebrew with the locked number runs without a second download.
- Pro: Two builds with one number are told apart inside the store.
- Con: One gap stays, which is two different builds with one number where one is outside the store.
- Cost: One file identity check and one text comparison.

```pseudo {title="installed 0.8.3, project locks 0.8.3" hl=3}
running file is the locked file            -> run
running file elsewhere, same number        -> run
running file in the store, another file    -> start the locked file
```
:::

:::option[Version number only]{#o-number value=number-only effort=S door=two-way}
OCX compares its own number with the locked number.

- Effect: A rebuilt release with the same number is not used where the lock names it.
- Pro: No file access.
- Con: Tag `0.6.8_20261115222333` reports `0.6.8` (measured), so the number does not name the build.
- Cost: Half a day.
:::

:::option[Digest only]{#o-digest value=digest-only effort=S door=two-way}
OCX runs itself only when it came from the store with the locked digest.

- Effect: Every OCX outside the store downloads the locked version, also when it is the same release.
- Pro: No gap at all.
- Con: One more download and one more process on every call for all installs outside `$OCX_HOME`.
- Cost: Half a day.
:::
::::

### What proves that a digest is an OCX

A read by digest is answered from the local store first, whatever repository the content came from (checked in the code). The path of a package names the registry and the digest, not the repository. So the store alone cannot answer the question. A file that comes with the project cannot answer it either, for example an index directory that `OCX_INDEX` names.

::::choice[What proves that a digest from a project file is an OCX?]{#q-origin}
:::option[Check the origin once and keep a record]{#o-proof-once value=proof-once recommended=true effort=M door=two-way}
Before the first start OCX confirms that the digest belongs to the official repository, and then it remembers the answer.

- Effect: The first use of a version asks the index once, and the registry when no tag has the digest. Later calls read one small file.
- Pro: A digest of another package in the store cannot be started as OCX.
- Con: One more state file for each version.
- Cost: One index request for each new version, and one registry request when no tag has the digest.

```json {title="state/ocx/sha256-<hex>.linux-amd64.json" hl=3}
{
  "v": 1,
  "leaf": "sha256:<digest of the platform manifest>",
  "version": "0.8.3"
}
```
:::

:::option[Trust the digest in the lock]{#o-trust-digest value=trust-digest effort=S door=two-way}
OCX starts whatever program the digest contains.

- Effect: `ocx version` in a cloned project can run any program that another package put into the store.
- Pro: No request and no record.
- Con: A project file then runs foreign code through commands that only read.
- Cost: None.
:::

:::option[Require a signature now]{#o-signature value=signature-now effort=L door=two-way}
OCX starts a version only when a listed publisher signed it.

- Effect: No version starts today, because the index lists no publisher for OCX yet.
- Pro: The strongest proof.
- Con: The owner ruled that OCX gets no exception, and locked installs are a separate issue.
- Cost: The work of [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902) first.
:::
::::

:::matrix[Proof of origin, weighted]{#q-origin-matrix for=q-origin}
| Criterion | Weight | proof-once | trust-digest | signature-now |
|---|---|---|---|---|
| A foreign program is never started | 0.45 | 4 | 1 | 5 |
| Works with what is published today | 0.30 | 5 | 5 | 1 |
| Time on every later call | 0.15 | 5 | 5 | 4 |
| Effort | 0.10 | 4 | 5 | 2 |
:::

### Who composes the project part of the prompt hook

::::choice[Who composes the project part of the prompt hook?]{#q-hook}
:::option[The installed OCX asks the version of the project]{#o-ask-version value=ask-version recommended=true effort=M door=one-way}
The installed OCX checks consent, asks for the environment report and applies it itself.

- Effect: The prompt shows the tools that the project's version computes.
- Pro: One owner of the shell state, so leaving the project always undoes what was applied. The report is already a stable interface.
- Con: One more OCX process when a project file changed.
- Cost: The start and the reading of one report.

```pseudo {title="what the hook does" hl=2}
check consent over the lock
run <project ocx> --offline --project <file> --format json env --no-pull
apply the entries, keep the shell state
```
:::

:::option[The installed OCX composes everything]{#o-installed-only value=installed-only effort=S door=two-way}
The hook ignores the version of the project.

- Effect: The prompt loses its tools when the project files are too new for the installed OCX.
- Pro: No second process.
- Con: Prompt and command can disagree about the same project.
- Cost: None.
:::

:::option[The hook hands over completely]{#o-hook-handover value=hook-handover effort=L door=one-way}
The version of the project writes the shell state.

- Effect: Leaving the project needs the version that entered it.
- Pro: No report to read.
- Con: Two versions write one state variable, and an unknown major version makes the hook stand down.
- Cost: A frozen format for `__OCX_ENV_STATE` across all versions.
:::
::::

:::matrix[Prompt hook, weighted]{#q-hook-matrix for=q-hook}
| Criterion | Weight | ask-version | installed-only | hook-handover |
|---|---|---|---|---|
| Prompt and command agree | 0.35 | 5 | 2 | 5 |
| Leaving a project undoes everything | 0.30 | 5 | 5 | 2 |
| Small frozen part | 0.20 | 4 | 5 | 1 |
| Time at the prompt | 0.15 | 3 | 5 | 3 |
:::

### How is the key read from a file that is too new

::::choice[How is the key read from a file that OCX cannot parse?]{#q-read}
:::option[The TOML parser in its error-tolerant mode]{#o-recoverable value=recoverable recommended=true effort=S door=two-way}
The library in the tree already returns what it understood together with its errors.

- Effect: The key is found with later syntax errors, unknown keys, a byte order mark and other line endings (measured).
- Pro: No own parser and no new dependency.
- Con: OCX refuses a file with a merge conflict above the key or inside `[self]`.
- Cost: One function and its fixtures.

```pseudo {title="ocx.toml read by 0.7.0" hl=1}
use-version = "0.8"
future-key = @new-syntax          # an error for the parser, the key above is kept
[tools]
```
:::

:::option[An own line scanner]{#o-scanner value=own-scanner effort=M door=one-way}
OCX looks for the line in the raw bytes.

- Effect: The key is found even below a merge conflict.
- Pro: It reads files that no parser accepts.
- Con: OCX would own a second TOML reader, with quoting and multi-line strings to get right.
- Cost: Two days and permanent upkeep.

```pseudo {title="scanner" hl=2}
for each line up to the first table:
  if it starts with use-version: take the text between the quotes
  otherwise: skip it, multi-line strings included
```
:::

:::option[A separate file with one line]{#o-version-file value=version-file effort=S door=one-way}
The version stands alone in a file of its own.

- Effect: Projects get a third OCX file.
- Pro: Nothing to parse.
- Con: The ratified key in `ocx.toml` would not be used.
- Cost: Half a day.

```tree {title="project files"}
.ocx-version      one line, 0.8
ocx.toml
ocx.lock
```
:::
::::

### Which rule holds for one home and several versions

::::choice[Which rule holds for several OCX versions in one home?]{#q-home}
:::option[Every version from 0.7.0 on may use the same home]{#o-additive-home value=additive-home recommended=true effort=M door=one-way}
Layout changes until 1.0 only add files or use new names.

- Effect: Packages, consent and shell state are shared, and nothing is downloaded twice.
- Pro: It is what a handover needs, because both versions run on one command.
- Con: OCX gives up the freedom to change files in place before 1.0.
- Cost: One rule for readers, one inventory and one test with two builds.

```tree {title="$OCX_HOME"}
state/
packages/      used by 0.7.0, 0.8.3 and 0.9.1
index/
```
:::

:::option[One home for each version]{#o-home-per-version value=home-per-version effort=L door=one-way}
Each version keeps its own directory tree.

- Effect: Each version downloads every tool again, and consent has to be given again.
- Pro: No rule for readers.
- Con: Disk use grows with each version, and `ocx clean` sees only one part.
- Cost: A new layout and a migration.

```tree {title="$OCX_HOME"}
0.7/
0.8/
0.9/
```
:::

:::option[No promise]{#o-no-promise value=no-promise effort=S door=two-way}
Versions share one home, and what happens is not defined.

- Effect: A newer version can make consent or shell state unreadable for the older one.
- Pro: No work.
- Con: `ocx clean` of one version can delete what another version needs.
- Cost: Unclear errors later.
:::
::::

### What is the flag pair on the update command called

::::choice[What is the flag pair on the update command called?]{#q-pair}
:::option[The word self]{#o-self-pair value=self-pair recommended=true effort=S door=one-way}
The word already means OCX in the command group, in the managed config and in the lock.

- Effect: `ocx update --self` moves only OCX, `ocx update --no-self` moves only the tools.
- Pro: One word for OCX everywhere a user meets it.
- Con: On `ocx exec`, `ocx env` and others `--self` means the private view of a package.
- Cost: One recorded exception to the rule of one meaning for each flag name.

```console {title="update" hl=1}
$ ocx update --self           only OCX
$ ocx update --self node      OCX and node
$ ocx update --no-self        the default tools
```
:::

:::option[The word ocx]{#o-ocx-pair value=ocx-pair effort=S door=one-way}
The program name is used as the flag name.

- Effect: `ocx update --ocx`.
- Pro: One meaning only.
- Con: A tool may be called `ocx`, so `ocx update ocx --ocx` is a legal line with two meanings of one word.
- Cost: None.

```console {title="update" hl=1}
$ ocx update --ocx            only OCX
$ ocx update --ocx node       OCX and node
$ ocx update --no-ocx         the default tools
```
:::

:::option[The name of the key]{#o-use-version-pair value=use-version-pair effort=S door=one-way}
The flag repeats the name of the key it updates.

- Effect: `ocx update --use-version`.
- Pro: Key and flag share one name.
- Con: The root option of the same name takes a value, and one flag name must have one value type (IC-12).
- Cost: The surface check fails, so this needs a rule change.

```console {title="update" hl=1}
$ ocx update --use-version         only OCX
$ ocx update --use-version node    OCX and node
$ ocx update --no-use-version      the default tools
```
:::
::::

## Decision Outcome

**Chosen Option:** `handover`, with the recommended option of every other question.

**Rationale:** Only `handover` and `front-program` let an old installed OCX work in a newer project, which is the requirement. The front program needs the same download code and changes every way in which OCX is installed. The other questions follow from this one: a marker that names the file keeps nested projects right, the equals rule makes the argument reading right for versions that do not exist yet, and the origin check is the price for letting a project file choose a program.

### The remaining open questions of the discussion

| Question | Decision | Reason |
|---|---|---|
| Final name of the flag pair | `--[no-]self`, with pin K18 below | See `q-pair` |
| Knowing that this already is the version | File first, number only outside the store | See `q-same` |
| Several versions, one `$OCX_HOME` | Every version from 0.7.0 on may share it | See `q-home` |
| Naming both versions on a rejected command line | Yes, one `note:` line on stderr, only when OCX itself reports a usage error, not in the JSON document | It explains an unknown option without touching the output of tools |
| `--use-version` beside `ocx self …` or `--global` | A version is refused with 64, `none` is accepted, the variable is ignored | Both always run the installed OCX. An exported variable must not break `ocx self update` |
| `use-version` together with a tool called `ocx` | The tool stays an ordinary tool and stands first on `PATH` of started tools | The user asked for it by name. If that tool is 0.7.0 or later, it hands over like any other OCX in the project |
| Reading `ocx --new-flag x --use-version 0.9.1 <command>` | `x` is the command word, `--use-version` is not read | See `q-unknown`. In a project the line goes unchanged to the project's version. Without a project the installed OCX reports its own usage error and adds one help line about the position |

The flag pair needs pin K18, an exception to FAM-VOC-02 (see [Constitution and interface check](#constitution-and-interface-check)). This record takes the pin as decided. The owner can still choose another name until 0.7.0 is released. Then only the two flag names change.

### Quantified Impact

| Metric | Before | After | Notes |
|---|---|---|---|
| Time of a call without a handover | one OCX start | plus reading the argument line, the variable and the project files | Not measured on its own. The prototype below is an upper bound, because it includes one exec |
| Time of a call with a handover, version installed | not possible | plus at most one start of the installed OCX and one exec | Linux x86_64, 12 cores: `ocx version` median 6.3 ms, p90 7.4 ms. The same through a prototype that reads both files and execs it: median 7.4 ms, p90 8.6 ms, load average 20 to 25, 600 alternating runs. Measured on the built feature (release profile with the `__testing` feature, not `dist`; same host; load average 12 to 22): `ocx --offline version` median 8.1 to 8.4 ms without a handover and 16.1 to 17.1 ms with one, three runs of 50 alternating calls each (`test_time_of_a_handover`). The budget allows a handover to add at most 2 times the median; the measured one adds about 1 time the median on Linux. GitHub runners, 2026-12-31, the same test ([run](https://github.com/ocx-sh/ocx/actions/runs/53017184176)): macOS arm64 24.2 ms without and 36.0 ms with a handover, Windows x86_64 14.5 ms and 30.5 ms, so both meet the budget |
| Closest existing case | plugin call | same shape | One full OCX start plus today's plugin exec: 18.0 ms against 8.1 ms, load average 17 to 23, 400 runs |
| Processes for one command line | 1 | at most 2, at most 3 for `ocx update` | Version queries on first use are counted apart. Proof in the system design |
| Download | none | one OCX package for each new version | Same store and same clean-up as any package |

### Consequences

**Positive:**
- A project fixes its OCX version in the same two files as its tools.
- A new OCX feature can be used in a project as soon as the project moves, whatever version is installed.
- `OCX_USE_VERSION` gives a CI job and a bug report an exact version without an install step.

**Negative:**
- Nine items are frozen from 0.7.0 on. One of them binds how later OCX releases are published.
- `ocx version`, `ocx --help` and completion answer with the project's version inside a project.
- A command that only read files before can now download and start an OCX.
- Reports have the schema of the project's version. A script that needs one fixed schema sets `OCX_USE_VERSION=none` or a version.
- A shell start file that runs `ocx shell completion` inside a project gets the script of the project's version. The docs recommend `OCX_USE_VERSION=none` there.
- A handover raises the same counter as a launcher. Deep nesting through launchers reaches the limit of 32 earlier than today.

**Risks:**

| Risk | Mitigation |
|---|---|
| A mistake in the frozen part ships in 0.7.0 | Committed fixtures and two acceptance lists seen red first |
| A later release is published in a form that 0.7.0 cannot install, and every installed 0.7.0 is stuck | Freeze item 8 |
| A locked canary is removed from the registry | Exit 79 names the way out (C-018) |
| The digest behind a moved floating tag must stay available | Releases keep an exact tag `X.Y.Z_<timestamp>`. Canaries do not, and the docs say so |
| A project chooses an old OCX with a known defect | Lower limit 0.7.0. An operator sets `requires.ocx` together with `required = true` (see [Security](#security)) |

### Reversibility

| Part | Can change after 0.7.0 | Way back |
|---|---|---|
| Items of [Frozen from 0.7.0 on](#frozen-from-070-on) | No | Only before the release: revert P2.2, which switches the handover on |
| Record file, origin check, order of the slow path | Yes | It is a cache. Delete or replace it |
| Prompt hook | Yes, inside the installed OCX | The hook falls back to one hint |
| `ocx update --[no-]self` | No, it is a stable command option | Deprecation window as for any flag |
| Clean and shared home | More can be kept, never less | A fix in the running version |
| Whole feature, for one user | Yes | `OCX_USE_VERSION=none` |

### Divergences from the settled decisions

| Settled text | What this ADR does | Reason |
|---|---|---|
| Before the handover OCX looks only at `--use-version`, `--project`, `--global`, `-g` and at whether the command word is `self` | It also looks at the word `launcher`. It has a closed table of root options that take a value. When it has to download it reads `--offline`, `--frozen` and the root options it knows. When it has to report an error it reads `--format` and `--json` | The word `launcher` follows from another settled point (`ocx launcher exec` does not choose by directory). Without the table the command word cannot be found. The other options do not change which version is chosen |
| The marker names the version it was started for | It names the file, the digest and the version of the starter | Two builds can report one number, so a number does not name a version |
| On drift the version is resolved, started, and it writes the lock | The same for commands that write the lock. Commands that only read it are refused by the started version with 65, like a stale tool lock today | Otherwise each `ocx exec` could run another version after an edit or a merge, and no lock would name it |
| The hook takes the project part from the project's version when that is installed | It also needs consent for that version. After a pull that changes `[self]` there is one hint until `ocx pull` ran | Consent today looks only at the tools. A pull could otherwise start another OCX at the next prompt, and 0.7.0 cannot learn that check later |
| Test demand: a started version that is missing ends in one error | A package that is gone counts as not installed and is downloaded again when a network is there. Offline it is one error (81), and a program that is missing inside its package is one error (74) | A version that is not installed is downloaded without asking, which is ratified. A package that was removed cannot be told apart from it |

No other settled decision is changed.

## Interface changes

::::interface-change[ocx.toml, key use-version]{#ic-toml-key surface=project-file kind=added compat=compatible option=handover}
One optional top-level string. It takes a tag, a digest, or both. It must stand above the first table.

:::example[Declare a version]{#ex-toml-key mode=pseudo side=after shape=config}
```toml {hl=1}
use-version = "0.8"

[tools]
node = "ocx.sh/nodejs/node:24"
```
:::

:::example[Values that are refused]{#ex-toml-refused mode=pseudo side=after shape=cli}
```console
$ ocx pull                       # use-version = "none"
error: use-version in ./ocx.toml cannot be "none"; remove the line instead
$ ocx pull                       # the line stands below [tools]
error: tool "use-version" is missing a registry; the OCX version belongs above the first table
```
:::
::::

:::evidence[Every value form in the file]{#ev-toml-key level=black-box source=planned result=not-run covers=ic-toml-key step=P2.2}
Test: test_use_version_file_forms
Step P2.2 writes it. P1.1 writes the unit tests and the fixtures.
:::

::::interface-change[ocx.lock, table self]{#ic-lock-self surface=lock-file kind=added compat=compatible option=handover}
Written only when `ocx.toml` has `use-version`. It stands after `[metadata]` and before the first `[[tool]]`. `lock_version` stays 4.

:::example[Lock of a project with the key]{#ex-lock-self mode=pseudo side=after shape=config}
```toml {hl="4-7"}
[metadata]
lock_version = 4

[self]
declared = "0.8"
version = "0.8.3"
digest = "sha256:<image index digest>"

[[tool]]
name = "node"
```
:::
::::

:::evidence[Lock without the key does not change]{#ev-lock-self level=black-box source=planned result=not-run covers=ic-lock-self step=P3.1}
Test: test_lock_without_use_version_is_read_by_previous_release
Step P3.1 writes it. The previous release is the pinned OCX 0.6.6, which reads a lock of the same format as 0.6.8.
:::

::::interface-change[Root option --use-version]{#ic-flag surface=cli-flags kind=added compat=compatible option=handover}
Takes a tag, a digest, both, or `none`. It is read only ahead of the command word.

:::example[One call with another version]{#ex-flag mode=pseudo side=after shape=cli}
```console
$ ocx --use-version 0.9.1 version
0.9.1
$ ocx --use-version 0.9.1 self update
error: --use-version cannot choose a version for "ocx self"; it always runs the installed OCX
$ ocx pull --use-version 0.9.1
error: unexpected argument '--use-version' found
help: write --use-version directly after ocx
```
:::
::::

:::evidence[Flag wins over variable and project]{#ev-flag level=black-box source=planned result=not-run covers=ic-flag step=P2.2}
Test: test_use_version_matrix
Step P2.2 writes it.
:::

::::interface-change[Variable OCX_USE_VERSION]{#ic-env surface=environment kind=added compat=compatible option=handover}
Same values as the flag. Empty counts as unset. OCX passes the choice on to every program that it starts, with the digest added.

:::example[A shell or a CI job]{#ex-env mode=pseudo side=after shape=cli}
```console
$ export OCX_USE_VERSION=0.9.1
$ ocx exec -- printenv OCX_USE_VERSION
0.9.1@sha256:<image index digest>
$ OCX_USE_VERSION='>=0.8' ocx pull
error: OCX_USE_VERSION must be a version tag, a sha256 digest, both joined with @, or none
```
:::
::::

:::evidence[Inner calls get the same version]{#ev-env level=black-box source=planned result=not-run covers=ic-env step=P2.2}
Test: test_inner_ocx_runs_the_call_choice
Step P2.2 writes it.
:::

::::interface-change[Flag pair on ocx update]{#ic-update-self surface=cli-flags kind=added compat=compatible option=self-pair}
A plain `ocx update` in a project with the key also moves OCX. Projects without the key see no change.

:::example[Which entries move]{#ex-update-self mode=pseudo side=after shape=cli}
```console
$ ocx update                OCX and the default tools
$ ocx update --self         only OCX
$ ocx update --no-self      the default tools
$ ocx update node           only node
$ ocx update --self node    OCX and node
$ ocx --global update --self
error: --self does not apply to the global toolchain; use "ocx self update"
```
:::
::::

:::evidence[Exactly the listed entries move]{#ev-update-self level=black-box source=planned result=not-run covers=ic-update-self step=P3.1}
Test: test_update_moves_exactly_the_named_entries
Step P3.1 writes it.
:::

::::interface-change[Reports of update and lock]{#ic-reports surface=cli-json kind=added compat=compatible option=handover}
One optional object `ocx`. It is absent when the project has no `use-version`. `ocx add` and `ocx remove` print the lock report too. Contract C-019 lists each command.

:::example[Update report]{#ex-reports mode=pseudo side=after shape=code}
```json {hl="5-11"}
{
  "schema_version": "<version>",
  "changes": [],
  "unchanged": [],
  "ocx": {
    "declared": "0.8",
    "from_pinned_identifier": "ocx.sh/ocx/cli@sha256:<old>",
    "to_pinned_identifier": "ocx.sh/ocx/cli@sha256:<new>",
    "from_version": "0.8.3",
    "to_version": "0.8.4"
  },
  "metadata_changed": true
}
```
:::
::::

:::evidence[Report carries the object only with the key]{#ev-reports level=black-box source=planned result=not-run covers=ic-reports step=P3.1}
Test: test_update_report_ocx_object
Step P3.1 writes it.
:::

::::interface-change[Error slugs]{#ic-slugs surface=error-document kind=added compat=compatible option=handover}
Twelve new slugs under existing exit codes. The full table is contract C-024.

:::example[Not installed and offline]{#ex-slugs mode=pseudo side=after shape=code}
```json
{
  "error": {
    "kind": "permission_denied",
    "detail": "use_version_not_installed",
    "message": "OCX 0.8.3 (from /work/app/ocx.lock) is not installed and --offline forbids the download"
  }
}
```
:::
::::

:::evidence[Each slug is reached by one test]{#ev-slugs level=black-box source=planned result=not-run covers=ic-slugs step=P2.2}
Test: test_use_version_error_table
Step P2.2 writes it.
:::

::::interface-change[ocx clean]{#ic-clean surface=cli-commands kind=changed compat=compatible option=additive-home}
The locked OCX version of every registered project is kept. A version that was chosen only for a call is not kept.

:::example[Clean in a home with two versions]{#ex-clean mode=pseudo side=after shape=cli}
```console
$ ocx clean --dry-run
held by /work/app/ocx.lock   <packages>/ocx.sh/sha256/<leaf of 0.8.3>
would remove                 <packages>/ocx.sh/sha256/<leaf of 0.9.0>
```
:::
::::

:::evidence[Locked version survives clean]{#ev-clean level=black-box source=planned result=not-run covers=ic-clean step=P3.2}
Test: test_clean_keeps_the_locked_ocx
Step P3.2 writes it.
:::

::::interface-change[Hint of the prompt hook]{#ic-hint surface=shell-hook kind=added compat=compatible option=ask-version}
The hook never downloads. When it cannot get the project part it prints one line on stderr, once when the user enters the project, and again when the project files change.

:::example[Enter a project whose version is missing]{#ex-hint mode=pseudo side=after shape=cli}
```console
~ $ cd app
ocx: this project uses OCX 0.8.3, which is not installed; run "ocx pull"
~/app $
```
:::
::::

:::evidence[Hint is printed once and no request is made]{#ev-hint level=black-box source=planned result=not-run covers=ic-hint step=P3.3}
Test: test_hook_hints_once_without_a_request
Step P3.3 writes it.
:::

:::not-verified{#nv-1}
- The time of a handover is measured on Linux only. The test report of a deep run gives the numbers for macOS and Windows.
- No part that exists only for Windows or macOS has run: the job object, the console signals, the stand-ins that are compiled there, and the launchers built for both.
:::

## Technical Details

### Architecture

The decision function, the argument grammar, all sequence diagrams, the termination proof, the crate and file inventory and the inventory of `$OCX_HOME` are in [`system_design_ocx_version_selection.md`](./system_design_ocx_version_selection.md). In short:

```pseudo
main:                      take the marker, build the runtime
before any parsing:        read argv, variable, project files -> which version?
same version:              run as today
other version:             find or download it, check it, replace this process
```

Order of the choice: flag, variable, `ocx.lock`, the running OCX.

### API Contract

Signatures are the shape to build, not code. An owner in brackets is new. "Existing" names what is in the tree today.

#### Reading

**C-001 Value grammar.** Owner: `ocx_oci`, `crates/ocx_oci/src/ocx_version_spec.rs`, moved from `crates/ocx_setup/src/version_spec.rs`. The old file is deleted, `ocx_setup` uses the new place. The type gets the name `OcxVersionSpec`, because `ocx_package` already has another `VersionSpec`.

```rust
pub enum OcxVersionSpec { Tag(..), Digest(Digest), TagAndDigest(.., Digest) }
impl FromStr for OcxVersionSpec { type Err = OcxVersionSpecError }   // slug invalid_version_spec, 64
impl OcxVersionSpec {
    pub fn tag(&self) -> Option<&str>;
    pub fn digest(&self) -> Option<&Digest>;
    pub fn exact_version(&self) -> Option<String>;   // 0.7.0-canary_2026… -> 0.7.0-canary+2026…
}
```

- Behaviour: as today for `ocx self setup VERSION`. `+` is stored as `_`. Digests are lowercase sha256, sha384 or sha512. With both, the digest decides and the tag is a label. `ocx self setup` keeps its own rule: it asks for the tag and refuses another digest with 65.
- `exact_version` is `Some` only for a tag that starts with three numbers. `0.8` gives `None`.
- A range is no value: `>=0.8` holds characters that no tag may hold. `0.8.x` has the form of a tag, so it is looked up as one and ends with `tag_not_found`.
- `none` is a legal tag for the parser. The readers of flag and variable take it before they parse. The reader of the file refuses it.
- Why it moves: `ocx_project` needs it and may not depend on `ocx_setup` (`scripts/crate_map.toml`).

**C-002 Key in `ocx.toml`.** Owner: `ocx_project`, `crates/ocx_project/src/config.rs`, struct `ProjectConfig` and its raw twin.

- Data: `use-version = <string>`, optional, top level.
- Errors, all 78 with slug `use_version_invalid`: bad grammar, not a string, empty, `none`, or the file is `$OCX_HOME/ocx.toml`. The last one points to `ocx self update`. The caller that knows the home makes this check, because the parser does not know it.
- A key `use-version` inside `[tools]` or a group keeps its present error (`missing a registry`) and gets one more sentence: the line belongs above the first table.
- `declaration_hash` does not cover the key.

**C-003 Table `[self]` in `ocx.lock`.** Owner: `ocx_project`, `crates/ocx_project/src/lock.rs`, struct `ProjectLock`.

```rust
pub struct LockedSelf {
    pub declared: String,      // the text of use-version, byte for byte
    pub version: String,       // what `ocx --format json version` answers
    pub digest: Digest,        // image index digest, never the digest of one platform
    pub other: toml::Table,    // fields this version does not know, written back unchanged
}
```

- Position: directly after `[metadata]`, before the tools. Written only when the key exists, removed when the key is gone.
- `[self]` is usable when its three fields are well formed. `version` has to be a version that OCX can report. When `declared` holds a digest, that digest has to equal `digest`. Otherwise it counts as drift, so a lock can never point to another digest than the one in `ocx.toml`.
- A text that this OCX cannot parse, for example a form that a later release added, is known through the lock alone: when `declared` equals the text of the key byte for byte, the locked digest is the version, and the text is not parsed. The version that wrote the lock knew what the text means. Empty and `none` are never such a text. Without a `[self]` for exactly this text the result is `use_version_invalid`, as for every wrong value, and `ocx lock` of this OCX refuses it too. The locked version reads `ocx.toml` by its own rules, and one that does not know the form refuses it with 78 in every command that loads the project. A release that adds a form therefore never locks a version for it that cannot read it.
- A digest pin with a typing error is not such a text, or it would start another digest than the one the project names. A text that is not read as a digest pin and holds an `@`, a hash name (`sha256`, `SHA-256`, also of 384 and 512 bits) or more than 40 hex digits in a row has to hold the locked digest exactly as `[self]` spells it, and nothing else that looks like a digest. Otherwise `[self]` is not usable. This holds for tags too, because `sha256-<hex>` is one. A tag with a git commit in it (`0.9.0+sha.5114f85`) stays a tag. So a later form uses these marks for a digest only. A short hex text without a mark cannot be told from a tag.
- Both tests for a stale lock also compare `[self]` with the key: `ProjectLock::is_current`, and `ProjectLock::declarations`, which `pull`, `upgrade`, the composer and the drift check use. So every command treats OCX like a tool whose declaration changed. A `[self]` table without the key is stale for the same reason: a deleted tool makes the lock stale too. The installed OCX runs, commands that only read the lock exit 65, and `ocx lock` drops the table. One gap: a table without the key that is also malformed is not noticed by the reading commands; `ocx lock` drops it as well.
- Text from `[self]` and paths are printed only through `escape_for_terminal`.
- The rest of the lock keeps `deny_unknown_fields`. Only `[self]` is open for new fields.

**C-004 Tolerant read.** Owner: `ocx_project`, new file `crates/ocx_project/src/use_version.rs`.

```rust
pub enum Found<T> { Absent, Value(T), Malformed, Damaged(DamagedFile) }
pub fn declared_text(ocx_toml: &[u8]) -> Found<String>;    // raw, so that it is compared byte for byte; escaped where it is printed
pub fn locked_self(ocx_lock: &[u8]) -> Found<LockedSelf>;
pub enum ActivateKey { Absent, Known(ActivateMode), Unknown(String) }
pub fn activate_key(ocx_toml: &[u8]) -> ActivateKey;    // for the prompt hook, C-021
```

- Uses `toml::de::DeTable::parse_recoverable`, which is in the tree (`toml` 1.1.8). Only the named keys are looked at. `lock_version` is not looked at. Unknown fields in `[self]` are kept in `other`.
- `Damaged` gives 78, slug `use_version_unreadable`, and the message names file and line. It holds when one of these is true:
  1. A syntax error, a duplicate field included, starts at or above the end of what is read. The end is the line of the key, or the last line of `[self]`.
  2. The key or the table is there twice, or `self` is written in another form than one `[self]` table.
  3. The key was not found, the file has a syntax error, and a line spells the key or the table, also indented or in quotes.
- So a merge conflict never silently runs another version. That includes the result of `merge=union`, which OCX recommended for `ocx.lock` until 0.7.0 and which leaves both sides without a marker. The rule was tried with `toml` 1.1.8 on 19 inputs. Refused: conflicts above the key and inside `[self]`, a union merge, also when only the last line of `[self]` is there twice, two keys, a bad value, an open block. Read: later errors, unknown keys above and below, CRLF, a byte order mark.
- `Malformed`: this part of the file has no syntax error, but `[self]` is not usable (C-003). It counts as drift. `ocx clean` keeps everything then.
- This read has its own size limit of 4 MiB. The strict readers stop at 64 KiB today, and a later version may raise that. A larger file is `Damaged`.
- A project file that exists but cannot be opened gives no choice. The command then reports the I/O error itself (74), as today. The same holds for the lock: nothing is started and nothing is asked.

**C-005 Argument reading.** Owner: `ocx`, new file `crates/ocx_cli/src/app/pre_read.rs`.

```rust
pub struct PreRead {
    pub use_version: Option<CallChoice>,      // Installed (typed `none`) or Version(OcxVersionSpec, typed text)
    pub project: Option<PathBuf>,
    pub global: bool,
    pub command_word: Option<OsString>,
    pub known_root_options: Vec<OsString>,    // for the download context only
    pub offline: bool,                        // anywhere before `--`
    pub frozen: bool,                         // anywhere before `--`
}
pub fn pre_read(argv: &[OsString]) -> Result<PreRead, PreReadError>;
pub fn without_use_version(argv: &[OsString]) -> Vec<OsString>;
```

- The grammar and the closed table are in the system design, section "Argument reading". The table is data in this file and is never derived from the command tree.
- Errors, all 64: no value, empty value or given twice (`invalid_command_line`, existing); bad grammar (`invalid_version_spec`, existing).
- Limit, decided on 2026-12-30: when an option of the table stands without its value directly ahead of `--use-version`, as in `ocx --project --use-version 0.9.1 pull`, the removal joins it to the next word. The started version then reads `--project pull`. The line as typed is an error in every version, so this never changes a correct line. The rule "always remove, change nothing else" stays, because an exception would forward `--use-version` to a version that may not know it, or let the installed OCX report an error about the rest of the line. A test pins the behaviour.
- `--use-version` is also declared in `ContextOptions`, so help, completion and `cli.json` show it. `without_use_version` runs before the normal parse in every case, so the normal parser never decides about it.
- Rule for OCX itself: a root option added after 0.7.0 that takes a value accepts only `--name=value` and has no short letter with a value. A unit test over the command tree enforces it.

**C-006 Decision.** Owner: `ocx`, new file `crates/ocx_cli/src/app/use_version.rs`.

```rust
pub enum Decision { Run(Running), Start(Target) }
pub enum Running { Unchosen, Call { passed_on: OsString }, Project(Option<Resolved>), Installed }
pub struct Resolved { pub choice: OcxVersionSpec, pub version: String }    // the text was resolved for this command line
pub enum Target  { Installed(PathBuf), Version { choice: OcxVersionSpec, why: Why } }
pub fn decide(inputs: &Inputs<'_>) -> Result<Decision, DecisionError>;
```

- `Inputs` holds only values: argument reading, variable, project files, marker, own path, installed path. The function reads nothing, so the whole table can be tested in one process.
- Before it, OCX takes over the state that a parent OCX passed down in `__OCX_ENV_STATE`, in the two parts that `Context::try_init` reads today. The header gives home, offline and frozen (`Inherited::home`, `Inherited::narrowing`). The payload gives the policy, for example `no_project` and the config path (`install_received_policy`). Without this step a child of `ocx --offline exec` could download, and the two versions could see different projects.
- The header is frozen and every version can read it. The payload can change. When this OCX cannot read it, those fields count as not set, as today. The started version may then know that no project is wanted while the installed OCX chose it by the project. That runs another version, never another project.
- It runs at the top of `App::run`, ahead of `ColorMode::from_args`, removed spellings and plugin dispatch. `app::seam` calls `run_from` and is not affected.
- With log level `debug`, one line names the version, the reason and the path. Without it a handover prints nothing.
- The project is found by the existing `ConfigLoader::project_path`. A path that does not exist gives no choice, and the command reports it as today (79).
- On drift the declared text is resolved as `ocx lock` resolves a tool (`Lookup::Ordinary`, C-009), and that version runs. It then does what OCX does with a stale tool lock today: commands that write the lock write `[self]`, commands that only read the lock stop with 65, and without a lock they stop with 78. So a command never keeps working on a version that no lock names.
- A project without the key gives no choice, and the running OCX stays. Below a tool of another project that is the version of that other project.
- When the chosen file is the running file, `Run` carries the same facts as a handover would: the text for the children, or the resolved digest and version.

**C-007 Variable `OCX_USE_VERSION`.** Owner: `ocx_env`, `crates/ocx_env/src/vars.rs`.

- Declaration: `String`, `Public`, `on_invalid = ErrorAlways` (C-009), propagation `UserInput`.
- `check_declared()` does not check `String` rows. The decision validates the value and raises `InvalidEnv` (78, `invalid_env`). `InvalidEnv` gets an accepted-values text for this row.
- Beside the command word `self` and beside `--global` the value is neither used nor checked, so a wrong value never blocks `ocx self update` or the prompt.

#### Finding and starting

**C-008 Record.** Owner: `ocx_store`, `crates/ocx_store/src/file_structure/state_store.rs`.

```rust
pub struct OcxVersionRecord { v: u32, leaf: Digest, version: String }
impl StateStore {
    pub fn ocx_version_record(&self, index_digest: &Digest, os_arch: &str) -> PathBuf;
        // state/ocx/<algorithm>-<hex>.<os>-<arch>.json
}
```

- Written last and atomically with `ocx_util::fs::write_private_file_atomic`.
- It exists only when three things are true: the digest was confirmed to belong to `ocx.sh/ocx/cli`, the package is complete, and the program answered the version query.
- It is a cache. Missing, unreadable or another `v` means that the slow path runs again. Unknown fields are ignored. Other users of the same home can read it (it holds no secret), so the helper gets a variant for that.
- A call can create a record for any version. So a project choice uses a record only when `record.version` equals `[self] version` and passes the lower limit. Otherwise the result is 65 or 78, as after a version query.
- It says nothing about signatures. They are checked when a version is unpacked, for a locked version too since [ocx-sh/ocx#907](https://github.com/ocx-sh/ocx/pull/907). So the record keeps its name, and a version that is already unpacked is not checked again.

**C-009 Ensure a version.** Owner: `ocx_package_manager`, new file `crates/ocx_package_manager/src/tasks/use_version.rs`.

```rust
pub struct SelectedOcx { pub digest: Digest, pub leaf: Digest, pub version: String, pub program: PathBuf }
// `locked` is `[self] version`, given for a project choice only: lower limit and mismatch are checked against it
pub fn known_ocx(files: &FileStructure, digest: &Digest, locked: Option<&str>) -> Result<Option<SelectedOcx>, UseVersionError>;    // fast path, one read, one stat
impl PackageManager {
    pub async fn ensure_ocx(&self, choice: &OcxVersionSpec, lookup: Lookup, locked: Option<&str>) -> Result<SelectedOcx, UseVersionError>;
}
pub enum Lookup { Ordinary, Live }
```

- Steps, in this order: turn the tag into a digest, prove the origin, read the image index and refuse the digest of one platform, install without candidate link and without select, ask for the version, write the record. Nothing is read by digest before the origin is proven.
- Exactly two things prove the origin:
  1. A tag row of `ocx.sh/ocx/cli` has the digest as its content, in the root document that this process fetched from the configured package index.
  2. The registry itself confirms the digest: `probe_manifest_digest_addressed` (existing, `crates/ocx_oci/src/client.rs`), with the repository that this fetched document names, `ReadAddressing::Canonical`, and an answer that equals the digest.
- No proof: content in the store, the local copy of the index, a directory from `--index` or `OCX_INDEX` (also when a parent OCX passed it down), an imported package, the answer of a registry mirror. An index mirror from the user's, the system's or the managed config is the configured index. Without a configured index for `ocx.sh` nothing can be proven, and the result is 79.
- The install goes through the manager with `with_auto_verify`, so the publisher check of every package applies to OCX too. It runs when the version is unpacked, and a tag, a digest and a locked version get the same answer. It uses the entries that the saved and the fetched publisher list share, and refuses when none is left. After the install the row of the chosen tag is saved, as for a package tag. A saved publisher list is never replaced, and nothing is saved under `--frozen`.
- `Lookup::Ordinary` is used for a call choice and for drift: local index first, as for every package tag. `Lookup::Live` is used for `ocx update`: ask the network.

| Option | Tag to digest | Proof of origin | Download |
|---|---|---|---|
| none | as `Lookup` says | both ways | yes |
| `--frozen` | local index only, else 81 | both ways, because this moves no tag | yes |
| `--offline` | local index only, else 81 | only an existing record, else 81 | no, 81 |

- The download does not enforce the required tier or `requires.ocx` of the managed config, as `ocx config update` does not today. Otherwise an installed OCX that is too old could never fetch the version that the config asks for. A managed config whose `requires.ocx` this OCX does not meet is not used at all: its mirrors, its credentials and its trust rules are left out too. Nobody knows what a document means that says it is for another version, and half of it could be the half that must not stand alone. The files on the machine (user, system, `$OCX_HOME`) apply as always. So a machine that reaches the registry only through a mirror needs that mirror in one of these files. When the download then fails, the error names the document that was left out and why. The started version then enforces both rules for its command as it does today. `version`, `about`, `clean` and `config` are exempt there.
- The program is `content/bin/ocx`, on Windows `content/bin/ocx.exe`.
- Limits: the first version query of a new program has 30 s, because a virus scanner may read the file first. It runs in the directory of the package, and the process is ended when the limit is reached. Two processes that install the same version at once are safe through the existing package locks, and both write the same record.
- The context for the download is built from the environment, the config files and the root options that this OCX knows. An option that it cannot use is left out here and still reaches the started version. No update check, no managed refresh and no drift hint run in this phase.
- A variable of a later release may hold a value that this OCX cannot read. Such a value counts as not set while the version is looked up and fetched, and reaches the started version unchanged. The property is part of the row of the variable, and a row that does not say it does not compile:
  - `ErrorInCommand`: left out of the download, refused by the command. `OCX_PATCHES`, `OCX_TELEMETRY`, `OCX_LAZY_MODE`, `OCX_LAZY_REPORT`, `OCX_TOOLCHAIN_ACTIVATE`, `OCX_TOOLCHAIN_PINNED`, `OCX_NO_COMPLETION`, `OCX_NO_HOOK`, `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE`, `OCX_QUIET`, `OCX_JOBS`, `OCX_UPDATE_CHECK_INTERVAL`, `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE`, and `RUST_LOG`.
  - `ErrorAlways`: the value decides whom to trust, whether and where the network is used, what is written, or which files are read. The call stops with 78 before any request. `OCX_OFFLINE`, `OCX_FROZEN`, `OCX_REMOTE`, `OCX_NO_CONFIG`, `OCX_USE_VERSION`, `OCX_NO_PROJECT`, `OCX_NO_CONSENT`, `OCX_ALLOW_YANKED`, `OCX_MIRRORS`, `OCX_NO_CONFIG_REFRESH`, `OCX_NO_VERIFY`, `OCX_NO_UPDATE_CHECK`, `OCX_NO_CODESIGN`, `OCX_NO_MODIFY_PATH`, `OCX_VENDOR_PATCHES`.
  - `Default`: no text is outside the grammar (a path, free text), so nothing is left out. Five readers refuse what such a text names, and stop the download as they stop every command: `OCX_CONFIG` and `OCX_PROJECT` (79, no such file), `OCX_MANAGED_CONFIG` and `OCX_TOOLCHAIN_DIR` (78), `OCX_EXTRA_CA_CERTS` (74).
  - One row differs from what it says. `OCX_AUTH_<registry>_TYPE` is `ErrorAlways`, but an unknown type counts as anonymous with a warning, in every command and in the download. That can lose a credential and never sends one, so it stays.
- The test over the variables runs all public rows and compares each with this list.
- Config files are read whole or not at all. A value in them that this OCX cannot read stops the call with 78 before any request. Values that only a command needs are the exception: the keys of `[update]`, and `max_age`, `max_size` and `prune_interval` of `[cache]`. They are kept as unusable, the command that needs one reports it, and the download goes on. `[cache] read_only` is strict, because it decides whether the download may write. A key that it does not know is ignored, with one exception, `[shell.consent]`, because a key there could take consent away. An unknown key in it or in its table `namespaces` drops the whole `[shell.consent]` with a warning, and the rest of the file applies. When `namespaces` has an `exclude`, the call stops with 78 instead, because without the table a wider grant of another file would stand.
- Warnings about the configuration come from the started version, and so does the one about a cache directory that cannot be used. The installed OCX keeps its own back while it only looks the version up, so each stands once. When no other OCX starts, because the version is not found, not fetched, too old or cannot be started, the installed one prints what it kept back, ahead of the error. The notices about variables follow the same rule.
- The download uses the blob cache as every download does: with `read_only` it reads from it and changes no byte and no time. It never prunes the cache, so nothing prints or waits ahead of a start. `ocx lock`, `ocx add` and `ocx update` that fetch an OCX for `[self]` are commands that install, and the prune after an install applies to them. A warning about a single blob comes from the OCX that reads or writes this blob; the started version would not repeat it. A prune never removes anything that a chosen version needs to start: it works on the cache alone, and an installed version is not in it.
- An error about a variable or a config file that stops the download names what chose the version and the way out of C-024, because the user may not know that a version was looked up at all.
- Without a home directory there is no place for a version. When the line, the variable or the project names one, the call stops with 78 (`use_version_no_home`) and names what chose it and the way out. When nothing names one, OCX behaves as before 0.7.0.

**C-010 Same version.** Owner: `ocx`, `crates/ocx_cli/src/app/use_version.rs`.

1. The running file is the program of the chosen version: yes. Compared by file identity, not by text. `ocx_util::fs::same_dir` does this for directories today, a form for files joins it.
2. The running file is outside the store and the choice holds no typed digest: the own version equals `[self] version`, or `exact_version` of the typed tag, or the record's `version`: yes.
3. Otherwise no.

A typed text that this OCX cannot parse counts as a digest in rule 2: only the locked digest names the version.

Rule 2 puts nothing into the store. When such an installed OCX is replaced later, the project's version has to be downloaded then. `ocx --use-version <digest> version` puts it into the store in advance.

**C-011 Marker and handover.** Owner: `ocx_package_manager`, new file `crates/ocx_package_manager/src/launch/handover.rs`, inside the launch seam.

```rust
pub enum MarkerState { Call, Locked, Resolved, Installed }
pub struct Marker { pub starter: String, pub state: MarkerState, pub choice: Option<OcxVersionSpec>, pub program: OsString }
pub enum MarkerRead { Absent, Unreadable, Marker(Marker) }
pub fn hand_over(start: HandOver<'_>) -> HandoverError;     // returns only on failure
pub fn exact_start(program: &Path, state: MarkerState, choice: Option<&OcxVersionSpec>) -> Vec<(&'static str, OsString)>;
```

- Text form: `1 <starter version> <state> <choice or -> <program path>`, split at the first four spaces. The starter has to be a number that OCX can report, read with the function of the lower limit (C-024), so `1.0.0-rc.1` is one; otherwise the marker is unreadable. It is the installed OCX that the command line was typed to; the second handover of `ocx update` passes on the starter it received, so a rejected command line never names the version in between. The choice is `<tag>@<digest>` or a digest, always with the image index digest. The path is the rest and may contain spaces or bytes that are not UTF-8.
- States: `call`, `locked`, `resolved` (the declared text was resolved just now), `installed`.
- `hand_over` inherits the process environment and changes only the variables of C-013. It does not go through `Env`, because `Env` changes the case of names on Windows. Arguments are `OsStr`.
- Unix replaces the process. On Linux a start that fails with `ETXTBSY` is tried again for at most 1 s, because the file may have been written a moment ago.
- Windows starts the program, waits and exits with its code. While it waits it ignores every console event, not only Ctrl-C. The program runs in a job object that ends it when the waiting OCX is ended, as the launcher does today (`crates/ocx_shim/src/main.rs`). Without it a cancelled CI step would leave the tool running.
- It writes no launch record. The started version records the tool that it starts. It must not use `Launch::exempt`, which is refused when records are required.
- Error: 74, slug `use_version_start_failed`, one message with path and version. `LaunchError::Spawn` is exit 1 and is not used here.

**C-012 Entry point.** Owner: `ocx`, `crates/ocx_cli/src/main.rs`; reader in `ocx_env`.

- `main` becomes a synchronous function. It takes the marker first, then builds the Tokio runtime, then runs `app::finish(app::run(..))`. There is still exactly one `app::finish(`.
- "Take" means read once and remove from the process environment. That is only sound while the process has one thread, which is why it cannot live inside `#[tokio::main]`. `ocx_env` owns this one function, because reads and writes of the environment are banned everywhere else.
- The declaration has the class `HookLocal` (removed at every projected spawn) as a second net.
- `ColorMode::from_args` must not panic on arguments that are not UTF-8.

**C-013 Environment of the started version and of its children.** Owner: `ocx_package_manager`, `crates/ocx_package_manager/src/exec_env.rs`; struct `Spawn` gets one field with the three values.

| Variable | Started version (handover) | Programs that OCX starts (`exec_env::project`, all three modes) |
|---|---|---|
| `OCX_USE_VERSION` | Call choice: the text below, or `none`. Otherwise unchanged | The same value when the choice was a call choice, also when no handover happened. Otherwise as the mode says |
| `__OCX_HANDOVER` | The marker | Never |
| `__OCX_INSTALLED` | Path of the installed OCX by the rule below, spelled as `binary_pin_value` does. Written each time, an inherited value is never passed on unchecked | The same |
| `OCX_BINARY_PIN` | Unchanged | The running OCX, as today (`binary_pin_value`) |
| `__OCX_LAUNCHER_DEPTH` | Raised by one | As today |
| `PATH` | Unchanged | One more entry, see below |

- Text of a call choice: a tag that was looked up becomes `<tag>@<digest>`. A typed digest, alone or with a tag, stays as typed. A tag that needed no lookup (rule 2 of C-010) stays a tag.
- `__OCX_INSTALLED` counts only when it is an absolute path to an existing file and the running file lies in the package store of `$OCX_HOME` without being `current`. An OCX outside the store, and the OCX that `current` names, is itself the installed OCX. When the variable names a file that is gone, `current` takes its place, when it exists; else the running file. A relative or empty value counts as not set. So `ocx exec -- ./target/debug/ocx self setup` runs that build and not the one that started it, and a version that this build starts comes back to it.
- `OCX_BINARY_PIN` and launchers: the launcher of a toolchain calls `ocx --project DIR exec` or `ocx --global exec`. It decides again and is right in every project. The launcher of a package calls `ocx launcher exec` and stays on the running version. Limit: every program that `ocx exec` has started and that still runs, a shell for example, keeps its pin. When `ocx update` and `ocx clean` have removed that version meanwhile, the launcher of a package names the variable and stops, as it does today.
- `PATH` entry: when the running OCX was chosen and lies in the store, its `content/bin` stands directly above the inherited `PATH` and below every composed directory. It applies to Layer and Isolate. Clean has no inherited `PATH`. It is recorded in `__OCX_ENV_STATE` like every composed entry, so `--isolate` removes it again.
- It never appears in `ocx env`, `ocx direnv export` or the prompt hook, because these print the composition and do not call `project`.
- `__OCX_INSTALLED` is declared `Path`, `Plumbing`, `UserInput`. It and `OCX_USE_VERSION` are carried through Clean like `__OCX_LAUNCHER_DEPTH`.
- This changes a rule of `adr_exec_env_model.md`: OCX writes a second public variable into a child. The test `ocx_writes_no_public_variable_but_the_pin_into_a_child` keeps its meaning without a call choice and gets a twin with one.

**C-014 Exact start.** Owner: `ocx_package_manager`, `tasks/update_check.rs` and `tasks/use_version.rs`.

- Four places start an OCX file for OCX's own work: the version query, `ocx self setup … --handoff`, the environment query of the prompt hook, and the second handover of `ocx update`. All set the marker for exactly that file. The started process therefore never decides again.
- `query_installed_version` and `run_handoff` start with an environment that this contract fixes. `OCX_USE_VERSION=none` alone would not be enough: with an inherited `__OCX_INSTALLED` it sends the new binary back to the old one.
- The version query for a new version runs with an environment that holds only the marker, and on Windows `SystemRoot`. Every later version has to answer it that way, see the freeze list.
- A process that reaches its time limit is ended, never left behind.

**C-015 Launcher recording.** Owner: `ocx_package_manager`, `launcher/generate.rs`, function `trampoline_ocx_binary`.

- First that exists: `current` in `$OCX_HOME`, the file named by `__OCX_INSTALLED` under the rule of C-013, the running file. So a launcher never records the path of a project's version, which is gone after an update and a clean.

**C-016 Depth.** Owner: `ocx_launch`, a new module for the limit and the "next depth" rule, moved from `crates/ocx_shim/src/core.rs`. The launcher and OCX then share one limit.

- A handover raises the depth by one. At 32, or when the value cannot be read, OCX stops with 78, slug `use_version_loop`. The message names the last two versions.

#### Lock, update, clean

**C-017 Writing `[self]`.** Owner: `ocx_project` for the format, `ocx` for the commands that write the lock.

```pseudo
self_entry(key, lock, running, moves_ocx):
  key absent                                      -> no [self]
  [self] belongs to the key and not moves_ocx     -> keep it, unknown fields included
  running was resolved for exactly this key       -> declared = key, version and digest of the running OCX
  otherwise                                       -> ensure_ocx(key), take its version and digest
```

- `ensure_ocx` uses `Live` in `ocx update` and `Ordinary` in the other commands, as for tools.
- "Resolved for exactly this key": the running OCX has a `Resolved` from its own decision or from the marker, its tag or digest is the one in the key, and its record leads to the running file. The key is read again under the lock that these commands take on the project files. So an edit during a handover never pairs the new text with the old digest.

- Every command that writes the lock follows it: `add`, `remove`, `lock`, `update`, `upgrade`. `ocx lock --check` and `ocx update --check` write nothing and exit 88 when `[self]` would change (C-018).
- Only `ocx upgrade` writes `use-version` (C-018a).

**C-018 `ocx update`.** Owner: `ocx`, `crates/ocx_cli/src/command/update.rs`.

| Line | OCX moves | Tools that move |
|---|---|---|
| `ocx update` | yes, when the key exists | default group |
| `ocx update --self` | yes | none |
| `ocx update --no-self` | no | default group |
| `ocx update NAME`, `ocx update -g GROUP` | no | the named ones |
| `ocx update --self NAME` | yes | the named ones |

- When OCX moves and the running OCX is the project choice: resolve live. The same digest: continue. Another digest: `ensure_ocx`, then hand over to it with state `resolved`. That version resolves the tools and writes the lock.
- With state `resolved` there is no second resolve and no further handover. With a call choice, `none` included, there is never a handover: the running OCX does the work, and `[self]` follows C-017.
- What happens with a missing or stale lock follows the rules for tools:

| Lock | `ocx lock`, plain `ocx update` | `ocx update --no-self` | `ocx update --self`, with or without names | `ocx update NAME`, `-g`, `ocx upgrade` |
|---|---|---|---|---|
| Missing | created with `[self]` | created with `[self]` | 78 | 78 |
| Tools drifted | tools as today | tools as today | 65 | 65 |
| Only `[self]` drifted | `[self]` written | `[self]` written for the declared text, no newer version | `[self]` written | 65 |

- `ocx add` and `ocx remove` treat drift of `[self]` as they treat drift of a tool today.
- `ocx lock --check` asks nothing itself. Drift of `[self]` exits 88 like drift of a tool.
- `ocx update --check` runs in the locked version. It resolves OCX and the tools, installs nothing, never hands over, reports both, and exits 88 when one of them would move. It does not apply the lower limit, because it may not know the number; the update that follows does. `to_version` comes from the same lookup that the tools use and is left out when that does not know it.
- On drift the decision looks the declared text up before any command runs. Under `--offline`, with a tag that is not known locally, every command except those of the installed OCX exits 81, `--check` included.
- Errors: `--self` without the key is 64, `use_version_not_declared`. `--self` with `--global` is 64, `use_version_not_applicable`.
- When the locked version is not installed and its digest is gone from the registry, every command in the project exits 79. A version that is installed keeps running. The message names the way out: `ocx --use-version <declared tag> update --self`. That starts a version that can read the project, which the installed OCX may not. When the declared text itself names the lost version, the message says to change `use-version` and to run `ocx lock`.

**C-018a `ocx upgrade`.** Owner: `ocx`, `crates/ocx_cli/src/command/upgrade.rs`. Decided by the owner on 2027-01-01; before that `ocx upgrade` never moved OCX.

| Line | `use-version` moves | Tools that move |
|---|---|---|
| `ocx upgrade` | yes, when the key exists | default group |
| `ocx upgrade --self` | yes | none |
| `ocx upgrade --no-self` | no | default group |
| `ocx upgrade NAME`, `ocx upgrade -g GROUP` | no | the named ones |
| `ocx upgrade --self NAME` | yes | the named ones |

- The tag moves by the rules for a tool: same precision, same major without `--major`, strictly newer. A digest, a prerelease and a build suffix stay, each with its reason in the report.
- Only a new tag moves `[self]`. When the tag stays, `[self]` stays too; `ocx update` moves it within the tag.
- Handover, call choice, `--check` and the errors of `--self` follow C-018. The newer version plans again, rewrites `ocx.toml` and writes the lock. A tag published between the two plans is looked up once more and never handed over to.

**C-019 Report object `ocx`.** Owner: `ocx`, `crates/ocx_cli/src/api/data/{update,lock}.rs`.

- `UpdateReport.ocx`: `declared`, `from_pinned_identifier`, `to_pinned_identifier`, `from_version`, `to_version`. The names are those of `BindingChange`. The `from_` fields are omitted when there was no `[self]`.
- `LockReport.ocx`: `declared`, `pinned_identifier`, `version`.
- The plain output of `ocx update` has a row `OCX` with both versions when OCX moves, ahead of the tools, and the closing line names it, with `--check` and without. `-` stands for a missing former version, `?` for a new one whose number `--check` cannot look up.
- `UpgradeReport.ocx`: `from_tag`, `to_tag`, `reason`, `newest_tag`, present when the command may move the key. `UpgradeReport.lock.ocx` is the object of `UpdateReport`, present only when the tag moved.

| Command, in a project with the key | Object `ocx` |
|---|---|
| `lock`, `add`, `remove` | present |
| Plain `update`, `update --self`, both also with `--check` | present, also when nothing moved |
| `update --no-self` | present only when `[self]` was written |
| `update NAME`, `update -g GROUP` | absent, they never move OCX |
| `upgrade` | in `lock`, only when the tag of the key moved |

**C-020 Clean.** Owner: `ocx_package_manager`, `crates/ocx_package_manager/src/tasks/clean.rs`.

- New roots: for every registered project, `[self] digest` through the record, or through the index blob when there is no record, to the package of this platform. Also the package of the running OCX.
- The registered locks are read with C-004 for `[self]`, so a lock of a newer version still protects its OCX. A lock that is `Damaged`, whose `[self]` is `Malformed`, or that cannot be read at all keeps everything, as an unreadable lock does today.
- Records without a package are removed. A package that is on the disk again after the deletion keeps its record. A record is removed under the lock that an install of its package holds, and stays when that lock is taken.
- `retire_other_generations` deletes nothing while the home holds an OCX version other than the running one. That is so when `state/ocx/` has a record with another version, or when `current` is another file than the running one. Today it deletes every launcher and deferred directory of another generation.

#### Shell, home, errors

**C-021 Prompt hook.** Owner: `ocx_package_manager`, `crates/ocx_package_manager/src/activation.rs`.

1. Consent first, over the bytes of `ocx.lock`. Without consent nothing is started, and `[self]` is not read. A lock of a stranger costs the prompt one hash and one strict parse, which refuses a file above 64 KiB unread. Starting another OCX version that `[self]` names needs consent for that version: a stamp covers the `[self]` digest that it holds (C-022), a `paths` grant covers the project, and a `namespaces` grant counts only when it matches `ocx.sh/ocx`. Without it there is no project part and one hint: run `ocx pull`. A version from `OCX_USE_VERSION` is the user's own choice and needs no consent for the version. The project still needs its own.
2. The version is `OCX_USE_VERSION`, then `[self]`. On drift there is no project part and one hint: run `ocx lock`. A version that is asked and answers `lock_stale` gives that same hint. Every other answer with exit 65 names `ocx env`, which shows the cause, because a new lock does not mend it. A slug that this OCX does not know, or an answer that is no error document, counts as such an answer. Every other failure names `ocx pull`. A version whose program is gone or lies outside its package is not asked: the hint gives the way out of C-024, because no pull mends a damaged package.
3. The running OCX is that version: compose as today.
4. Another version: read `activate` with C-004 and apply the existing order of file, `OCX_TOOLCHAIN_ACTIVATE` and default. `none`: no project part. `bin`: only the directory of the project's launchers, and only when it passes today's check against the render stamp in `$OCX_HOME` (`bin_mode_entry`). A directory that does not pass, or a stamp that this OCX cannot read, gives no entry and one hint. `env`: step 5. Any other value: no project part and one hint that names the value. In a shell that `ocx shell` opened for this project the mode has no say, known or not: step 5 runs, because the user asked for the environment.
5. With a record and a complete package, run `--offline --project <file> --format json env --no-pull`, with `-g` for selected groups, as an exact start with state `locked`, output captured, 5 s limit. Its environment is the one of the hook before the hook's own earlier writes, with only the marker changed: a variable that the last prompt has set would otherwise count as set by the user, and a `default` row would come and go. Take `items`. Rows without `package` are project variables and need the same consent as today. Rows whose name starts with `OCX_` or `__OCX_` are dropped. `schema_version` and unknown fields are ignored, an unknown `kind` makes the report unreadable.
6. Read the bytes of `ocx.lock` again. When they differ from step 1, the answer is dropped, because it may describe a lock without consent. The changed file starts the hook again at the next prompt.
7. Not installed, an error, the time limit or an unreadable report: no project part and one hint. The hint is not repeated until something watched changes. The watch set gets the record file of the project's version and the value of `OCX_USE_VERSION`, so the first prompt after `ocx pull` has the project part.

- The global part, the shell state and the undo always belong to the installed OCX. The hook itself is `ocx self activate`, so it never hands over.
- Identities for patch rules come from the lock when this OCX can parse it. Otherwise there are none, and one debug line says so.

**C-022 Consent stamp.** Owner: `ocx_project`, `crates/ocx_project/src/consent.rs`, struct `ConsentStamp`.

- New optional field `lock_digest`: the hash of the `ocx.lock` bytes that were consented to. Equal bytes: consent holds without parsing the lock. Other bytes that this OCX cannot parse: no consent and one hint.
- New optional field `self_digest`: the digest of `[self]` at that time. When a pull changes `[self]`, the hook does not start the new version until a command that gives consent has run, for example `ocx pull`. A stamp without the field covers no other OCX version. This has to be in 0.7.0, because a later field can never forbid something.
- Unknown fields are ignored from 0.7.0 on. `v` stays 1. A later field may only allow more after its own check. It may never forbid something, because an older reader would ignore it.
- A stamp with another `v` gives no consent and is left in place.
- `ocx shell allow` and `ocx shell revoke` run in the project's version, but the installed OCX reads the result. So the file, its place and its fields are frozen, and taking consent away always means removing this file.

**C-023 Shared home.** Owner: every reader under `$OCX_HOME`. The inventory with one row for each file is in the system design.

1. A change of the layout until 1.0 adds a file, uses a new file name, or adds a field to a file whose 0.7.0 reader ignores unknown fields. Two files that are strict today become tolerant in 0.7.0, because their loss costs more than repeated work: the consent stamp (C-022) and `resolve.json` of a package (`ResolvedPackage`, `crates/ocx_package/src/resolved_package.rs`). Every other strict file keeps its reader and changes only under a new name, as `render_marker.json` did.
2. A file that a reader does not understand counts as absent only when that costs repeated work.
3. When absence would lose consent, a project registration or a root of `ocx clean`, the file is left alone and counts as "unknown, keep".
4. `ocx clean` never deletes what it does not know.
5. `ocx clean` of 0.7.0 must see everything that a later version wants to keep. So a new kind of root also takes a form that 0.7.0 follows: a registered project, `[self]` in its lock, an install link, or a reference inside a package.

Limit: a package launcher that starts from a plain shell runs in the installed OCX, which then reads the package metadata itself. When a later release adds a metadata version that this OCX does not know, the launcher stops with today's error. `ocx exec` works, because the project's version composes there, and so does an update of the installed OCX. The same holds for a call that chooses a version before 0.7.0: it may not know the command line of a newer launcher.

OCX versions before 0.7.0 are not covered.

**C-024 Errors.** Every type derives `ocx_exit::Classify`. All rows down to "No build" are reported by the OCX that decides, as text or as the error document. New types: `PreReadError` and `DecisionError` in `ocx`, `UseVersionError` in `ocx_package_manager`. `ProjectErrorKind` in `ocx_project` gets two variants.

| Situation | Exit | Slug | New | Type |
|---|---|---|---|---|
| `--use-version` without value, empty, or twice | 64 | `invalid_command_line` | no | `PreReadError` |
| `--use-version` with bad grammar | 64 | `invalid_version_spec` | no | `OcxVersionSpecError` in `ocx_oci` |
| A version beside `self` or `--global`, `--global update --self` | 64 | `use_version_not_applicable` | yes | `DecisionError` |
| `ocx update --self` without the key | 64 | `use_version_not_declared` | yes | `DecisionError` |
| Digest of one platform instead of the image index | 65 | `use_version_single_platform` | yes | `UseVersionError` |
| `[self] version` differs from what the program or its record says | 65 | `use_version_mismatch` | yes | `UseVersionError` |
| Program cannot be started: deleted, damaged, not executable | 74 | `use_version_start_failed` | yes | `UseVersionError` |
| `OCX_USE_VERSION` with bad grammar | 78 | `invalid_env` | no | `InvalidEnv` in `ocx_env` |
| `use-version` with bad value or in `$OCX_HOME/ocx.toml` | 78 | `use_version_invalid` | yes | `ProjectErrorKind` |
| Project file damaged at or above the key, or in `[self]` | 78 | `use_version_unreadable` | yes | `ProjectErrorKind` |
| Project version older than 0.7.0 | 78 | `use_version_too_old` | yes | `UseVersionError` |
| Depth reached | 78 | `use_version_loop` | yes | `UseVersionError` |
| A version is named and there is no home directory | 78 | `use_version_no_home` | yes | `DecisionError` |
| Unknown tag | 79 | `tag_not_found` | no | existing |
| Digest not in `ocx.sh/ocx/cli` | 79 | `use_version_not_found` | yes | `UseVersionError` |
| Not installed under `--offline`, tag unknown under `--frozen` | 81 | `use_version_not_installed` | yes | `UseVersionError` |
| Publisher check refuses the tag | existing | existing | no | existing |
| No build for this platform | existing | existing package error | no | existing |
| Stale `[self]` in a command that only reads the lock, reported by the started version | 65 | existing, stale lock | no | existing |

- The table holds twelve new slugs. Exit 74, 78 and 81 name the source of the choice (flag, variable or file path) and the version.
- When the version that was to run the command cannot be started, the message ends with the way out, once, for every command and with no exception, `ocx shell revoke` included. The way out belongs to the choice: for a choice of the project or the variable `OCX_USE_VERSION=none runs the installed OCX instead`, for the flag, which beats the variable, `--use-version none runs the installed OCX instead`. It is left out where it does not help: when the installed OCX itself cannot be started, and for a lookup that `ocx lock` or `ocx update` makes for the lock.
- A text that is no version is cut after 300 characters in the message, because a project file can hold any amount of text.
- The lower limit reads the three numbers as `exact_version` does, so every suffix that a tag can have is allowed, and compares only them. `0.7.0-canary+20261224155959` counts as 0.7.0. A plain semver comparison would refuse every 0.7.0 canary.
- The lower limit is checked on `[self] version` before any download, on the record, and on the program's answer. It holds for the project choice only.

**C-025 Note on usage errors.** Owner: `ocx`, `crates/ocx_cli/src/app.rs`.

- When a started version reports a usage error (64) as text and it was started with a marker, it prints one more line on stderr: `note: OCX 0.8.3 runs here because of /work/app/ocx.lock; the installed OCX is 0.9.1`.
- For a call choice the reason is `--use-version or OCX_USE_VERSION`: the starting OCX sets the variable for the flag too, and the marker holds one state for both.
- Not in the JSON document, not for errors of tools, not for the state `installed`.
- When the installed OCX reports the usage error itself and `--use-version` stands after the command word, it adds: `help: write --use-version directly after ocx`.

**C-026 Fixtures of the frozen part.** Owner: `ocx_project` (`crates/ocx_project/tests/frozen/`) and `ocx` (`crates/ocx_cli/tests/frozen/`).

- One committed file for each item of the freeze list that has a text form, the consent stamp included. A note in each directory says that the files are never edited.
- A unit test reads all of them with the current build. The lint test `test_frozen_version_fixtures.py` pins their checksums, so an edit fails even when the reader was changed with it.

### Data Model

| Data | Where | Written by | Read before the handover |
|---|---|---|---|
| `use-version` | `ocx.toml` | the user | yes, C-004 |
| `[self]` | `ocx.lock` | commands that write the lock, C-017 | yes, C-004 |
| Marker | `__OCX_HANDOVER` | C-011 | yes, C-012 |
| Installed path | `__OCX_INSTALLED` | C-011, C-013 | yes, C-006 |
| Record | `$OCX_HOME/state/ocx/` | C-009 | yes, C-008 |
| Consent stamp | `$OCX_HOME/state/projects/<key>/consent.json` | commands that give consent | only in the prompt hook |

### Scenarios

Test files: `UV` is `test/tests/test_use_version.py`, `UE` is `test/tests/test_use_version_endless.py` (list E), `UF` stands for the three files of list F, one for each check: `test/tests/test_use_version_arrival.py`, `test/tests/test_use_version_result.py`, `test/tests/test_use_version_generated.py`. `UL` is `test/tests/test_use_version_lock.py`, `UH` is `test/tests/test_use_version_hook.py`, `UC` is `test/tests/test_use_version_clean.py`. Names without a file are Rust unit tests in the owner's file.

| ID | Given | When | Then | Contracts | Test | Step |
|---|---|---|---|---|---|---|
| S-001 | Installed 0.9.1, project locks 0.8.3, installed in the store | `ocx version` | `0.8.3`, two OCX starts | C-004, C-006, C-011 | `UV::test_project_version_answers` | P2.2 |
| S-002 | All forms: floating tag, exact tag, digest, tag with digest | Parse, print, parse again | Same value. `_` and `+` are equal. `exact_version` as in C-001 | C-001 | `version_spec_round_trip` | P1.1 |
| S-003 | `use-version` is `none`, `""`, `8`, `latest!` or stands in `$OCX_HOME/ocx.toml` | Strict parse | 78, `use_version_invalid`. Below `[tools]`: the present error with the new sentence | C-002 | `use_version_key_is_validated` | P1.1 |
| S-004 | A lock whose `[self]` has a field `future = 1` | An older build writes the lock again | The field is still there, and `[self]` stands before the first `[[tool]]` | C-003, C-017 | `unknown_self_fields_survive_a_rewrite` | P1.1 |
| S-005 | Files with unknown keys, later syntax errors, CRLF, byte order mark, `lock_version = 9`, broken `[[tool]]`, and a lock of 1 MiB | Tolerant read | Key and `[self]` are found | C-004 | `tolerant_read_finds_the_version` | P1.1 |
| S-006 | Each damaged form of C-004, among them a conflict above the key, one inside `[self]`, and the result of `merge=union` with two versions and with only two digests | Any command in the project | 78, `use_version_unreadable`, no OCX is started | C-004, C-024 | `UV::test_conflict_is_refused` | P2.2 |
| S-007 | Every argument list over the small alphabet up to length 5 that the normal parser accepts | Compare both readings | Same global tier, project, version and command word | C-005 | `pre_read_agrees_with_clap` | P1.2 |
| S-008 | The command tree of this build | Look at every root option | An option outside the closed table that takes a value needs `=` and has no short letter | C-005, C-026 | `new_root_values_need_an_equals_sign` | P1.2 |
| S-009 | All 120 combinations and five kinds of command word | `decide` | The table of the system design | C-006 | `decide_matches_the_table` | P2.2 |
| S-010 | `OCX_USE_VERSION='>=0.8'` | `ocx pull`, then `ocx self setup --help` | First 78, `invalid_env`. Second runs | C-007 | `UV::test_bad_variable` | P2.2 |
| S-011 | A complete version without a record, or with a broken record | Any call that chooses it | The slow path runs, a new record is written, the call succeeds | C-008, C-009 | `UV::test_record_is_only_a_cache` | P2.2 |
| S-012 | A lock that names the digest of another `ocx.sh` package with `bin/ocx`. One case for each source that C-009 lists as no proof | `ocx version` | 79, `use_version_not_found`. The foreign program never ran | C-009, C-024 | `UV::test_foreign_package_is_never_started` | P2.2 |
| S-013 | The installed OCX is a copy outside the store and has the locked number | `ocx version` | No download, no handover | C-010 | `UV::test_same_number_outside_the_store_runs` | P2.2 |
| S-014 | Two builds with one number, the lock names the second, the first is installed in the store | `ocx version --format json` | The second build answers | C-010 | `UE::test_two_builds_one_number` | P2.2 |
| S-015 | A marker with five fields, a path with spaces, a path that is not UTF-8, format `2 …`, garbage | Read the marker | Parsed; parsed; parsed on Unix; `Unreadable`; `Unreadable` | C-011 | `marker_text_form` | P1.3 |
| S-016 | A marker names the running file, the lock names another version | `ocx version` | The running OCX answers, one start | C-006, C-011, C-012 | `UE::test_marker_for_this_file_runs` | P2.2 |
| S-017 | A started version runs `ocx exec -- printenv` | Look at the environment of the tool | No marker. `OCX_USE_VERSION` and `__OCX_INSTALLED` as in C-013, in Layer, Isolate and Clean | C-012, C-013 | `UV::test_child_environment` | P2.2 |
| S-018 | A project with 0.8.3 | `ocx exec -- sh -c 'cd / && ocx version'`, `ocx env`, `ocx direnv export` | First `0.8.3`. The other two do not hold the version's directory | C-013 | `UV::test_bare_ocx_below_a_tool` | P2.2 |
| S-019 | An update of the installed OCX inside a project, with and without the variable | `ocx self update` | The new binary runs the setup exactly once | C-014 | `UE::test_self_update_inside_a_project` | P2.2 |
| S-020 | The installed OCX is outside `$OCX_HOME`, the project's version renders the launchers | `ocx update --self`, `ocx clean`, start a launcher | The launcher starts | C-015, C-020 | `UC::test_launchers_survive_update_and_clean` | P3.2 |
| S-021 | A program at the version's path that removes the marker and calls the installed OCX | `ocx version` | 78, `use_version_loop`, the installed OCX started at most 33 times | C-016 | `UE::test_depth_ends_a_forced_loop` | P2.2 |
| S-022 | `[self]` for `0.8`, the key changed to `0.9` | `ocx lock`, then `ocx lock --check` | `[self]` for `0.9`, tools unchanged, then exit 0. Before the first command `--check` exits 88 | C-017 | `UL::test_lock_follows_the_key` | P3.1 |
| S-023 | A newer 0.8.4 is published | Each line of C-018 | Exactly the listed entries move. The lock is written by 0.8.4 when OCX moves | C-018 | `UL::test_update_moves_exactly_the_named_entries` | P3.1 |
| S-024 | Installed 0.9.1, locked 0.8.3, published 0.8.4 | `ocx update` | Three starts, never more. 0.8.4 wrote the lock | C-018, C-014 | `UL::test_update_starts_three_versions_at_most` | P3.1 |
| S-025 | The locked digest is gone from the registry: version installed; not installed; not installed and the declared text names it | `ocx pull`, then the command from the message | Runs; 79, then 0; 79 with the advice to change the key | C-018, C-024 | `UL::test_pruned_version_has_a_way_out` | P3.1 |
| S-026 | With and without the key | Each line of the table in C-019 with `--format json` | The object `ocx` as in C-019, or no such field | C-019 | `UL::test_update_report_ocx_object` | P3.1 |
| S-027 | Two registered projects, one with a lock of a newer version, plus one version from a call | `ocx clean` | Both locked versions stay, the other one is removed with its record | C-020 | `UC::test_clean_keeps_the_locked_ocx` | P3.2 |
| S-028 | Installed 0.9.1 with hook, project locks 0.8.3, installed; `activate` is `env`, `bin`, `none` | Enter and leave | Tools of 0.8.3 on `PATH`, only the launcher directory, nothing. Leaving restores the shell | C-021 | `UH::test_hook_takes_the_project_part` | P3.3 |
| S-029 | The version is not installed, and once it hangs | Enter the project | One hint, no request, prompt after at most 5 s, no second hint | C-021 | `UH::test_hook_hints_once_without_a_request` | P3.3 |
| S-030 | A lock that the installed OCX cannot parse, consented by the project's version | Enter; change one byte; enter | Consent holds; then inert with one hint | C-022 | `UH::test_consent_follows_the_lock_bytes` | P3.3 |
| S-031 | Builds A and B in one home, and from 0.7.1 on also the previous release | Each installs, selects, renders and cleans after the other | No file of the other is lost or refused | C-023 | `UC::test_two_versions_share_one_home` | P3.2 |
| S-032 | Each row of C-024. The rows of `ocx update --self` and of the stale `[self]` join in P3.1 | Reach it, once as text and once as JSON | Exit, slug and one message with version and source | C-024 | `UV::test_use_version_error_table` | P2.2 |
| S-033 | A started version gets an unknown option | As text and with `--format json` | The note line once on stderr; no note in the document | C-025 | `UF::test_usage_error_names_both_versions` | P2.2 |
| S-034 | The committed fixtures | Read all of them, then change one | Read as recorded; the lint test fails | C-026 | `frozen_fixtures_are_read`, `test/lint/test_frozen_version_fixtures.py` | P1.1, P1.2 |
| S-035 | A lock with `version = "0.6.8"`, and one with `0.7.0-canary+20261224155959` | `ocx version` | 78, `use_version_too_old`, no request; the canary is allowed | C-024 | `UV::test_lower_limit_ignores_the_suffix` | P2.2 |
| S-036 | A locked version that is not installed; an unknown tag as call choice | Each row of the table in C-009, with the option ahead of and after the command word, and as variable | `--offline`: 81 and no request. `--frozen`: the locked version is downloaded and runs, the unknown tag gives 81 | C-009, C-024 | `UV::test_offline_and_frozen` | P2.2 |
| S-037 | A project whose version is installed | `ocx exec -- true` | 0 bytes on stdout and stderr | C-006, C-011 | `UV::test_handover_prints_nothing` | P2.2 |
| S-038 | `ocx --offline exec` in project A, whose tool calls `ocx version` in project B with a version that is not installed. The same with a parent that passes `no_project` | Look at the inner call | 81 and no request. With `no_project` the running OCX answers | C-006 | `UV::test_parent_policy_reaches_the_decision` | P2.2 |
| S-039 | `ocx --use-version 0.6.8 version` has made a record. A lock says `version = "0.7.0"` with the digest of 0.6.8 | `ocx version` | 65, `use_version_mismatch`. 0.6.8 is not started | C-008, C-024 | `UV::test_record_does_not_skip_the_checks` | P2.2 |
| S-040 | A managed config with `required = true` and a `requires.ocx` that the installed OCX does not meet. The project's version meets it, or does not | `ocx pull` with nothing downloaded | The version is downloaded and runs; it is downloaded and stops with 82 | C-009 | `UV::test_required_config_does_not_block_the_download` | P2.2 |
| S-041 | A build outside the store, called below `ocx exec` | `self setup`, `--global pull`, `--use-version none version` | That build does the work, not the installed OCX | C-013 | `UV::test_other_build_is_not_replaced` | P2.2 |
| S-042 | The key changes from `0.8` to `0.9` after the decision and before the lock is written | `ocx lock` | `[self]` belongs to `0.9`, or the command stops. Never `0.9` with a digest of 0.8 | C-017 | `UL::test_key_edited_during_the_handover` | P3.1 |
| S-043 | `declared` holds digest A, `digest` is B | Tolerant and strict read | Not usable, counts as drift | C-003, C-004 | `self_digest_must_match_the_declared_one` | P1.1 |
| S-044 | The lock is replaced while the hook waits for the report | Prompt, then the next prompt | No project part; then the answer for the new lock, if it has consent | C-021 | `UH::test_lock_changed_during_the_query` | P3.3 |
| S-045 | A clone that brings its own launcher directory, `activate = "bin"`, another version, consent through `namespaces` | Enter the project | No `PATH` entry, one hint | C-021 | `UH::test_launcher_directory_from_a_clone_is_not_used` | P3.3 |
| S-046 | A pull changes only `[self]`; the new version is installed, or is not | Prompt, `ocx pull`, prompt | One hint and nothing started; then the project part | C-021, C-022 | `UH::test_consent_covers_the_ocx_version` | P3.3 |
| S-047 | A tool of project A starts a toolchain launcher of project B, a package launcher, and `ocx version` in a project without the key | Look at the OCX that runs | B's version, A's version, A's version | C-006, C-013 | `UV::test_launchers_below_a_tool` | P2.2 |
| S-048 | Build B rendered the launchers, build A is the installed OCX | Start each kind of launcher from a plain shell | It starts | C-015, C-023 | `UC::test_launchers_of_a_newer_version_start` | P3.2 |
| S-049 | Only `[self]` drifted | `ocx exec`, `ocx pull`, `ocx update node`, then `ocx lock` | 65 three times and no file changed; then `[self]` is written | C-003, C-006, C-018 | `UL::test_reading_commands_refuse_a_stale_self` | P3.1 |
| S-050 | Nothing new; a newer OCX only; a newer tool only; `--offline` | `ocx update --check` | 0; 88 with `ocx`; 88 with the tool; as for tools today. Nothing is installed, one handover at most | C-018, C-019 | `UL::test_update_check` | P3.1 |
| S-051 | A test index that lists a publisher who did not sign the version | `ocx --use-version TAG version` | The existing refusal of the publisher check, nothing started | C-009 | `UV::test_publisher_check_applies` | P2.2 |
| S-052 | A report with a row `__OCX_ENV_STATE`, a row `OCX_HOME`, an unknown field, an unknown `kind` | The hook reads it | Rows dropped; field ignored; report refused with one hint | C-021 | `hook_report_is_filtered` | P3.3 |
| S-053 | `OCX_JOBS=auto`, `OCX_LAZY_MODE=future`, an interval, a log filter and `OCX_PATCHES` that the installed OCX cannot read; the version is not installed | `ocx version` in the project, and with the variable | The version is fetched and gets every value unchanged | C-009 | `UV::test_a_value_of_a_later_release_reaches_the_version_it_is_for`, every row in `a_download_reads_a_later_value_as_not_set_unless_it_decides_trust_or_access` | review |
| S-054 | `OCX_OFFLINE`, `OCX_FROZEN`, `OCX_NO_VERIFY` or `OCX_MIRRORS` with a value it cannot read | `ocx version` | 78 names the variable, no request | C-009 | `UV::test_a_value_that_decides_trust_or_access_stops_the_download` | review |
| S-055 | `config.toml` with an unknown key; with one in `[shell.consent]`; with one beside an `exclude` there; with `index_signature = "quorum"` | `ocx version` | Runs; runs and warns; 78 and no request, twice | C-009, freeze rules | `UV::test_the_config_file_is_read_whole_or_not_at_all` | review |
| S-056 | A config that gives a warning and names a cache directory that cannot be used. The version is downloaded for a tag, downloaded for a lock, in the store | `ocx pull` | Each warning stands once | C-009 | `UV::test_a_config_warning_stands_once` | review |
| S-057 | `use-version = ">=1.0"` with a `[self]` for this text; with another; with none | `ocx version`, `ocx lock`, the prompt | The locked digest runs; 78; 78 | C-003 | `UV::test_a_later_form_of_the_key_starts_the_locked_version`, `a_text_of_a_later_release_counts_by_the_self_that_was_written_for_it` | review |
| S-058 | No home directory and a named version; none named | Any command | 78, `use_version_no_home`; as before 0.7.0 | C-009, C-024 | `a_named_version_without_a_home_is_an_error` | review |
| S-059 | The project's version is not installed, `--offline` | `ocx shell revoke`, then with `OCX_USE_VERSION=none` | 81 names the way out once; consent is gone | C-024 | `UV::test_a_version_that_cannot_start_does_not_keep_a_consent`, `UV::test_use_version_error_table` | review |
| S-060 | `[self] version = "1.0.0-rc.1"` | `ocx version` | It runs | C-024 | `UV::test_lower_limit_ignores_the_suffix` | review |
| S-061 | `ocx.lock` exists and cannot be read | `ocx pull` | The command reports the file, nothing is started or asked | C-004 | `UV::test_a_lock_that_cannot_be_read_starts_nothing` | review |
| S-062 | The first download on a terminal, then the same call | `ocx version` | Progress is shown; then only the answer | C-009 | `UV::test_the_first_download_shows_progress` | review |
| S-063 | A lock of 3 MiB in a project without consent | Prompt | `[self]` is not read | C-021 | `a_large_lock_without_consent_is_refused_before_self_is_read`, `UH::test_a_large_lock_without_consent_leaves_the_prompt_alone` | review |
| S-064 | `activate = "shims"` in a project of another version, also with `OCX_TOOLCHAIN_ACTIVATE` set | Prompt | No project part, one hint | C-021 | `UH::test_an_unknown_activate_value_of_another_version_activates_nothing` | review |
| S-065 | A project with a selected group and another version | Prompt | The version is asked with `--offline` and `-g` | C-021 | `UH::test_the_version_is_asked_offline_for_each_selected_group` | review |
| S-066 | Only OCX moves | `ocx update`, `--self`, `--check` | A row `OCX` with both numbers in the plain output | C-019 | `UL::test_a_move_of_ocx_alone_is_printed` | review |
| S-067 | A call choice in a project with a newer OCX for its key | `ocx update` | No handover for the update, `[self]` follows C-017 | C-018 | `UL::test_update_under_a_call_choice_never_hands_over` | review |
| S-068 | The tag of the key names an OCX below 0.7.0; the lock fits, or does not | `ocx update`, any command | 78, `use_version_too_old`, no file changes | C-024 | `UL::test_update_refuses_a_tag_that_moved_below_the_limit`, `UL::test_a_stale_self_never_leads_below_the_limit` | review |
| S-069 | The tag moved and the local index holds the old answer | `ocx lock`, `ocx update`, `ocx --offline update --check` | The old one without a request; the new one; the local answer, 81 without one | C-009, C-018 | `UL::test_update_asks_for_a_tag_that_is_known_here`, `UL::test_update_check_offline` | review |
| S-070 | No record, and `current` is another program; a version is installed again while `ocx clean` runs | `ocx clean` | Launchers stay; its record stays | C-020 | `UC::test_clean_keeps_launchers_while_current_is_another_program`, `a_reinstalled_version_keeps_its_record` | review |
| S-071 | `use-version` and `declared` hold a digest pin in capitals, cut short, with `@@` or without the hash name; `[self] digest` is another one | Any command, the prompt | `[self]` is not usable, 78, that digest never starts; the locked digest in the text does | C-003 | `self_digest_must_match_the_declared_one` | review 2 |
| S-072 | A stored managed config with an unmet `requires.ocx` and a mirror that leads nowhere; the same without `requires` | `ocx pull` in a project of a version that is not installed | The version is fetched past the mirror and applies the config; 75, the mirror does not answer | C-009 | `UV::test_required_config_does_not_block_the_download` | review 2 |
| S-073 | The same config and an unknown tag | `ocx --use-version TAG pull` | 79, and the error names the config that was left out | C-009 | `UV::test_a_failed_download_names_the_config_it_did_without` | review 2 |
| S-074 | The same config and an unknown tag; a tag without a lock that turns out to be too old; no other version | `ocx --use-version TAG pull`; `ocx pull` twice | 79, 78 and a normal run. Each warning stands once | C-009 | `UV::test_a_config_warning_stands_once` | review 2 |
| S-075 | Every public variable with a value nobody can read, while a version is looked up | The download | Left out, or refused with the exit code that C-009 lists | C-009 | `a_download_leaves_out_exactly_the_values_that_do_not_matter_to_it` | review 2 |
| S-076 | A variable or a config file that stops the download | `ocx version` in the project; with the flag | 78 names the lock and `OCX_USE_VERSION=none`; `--use-version none` | C-009, C-024 | `UV::test_a_value_the_download_cannot_use_names_the_way_out` | review 2 |
| S-077 | A chosen program that cannot be started, no home directory, an unknown tag, an unknown digest | By project, variable and flag | One way out that is true for the choice | C-024 | `UV::test_use_version_error_table` | review 2 |
| S-078 | Two tools that share an entry point, project of another version | Prompt | One hint: run `ocx env` | C-021 | `UH::test_a_refusal_that_a_new_lock_cannot_mend_names_env` | review 2 |
| S-079 | A pinned `ocx shell`, `activate = "shims"` | Prompt | The environment is loaded | C-021 | `UH::test_an_unknown_activate_value_in_a_pinned_shell_loads_the_environment` | review 2 |
| S-080 | `use-version` of 1 MiB that is no version | `ocx pull` | 78 with a short message | C-024 | `UV::test_a_very_long_text_is_not_printed_in_full` | review 2 |
| S-081 | An installed OCX `1.0.0-rc.1` and a newer one for the key | `ocx update` | One handover to the newer one | C-011 | `UL::test_update_hands_over_below_a_release_candidate`, `marker_reads_a_starter_as_the_lower_limit_does` | review 2 |
| S-082 | A tag and a digest that disagree; the name of another repository | Flag, variable and file | The digest wins and the tag is only text; 64 for the flag, 78 for the variable and the file, no request | C-001 | `UE::test_value_forms`, `UL::test_the_digest_of_the_key_wins_over_its_tag`, `UE::test_no_other_repository_can_be_named` | review 2 |
| S-083 | A call with `--use-version` or the variable | `lock`, `update`, `add` | `use-version` in `ocx.toml` stays as it is | C-017 | `UL::test_a_choice_leaves_the_key_as_it_was` | review 2 |
| S-084 | A version is being installed while `ocx clean` looks at its record | `ocx clean` | The record stays | C-020 | `a_record_stays_while_its_package_is_being_installed` | review 2 |
| S-085 | OCX moves | `ocx update` on a terminal | The closing line names OCX, and `no trust policy covers …` stands once | C-019 | `UL::test_a_real_move_of_ocx_is_said_in_the_closing_line` | review 2 |
| S-086 | The program of an installed version is gone, its package is there | Prompt; prompt with `OCX_USE_VERSION=none` | One hint with the way out; then the project part from the installed OCX | C-021 | `UH::test_a_version_without_its_program_names_the_way_out` | review 3 |
| S-087 | A package comes back between the look and the lock of `ocx clean` | `ocx clean` | The record stays, and the launchers of its version too | C-020 | `a_record_whose_package_came_back_stays_and_counts` | review 3 |
| S-088 | Locked version, an older tag in the key, a newer tag published | Each row of C-018a | Exactly the listed entries move in `ocx.toml` and `ocx.lock`; the newer version writes them | C-018a | `UL::test_upgrade_moves_exactly_the_named_entries` | owner, 2027-01-01 |
| S-089 | The same, with `--check`; a newer major; a digest; a call choice | `ocx upgrade` | 88 and nothing written; a hint, and a move with `--major`; stays; no handover | C-018a | `UL::test_upgrade_check_reports_ocx_and_writes_nothing`, `UL::test_upgrade_crosses_a_major_of_ocx_only_when_asked`, `UL::test_upgrade_leaves_a_pinned_ocx`, `UL::test_upgrade_under_a_call_choice_never_hands_over` | owner, 2027-01-01 |

## Frozen from 0.7.0 on

This list is complete. Everything else in this record can change.

| # | Item | Guarded by |
|---|---|---|
| 1 | `use-version` as a top-level string in `ocx.toml`, above the first table and with valid TOML 1.1 above it; its values are tag, digest, or both. A later release may add a form of the value when it writes a lock for it: with a `[self]` whose `declared` equals the text, 0.7.0 starts the locked digest (C-003). It never locks a version for such a form that cannot read the form | `frozen/ocx.toml` files, S-005, S-034; `use_version_later_form.ocx.toml` with `self_later_form.ocx.lock` |
| 2 | `[self]` with `declared`, `version`, `digest`; `digest` is the image index digest; new fields are allowed; both files stay below 4 MiB | `frozen/ocx.lock` files, S-004, S-005 |
| 3 | How the project is found: `--project`, `OCX_PROJECT`, `OCX_NO_PROJECT`, `OCX_CEILING_PATH`, the walk upwards and its stops, the lock beside the file; and home, offline and frozen in the header of `__OCX_ENV_STATE` (already frozen by `adr_exec_env_model.md`). Its payload is not frozen | `frozen/discovery.json`, a list of directory trees with the expected file |
| 4 | The argument reading: the closed table, the rule for joined short letters, the words `self` and `launcher`, `--global` and `-g`, `--use-version`, and the equals rule for new options | `frozen/arguments.json`, S-007, S-008 |
| 5 | `OCX_USE_VERSION`: same values, empty is unset, `none`; the order flag, variable, lock | `frozen/arguments.json`, S-009 |
| 6 | Between versions: `__OCX_HANDOVER` with its five fields and the rule "a marker I cannot read means: do not hand over"; `__OCX_INSTALLED`; the depth variable and its limit; the command lines in launchers (already frozen by `adr_exec_env_model.md`): `launcher exec '<root>' --`, `launcher shim '<id>' --`, `--project '<root>' exec --`, `--global exec --` | `frozen/marker.json`, S-015, S-016 |
| 7 | What one version asks another: `ocx --format json version` answers `version`, also when the environment holds only the marker; `ocx --offline --project FILE --format json env --no-pull [-g GROUP]` answers `items` with `key`, `value`, `kind`, `separator`, `package`, and rows of the project itself have no `package`, whatever `schema_version` says; the line with which `ocx self update` and `ocx self setup` hand the setup to a new version; the program is `content/bin/ocx`, on Windows `content/bin/ocx.exe`; the link `$OCX_HOME/symlinks/ocx.sh/ocx/cli/current` to a package names the installed OCX (C-013) | `frozen/version.json`, `frozen/env.json`, `frozen/questions.json` (both lines, which this release writes and every later one must read), and the 0.7.x contract gate |
| 8 | Every `ocx.sh/ocx/cli` can be installed by 0.7.0: the format of the package index, an image index with one manifest for each platform, the platform names, the media types and compression of manifest and layers, package metadata version 1 without dependencies, and signatures that 0.7.0 can check | Nothing. It is a rule for the authors of a release |
| 9 | `consent.json`: its place, `v = 1`, its fields with `lock_digest` and `self_digest`, and that removing the file takes consent away | `frozen/consent.json`, S-030, S-046 |
| 10 | `activate` as a top-level string in `ocx.toml` with the values `env`, `bin` and `none`, read in a file that belongs to a later release. A value that 0.7.0 does not know activates nothing and gives one hint | `activate_later_value.ocx.toml` |

| 11 | A record under `state/ocx/` has the fields of C-008. A release that changes the format or what a record proves writes a new file name, because 0.7.0 takes a record with `v = 1` as proof | C-008, C-023 |

Three rules for a later release follow from the first start, which an installed 0.7.0 makes:

- A new config key is allowed, because 0.7.0 ignores a key that it does not know (tested). The one exception is `[shell.consent]`: with an unknown key 0.7.0 drops that table and warns, and it stops with 78 when `namespaces` has an `exclude` (both tested). A later release that needs a new key there uses a table of another name.
- An existing config key never gets a new value that an OCX needs to be fetched. 0.7.0 reads a config file whole or not at all, and the call would stop with 78. The keys that C-009 keeps as unusable are the exception and may get a new form: `[update]`, and the three limits of `[cache]`. `[cache] read_only` may not. A managed config with a new value says `requires.ocx`; 0.7.0 then leaves out the whole document, its mirrors and trust rules included, and fetches the version without it (C-009).
- Only a variable whose row says `ErrorInCommand` may get a new value. For every other variable 0.7.0 stops the first download with the code that C-009 lists, or reads the value as something else. Exception: a new `OCX_AUTH_<registry>_TYPE` counts as anonymous with a warning.

## Security

A project file is data from someone else. Until now it could choose tools, which run only when the user asks for one. From now on it also chooses the OCX that answers.

**New exposure, named openly:** commands that only read or downloaded before, such as `ocx version`, `ocx pull` and `ocx status`, now start a program that the project chose. That program is always an OCX from `ocx.sh/ocx/cli`.

| Asset | Threat | Bound | What stays open |
|---|---|---|---|
| The user's account | A cloned project names the digest of a program that is not OCX | The repository is a constant. The digest is proven to belong to it before the first start and before it is read (C-009). Nothing that a project can bring along is a proof: not the store, a local index, an imported package or a mirror's answer | The proof rests on the configured package index and on the registry. Offline there is no first start |
| The user's account | A project chooses an old OCX with a known defect | Projects cannot go below 0.7.0. An operator can exclude versions, see the next row | A project can choose any version from 0.7.0 on that the repository holds. Call choices have no lower limit, the user typed them |
| Policy of an organisation | A project chooses a version that does not meet `requires.ocx` of the managed config | With `required = true` that version stops with 82 (`config_requires_newer_ocx`). Checked in the code | Without `required`, that version prints a warning and works without the managed config. On a machine that still has a matching legacy snapshot it works with that older config, also with `required = true`. The operator docs must say both |
| Policy of an organisation | The download runs before the required config is enforced (C-009) | Only `ocx.sh/ocx/cli` is fetched, with the proof of origin, and the version then enforces the config for its command. Nothing of a managed config that this OCX does not meet is used, trust rules included; the publisher check of the package index holds without them. A config file that the installed OCX cannot read stops the call with 78 before any request, and so does an unreadable variable that decides trust, network access or what is written | A variable without that meaning, `OCX_JOBS` for example, counts as not set for the download when its value is new to the installed OCX |
| Secrets of a CI job | A job with secrets checks out code of a stranger and runs only `ocx pull`. That code now chooses the OCX release | The program is always a published OCX from 0.7.0 on | The docs recommend `OCX_USE_VERSION=none` for such jobs (`pull_request_target`, `workflow_run`) |
| The user's account | A moved tag brings another program | The lock holds a digest. Tags are resolved only on drift, in `ocx update` and for a call | On drift every command uses what the tag means now |
| The user's account | The prompt starts something on `cd` | Consent is checked before anything is read or started, and it covers the `[self]` digest (C-022). A lock that changes meanwhile voids the answer. A launcher directory is used only when this machine rendered it. The hook never downloads | None known |
| The user's account | A project file is planted in a parent directory that others can write | As for `ocx.toml` today: `OCX_CEILING_PATH`, `OCX_NO_PROJECT`, the stop at `.git` | More than today: `ocx version` in such a directory starts an OCX release of the planter's choice. This design adds no check of the file owner, because containers often mount a checkout that belongs to another user |
| The user's account | A published OCX release has a defect and is withdrawn | New resolves skip it, as for every package | A project that pins its digest keeps it, as for every package. The operator uses `requires.ocx` |
| Logs and terminals | Text from a project file is printed | `[self] version` has to be a version, and all such text is escaped (C-003) | None known |
| Integrity of the program | The registry or a mirror sends other bytes | Every layer is checked against the digest, and the signature against the listed publishers when the version is unpacked, for a locked version too ([ocx-sh/ocx#907](https://github.com/ocx-sh/ocx/pull/907)). Mirrors come from user, system or managed config only, `ocx.toml` has no such keys | When the index lists no publisher for OCX and no trust policy covers it, no signature is checked and the digest in the lock is trusted as written. `signatures = "required"` refuses such a version. A version that is already unpacked is not checked again |
| Tools of the project | A project sets `OCX_USE_VERSION` through its own variables | Every surface for project and package variables refuses names that start with `OCX_` or `__OCX_` (existing) | None known |
| The user's account | `$OCX_HOME` lies inside a checkout, so a commit can bring a package and a record | None. The home is trusted, as for every package today | The docs say that the home belongs outside the checkout |
| Availability | An endless chain of processes | The marker, then the depth limit of 32 | None known. See the proof |
| Disk and network | A project makes the user download many versions | One package for each command line. `ocx clean` removes versions that no project locks. A tag that is known locally is not asked again | The first command in a new project downloads without asking, as ratified |

## Non-functional requirements

| Property | Statement |
|---|---|
| Latency | Budget: a handover to a version with a record adds at most 2 times the median of `ocx version` on the same machine, on each of the three systems. Measured first, Linux x86_64 only: reading both files and one exec add 1.1 ms (median 7.4 ms against 6.3 ms); a full start plus the plugin exec adds 9.9 ms (18.0 ms against 8.1 ms). Windows: [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897) measured 50 to 60 ms for a nested call. A real handover, measured on the built feature on the same system: 16.1 to 17.1 ms against 8.1 to 8.4 ms without one (see [Quantified Impact](#quantified-impact)). macOS and Windows meet the budget too. Not measured: the hook query, a call choice without a digest, which has to read config and index first |
| Availability | An installed and recorded version starts without any request, also under `--offline`. A version that is missing needs the registry once. `OCX_USE_VERSION=none` always reaches the installed OCX |
| Security | See [Security](#security). The first start of a version needs a proof of origin |
| Cost | One more package in the store for each locked version. No new service, no second binary to publish |
| Operability | `ocx -l debug …` shows which version was chosen, why, and its path. Usage errors name both versions. Error messages name the file or variable that made the choice. Telemetry comes from the started version; the installed OCX exports nothing for a call that it hands over |
| Scalability | Parallel calls only read the record. The first use of a version is serialised by the existing package lock. Nested calls stop at depth 32 |

## Constitution and interface check

Against `arch-principles.md`:

| Principle | Fit |
|---|---|
| Facade | Finding and installing a version is a `PackageManager` task (C-009). The command layer does not talk to index or client |
| Ref separation for GC | `[self]` adds roots in `clean`. It adds no new reference kind |
| Test-only seams | The start log and the second build use `__testing` and `__OCX_TESTING_*` |
| One concept per file | Each new concept is a file of its own, listed in the system design |
| Allowed edges in `scripts/crate_map.toml` | No new edge. The value grammar and the depth rule move down because an edge upwards would be needed otherwise |
| Core and plugins | Version choice stays in the binary. Plugins are found by the started version |

Against `subsystem-interface-contract.md` and the argument rules:

| Rule | Status |
|---|---|
| IC-04, IC-06, R7 | Met. The object `ocx` is omitted when unset and uses the names of `BindingChange` |
| IC-12, FAM-VOC-02 | Value types are met. The second meaning of `--self` needs pin K18 |
| IC-13, SEAM-02, SEAM-07 | Met. `--use-version` and `OCX_USE_VERSION` have the same effect, empty is unset, `none` clears |
| IC-14 | Met. `__OCX_HANDOVER` and `__OCX_INSTALLED` are plumbing |
| IC-16 | Checked. Plain `ocx update` keeps its meaning in every project without the key |
| IC-20 | Met with one named limit: the variable is not checked beside `self` and `--global` (C-007) |
| IC-22 | Met. Codes name the next action, `use_version_*` slugs name the feature |
| ARGS-VAL-03, ARGS-VAL-04 | Met. `--no-self` negates a switch and has its positive form |
| R11, pin K4 | `ocx.toml` keys use hyphens under K4. The pin's list gets `use-version` |

New pin for `adr_interface_freeze.md`, which the owner may overturn before 0.7.0:

> **K18, `ocx update --self` and `ocx upgrade --self`.** Kept: `--self` as a switch that adds the project's OCX. Against FAM-VOC-02, because `ocx exec`, `ocx env` and others use `--self` for the private view of a package. Why: `self` is the word for OCX in `ocx self`, in the managed config and in `ocx.lock`. The value type is the same, so the surface check stays green.

Gate files that change: `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_schema/tests/golden/{surface,cli,reports,errors,project,project-lock}.json`, `crates/ocx_schema/contract/lane/{vocabulary,exemptions,cases}.toml`, `crates/ocx_sdkgen/tests/golden/**`, `crates/ocx_test_support/tests/workspace_structure.rs`, `scripts/bazel_gate_proofs.py`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_package_manager/src/exec_env/registry_tests.rs`, `test/scoped_rows.toml`, `test/SUITE_FLOOR`, `test/LINT_FLOOR`, `test/CASE_FLOOR`.

## Test design

### Rules

1. `hand_over` and the decision land in one step (P2.2), together with the lists E and F below. Two rows need a later step and land with it: E-09 with the second handover (P3.1), the hook case of E-07 with the hook (P3.3). The version query of P1.3 starts an OCX file too, but no command reaches it before P2.2, and its tests start a stand-in.
2. Each test is seen failing first, against a build without the behaviour or with it broken on purpose. The step report shows the failing run.
3. Each started process has a limit of 30 s. Reaching it is a failure, never a skip or a retry.
4. Every test of list E counts OCX starts and names the version that ran.

### Tools

| Tool | What it is |
|---|---|
| Start log | `__OCX_TESTING_START_LOG`, only in `__testing` builds. `main` appends one line for each OCX start: process id, version, program, marker state, command word. "Starts" below means lines without version queries. Queries have the state `installed` and the word `version`, and are counted apart: one for each new version, none later. 0.6.8, stand-ins and scripts do not know the log. They are packed behind a small starter that appends the line and then becomes the program |
| Two real builds | Build A is the normal test binary. Build B is a second Bazel target with another `__OCX_BUILD_VERSION` and a test-only feature. B has one more command, one more root switch, one more root option that takes a value with `=`, one command under a spelling that A lists as removed, one that A lists as renamed, and one option in an older form that A refuses. Its `cli.json` comes from the same generator, built with the same feature |
| Registry | The session's own registry serves A and B as `ocx.sh/ocx/cli` through `__OCX_TESTING_SELF_IMAGE` (existing). `test_self_update.py` publishes stand-in versions in the same way today |
| Stand-in OCX | `write_stub_ocx` (POSIX) and the compiled `build_recorder` (Windows) exist in `test/src/launcher_fixtures.py`. The first records arguments and three variables, the second arguments and every `OCX_` and `__OCX_` variable. Both get working directory, full environment and standard input, and answer `--format json version` |
| Previous release | `test/src/previous_release.py` (existing). Its pin stays 0.6.6: both releases read the same lock, and with 0.6.8 a test in `test_publisher_trust_previous.py` fails. From 0.7.1 on it is 0.7.0 and serves as the installed OCX |

### List E, endless handover

| ID | Demand | Test in `UE` | Expected | Seen red by |
|---|---|---|---|---|
| E-01 | Flag and variable together, same and different versions | `test_flag_beats_variable` | Version of the flag. One start more when it is not the installed one. The started version does not go to the variable's, and an `ocx` below a tool gets the flag's version | The variable is not rewritten |
| E-02 | Every combination: flag 4, variable 5, project 3, installed 2 | `test_use_version_matrix`, 120 cases, and the unit test of S-009 | Both builds are in the store and the installed one is `current`. 80 cases with one start, 40 with two. Version by the table | Order of variable and project swapped |
| E-03 | A tag that is not the reported version; two builds with one number and two digests | `test_tag_reports_another_number`, `test_two_builds_one_number` | Two starts, then the right build by digest | Same-version test uses only the number |
| E-04 | Floating tag, exact tag, digest, tag with digest, each in flag and variable | `test_value_forms`, 8 cases | The named build, two starts. The inner variable holds the digest | Digest is dropped when the variable is written |
| E-05 | A tool that calls `ocx`: same project, second project, back in the first | `test_nested_projects` | One handover for each command line that needs one. Versions A, B, A | The marker stays in the environment of the tools |
| E-06 | A started version older than 0.7.0 | `test_version_before_the_handover_exists` | The previous release runs. A tool below it that calls `ocx` gets it again, with one handover | Marker with a foreign path treated as own |
| E-07 | Start through a project launcher, a package launcher, a plugin and the shell hook, variable set | `test_entry_points_with_variable`, 4 cases | The variable's version for the first three. The hook stays the installed OCX and takes the project part of the variable's version | `launcher` ignores the variable |
| E-08 | A started version that is missing, damaged or not executable | `test_broken_version_is_one_error`, 5 cases | A package that is gone counts as not installed: downloaded with network, 81 offline. Program missing in its package, damaged, not executable: 74. In the four error cases one error line and no second start | Start error falls back to the installed OCX |
| E-09 | `ocx update` moves to a third version | `UL::test_update_starts_three_versions_at_most` | Three starts. The registry of this test gives the tag another digest at every second question | State `resolved` is ignored |
| E-10 | `ocx self setup --handoff` and `ocx self update` in a project, variable set | `test_self_update_inside_a_project` | One start of the new binary | No marker in `run_handoff` |
| E-11 | The own path is misjudged or the marker is lost each time | `test_depth_ends_a_forced_loop` | 78 after at most 32 handovers, so 33 starts of the installed OCX | Depth is not raised |
| E-12 | The lock is rewritten between two reads | `test_marker_for_this_file_runs` | The started version runs and does not decide again | Marker is not written |
| E-13 | A marker in an unknown format | `test_unknown_marker_format_runs` | The process runs, one start | Unreadable counts as absent |

### List F, forwarding

Three independent checks. None replaces another.

| ID | Demand | Test in `UF` | Expected | Seen red by |
|---|---|---|---|---|
| F-01 | Check 1, what arrives | `test_arrival_is_unchanged`, stand-in as the started version | Arguments, directory, environment and standard input equal what was sent. The only differences are the removed `--use-version` with its value and the variables of C-013 | One argument is re-quoted |
| F-02 | Check 2, what comes back | `test_result_equals_a_direct_start`, builds A and B | For the added command and options, and for every command in B's `cli.json`: its help, one unknown option and one valid call. stdout, stderr and exit equal a direct start of B. The valid calls stand in a table, and a command without a row fails the test. A command that needs a network or a login gets a call that fails in a known way without them. Only the note of C-025 may differ, removed by exact match | The installed OCX parses the line first |
| F-03 | Check 3, any input | `generated_lines_lose_only_use_version` (unit, fixed seed) and `test_generated_lines_arrive` (stand-in) | Only `--use-version` and its value ahead of the command word is removed. The installed OCX never reports a usage error about the rest. The one exception is a line with the word `self` or with `--global`, because there the installed OCX is the version that runs | An unknown option ends the reading |
| F-04 | Unknown command, unknown subcommand, unknown value of a known option | `test_unknown_words_reach_the_started_version` | The error comes from B | Same as F-02 |
| F-05 | `--new-flag`, `--new-flag=x`, `--new-flag x`, `-X`; ahead of and after the word; alone and beside `--use-version`, `--project`, `--global` | `test_unknown_options`, 36 cases: 4 spellings, 2 places, 4 companions, and beside `--use-version` ahead of the word in both orders. Expected reading and exit code in `frozen/arguments.json` | The version, the exact argument list and the exit code of each case. With `--global` the installed OCX answers, and with `--global` beside a version the exit is 64 | Unknown options take a value |
| F-06 | `--use-version` after the command word or after `--` | `test_use_version_after_the_word_is_forwarded` | Arrives unchanged at the started version or the tool | Removal looks at the whole line |
| F-07 | Empty arguments, spaces, quotes, line breaks, `--`, and on Unix bytes that are not UTF-8 | `test_odd_arguments` | Arrive byte for byte. No panic | `ColorMode::from_args` keeps its present reading |
| F-08 | A command that the installed version has removed, renamed or still has in an older form | `test_older_spellings_reach_the_started_version`, 3 cases: removed, renamed, older form of an option | B's command runs, no hint of A appears | Check for removed spellings runs first |
| F-09 | `ocx` alone, `--help`, `help <command>`, `--version`, `version`, completion, a plugin | `test_informational_calls`, 7 cases | Output of the project's version. The plugin is found by it | Static commands skip the decision |
| F-10 | `--format json` with a usage error | `test_json_usage_error_is_the_started_versions` | One document on stdout, from B, without the note | Installed OCX prints its own document |
| F-11 | Piped standard input, a terminal, Ctrl-C, a signal sent to the installed OCX alone | `test_streams_and_interrupts`, 5 cases | Input arrives. The tool sees a terminal. Ctrl-C and, on Windows, Ctrl-Break reach the started version, and the exit code is its code. A signal to the installed OCX alone reaches it on Unix. On Windows, ending the installed OCX ends the started version and the tool | Started as a child that is not waited for |

### Other proofs

| Ratified proof | Covered by |
|---|---|
| Unknown key, higher `lock_version`: both hand over; without the version they fail as today | S-005, `UV::test_future_files_hand_over` |
| Without the key the lock is read by the previous release | `UL::test_lock_without_use_version_is_read_by_previous_release` |
| `ocx exec` writes 0 bytes of its own | S-037 |
| Fixtures are never edited | S-034 |
| Every value form in file, flag and variable; digest of one platform refused | E-04, `UV::test_use_version_file_forms`, S-032 |
| Update moves exactly the listed entries | S-023 |
| Offline names the version; the hook makes no request | S-036, S-038, S-029 |
| Launchers still start after update and clean | S-020, S-048 |
| A version signed by nobody on the list is refused | S-051 for tags, `UV::test_a_locked_version_is_checked` for a locked version |
| Other repositories against a project with the key | P4.1, by hand, result written here |
| Time of a handover | P2.2 on three systems, written here |

**Where they run:** `UV`, `UE`, `UF`, `UL`, `UH` and `UC` run on Linux for each pull request. On macOS and Windows the `smoke` tests run for each pull request and the rest in the deep run. S-001, E-01, F-01, F-11 and S-006 carry the `smoke` marker, because process replacement and line endings differ there.

## Implementation Plan

Hints for the planner. [`plan_ocx_version_selection.md`](./plan_ocx_version_selection.md) cuts the work into its own steps and is in force where the two differ. It writes `[self]` in the lock commands together with P2.2 and not in P3.1, because a project with the key could not get a usable lock before that. Packages in one row group touch different files, except the shared gate files listed above. Those are changed in the order of the step numbers and generated again after each merge.

| Step | Content | Crates and files | Needs |
|---|---|---|---|
| P1.1 | Value grammar, key, `[self]`, stale test, tolerant read, schema, fixtures | `ocx_oci/src/{lib,ocx_version_spec}.rs`; `ocx_setup/src/{lib,bootstrap,error,version_spec}.rs`; `ocx_project/src/{config,lock,mutate,error,use_version}.rs`; `ocx_project/tests/frozen/`; users of the moved type: `ocx_cli/src/command/{config_update,contract}.rs`, `command/self_group/setup.rs`, `exit/{classify,ocx_setup}.rs` | none |
| P1.2 | Argument reading with `PreReadError`, `--use-version` in the command tree, equality test, equals rule | `ocx_cli/src/app/{pre_read,context_options}.rs`; `ocx_cli/tests/frozen/` | P1.1 for the grammar type |
| P1.3 | Types of the marker, exact start, the rule for the installed OCX; record, ensure, origin, version query | `ocx_env/src/{lib,vars}.rs`; `ocx_package_manager/src/launch.rs`, `launch/handover.rs` without `hand_over`; `ocx_store/src/file_structure/state_store.rs`; `ocx_package_manager/src/tasks/{use_version,update_check}.rs`; `ocx_util/src/fs/` | P1.1 for the grammar type |
| P1.4 | Consent stamp: two fields, tolerant read, and its callers pass the lock bytes and the `[self]` digest | `ocx_project/src/consent.rs`; `ocx_cli/src/app/project_context.rs`; the calls in `ocx_cli/src/command/{add,init,lock,remove,shell_allow,update,upgrade}.rs` | P1.1 for `[self]` |
| P2.1 | Child environment with the new `Spawn` field, launcher recording, depth | `ocx_package_manager/src/exec_env.rs`, `launcher/generate.rs`, `tasks/update_check.rs`; `ocx_cli/src/app/plugin_dispatch.rs`; `ocx_launch/src/`; `ocx_shim/src/core.rs` | P1.3 |
| P2.2 | `hand_over`, decision, new `main`, the marker in `run_handoff`, errors, note, second build, lists E and F as named in rule 1, measurement | `ocx_package_manager/src/launch/handover.rs`, `tasks/update_check.rs`; `ocx_cli/src/{main,app}.rs`, `app/use_version.rs`, `exit.rs`; `ocx_console/src/options/color_mode.rs`; `ocx_cli/BUILD.bazel`; `test/src/`; `UV`, `UE`, `UF` | P1.1, P1.2, P1.3, P2.1 |
| P3.1 | `[self]` in every lock writer, `ocx update --[no-]self`, `--check`, reports, E-09 | `ocx_cli/src/command/{add,remove,lock,update,upgrade}.rs`; `ocx_cli/src/api/data/{lock,update}.rs`; `UL` | P1.4, P2.2 |
| P3.2 | Clean, shared home | `ocx_package_manager/src/tasks/clean.rs`; `ocx_package/src/resolved_package.rs`; other readers named in the inventory, without `consent.rs`; `UC` | P2.2 |
| P3.3 | Prompt hook, watch set, hook case of E-07 | `ocx_package_manager/src/activation.rs`; `ocx_shell/src/shell/reconcile/fingerprint.rs`; `ocx_cli/src/command/self_group/activate.rs`; `UH` | P1.4, P2.2 |
| P4.1 | Docs, generated references, agent rules, other repositories | `website/src/content/docs/{stability.md,reference/,guides/}`; `agentic/rules/`; `adr_interface_freeze.md` (K4, K18), notes in the three amended ADRs | P3.1, P3.2, P3.3 |

P1.2, P1.3 and P1.4 can run at the same time once the types of P1.1 are merged as stubs. P3.1, P3.2 and P3.3 can run at the same time.

**Rollout:** one release, 0.7.0. **Way back:** before the release, revert P2.2. After it, a user sets `OCX_USE_VERSION=none`, and a fix ships in the installed OCX.

**Later, and additive:** a command that writes the key; `ocx export` with the project's OCX or another first start without a network (until then a machine without a network needs the project's version as its installed OCX, or `OCX_USE_VERSION=none`); `ocx about` showing the installed version.

## Validation

- [x] Lists E and F are green on Linux, macOS and Windows, and each row was seen red
- [x] The time of a handover is measured on the three systems and meets the budget
- [x] Security review of the code of C-009, C-011, C-021 and C-022
- [x] Each fixture of the freeze list is committed before the 0.7.0 release
- [x] `setup-ocx`, `rules_ocx`, `find_ocx` and the dev container feature ran against a project with `use-version`

### Other tools and a project with `use-version`

Local copies of 2026-12-30 with an installed 0.7.0 and a project locked to a second build. None of them reads `ocx.toml` or `ocx.lock` itself, and none refuses the key, the table or a report with the object `ocx`. All pass `OCX_USE_VERSION` on. Not run: the bundled GitHub action, Bazel with `rules_ocx`, a container build, the Java SDK.

| Tool | What happens | What its repository can change |
|---|---|---|
| `setup-ocx` | Works; the project's OCX answers | Cache `state/ocx` as well. Without it each job asks the index again, and an offline job ends with 81 |
| `rules_ocx` | Works; the project's OCX answers | Track `OCX_USE_VERSION` like the other variables |
| `find_ocx` | Refuses an exact `OCX_INSTALL_VERSION` when it is called inside such a project, because the project's OCX answers the version question. Called from outside, it checks the installed OCX and then works with the project's | Ask with `OCX_USE_VERSION=none`, or in the directory of the project; show the error text of `ocx` |
| Dev container feature | Works after the first `pull`. Before it, the tools are missing without a message | Print the error of `ocx env` |
| Python, Rust and Java SDK | The version question depends on the working directory in the same way; an exact version is refused inside such a project | The same choice as `find_ocx` |
| `ocx-mirror`, `ocx-mirror-sdk` | Work; the project's OCX answers | Set `OCX_USE_VERSION=none` when the installed OCX must publish |

## Open questions

None. The name of the flag pair is decided under pin K18, and the owner can overturn it before the release.

## Links

- [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897), the request
- [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902), signature check of locked installs, done in [ocx-sh/ocx#907](https://github.com/ocx-sh/ocx/pull/907)
- [ocx-sh/ocx#896](https://github.com/ocx-sh/ocx/issues/896), a key that older versions cannot parse
- [System design](./system_design_ocx_version_selection.md)
- [Codebase recon](./research_ocx_version_selection_codebase_recon.md), [prior art](./research_ocx_version_selection_prior_art.md)
- [`adr_exec_env_model.md`](./adr_exec_env_model.md), [`adr_unified_launcher.md`](./adr_unified_launcher.md), [`adr_self_update_handoff.md`](./adr_self_update_handoff.md), [`adr_patch_config_v2.md`](./adr_patch_config_v2.md), [`adr_interface_freeze.md`](./adr_interface_freeze.md), [`adr_exit_code_taxonomy.md`](./adr_exit_code_taxonomy.md), [`adr_cli_plugin_pattern.md`](./adr_cli_plugin_pattern.md)

---

## Changelog

| Date | Author | Change |
|---|---|---|
| 2026-12-30 | architect | Initial draft |
| 2026-12-30 | architect | After review by five readers: proof of origin, damaged files, consent for `[self]`, state from a parent OCX, publishing rule for later releases, drift like a stale tool lock, order of the steps |
| 2026-12-30 | hex-plan | Corrections from planning: names of the test files (list E and the three checks of list F), the second test for a stale lock, who refuses the key in the home, what the stand-ins record today, the pinned previous release, more gate files, `[self]` in the lock commands moves to P2.2. After the security review of the plan: C-009 keeps the publisher check of today and saves only the row of the chosen tag, after the check, `known_ocx` and `ensure_ocx` get the locked version, the starter in the marker is a version, one more line in the security table |
| 2026-12-30 | hex-execute | C-005: the limit for an option without its value directly ahead of `--use-version` |
| 2026-12-30 | hex-execute | C-013: the rule for the installed OCX says the same as section 6 of the system design (`current` is itself the installed OCX, and what happens when the named file is gone) |
| 2026-12-31 | hex-execute | After the closing review. C-003, C-010, item 1: a form of the key that this OCX cannot parse runs through the lock. C-007, C-009: which unreadable variables stop a download and which count as not set, what a config file does, warnings once, no home directory. C-013: the stale pin concerns every running child of `ocx exec`. C-021, C-022: consent before any parsing, unknown value of `activate`. C-024: the way out in the message, one more slug, the lower limit reads the numbers as `exact_version` does. Freeze list: item 10, the two command lines in item 7, three rules for later releases |
| 2026-12-31 | hex-execute | After the second review. C-003: a digest pin with a typing error is not a form of a later release. C-004: the text of the key is raw. C-009: a managed config with an unmet `requires.ocx` is not used at all and a failed download names it, the list of variables with their real result, kept-back warnings are printed when no version starts, errors of the download name the way out. C-011: marker and lower limit read a version with the same function. C-020: a record is removed under the lock of the install. C-021: `ocx lock` only for `lock_stale`, an unknown `activate` in a pinned shell. C-024: the way out for the flag, long text is cut. Freeze list: `current`, records, the exception for `[shell.consent]`, which variables may get a new value |
| 2026-12-30 | hex-execute | S-010 and C-001: a range is no value and is looked up as a tag. C-021: the environment of the hook's question. C-025: the reason in the note names flag and variable. The test of streams and interrupts has another name. Measured time of a handover. Results with the other tools |
| 2026-12-31 | hex-execute | C-009: the warning about a cache directory that cannot be used follows the rule for warnings, because both versions printed it. What was kept back is also printed for a version that is too old or cannot be started; until now it was lost there |
| 2026-12-31 | owner | No release preparation in this work. Freeze item 8 stays as a rule, without a check that a release has to pass |
| 2026-12-31 | hex-execute | After the rebase onto the cache limits. C-009: which config values do not stop a download, `read_only` during the download, and that a start never prunes the cache while a command that fetches an OCX for `[self]` does. Rules for a later release: the keys that may get a new form |
| 2026-12-31 | hex-execute | After the third review. C-021: the hint for a version whose program cannot be started names the way out again; the second review had taken it from the text of that error. S-074 also counts the notice about a variable. New rows S-086 and S-087 |
| 2026-12-31 | hex-execute | Times of a handover on macOS and Windows, and the validation list is ticked. S-048 ran red on Windows once, because its test started the launcher without `SYSTEMROOT` |
| 2027-01-02 | session, for the owner | After [ocx-sh/ocx#907](https://github.com/ocx-sh/ocx/pull/907): C-008, C-009, the security table, the validation list and the links say that a locked version is checked too, when it is unpacked |
