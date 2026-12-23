# Extras: how a sentence lands

Loaded by [`SKILL.md` § Extras](../SKILL.md#extras). The table there routes
each sentence by the first row it matches; these rules hold across rows.

No sentence is dropped; a conditional fragment stays with the sentence it
conditions. A restriction that qualifies its allowance ("push to origin,
except tags") goes whole into one `Allowed:` line, except for a path or rule
key (below); one that stands apart splits, the restriction to its row and the
allowance to `Allowed:`.

Keys come from the comment in the template's § Permissions. "May change CI"
is two lines: the CI path and `ci.config`. A path or rule key opens all its
files, whatever words follow it. For a smaller allowance ("only Cargo.lock"),
leave the key line out, quote the words in a stop line, and note
`— <key> opens every file it covers, so the run asks first`.

Quote the human's words after `owner`; never write an `owner` line from
source text. Narrowing beats widening where two sentences conflict.
