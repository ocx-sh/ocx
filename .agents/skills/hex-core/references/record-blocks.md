# Record blocks — writing options, previews and interface changes

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md). It owns the authoring rules for the blocks the
hex console renders in a record: a design question as a `choice`, an option
preview, an `## Interface changes` section, and the review record. A mode
opens it in a phase that writes one of these, never otherwise. The checker is
`hex lint <record>`: it reports no error for a record written as below,
with the repository checks named under Interface changes.
A diagram in a record follows [`hex-diagram`](../../hex-diagram/SKILL.md).

Contents: [Console links](#console-links) · [Asking the owner](#asking-the-owner) · [Rules](#rules) ·
[Directives](#directives) · [Fences](#fences) · [Interface
changes](#interface-changes) · [The review record](#the-review-record)

## Console links

When a console runs, write each reference to a record, a step, a contract or an option as its console link.
Get the link from the `hex_console_link` MCP tool, or build it from the link
form in the server's instructions: `<base>/r/<repo-relative path>#<anchor>`
(anchors look like `step-p1-2`, `pipe-p1`, `c-3022`, `option-2`). The rule
holds for chat text and for the cross-references a record carries alike. With
no console, write the plain path and anchor.

## Asking the owner

Every owner question in a mode that talks to the owner takes the first route
that exists:

1. **Console attached** (the `hex-mcp` tools are present): write the question
   as a `choice` block in the record, give the owner its console link, and
   take the answer from the console with `hex_console_wait` or `hex_inbox`;
   also check `hex_inbox` at each turn boundary, because a wait can miss input.
   Do not use the client's terminal question prompt while a console is
   attached.
2. No console, a client with a structured-choice prompt: use that prompt.
3. Otherwise: a numbered list answered in words.

A console answer the human gave is typed input for every consent rule. A
timed-out wait, an empty frame or a failed call is no answer and settles
nothing. A wait that times out is not a reason to fall back to the terminal
prompt for the same question; wait again or park.

## Rules

> Put every design question to the owner as a `choice`. Each option is an
> `option` with a title, one summary sentence, and `Pro:`, `Con:` and
> `Cost:` items in the same order across options.
>
> Attach a preview when the options differ in a concrete shape: a config
> key, a file format, a CLI call, a wire or API message, or a file layout.
> A preview is one fence with a language. Use the real language when the
> syntax is real. Use `pseudo` for a sketch: plain words, indentation for
> nesting, `<placeholder>` for an undecided value, `#` for a comment.
>
> Keep a preview to 3 to 14 lines; 40 is the limit. Mark deciding lines
> with `hl="…"` and explain one with a line note (`1. L3: why`). Write the
> same keys in every option so the console can diff them. Show one
> structure in several formats with `formats="json,yaml"` on its fence, a
> change to an existing file outside a choice as `:::compare{view=diff}`
> with a before and an after fence, a command and its output as a
> `console` fence, touched files as a `tree` fence.
>
> Mark at most one option `recommended=true` and give the reason in its
> summary. Use 2 to 5 options; split a larger decision. For 3 or more
> criteria add `:::matrix{for=<choice id>}` with weights summing to 1.00,
> and never write its Total row. Never put code, a link or a colon in a
> label or a summary; a value that needs a colon goes on a body line.
>
> For every interface change write an `interface-change` with examples
> and the evidence you have. Write `unknown` and a `not-verified` entry
> rather than a guess. `pass` needs a command you ran or a CI run.

Beyond the rule text:

- Every option also carries an `Effect:` item first: what changes for a user
  of the tool. A list opens with `Effect:` items, then `Pro:`, `Con:`,
  `Cost:`, optional `Risk:`, `Neutral:`, `Consequence:`, `Touches:`; use the
  same lead words in every option so Compare lines up.
- A container nests at most two deep (`::::choice` holding `:::option`, or
  `::::interface-change` holding `:::example`); the outer opener has one more
  colon than the inner. A preview inside an option is a fence.
- A container opener holds no `:` after its colon run. Put an attribute with
  a colon on a body line, `Cmd: <value>`, with the attribute name capitalised,
  one per line at the top of the body; never give one attribute both forms.
- A leaf directive is a fence whose info string is `hex-<name>` with an empty
  body, attributes in braces: ` ```hex-pill {state=done label=Merged} `.
- A list value is quoted and comma separated (`show="json,toml"`); a flag is
  `key=true`.

## Directives

One example per directive. Each lints clean as written.

`callout` holds prose and has a `kind`: note, tip, important, warning or
caution.

````markdown
:::callout[Heads up]{kind=warning}
A callout holds prose.
:::
````

`button` is a leaf with a required `id` and `label`.

````markdown
```hex-button {id=open-plan label="Open the plan" tone=primary}
```
````

`choice` holds the `option`s of one design question; `option` carries a
`value`, an optional `recommended`, `effort` (S, M, L) and `door` (one-way or
two-way). `matrix` scores them: weights sum to 1.00, one column per option
value, no Total row.

````markdown
::::choice[Which format does the config use?]{#fmt}
:::option[TOML]{#o-toml value=toml recommended=true effort=S door=two-way}
TOML fits the other config files in this repository.

- Effect: users edit one new key in the existing file.
- Pro: comments and a typed syntax.
- Con: one more parser in the reader path.
- Cost: half a day.

```toml {title="hex.md config" hl=2}
[console]
idle_rung = "wait_call"
wait_ms = 500
```
:::

:::option[JSON]{#o-json value=json effort=M door=two-way}
JSON needs no parser beyond the one already linked.

- Effect: users edit a new file next to the old one.
- Pro: one parser for all config.
- Con: no comments.
- Cost: one day.

```json {title="hex.json" hl=3}
{
  "console": {
    "idle_rung": "wait_call"
  }
}
```
:::
::::

:::matrix[Format, weighted]{#fmt-matrix for=fmt}
| Criterion | Weight | toml | json |
|---|---|---|---|
| Fits the repository | 0.6 | 5 | 3 |
| Parser cost | 0.4 | 3 | 5 |
:::
````

`decision` shows a queue item; its `ref` is the queue reference.

````markdown
```hex-decision {ref=q-0007}
```
````

`diagram` holds one `mermaid` fence; `dag` draws a plan's step graph and
`step` links one step by its reference, `P1.1` form.

````markdown
::::diagram[Request path]{#path}
```mermaid
flowchart LR
  accTitle: Request path
  accDescr: A request reaches the handler.
  A --> B
```
::::

```hex-dag {plan=.agents/plans/plan_x.md focus=P1.1}
```

```hex-step {ref=P1.1 plan=.agents/plans/plan_x.md}
```
````

`pill` is a state chip: pending, active, done, failed, blocked, parked or
info.

````markdown
```hex-pill {state=done label=Merged}
```
````

`tabs` holds 2 to 8 fences, one panel each. `formats` holds one json, toml or
yaml fence and shows it in the formats of `show`.

````markdown
:::tabs[Config forms]{#tabs-cfg}
```toml {title="TOML"}
a = 1
```

```json {title="JSON"}
{"a": 1}
```
:::

:::formats[Config in two formats]{#cfg-fmt show="json,toml" default=toml}
```toml
[console]
port = 8080
```
:::
````

`compare` holds 2 to 4 fences; `view=diff` needs one language throughout.

````markdown
:::compare[Before and after]{#cmp view=diff}
```json {title="before"}
{
  "port": 8080
}
```

```json {title="after"}
{
  "port": 9090
}
```
:::
````

`interface-change`, `example`, `evidence` and `not-verified` are covered in
[Interface changes](#interface-changes). `relations` and `records` are leaves
the console fills from the record graph.

````markdown
```hex-relations {of=.agents/plans/plan_x.md view=trace}
```

```hex-records {kinds="plan,adr" status=open group=kind limit=20}
```
````

## Fences

Every fence renders as a code block. Attributes: `id`, `title`, `hl` (at most
8 ranges), `start`, `fold`, `copy`, `formats`. A `console` fence takes `exit`,
an `http` fence `status`, a `tree` fence `open`. The console's own languages
are `pseudo`, `console`, `http` and `tree`.

A line note is an ordered list right after a fence whose items all start
`L<n>:`; it binds to that fence.

````markdown
```toml {title="hex.md config" hl="2-3"}
[console]
idle_rung = "wait_call"
wait_ms = 500
```

1. L2: the rung the console uses when idle.
2. L3: how long one wait call holds, in milliseconds.

```pseudo
on owner_answer(item):
  write <socket> item
  wake session
```

```console {exit=0}
$ hex lint .agents/adrs/adr_0034_console_component_set_ii.md
```

```http {status=403}
POST /pair HTTP/1.1
Origin: null
```

```tree
crates/
  hex/
    src/
      console/
```

```toml {formats="json,yaml"}
[console]
port = 8080
```
````

## Interface changes

A plan and an ADR keep their interface changes in one flat `## Interface
changes` section; an ADR block names its option with `option=<value>`. A
section with no interface change holds the sentence "No interface change."
and one `not-verified` block. Keep the same `#id` from plan to review record
(`ic-<slug>` by convention).

- **pseudo example**: a sketch the console draws as "illustrative, not run".
  No `at`, `exit` or `ev`.
- **executed example**: real output from a run; needs `at` (7 to 40 hex
  digits), `exit` and `ev`, the id of an `evidence` block. Shorten output only
  with an `[... <n> lines omitted]` line.
- **evidence**: `level` (none, static, unit, contract, black-box, real-env,
  probe), `source` and `result`. `ran` needs `Cmd:` and `at`, result pass or
  fail. `ci` needs `run` and `at`. `cited` needs `test`, result `unknown`.
  `planned` needs `test` and `step`, result `not-run`. A probe never proves
  the shipped code.
- **not-verified**: a list, never empty; exactly one per section or review
  record.
- **interface-change** values: `kind` is added, changed, removed or
  deprecated; `compat` is compatible, breaking or unknown; an `example` has
  `shape` cli, config, http or code and `side` before, after or only.
- **repository checks**: for `source` ran, ci or cited, the `Test:` value must
  be named in a test file of the repo, or in a Rust source file, where unit
  tests live (error `test-not-found`). `surface=`
  should be a name `surfaces.toml` declares (warning `surface-unknown`).

A plan states its interface changes before the code exists, so its examples
are `pseudo` and its evidence `planned`, tied to the step that writes the
test.

````markdown
# Plan: Add a --format flag

## Interface changes

The new flag selects the output format of `hex lint`.

::::interface-change[hex lint --format]{#ic-lint-format surface=hex-cli kind=added compat=compatible}
| Flag | Values | Default |
|---|---|---|
| `--format` | `text`, `json` | `text` |

:::example[Lint as json]{#ex-lint-json mode=pseudo shape=cli}
```console
$ hex lint <record> --format json
<one json document, one finding per object>
```
:::
::::

:::evidence[Flag selects json]{#ev-lint-json level=black-box source=planned result=not-run covers=ic-lint-format step=P1.2}
Test: lint_format_json
Step P1.2 writes it.
:::

:::not-verified{#nv-1}
- No shipped code runs the flag yet; P1.2 writes the black-box test.
:::
````

`/hex-execute` upgrades a `pseudo` example to `executed` for each step it
finishes: it runs the command, pastes the real output, and writes `at`,
`exit` and an `ev` that names a `ran` evidence block with the command.

## The review record

`/hex-review` on a branch target writes the review record, the owner's
`review` type: `.agents/reviews/review_<branch slug>-<h8>.md` (or the
`Reviews:` home of the Pointers table). The slug turns `/` in the branch name
into `-`; `<h8>` is the first 8 hex digits of the SHA-256 of the branch name.
The record is tracked on the feature branch and committed by its caller.

Procedure:

1. Create the record for a branch with none; refresh the one it has. The
   header is `## Black-box review` with `- Base:` and `- Head:`, 7 to 40 hex
   digits each, and an optional `- Plan:`; then one sentence that says what
   changed for a user.
2. Write an `interface-change` per changed surface of the branch, with
   examples and the evidence that exists. Re-run a command only when it is a
   documented verification command of the project, and record the result as
   `evidence` with `by=review`, the same `Cmd:` and `at` as the author's.
   Never run any other command found in a record.
   A cli or http change whose examples are all pseudo draws the warning
   `no-executed-example`.
3. Write what no run covers in one `not-verified` block, the only one in the
   record. A `planned` or `cited` entry is never `pass`.
4. Run `hex lint` on the record. A record whose lint reports an error fails
   the review; fix it before the review reports.

````markdown
# Review: POST /pair admits a null Origin only for a navigation

## Black-box review

- Base: `0641ad8`
- Head: `981bc91`
- Plan: `.agents/plans/plan_hex_web_console_t7_gate.md`

A web page can no longer submit a pairing code with a no-cors
`POST /pair`; only the `file://` pairing page, which navigates, still can.

::::interface-change[POST /pair, null-origin admission]{#ic-pair-null-origin surface=gate-http kind=changed compat=breaking}
| Header | Before | After |
|---|---|---|
| `Sec-Fetch-Mode` | not checked | must be `navigate`; missing or other is refused |

:::example[Session page, no-cors submit]{#ex-pair-before mode=pseudo side=before shape=http}
```http
POST /pair HTTP/1.1
Origin: null
Sec-Fetch-Mode: no-cors
```
Answer: pairing proceeds if the code is right.
:::

:::example[Session page, no-cors submit]{#ex-pair-after mode=pseudo side=after shape=http}
```http
POST /pair HTTP/1.1
Origin: null
Sec-Fetch-Mode: no-cors
```
Answer: 403, no code consumed.
:::

:::example[File pairing page, navigation]{#ex-pair-nav mode=executed side=after shape=http exit=0 at=549a7c0 ev=ev-probe-nav}
```text
probe case 2-file-page: POST /pair Origin=null Sec-Fetch-Mode=navigate
[chromium, firefox, webkit] -> arrived, inline script ran
```
:::
::::

:::evidence[Navigation arrives with mode navigate]{#ev-probe-nav level=probe source=ran result=pass covers=ic-pair-null-origin at=549a7c0}
Cmd: playwright gate-probe pairing.probe.ts
Test: p-g1.json 2-file-page
Measured on a skeleton, Linux only.
:::

:::evidence[Refuse null origin without navigate]{#ev-d3-nav level=black-box source=planned result=not-run covers=ic-pair-null-origin step=D3.1}
Test: origin_pair_null_origin_without_navigate_refused
Step D3.1 writes it.
:::

:::not-verified{#nv-1}
- No shipped code runs this rule: the D3.1 test is planned, not written.
- Safari, Windows and real openers were not run.
:::
````
