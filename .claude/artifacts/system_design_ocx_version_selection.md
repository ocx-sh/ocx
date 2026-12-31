# System design: OCX version selection

Status: Proposed, 2026-12-30. Decisions, contracts (C-001 to C-026), scenarios, freeze list, security and test design are in [`adr_ocx_version_selection.md`](./adr_ocx_version_selection.md). This file holds the flows, the decision function, the argument reading, the proof and the inventories. Terms are defined once, in the ADR.

## 1. Fixed points

- One binary. Every OCX from 0.7.0 on can start another version and can be started by one.
- The order is flag, variable, `ocx.lock`, running OCX.
- The part before the handover reads the argument line, the variables of the choice and the state that a parent OCX passed down, `ocx.toml` and `ocx.lock`.
- The started version gets the command line unchanged, except for `--use-version` and its value ahead of the command word.
- OCX versions before 0.7.0 can be started by a call. They know nothing of this design.

## 2. C4 level 1, system context

```mermaid
flowchart LR
  accTitle: System context of OCX version selection
  accDescr: A user or CI job starts OCX. OCX reads the project files, uses the package index and a registry, and runs tools.
  user["User or CI job"]
  shell["Shell with prompt hook"]
  ocx["OCX, any version from 0.7.0"]
  project["Project files ocx.toml and ocx.lock"]
  index["Package index ocx.sh"]
  registry["OCI registry with ocx/cli"]
  tool["Tools of the project"]
  user -->|"runs a command"| ocx
  shell -->|"asks on cd"| ocx
  ocx -->|"reads the version"| project
  ocx -->|"resolves tags"| index
  ocx -->|"downloads versions"| registry
  ocx -->|"starts"| tool
  tool -->|"may call ocx again"| ocx
```

## 3. C4 level 2, containers

```mermaid
flowchart TB
  accTitle: Containers of OCX version selection
  accDescr: The installed OCX decides and starts another OCX version. Both share one OCX home. Launchers and plugins lead back to an OCX.
  installed["Installed OCX, decides first"]
  started["Started version, runs the command"]
  home[("OCX home, packages and state")]
  files["Project files"]
  launcher["Launcher program"]
  plugin["Plugin ocx-name"]
  tool["Tool"]
  installed -->|"reads one key and one table"| files
  installed -->|"finds or installs the version"| home
  installed -->|"replaces itself with"| started
  started -->|"reads completely"| files
  started -->|"reads and writes"| home
  started -->|"starts"| tool
  started -->|"starts"| plugin
  tool -->|"starts"| launcher
  launcher -->|"starts the pinned OCX"| started
```

## 4. Components

Each owner uses only the crates that `scripts/crate_map.toml` allows it today. No new edge is needed.

| Component | Owner crate | Does | Must not |
|---|---|---|---|
| Value grammar | `ocx_oci` | Parses and prints a version value | Know files or variables |
| Tolerant read, `[self]`, stale test | `ocx_project` | Reads one key and one table from bytes | Find the files, choose a version |
| Record | `ocx_store` | Path, reader and writer of one state file | Check origin |
| Marker, handover, child environment | `ocx_package_manager`, launch seam and `exec_env` | Starts another OCX, passes the choice on | Choose a version |
| Ensure, origin, version query | `ocx_package_manager`, tasks | Turns a value into a program that is safe to start | Read the argument line |
| Argument reading, decision | `ocx` | Chooses the version | Touch the store directly |
| Depth rule | `ocx_launch` | One limit for launchers and handovers | Depend on another crate |
| Taking the marker | `ocx_env` | Reads and removes one variable at process start | Interpret it |

## 5. Flows

### 5.1 A plain call

The version is installed and has a record.

```mermaid
sequenceDiagram
  autonumber
  accTitle: Plain call in a project
  accDescr: The installed OCX reads the version of the project, finds the record and replaces itself. The started version runs the tool.
  participant User
  participant Inst as Installed OCX 0.9.1
  participant Files as Project files
  participant Home as OCX home
  participant Started as Started OCX 0.8.3
  participant Tool
  User->>Inst: ocx exec node
  Inst->>Files: read the key and the self table
  Files-->>Inst: 0.8, 0.8.3, index digest
  Inst->>Home: read the record of the digest
  Home-->>Inst: program path and version
  Inst->>Started: replace the process, set the marker
  Started->>Started: marker names my file, so run
  Started->>Files: read both files completely
  Started->>Tool: start with the composed environment
  Tool-->>User: output and exit code
```

On Windows a process cannot be replaced. The installed OCX starts the program, waits and exits with its code. It ignores Ctrl-C meanwhile, so the started version handles it. This is what `child_process.rs` does today for tools.

### 5.2 Download

Runs when there is no usable record. The order is part of the contract: the record is written last.

```mermaid
sequenceDiagram
  autonumber
  accTitle: First use of a version
  accDescr: The installed OCX fetches the tag list, proves that the digest belongs to the OCX repository, installs it, asks for its version and writes the record.
  participant Inst as Installed OCX
  participant Index as Package index
  participant Reg as Registry
  participant Home as OCX home
  participant New as New OCX
  Inst->>Index: fetch the tag list of ocx/cli
  Index-->>Inst: tags with their digests
  Note over Inst: turn a tag into a digest
  alt a tag has the digest
    Note over Inst: origin is proven
  else no tag has it
    Inst->>Reg: ask the repository for the digest
    Reg-->>Inst: the same digest, or error 79
  end
  Inst->>Reg: read the image index, download
  Reg-->>Inst: content, checked by digest
  Inst->>Home: install without candidate and select
  Inst->>New: ask for its version, marker set
  New-->>Inst: 0.8.3
  Inst->>Home: write the record
  Inst->>New: replace the process, marker set
```

| Step | Failure | Exit |
|---|---|---|
| Tag to digest | Unknown tag | 79 |
| Tag to digest | Not known locally under `--offline` or `--frozen` | 81 |
| Origin | The digest is in no tag, and the registry does not confirm it | 79 |
| Origin | No record under `--offline` | 81 |
| Image index | The digest is the one of a single platform | 65 |
| Download | No build for this platform, publisher check, login, network | existing errors |
| Version query | The program does not start | 74 |
| Version query | The answer differs from `[self] version` | 65 |
| Version query | The answer is older than 0.7.0, a project chose it, and the answer does not contradict a locked number (that is the row for a wrong number, 65) | 78 |

Nothing is read by digest before the origin is proven. A tag that is known locally is taken from the local index (`Lookup::Ordinary`), and the fetched list then only serves the proof. The required tier of the managed config is not enforced here but by the started version (C-009).

The package stays installed after a failure of the version query. Without a record it is never used, and `ocx clean` removes it.

### 5.3 `ocx update`

```mermaid
sequenceDiagram
  autonumber
  accTitle: ocx update moves OCX and the default tools
  accDescr: The locked version resolves the declared text again. When it stands for another digest, the newer version is started and writes the lock.
  participant User
  participant Inst as Installed OCX
  participant Locked as Locked OCX 0.8.3
  participant Reg as Index and registry
  participant Newer as Newer OCX 0.8.4
  participant Lock as ocx.lock
  User->>Inst: ocx update
  Inst->>Locked: hand over, state locked
  Locked->>Reg: what does 0.8 stand for now
  Reg-->>Locked: digest
  alt same digest
    Locked->>Reg: resolve the default tools
    Locked->>Lock: write tools, keep the self table
  else another digest
    Locked->>Newer: install, ask for its version
    Locked->>Newer: hand over, state resolved
    Newer->>Reg: resolve the default tools
    Newer->>Lock: write the self table and the tools
  end
```

`ocx update --check` stays in the locked version after step 4. It resolves the tools too, installs and writes nothing, reports both, and exits 88 when OCX or a tool would move (C-018).

### 5.4 Prompt hook

```mermaid
sequenceDiagram
  autonumber
  accTitle: Prompt hook in a project with another OCX version
  accDescr: The installed OCX checks consent first, asks the version of the project for the environment and keeps the shell state itself.
  participant Shell
  participant Hook as Installed OCX
  participant Files as Project files
  participant Home as OCX home
  participant Proj as OCX of the project
  Shell->>Hook: a watched file changed
  Hook->>Files: read the bytes of ocx.lock
  Hook->>Home: read the consent stamp
  alt no consent for lock and version
    Hook-->>Shell: global part and one hint
  else consent and version installed
    Hook->>Proj: environment report, limit 5 s
    Proj-->>Hook: entries
    Hook->>Files: read the bytes again
    Hook-->>Shell: project part if they are equal
  else not installed, failed or too slow
    Hook-->>Shell: global part and one hint
  end
```

When the bytes of the lock changed meanwhile, the answer is dropped and the next prompt starts again. The installed OCX writes the shell state in every branch. So it can undo what it applied after the project changed to a version that it cannot ask.

## 6. Decision function

```mermaid
flowchart TD
  accTitle: Which OCX version runs
  accDescr: The marker comes first, then the word self and the global tier, then flag and variable, then the word launcher, then the project.
  start["A new OCX process"]
  marker{"Marker names this file?"}
  word{"Word self or global tier?"}
  choice{"Flag or variable set?"}
  launcher{"Word launcher?"}
  project{"Project names a version?"}
  run["Run here"]
  installed["Use the installed OCX"]
  chosen["Use the named version"]
  locked["Use the locked version"]
  start --> marker
  marker -->|yes| run
  marker -->|no| word
  word -->|yes| installed
  word -->|no| choice
  choice -->|yes| chosen
  choice -->|no| launcher
  launcher -->|yes| run
  launcher -->|no| project
  project -->|yes| locked
  project -->|no| run
```

The precise form:

```pseudo
take over the state of a parent OCX (__OCX_ENV_STATE)     # header: home, offline, frozen
                                                          # payload, when readable: no_project, config path

decide(argv, variable, project, marker, own_file, installed_file):

  if marker is present:
      if own_file is unknown or cannot be examined        -> Run
      if marker is Unreadable                             -> Run
      if marker.program is the same file as own_file      -> Run, with state and choice of the marker
      # the marker names another file: it leaked through an OCX before 0.7.0
      # and is treated as absent

  scan = pre_read(argv)                                   # section 7

  if scan.command_word == "self" or scan.global:
      if scan.use_version is a version                    -> error 64
      -> Use(installed)

  choice = scan.use_version, else variable when not empty
  if choice == none                                       -> Use(installed)
  if choice is a version                                  -> Use(version choice), Call
  if scan.command_word == "launcher"                      -> Run
  if ocx.toml is damaged                                  -> error 78
  if project has use-version:
      if [self] is damaged                                -> error 78
      if [self] is usable and belongs to use-version      -> Use(lock.self.digest), Project
      else                                                -> Use(resolve use-version, Ordinary), Project, resolved
  -> Run

Use(target): when the target is own_file (C-010)          -> Run, with the same facts a marker would carry
             else                                         -> hand over
```

**The installed OCX, seen from a running process:** the running file, when it is `current` in `$OCX_HOME` or lies outside the package store. Else the file that `__OCX_INSTALLED` names, when it counts by the rule of C-013 (an absolute path to an existing file). Else, when that variable is set but its file is gone, `current`, when it exists. Else the running file. So a user or a script that starts another build by its path gets that build, also below `ocx exec`.

**What `Run` means for a bare `ocx` below a tool:** outside every project, and in a project without the key, the version found on `PATH` runs, which is the version that started the tool. For the first case this is ratified, the second follows the same rule.

**Drift:** the version for the declared text runs, and then the rules for a stale tool lock decide. `ocx lock` and `ocx update` write `[self]`, commands that only read the lock stop with 65 (C-006, C-018).

**Commands without special treatment:** `ocx` alone, `--help`, `--version`, `help …`, completion, plugins and unknown words. In a project they are answered by its version. `ocx direnv export` is an ordinary command too: the user allowed the project in direnv, so it may download.

## 7. Argument reading

Input is the argument list after the program name. The reading stops at the command word and looks at nothing after it, except for `--offline` and `--frozen` ahead of `--`, `--format` and `--json`. These four never change which version is chosen.

### 7.1 Closed table of root options with a value

`--config` `-c`, `--project`, `--format`, `--jobs`, `--index`, `--blob-dir`, `--cache-dir`, `--log-level` `-l`, `--color`, `--use-version`.

The table is the union of 0.6.x and 0.7.0 plus `--use-version`. A row is never removed, also when the option is.

### 7.2 Grammar

```pseudo
for each token, from left to right:
  R1  "--"                          stop, there is no command word
  R2  "--name=value"                an option with its value
  R3  "--name", name in the table   takes the next token as its value,
                                    unless that starts with "-" and is longer than "-"
  R4  "--name", any other           a switch, known or unknown
  R5  "-abc"                        joined short letters, from left to right:
                                      c or l : takes the rest of the token, or the next token as in R3
                                      g      : global tier
                                      other  : a switch, known or unknown
  R6  anything else                 the command word, stop
```

- `--global` is a switch by R4 and selects the global tier.
- Tokens are compared as bytes. A token that is not UTF-8 is an ordinary token: with a leading `-` R4 or R5, otherwise R6.
- R2 for `--global=…` is not the global tier. It is a usage error in every version, reported by the version that runs.
- `--project` given twice: the first counts here. Every version refuses such a line itself.
- `--use-version` without a value, with an empty value or given twice is an error of the installed OCX (64).

**Why it is right for later versions:** in every version an option is in the table, or it was added after 0.7.0. If it was added later and takes a value, the equals rule (C-005) makes it one token, so R2 applies. If it takes no value, R4 or R5 applies. So the command word found here is the command word of every version.

### 7.3 Examples

Fixture `crates/ocx_cli/tests/frozen/arguments.json` holds these and more.

| Arguments | Version from flag | Project | Global | Command word |
|---|---|---|---|---|
| `pull` | none given | walk | no | `pull` |
| `--use-version 0.9.1 pull` | 0.9.1 | walk | no | `pull` |
| `--use-version=0.9.1 --new-switch pull` | 0.9.1 | walk | no | `pull` |
| `--new-flag=x --use-version 0.9.1 pull` | 0.9.1 | walk | no | `pull` |
| `--new-flag x --use-version 0.9.1 pull` | none given | walk | no | `x` |
| `-gq pull` | none given | not used | yes | `pull` |
| `-qc FILE pull` | none given | walk | no | `pull` |
| `-c=FILE pull` | none given | walk | no | `pull` |
| `--project - pull` | none given | `-` | no | `pull` |
| `--project --offline pull` | none given | no value | no | `pull` |
| `update -g ci` | none given | walk | no | `update` |
| `exec -- tool --use-version 1` | none given | walk | no | `exec` |
| `-- version` | none given | walk | no | none |
| `--global self update` | none given | not used | yes | `self` |

## 8. What the started version receives

| Item | Value |
|---|---|
| Program | `content/bin/ocx` of the chosen package, by its real path |
| Arguments | Unchanged, byte for byte, without `--use-version` and its value |
| Working directory, standard streams, terminal | Inherited |
| Signals | Unix: the same process gets them. Windows: the waiting OCX ignores console events, and a job object ends the program when the waiting OCX is ended |
| Process id | The same on Unix. Another one on Windows |
| Variables | Only the ones of contract C-013 change. Every other entry is inherited as it is, also names and values that are not UTF-8 |

## 9. Termination proof

### 9.1 Claim

One command line that a user, a shell or a tool starts leads to at most one handover. `ocx update` can add one more. So at most two OCX processes run for one command line, and at most three for `ocx update`. Version queries on the first use of a version are counted apart, and each is one process that starts nothing.

### 9.2 Steps

1. **A handover names its target.** `hand_over` is the only function that starts another OCX for a command line. It always sets the marker to the file that it starts (C-011).
2. **A started version from 0.7.0 on runs.** Its own file is the file in the marker, so `decide` answers `Run` in its first branch. When its own path is unknown, or the marker cannot be read, the answer is also `Run`.
3. **A started version before 0.7.0 runs.** It has no code for a handover.
4. From 1 to 3: after one handover of `decide` there is no second one.
5. **`ocx update`** hands over only when the running OCX is the project choice and not in state `resolved` (C-018). It sets state `resolved`. The target runs by step 2 and does not hand over in `ocx update`, because its state is `resolved`. That is one more handover.
6. **Exact starts** (version query, `self setup --handoff`, environment query) set the marker for the file they start. By step 2 none of them hands over.
7. **The marker does not leak.** Every OCX from 0.7.0 on removes it from its own environment before it starts anything (C-012). An OCX before 0.7.0 passes it on. The next OCX below it then finds a marker for another file and decides as if there were none. That is right, because it is a new command line.
8. **The net.** If steps 1 and 2 are broken by something outside OCX, for example a program in the store that removes the marker, every handover still raises the depth. At 32 the chain ends with one error.

Programs that call `ocx` again start a new command line. Their number is up to them, as it is today. The depth ends such a chain only when it goes through launchers or handovers.

### 9.3 The complete table

Flag has four values: absent, A, B, `none`. Variable has five: absent, empty, A, B, `none`. Project has three: none, locked to A, locked to B. The installed OCX is A or B. That makes 4 × 5 × 3 × 2 = 120 cases. A and B are two different files with two different numbers, both in the store with a record, and the installed one is `current`. The first process is the installed OCX, the command word is ordinary.

| Row | Flag | Variable | Project | Installed | Cases | Version that runs | Cases with 0 handovers | Cases with 1 | `OCX_USE_VERSION` for tools |
|---|---|---|---|---|---|---|---|---|---|
| 1 | A or B | any of 5 | any of 3 | A or B | 60 | the flag's | 30 | 30 | the flag's, with digest |
| 2 | `none` | any of 5 | any of 3 | A or B | 30 | installed | 30 | 0 | `none` |
| 3 | absent | A or B | any of 3 | A or B | 12 | the variable's | 6 | 6 | the variable's, with digest |
| 4 | absent | `none` | any of 3 | A or B | 6 | installed | 6 | 0 | `none` |
| 5 | absent | absent or empty | none | A or B | 4 | installed | 4 | 0 | unchanged |
| 6 | absent | absent or empty | A or B | A or B | 8 | the project's | 4 | 4 | unchanged |
| Sum | | | | | 120 | | 80 | 40 | |

**Why the table is complete:** rows 1 and 2 hold every flag value except "absent". Rows 3 and 4 hold every variable value except "absent" and "empty". Rows 5 and 6 hold every project value for what is left. So each case is in exactly one row.

**Why the counts are right:** in rows 1, 3 and 6 the chosen version is A or B, and it is the installed file in exactly half of the cases. The same file runs without a handover (C-010). The counts hold only for two different files; the upper bound of 9.1 needs no such condition. Section 9.5 has the cases where number and file do not match. In rows 2, 4 and 5 the installed OCX is the choice.

### 9.4 Command words

| Line | Flag names a version | Flag is `none` | Variable names a version | Variable is `none` | Project has a version |
|---|---|---|---|---|---|
| Ordinary word, unknown word, no word | that version | installed | that version | installed | the project's |
| `launcher` | that version | installed | that version | installed | not looked at, stays |
| `self` | error 64 | installed | ignored, installed | ignored, installed | not looked at, installed |
| `--global` with any word | error 64 | installed | ignored, installed | ignored, installed | not looked at, installed |

"Installed" costs one handover when the first process is not the installed OCX, which happens when a tool below a started version calls `ocx self …`. The marker state is then `installed`. All other bounds stay.

### 9.5 Special cases

| Case | What happens | Handovers |
|---|---|---|
| Flag 0.8.3, variable 0.9.1 | 0.8.3 is started with `OCX_USE_VERSION=0.8.3@…`. Its marker names its file, so it runs | 1 |
| A tool of project A calls `ocx` in project B, and a tool there calls it in A again | Each call is a new command line without a marker. Versions A, B, A | 1 for each change |
| The started version is older than 0.7.0, and a tool below it calls `ocx` | `PATH` leads to the installed OCX. The leaked marker names another file. The inherited variable names the old version, so it is started again | 1 |
| The same with `--clean` in that old version | The old version drops the variable. The installed OCX answers by project. Documented limit | 0 or 1 |
| Tag `0.6.8_20261115222333` reports `0.6.8` | The record leads from the digest to the file. The number is not used | 1 |
| Two builds report one number, both in the store | The files differ, so the chosen one is started | 1 |
| Two builds report one number, one is outside the store | The one outside runs. Accepted gap | 0 |
| The lock changes after the installed OCX read it | The started version does not decide again. It works on the lock as it is now, and a lock that no longer fits is stale for it | 1 |
| Drift | The declared text is resolved as for a tool, and that version runs with state `resolved` | 0 or 1 |
| A build outside the store is called below `ocx exec`, with the word `self` | It is itself the installed OCX and runs | 0 |
| A tool of project A calls `ocx` in a project without the key | A's version runs | 0 |
| `ocx self update` replaces the file at the same path while it runs | The own file cannot be examined, or it is the same path. Both answer `Run` | 0 |
| Two hard links to one file, because two packages share a layer | Same file, same bytes, so it is the same OCX | 0 |

## 10. Crate and file inventory

New files:

| File | Contract |
|---|---|
| `crates/ocx_oci/src/ocx_version_spec.rs`, moved from `crates/ocx_setup/src/version_spec.rs` | C-001 |
| `crates/ocx_project/src/use_version.rs` | C-004 |
| `crates/ocx_project/tests/frozen/` | C-026 |
| `crates/ocx_cli/src/app/pre_read.rs` | C-005 |
| `crates/ocx_cli/src/app/use_version.rs` | C-006, C-010, C-024 |
| `crates/ocx_cli/tests/frozen/` | C-026 |
| `crates/ocx_package_manager/src/tasks/use_version.rs` | C-009 |
| `crates/ocx_package_manager/src/launch/handover.rs` | C-011 |
| One module in `crates/ocx_launch/src/` for the depth rule | C-016 |
| `test/tests/test_use_version.py`, `test_use_version_forwarding.py`, `test_use_version_lock.py`, `test_use_version_hook.py`, `test_use_version_clean.py` | Lists E and F, scenarios |
| `test/lint/test_frozen_version_fixtures.py` | C-026 |

Changed files:

| File | Change | Contract |
|---|---|---|
| `crates/ocx_cli/src/main.rs` | Synchronous `main`, takes the marker, builds the runtime | C-012 |
| `crates/ocx_cli/src/app.rs` | Decision at the top of `App::run`, note on usage errors | C-006, C-025 |
| `crates/ocx_cli/src/app/context_options.rs` | `--use-version` in the command tree | C-005 |
| `crates/ocx_cli/src/command/{add,remove,lock,update,upgrade}.rs` | `[self]`, flag pair | C-017, C-018 |
| `crates/ocx_cli/src/api/data/{lock,update}.rs` | Report object `ocx` | C-019 |
| `crates/ocx_cli/src/exit.rs`, `exit/detail_rows.txt` | New error types and slugs | C-024 |
| `crates/ocx_cli/src/command/self_group/activate.rs` | Project part from another version | C-021 |
| `crates/ocx_project/src/{config,lock,mutate,error}.rs` | Key, `[self]`, stale test, messages | C-002, C-003 |
| `crates/ocx_project/src/consent.rs` | `lock_digest`, `self_digest`, unknown fields | C-022 |
| `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/command/{add,init,lock,remove,shell_allow,update,upgrade}.rs` | Pass the lock bytes and the `[self]` digest to the stamp | C-022 |
| `crates/ocx_shell/src/shell/reconcile/fingerprint.rs` | Record file and `OCX_USE_VERSION` in the watch set | C-021 |
| `crates/ocx_setup/src/{lib,bootstrap,error}.rs`, `crates/ocx_cli/src/command/{config_update,contract}.rs`, `command/self_group/setup.rs`, `exit/{classify,ocx_setup}.rs` | Use the moved grammar | C-001 |
| `crates/ocx_store/src/file_structure/state_store.rs` | Record | C-008 |
| `crates/ocx_env/src/{lib,vars}.rs`, `vars/tests.rs` | Three variables, `take`, accepted values of `InvalidEnv` | C-007, C-012 |
| `crates/ocx_package_manager/src/exec_env.rs` and its tests | Two variables, one `PATH` row | C-013 |
| `crates/ocx_package_manager/src/launch.rs` | The new file in the launch seam, table of the firewall tests | C-011 |
| `crates/ocx_package_manager/src/launcher/generate.rs` | Order of recorded programs | C-015 |
| `crates/ocx_package_manager/src/tasks/update_check.rs` | Exact starts | C-014 |
| `crates/ocx_package_manager/src/tasks/clean.rs` | Roots, records, other generations | C-020 |
| `crates/ocx_package_manager/src/activation.rs` | Hook | C-021 |
| `crates/ocx_shim/src/core.rs` | Uses the shared depth rule | C-016 |
| `crates/ocx_util/src/fs/` | Identity of two files, beside `same_dir`; an atomic write that others can read | C-010, C-008 |
| `crates/ocx_package/src/resolved_package.rs` | Ignores unknown fields | C-023 |
| `crates/ocx_console/src/options/color_mode.rs` | No panic on arguments that are not UTF-8 | C-012 |
| `crates/ocx_cli/BUILD.bazel`, `test/BUILD.bazel`, `test/bazel.bzl`, `scripts/bazel_gate_proofs.py` | Second build, new test modules | Test design |
| `test/src/launcher_fixtures.py` | Stand-in records more, on both systems | Test design |

Callers that build a `Spawn` today and need the new field: `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`.

## 11. Files under `$OCX_HOME`

"Costs work" means that a file counts as absent when it is not understood. "Keep" means that it is left alone and never read as absent when that would delete something. Every row was read in the code.

| Path | Reader on an unknown field | Reader on another version | Class | Change in 0.7.0 |
|---|---|---|---|---|
| `state/ocx/<alg>-<hex>.<os>-<arch>.json` (new) | ignores it | slow path | costs work | new |
| `state/projects/<key>/consent.json` | refuses, reads as absent | reads as absent | keep, frozen | two new fields; ignores unknown fields; another `v` gives no consent, file stays |
| `state/projects/<key>/render_stamp.json`, `state/render_stamp.json` | refuses, reads as absent | reads as absent | costs work | none |
| `state/projects/<key>/render_marker.json`, `state/render_marker.json` | refuses, reads as absent | reads as absent | costs work; `clean` skips the home | none |
| `state/config-chain/current.toml` | ignores it | another `schema_version` reads as no chain; a file of this version that does not parse is refused as torn. A refresh writes over both and removes the documents the new chain does not name | keep, it is policy | none; a later form gets a new file name (C-023, rule 1) |
| `state/managed-config/snapshot.json`, `config.toml`, `pause.json` | the structs ignore unknown fields | `snapshot.json` that does not parse is not usable: a warning, and the next fetch writes over it. `config.toml` that does not parse is not applied, with a warning. `pause.json` that does not parse means no pause | keep, it is policy | none |
| `state/managed-config/.last-refresh-check`, `.patch-revalidation-timeout` | no content is read, only the time or that the file is there | no content is read | costs work | none |
| `state/patch-descriptors/…`, `state/patch-companions/…` | a map of tag to text, every key is kept | the map has no version | keep, they are roots | none; a later form gets a new file name (C-023, rule 1) |
| `state/patch-rule-sets/parsed/<alg>-<hex>.bin` | built again | built again | costs work | none |
| `state/patch-state.stamp` | no content is read, the time and size are part of the shell fingerprint | no content is read | costs work | none |
| `state/index_catalog/<hex>.json` | ignores it | a record that does not parse gives a warning; the bound restarts from the served catalog and the record is written over | costs work | none; a later form gets a new file name (C-023, rule 1) |
| `state/host/capabilities.json` | refuses | does not parse: detected again and written over | costs work | none |
| `state/referrers/<registry>.json`, `state/trust_root/<rekor>.json` | ignores it | a record that does not parse is a miss: asked or fetched again and written over. Offline there is no cached trust root then | costs work | none |
| `state/update-check/…` | empty files, only the time is used | | costs work | none |
| `state/telemetry/installation-id` | one text value | | keep | none |
| `packages/…/resolve.json` | refuses, the package is not usable | | keep | ignores unknown fields |
| `packages/…/metadata.json` | published format with its own rules | | keep | none |
| `packages/…/install.json` | the struct ignores unknown fields | | keep | none |
| `packages/…/refs/`, `digest`, `writable` | directories, links, text | | keep | none |
| `packages/…/launchers/<G>/`, `deferred/<G>/` | another generation is not used | | keep while another OCX version is in the home | `clean` rule of C-020 |
| `projects/` | links to projects | | keep, they are roots | none |
| `toolchain/`, `symlinks/`, `shims/` | links and directories | | keep | none |
| `index/`, `blobs/`, `layers/` | content by digest, index in its published format | | keep, collected by reachability | none |
| `locks/`, `temp/` | no content is read | | costs work | none |

## 12. How the tests see what happened

| Need | Way |
|---|---|
| Count OCX starts | `__OCX_TESTING_START_LOG` names a file. `main` appends one line before anything else. Only in builds with `__testing`, declared with visibility `Testing`. One write call for each line, so parallel starts do not mix |
| Tell handover from query | The line holds the marker state and the command word |
| Count a start of 0.6.8, a stand-in or a script | A small starter in the package appends the line and then becomes the program |
| A second real version | A second Bazel target of the same crates with another `__OCX_BUILD_VERSION` and one more test-only feature. `app/version.rs` reads that variable at build time. A trial while planning built both in one run and reached both from a Bazel test and from a local pytest run |
| A foreign package in the store | A package of the test registry with `bin/ocx` that writes a file when it runs. The test asserts that the file does not exist |
| A forced loop | A package whose `bin/ocx` is a script that removes the marker and calls the installed OCX. Unix only, on Windows a small compiled program as `build_recorder` makes today |
| A previous release | `ocx-previous` of the test toolchain, resolved by `test/src/previous_release.py` |

## 13. Claims that were not verified

- No code was run for this design. Numbers and behaviours marked "measured" come from the measurements named in the ADR.
- That `ocx --format json version` answers with an environment that holds only the marker, in every version that a call can choose. P1.3 proves it for 0.6.8 and this build.
- That a recorded `PATH` row for the version's directory is reverted by `--isolate` in every nesting. P2.1 proves it in the tests of `exec_env`.
- That the hook query stays below 5 s on Windows. P3.3 measures it.
- What the package index and the registry answer for a digest that no tag has. P1.3 proves it against the test registry and once against the real one.
- The job object and the console events on Windows. P2.2 proves them in F-11.
