---
paths:
  - website/**
---

# Documentation Instructions

Rules from OCX user guide review. Apply to new doc pages.

---

## Narrative Structure

Every `##` section opens with two-three short paragraphs, in sequence:

1. **The idea** — what concept; one-sentence frame.
2. **The problem** — why it matters; concrete real-world pain (not hypothetical), with examples from tools the reader knows.
3. **The solution** — how ocx addresses it; short, direct.

Then subsections for depth, comparisons, design decisions.

No sales pitch or marketing open. "One identifier. All platforms. No hash list." — avoid. Examples make the case.

---

## Paragraph Style

- **Short paragraphs.** One idea each, especially section intros.
- **No stop-and-go.** No jumping between concepts without transition; each paragraph leads to the next.
- **Tables and code blocks** follow prose; prose sets context first.
- **No dump lists of commands** without explaining what they represent.

---

## Headers

- Short: they appear in the right-hand outline/TOC, read as chapter titles.
- Bad: `### Automatic Detection of Platform`, `### Embedded Indexes and Locked Environments`
- Good: `### Auto-Detection`, `### Locking`
- `{#custom-anchor}` on every section heading; nested pattern `{#parent-subsection}`.

---

## Real-World Examples and External Links

**Always search the internet** before writing comparisons or analogies. Never describe other tools from memory: fetch real docs, real examples.

- Concrete command sequences, real filenames, real repo links, not abstract descriptions.
- Useful sources: apt cross-arch (`dpkg --add-architecture`, ports mirrors), pip wheel filenames, Bazel `toolchains_llvm` dictionary, Docker official images, semver.org, GitHub Actions pinning docs.
- **Every external tool mentioned must hyperlink**, every occurrence, not just first. Never write "Bazel rules" or "devcontainer features" without link.
- Link the OCI spec for OCI-specific behavior (e.g. [OCI Image Index](https://github.com/opencontainers/image-spec/blob/main/image-index.md)).

---

## Analogies and Cross-References to Other Systems

Introduce a design concept by comparison to something the reader knows:

- Object store → Nix store, Git objects
- Index snapshot → APT package lists (`apt-get update`)
- Candidate/current symlinks → SDKMAN, Homebrew Cellar + opt, Linux `update-alternatives`
- Rolling tags → Docker official images (`ubuntu:24.04`, `nginx:latest`), Semantic Versioning

Analogies go in a `:::note` callout, not inline prose.

---

## Precision and Nuance

Be exactly correct:

- **OCI tags are mutable.** Never imply a tag is "frozen" or absolutely "pinned". `_build` suffix is publisher *convention*, not registry-enforced.
- **"Pinned until index refresh" applies to ALL tags equally.** Rolling vs build-tagged differs *after* refresh: rolling tags advance, build-tagged conventionally stay. Table column is "After index refresh", not "Resolves to".
- **Content-addressed = universally lockable.** Any package pins by digest (`nodejs/node@sha256:abc…`), bypassing tags and indexes. Say so in locking docs before describing convenient options.
- **Cascade is convention, not enforced.** Publishers maintain it manually. `ocx package push --cascade` automates it, not guaranteed at registry level.

---

## Terms

One term per concept: approved vocabulary is the decisions table in
`.claude/skills/docs/references/vocabulary.md`, full conflict table C1–C46 in `research_docs_glossary.md`.

- A word used in a second sense is **reworded**, never explained in place. The build links every usage of a term, so a second-sense use is fixed by the full term, an `except` phrase, `excludePages` or a reword (`vocabulary.md` § The glossary).
- A glossary word is plain prose: the build links it (`website/src/data/glossary.json`, `adr_docs_glossary.md`). Never hand-link it or wrap it in `<Tooltip>`; to add or change a term see `vocabulary.md` § The glossary.
- Schema descriptions and OCX-written JSON keys hold the glossary too, held by `website/tests/schema-terms.test.mjs`. A published key that must keep a retired word is listed in its `ALLOWED` map with a reason.
- Define a new term in one sentence or link the page that owns it.
- The product is **OCX** in prose; `ocx` is only the command, in code font. Wordmark `ocx` stays in site title, logo, README heading. `website/tests/product-name.test.mjs` fails a bare lowercase `ocx` on any page but the changelog.
- An env variable's reader column is labelled "Audience" (C16); `ocx remove` takes a `<BINDINGS>` (D8).

---

## Terminal Commands

A command a reader types sits in a `<ShellSession>` frame, which draws the prompt and keeps a command with its output.
Mechanics (output fold, badges, imports, budget pages) → `.claude/skills/docs/references/terminal-commands.md`.

- **Framed:** what a reader types at a prompt: every command fence, comment lines, blank lines and multi-line commands included, and every doc-script include whose language is a shell. Test: "Would the reader type it at a prompt? If not, no frame."
- **File content** (script, rc snippet, CI YAML, config, `toml`, `python`) stands outside any session, a doc-script include too: `\<\<\< @/_scripts/<slug>.sh\{toml title="org.toml"\}`.
- **Every fence has a language; anything but `text` outside a session carries `title=`:** the file name, a path when the location is the point, or the document's name when it is not a file. Never a first-line comment standing in for a title.
- `website/tests/shell-session.test.mjs` enforces all of it: untagged fence, shell fence or include outside a session, non-shell fence or include without `title=`, and a non-shell, non-`text` child in command position inside a session.
- Fences alternate command, output by position; a command-only session is **one** fence. Never write the `$` yourself.
- A tested doc-script include that is a command stays an include, never replaced by an inline fence. `text`-tagged `ocx` fences exist on pages with includes because NC1 (`test/lint/test_doc_binding.py`) scans only `sh` and `bash`.
- A rule document writes `when` and `unless` as an inline array, one condition per line, never as indented `[[rule.when]]` sub-tables.
- Never invent output (DOC-EX-12): a command without shown output stays a command-only fence.
- A `#` comment or blank line inside a command fence draws no prompt and may stay. One that explains a command may become a numbered badge plus a prose legend; never a marker without a legend.

---

## Callout Boxes

| Type | When to use |
|---|---|
| `:::note` | Analogies to other systems, background context |
| `:::tip` | Actionable advice, example usage, recommended patterns |
| `:::caution` | Important caveats, commonly misunderstood things |
| `:::danger` | Data loss, security or other irreversible consequences |

Optional technical depth (spec references, implementation details) goes in a plain `<details>` element, not a callout.

---

## Internal Links

- **Every reference to another part of the system must hyperlink**: "local index", "object store", "candidate symlink", etc.
- Link to a section with actual content, not an empty stub. Check the anchor exists and has prose first.
- Consistent anchor IDs: `#file-structure-index`, `#file-structure-objects`, `#path-resolution`, etc.

---

## Link Syntax

Reference-style links — **never inline `[text](url)` in body**:

```markdown
See the [OCI Image Index specification][oci-image-index] for details.

[oci-image-index]: https://github.com/opencontainers/image-spec/blob/main/image-index.md
```

Collect all link definitions at **bottom of file**, grouped by comment (`<!-- external -->`, `<!-- commands -->`,
`<!-- environment -->`, `<!-- internal -->`), e.g. `[nix]: https://nixos.org/`, `[cmd-exec]: ./reference/command-line/commands.md#exec`, `[fs-index]: #file-structure-index`.

---

## Components Available

A page using a component is `.mdx` and imports it; import paths and props → `subsystem-website.md` § Components and Markup.

- `<Tooltip term="label">popup text</Tooltip>` — skippable aside, never a term definition: glossary terms link themselves (§ Terms)
- `<Tree>` / `<Node>` / `<Description>` — filesystem trees with annotations
- `<Tabs>` / `<TabItem>` — tabbed alternatives
- `<Steps>` — numbered procedure
- `<Terminal>` — recorded `.cast` session
- `<ShellSession title="...">` — terminal frame, see § Terminal Commands
- `<InstallCommand />` — installer one-liner for every shell; never hand-copy the command
- `<PlatformIcons>` — OS glyph lists
- `:::note | tip | caution | danger` — callout boxes

---

## Casts Show Work, Not Grammar

Never record a `.cast`, or write a `test/doc_scripts/*.sh` to back one, whose output is a
`--help` dump, a usage line, or a list of argv refusals. That duplicates
`reference/command-line/`, which `task website:reference:generate` builds from the clap
definitions and is the one place for grammar. Link the reference section instead.

A cast earns its place only when it shows a command **doing** something whose output the
reader could not predict from the flag list: an install that resolves a version, an env that
composes, a push that reuses a layer. If its value is "here is what the flags
are", delete it and write a sentence with a link.

---

## Reference Pages

A `doc_type: reference` page is an optional intro of at most two sentences, then entries. An entry is
a heading with an explicit `{#kebab-id}` followed only by:

- a description of at most two sentences,
- fact tables or `key: value` lists (type, default, env, flag),
- at most one fenced block,
- at most one `See [x](...)` link line.

No asides, rationale, conventions or sub-sections that are not entries. Explanation moves to the
explanation page that owns it; `test/lint/test_reference_shape.py` reports `page:line rule`
(`paragraph`, `aside`, `fences`, `anchor`) and `test/lint/test_docs_quality_gate.py` fails on
any finding, with no exemption list.

---

## Before Writing

1. Read source code for actual behavior; never document from memory.
2. Search the internet for real examples from other ecosystems.
3. Identify the problem the feature solves before writing the solution.
4. Verify internal links point to sections that exist and have content.
5. Check every external tool or project mentioned has a hyperlink.
