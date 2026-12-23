---
summary: Bundle-generic rule — re-anchor hex state from files, not conversation memory
keywords: hex,state,rule,compaction,memory,re-anchor,discuss,finalize,backup-ref,retro,friction
license: Apache-2.0
repository: https://github.com/michael-herwig/arcana
---

# Hex state lives in files, not in conversation memory

Hex state lives in files, not in conversation memory: before a turn that would edit code or config, run `ocx package exec ocx.sh/arcana/hex:0.7.3 -- hex status`; without `ocx`, read the discussions home from `.agents/memory/hex.md` › Pointers and list `refs/heads/backup/*-pre-finalize`.
A discussion at `State: active` that is git-untracked or locally modified forbids code and config edits; settle it through `/hex-discuss`, or set `State: parked` when it is abandoned. A committed, unmodified copy is another session's and inert.
An armed `backup/<branch>-pre-finalize` ref for the checked-out branch forbids committing onto, rewriting or merging that branch; re-enter `/hex-finalize`, or release it with the rename `finalize.md` gives.
In a hex project (`.agents/memory/hex.md` found searching upward), real friction with a skill, rule or project config (a retry, a corrected assumption, a workaround, a step far over its expected time, a misleading instruction) gets one entry:
`ocx package exec ocx.sh/arcana/hex:0.7.3 -- hex retro capture --kind slow|inconvenient|pitfall|defect --scope harness|project --artifact <skill, rule or agent name, or project> --what <friction> --tell <observable symptom>`
(optional `--severity low|medium|high`, `--proposed-change`, `--evidence`; no secrets or raw output). Do not edit the skill or rule for it, because `/hex-retro` proposes the edit from the inbox.
Outside a hex project that clause does not apply: write no entry and do not mention skipping one.
After compaction, re-anchor from these files.
