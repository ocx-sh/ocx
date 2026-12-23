# Queue — the decision queue of a goal loop

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md). It owns the contract of the decision queue
(`adr_0032`): how a goal loop raises, classes, answers and applies a decision
it cannot settle from its sources. The verbs are `hex queue` (contract:
`hex queue --help`). Levels, track reports and waits are in
[`tracks.md`](tracks.md).

Contents: [Scope](#scope) · [Classes](#classes) · [Proceeding](#proceeding) ·
[The record](#the-record) · [Answers](#answers) · [Assumptions and late
answers](#assumptions-and-late-answers) · [Merge check](#merge-check) ·
[All parked](#all-parked) · [Spend](#spend) ·
[Without a queue](#without-a-queue)

## Scope

The queue serves a goal session in state `running` or `paused` whose session
file carries `queue: 1`; `hex goal start` writes it. With the flag set and
`hex/queue/` missing under the git common dir, every queue-reading verb exits
1 and says so. Outside a loop a mode keeps its single gate and its open
questions and adds no record.

## Classes

A record is `two_way` or `one_way`. A `consent` record is always `one_way`,
and no caller supplies a class. The class is the maximum over three inputs:
the declared `blocks` and `acts`, the file sets of the plan steps in
`blocks.steps`, and the real diffs. Declared scope is a lower bound. It is
computed at `hex queue add`, at `hex worktree commit` on every commit of a loop
branch, at `hex queue check` on the full merge range, and ad hoc by
`hex queue classify` with `--paths`, `--range <a>..<b>` or `--command`.
`one_way` is sticky: no later event lowers it.

The default rules are a spine constant. Paths are normalised, resolved and
case-folded on a case-insensitive file system; a rule matches a path on either
side of a rename or a delete.

| Rule | Matches |
|---|---|
| `act.push` | `git push`, a forge merge, a workflow dispatch |
| `act.release` | `git tag`, `gh release`, `cargo publish`, `npm publish`, `grim publish`, `grim release`, `ocx` push or index commands, `twine upload` |
| `dep.manifest` | `Cargo.toml`, `package.json`, `pyproject.toml`, `setup.py`, `go.mod`, `Gemfile`, `ocx.toml`, `grimoire.toml`, `requirements*.txt` |
| `dep.lock` | `*.lock`, `package-lock.json`, `pnpm-lock.yaml`, `go.sum` |
| `build.config` | `build.rs`, `.cargo/config.toml`, `.npmrc` |
| `ci.config` | the CI configuration files and directories hex knows, such as `.github/workflows/` |
| `gate.files` | `Taskfile.yml`, `taskfiles/`, `.pre-commit-config.yaml`, `.githooks/` |
| `agent.config` | `.claude/**`, `.mcp.json`, `CLAUDE.md`, `AGENTS.md`, `.agents/memory/hex.md` (§ Preferences hunks) |
| `iface.schema` | `*.proto`, `*.schema.json`, `openapi.*`, `migrations/` |
| `licence` | `LICENSE*`, `COPYING*`, `NOTICE*` |
| `goal.protected` | the goal session's protected set |
| `project` | each glob of the Preferences key `one-way-doors` |
| `uncertain` | empty `blocks.paths` and `acts`; a path outside the repository; a diff the spine cannot compute; a malformed `one-way-doors` glob; a snapshot error |

**Project doors.** The Preferences key `one-way-doors` ([`config.md`](config.md))
holds repository globs for public interfaces, wire formats and schemas. It only
adds rules. `hex goal start` snapshots the rule set into the session file with
its SHA-256, so a mid-run Preferences edit changes nothing.

**Pre-authorisation.** An `Allowed:` line in the goal file's § Permissions may
name one of the rules above, such as `dep.lock`: those paths then change
without a decision. The default list names none. `hex goal start` copies the
rules into the session file as `preauthorised`, and only those the human saw
beside the paste, so a later edit of any file widens nothing. A CI path needs
two lines: the path, which lifts its protection, and `ci.config`, which lifts
the decision. With the `one-way-doors` key absent, `hex goal start` warns that
public-interface classing rests on that key.

## Proceeding

| Class | At `hex queue add` | Steps | Merge |
|---|---|---|---|
| `two_way` | `proceeded` on the recommendation | released; commits carry `Hex-Assumes:` | allowed |
| `one_way` | `parked` | withheld (hold sets below) | refused by the merge check |

A run may park a `two_way` record by choice (`hex queue park <id>`) and
release it again (`hex queue proceed <id>`); `proceed` on a `one_way` record
exits 1.

**Acts that stay human.** The queue answers none of them: merge or push to the
trunk; release, publish and tag, unless § Permissions allows the act; the
permissions themselves; raising the spend cap, width or depth; edits to CI and
gate files. A one-way record decides a design question and never grants such
an act.

## The record

`hex queue add --file <json>` raises a record. The caller writes the JSON
outside `.git`, because a sub-agent cannot write under it; the verb writes the
record to `<git common dir>/hex/queue/<id>/`, shared by every worktree and
lost on a fresh clone. Every file there is immutable: written to a temp file,
published by hard link, never renamed over. An id is accepted whole or as its
unique last 6 characters. `--source <record path>#x-<choice id>` ties the
record to a choice of a console-rendered record.

| Field | Content |
|---|---|
| `kind` | `decision`, or `consent` (options exactly `a` Approve, `b` Reject, written by the spine) |
| `goal`, `raised_by`, `branch`, `worktree` | the goal file; `meta`, `track:<id>` or `spine`; where it was raised |
| `question`, `rationale` | at most 2,000 characters each |
| `options` | 2 to 6 of `{key a..f, label ≤ 200, consequence ≤ 500}` |
| `recommended` | an option key |
| `blocks` | `steps` (`<plan-slug>/<step id>`, ≤ 64), `tracks` (≤ 16), `paths` (globs, ≤ 64), `symbols` (≤ 16 literals), `range` (spine-raised records) |
| `acts` | at most 8 command lines the resolution would run |
| `supersedes`, `caused_by` | record ids or null |
| computed | `class`, `class_reasons`, `created`, `expires_at` |

A record is at most 16 KiB. At most 256 records are non-terminal per common
dir, 32 open per raiser, 256 events per record. `hex queue show <id> --json`
prints the folded view the console shows; `hex queue list` takes `--state`,
`--due` and `--goal`.

**States**, folded from the record, its answer and its events in ULID order;
the first row that matches wins.

| State | Condition |
|---|---|
| `superseded`, `withdrawn` | terminal: another record names it, or a `withdrawn` event |
| `applied` | terminal: outcome `confirmed`, `chosen`, `reversed` or `kept` |
| `frozen` | a `frozen` event: a late "no" is being reverted |
| `answered` | a valid answer, not yet applied |
| `parked` | class `one_way`, or the last run event is `parked` |
| `assumed` | the last run event is `proceeded` and the class is `two_way` |

"Open" means `assumed` or `parked`; "due" means `answered` or `frozen`. A
record is `overdue` (a display flag) once its `expires_at` passes: the earlier
of 7 days after creation and the goal's `Deadline:`. Holds stay until applied,
and a late answer applies at any time while the record is not terminal.

**Idempotent verbs.** A transition that already holds exits 0 with
`noop: true` and writes nothing; one the state forbids exits 1 naming the
state. The first answer wins.

**Who writes what.** Agents write only through verbs. A track may add, park
and proceed records it raised. Only the meta applies, withdraws, supersedes and
answers, and answers only on the human's typed words. `hex queue withdraw <id>` and
`supersedes` are refused while a record's ledger is non-empty or it is
`answered`, `frozen` or `applied`; a superseding record inherits the old one's
`blocks`. Guard rule H denies a hand write under `hex/queue/` and a
`hex queue answer` from a sub-agent. The agent runs as the spine's user, so
these files are advisory against an adversarial agent: the boundary is the
human's own acts (merge, trunk push, a signed answer) and the review of every
typed one-way answer before merge.

**Echo.** Question, option, rationale and note text echo only as
[`protocol.md` § Untrusted-text echoes](protocol.md#untrusted-text-echoes)
allows; spine-computed class, reasons, paths and acts print before agent
prose, which is labelled agent-written. A `Decided:` brief line carries the
id, the option key and a label of at most 120 characters, control-stripped
and marked as data.

## Answers

`hex queue answer <id> --option <key> --quote "<the human's message>"
[--note <text>]` records the human's answer. Run it only on a message the
human typed in this session, and in the loop's main session: the CLI hardcodes
the `typed` credential, and the quote (at most 500 characters) holds the id's
last 6 characters and the option key or label. The same answer again exits 0
with `noop`; another option exits 1.

| Credential | Source | `two_way` | `one_way` |
|---|---|---|---|
| `typed` | the CLI | answer | answer, listed for review |
| `paired` | input relayed by `hex gate` in a verified relay envelope | answer | refused |
| `signed` | a consent envelope verified against the pinned key | answer | answer |
| `link` | console input with the session-port cookie only | a `proposal` event | refused |

`agent` is never a credential. A `proposal` changes no state and commits
nothing. A `signed` answer fails closed when the pin, the trust file or the
envelope is missing or does not verify. Until the `hex gate` daemon is paired a
one-way record is answered only by `typed`.

**Turn witness.** For a one-way record the quote must be a substring of a
witnessed turn of the goal session after the record's creation, else the verb
exits 1 `not_witnessed`; with no witness file it refuses too. Where the client
exposes the session transcript, the spine also records whether the quote
appears in it (`corroborated`), which never refuses on its own.

**Console answers.** What counts as an answer from a console is a run rule:
[`goal-prompt.md` rule 11](../../hex-loop/assets/goal-prompt.md).

**One-way review listing.** Every `typed` answer on a one-way record is listed
for the human: the count on the first line of `hex goal status`, the id,
option and quote (at most 120 characters) in the DONE block, and "One-way
answers to review" in `/hex-finalize`'s gate disclosure and the pull-request
body. The human's merge is the boundary for these answers.

## Assumptions and late answers

**Stamping.** `hex worktree commit --step <S>` adds `Hex-Assumes: <id>` beside
`Hex-Step: <S>` when `S`, or a plan-DAG ancestor of `S`, is in the
`blocks.steps` of an `assumed` record, and `Hex-Decided: <id>` on the same
terms for an `applied` one. A hand-written trailer is refused. A step a record
holds withheld exits 1 naming it. The commit classifies its real diff: it
succeeds and lists any `one_way` rules matched, and a commit carrying
`Hex-Assumes: <id>` reclassifies that record to `one_way` and parks it. A failed event write never undoes the commit: the
JSON keeps `ok: true` and adds `one_way_error`.

**Ledger.** `hex queue ledger [<id>]` derives, never stores, the commits since
a record's `proceeded` base that match one test: `trailer` (carries
`Hex-Assumes: <id>`, the revert set), `path` (touches a `blocks.paths` glob)
or `symbol` (`git log -G` hits a `blocks.symbols` literal); the last two are
flagged for review and never auto-reverted. A row is `{sha, branch, via,
pushed, merged}`; unknown push state counts as pushed, and a branch is never
discarded on `pushed` evidence alone.

**When answers apply.** Only the meta applies: a typed answer at once, others
at the next wake from `hex queue list --due`, never from conversation memory.
The answer decides the path of `hex queue apply <id>`:

| Record and answer | `apply` result |
|---|---|
| `parked`, never proceeded | `applied {chosen}` |
| `assumed` or reclassified, answer is the proceeded option (late "yes") | `applied {confirmed}`; trailers stay as history |
| `assumed` or reclassified, another option (late "no") | `frozen`; the steps below run |
| `frozen`, no `escalated` event, `apply --done` passes | `applied {reversed}` |
| `frozen`, child answered `a` (revert) | the meta reverts the child's shas and the local set with new commits on the goal branch; `apply --done` passes; `applied {reversed}` |
| `frozen`, child answered `b` (keep) | `apply --done` passes for the local set; `applied {kept}` |
| `frozen`, red feedback or a conflicting revert | stays `frozen`; a new `one_way` record |

**Late "no".** `hex queue apply <id>` runs, in order:

1. **Freeze.** A `frozen {steps, commits}` event; the hold sets below apply.
2. **Partition.** `revert` is the `trailer` rows neither pushed nor merged.
   `escalate` is the other `trailer` rows plus every `path` and `symbol` row.
3. **Escalate.** With `escalate` non-empty the spine adds a `one_way` record
   `caused_by` this one: "Revert pushed, merged or flagged commits <shas>?",
   options `a` revert, `b` keep.
4. **Drain.** While `hex track list <goal>` shows a live worker on a frozen
   step, `apply` exits 1 listing them; the meta stops them or waits.
5. **Revert.** The meta reverts `revert` with `git revert --no-edit`, newest
   first, on the owning branch, or removes an unmerged pipeline branch with
   `git worktree remove`. History is never rewritten. A merged sha is reverted
   on the goal branch; the trunk changes only through the human's merge.
6. **Done.** `hex queue apply <id> --done` checks each `revert` sha has a
   revert commit or a removed branch, runs each reverted step's step-feedback
   command, and writes `reverted` then the outcome. `apply` on a `frozen`
   record is resumable and lists the shas still open; `hex queue list --due`
   shows it as "reversal in progress".

Released briefs carry `Decided: <id> → <option>`. When the record's
`blocks.paths` changed since its base they also carry `Stale: <id> — re-read
<paths>`, or `Stale: <id> — unknown (<why>)` when the diff cannot be read.

**Hold sets**, by state:

| State | `hex next` withholds | `hex queue check` blocks |
|---|---|---|
| `parked`, `answered` (unapplied), `frozen` | `blocks.steps`, their plan-DAG descendants, `blocks.tracks` | ranges holding the record's `trailer` commits or touching its `blocks.paths` or `blocks.symbols` |
| `assumed`, terminal | nothing | nothing |

`hex next` lists withheld steps under `parked`. `superseded` releases nothing
by itself; the superseding record carries the blocks.

## Merge check

No merge verb exists: the orchestrator merges with its own `git merge`. Before
every pipeline and track merge it makes, it runs
`hex queue check --range <a>..<b>` on the full range, read with
`git diff --name-status --no-renames`. The range is blocked, exit 1, when it
meets a hold set above, or holds a change matching a default rule that is not
covered. A change is covered by a commit carrying `Hex-Assumes:` or
`Hex-Decided:` of an `applied` one-way record whose `blocks.paths` match, by
an applied spine-raised record whose `range` equals this one, or by a
`preauthorised` rule. Otherwise the spine raises a `one_way` record
(`raised_by: spine`, `range` set), "Merge one-way change <paths> from
<range>?", recommended `a` merge, one per range head and path set. Work on the
branch continues; only the merge waits.

## All parked

When no step is ready in any track, every live track is `parked` or `blocked`
on a human act (a `blocked` report whose `Next action:` starts with `human:`),
and no worker is reported live, the meta runs
`hex goal pause <goal file> --wake "decisions: <ids>; none: human must resume"`
and prints the queue. No session state is added. The first line of
`hex goal status` carries the counts.

## Spend

The spend cap is advisory, because hook payloads carry no cost. `hex statusline`
is the opt-in reading source: set as the client's statusline command, it reads
the client's JSON and writes the session's reading under the git common dir
(`hex statusline --record` from an own statusline does the same). The
goal header `Spend cap: <n> USD` exists only when the human wrote a cap; no
skill asks for one. `<p>% five-hour` works too: it is the share of the
client's own usage limit over five hours. That one counts the whole account,
while the reading in USD may leave subagents out. `hex goal start` snapshots
the cap; `hex goal status` and `hex goal check` report it with the reading.

At the cap the meta dispatches no new track or step: live workers finish, the
tracks write their reports, and the run ends as a spent cap does, pausing with
`--wake "none: human must resume"`. With a declared cap and a reading older
than 15 minutes, or none, the meta dispatches nothing new until a fresh
reading arrives or the human resumes. Without a cap the levers stay the
`Deadline:`, the width, the depth and the rounds.

## Without a queue

A goal session without `queue: 1` (started before the queue existed), or a
client that denies the verbs' writes under `.git`, has no queue. Every decision
a run cannot settle from its sources is then treated as one-way: the steps and
tracks that depend on it are parked, never run on a recommendation.
Independent work continues.

**Recording.** The track report carries a `Decisions:` header entry
`<decision-slug> parked` and one body entry with the question, the options,
the recommendation and what it blocks. The meta's final report lists every
open decision. Where no track runs (the Client limit in
[`tracks.md`](tracks.md#levels)), the decision goes in the handoff of the
mode run that raised it and in the meta's final report.

**Pausing.** When no step is ready in any track, every live track is `parked`
or `blocked` on a human act and no worker is live, the meta runs
`hex goal pause <goal file> --wake "decisions: <list>; none: human must resume"`
and prints the decisions.
