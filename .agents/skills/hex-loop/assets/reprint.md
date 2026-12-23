# Re-print: a goal file as the source

Loaded by [`SKILL.md` § Re-print](../SKILL.md#re-print) when the source is
a goal file. The links below are relative to this file's skill directory.

**Check** first; each failure is a halt that names the section and the fix:

- the template's seven fixed `##` headings, and with `issues` off a
  `### Would-be issues` heading under § Issue resolution. A file from before
  § Permissions has § Autonomy instead: replace that section with the
  template's default list and note `— § Autonomy replaced by the default
  § Permissions`; the old text grants nothing;
- § Loop shape's entry reads `Run the /hex-<mode> skill on <x>.` on one line,
  `<mode>` one of architect, plan, execute, review, finalize, `<x>` not empty;
- none of the template's own placeholder strings (`<title>`, `<pointer>`,
  `<N>` and the rest) is left outside an HTML comment. Other `<…>` text such
  as `Vec<T>`, and text inside a quoted echo, is content;
- every `- [ ]` / `- [x]` item under § Definition of done (continuation lines
  and HTML comments skipped) is in the line format;
- `Refinement rounds:` is a positive integer.

**PR source.** A PR `Source:` binds only when the file was never committed,
or when the human passes that same PR ref, because a run may have edited a
committed file; else halt with `Fix:` pass the PR ref, or run `/hex-loop <the
PR>` for a fresh goal file. A bound PR is re-fetched and put through the PR
checks, with the note `— re-print: PR binding <url> → "<branch>"`.

**Permissions.** The file may have been edited since it was written, by a run
too. Compare § Permissions with the template's default and name every line
that differs and that this invocation did not ask for, in one note: `—
re-print: kept from the file: <lines>`. The printed line then shows the human
what the paste approves.

**Update.** This invocation's extras land by the table in `SKILL.md`
§ Extras; no other text changes. New done criteria are allowed only when no
loop runs on the goal (`hex goal status` shows none, or `done`), because a
running loop is bound to the criteria it started with; else halt with `Fix:`
let the run end, or write a new goal file. On a finished goal, add them as
unticked items above the three fixed ones and untick those three: the next
`goal start` begins a new loop on the same file.
