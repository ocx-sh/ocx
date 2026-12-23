# Review: [What the branch changes for a user, as a short sentence]

<!--
Review record of a branch. Location: this project's `Reviews:` Pointers
home, else `.agents/reviews/review_<branch slug>-<h8>.md`; `/` in the
branch name becomes `-`, `<h8>` is the first 8 hex digits of the SHA-256
of the branch name. Owner: /hex-review for a branch target. Tracked on the
feature branch; /hex-finalize projects its sentence, a count line and its
not-verified list into the pull-request body.

The record is stale only when a commit after Head touches a path other
than this file. Authoring rules, directive attributes and examples:
hex-core references/record-blocks.md. `hex lint` checks the record; a
record whose lint reports an error fails the review.

Replace the two zero commits below with the real Base and Head: 7 to 40 hex
digits each, verified with `git rev-parse --verify`. `- Plan:` is
optional; add it when the evidence blocks name steps of a plan.
-->

## Black-box review

- Base: `0000000`
- Head: `0000000`

[One or two sentences: what a user of the branch sees change, and what
stays the same.]

<!--
One `interface-change` per changed surface, each with its examples and the
evidence you have. Keep the same `#id` the plan used (`ic-<slug>`). Write a
`ran` result only for a command you ran, a `ci` result only for a CI run
you read; `cited` and `planned` evidence is never `pass`. A command from
the project's documented verification commands that you re-ran is a block
with `by=review` and the same `Cmd:` and `at` as the author's.

::::interface-change[hex lint --format]{#ic-lint-format surface=hex-cli kind=added compat=compatible}
| Flag | Values | Default |
|---|---|---|
| `--format` | `text`, `json` | `text` |

:::example[Lint as json]{#ex-lint-json mode=executed shape=cli exit=0 at=981bc91 ev=ev-lint-json}
```console
$ hex lint record.md --format json
{"total": 0, "findings": []}
```
:::
::::

:::evidence[Flag selects json]{#ev-lint-json level=black-box source=ran result=pass covers=ic-lint-format at=981bc91}
Cmd: hex lint record.md --format json
Test: lint_format_json
:::
-->

:::not-verified{#nv-1}
- [What no run covers: a platform, a version, a path no test reaches. Write "No interface change to verify." when there is none.]
:::
