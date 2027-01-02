---
title: "Rule document"
---
<!-- doc_type: reference -->

A rule document is the TOML content of a `patch.v2` rule set. Each `[[rule]]` names companion packages and the conditions under which they apply, and its `when` and `unless` are lists of conditions that take the same fields.

## `api` {#rule-document-api}

The matcher-interface generation the document needs; this release supports `1`.

`ocx patch push` sets the lowest generation that covers what the document uses.

- Type: `integer`

## `rule` {#rule-document-rule}

The rules, in order. At least 1 and at most 256.

- Type: `array`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.mode` {#rule-document-rule-mode}

What a matched rule demands of its companions. Defaults to `required`.

- Type: `string`
- Values:
  - `optional`: A companion that cannot be applied is skipped.
  - `required`: A companion that cannot be applied fails the command.
  - `strict`: A rule that cannot be evaluated fails the command.
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.name` {#rule-document-rule-name}

The rule's name, unique within the document and shown in reasons and by `ocx patch why`.

- Type: `string`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.packages` {#rule-document-rule-packages}

The companion packages the rule applies when it matches, as literal OCI references. 1 to 64 entries.

- Type: `array`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.unless` {#rule-document-rule-unless}

Conditions of which any one removes the package. At most 32, with the same fields as `when`.

- Type: `array`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when` {#rule-document-rule-when}

Conditions that must all hold. Required, 1 to 32 entries; `ocx patch push` refuses a rule without `when`.

- Type: `array`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when.match` {#rule-document-rule-when-match}

How the field is compared with `values`.

- Type: `string`
- Values:
  - `literal`: The field equals one of the values byte for byte.
  - `glob`: The field matches one of the glob patterns.
  - `version`: The field, read as an OCX version, is admitted by one of the version lines or ranges.
  - `present`: The field exists, whatever its value.
  - `always`: Holds for every package.
  - `script`: A Starlark `match(ctx)` function decides.
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when.on` {#rule-document-rule-when-on}

The field the condition reads: `package:identifier`, `package:digest`, `annotation:<key>` or `fact:<name>`.

Required for every kind except `always` and `script`.

- Type: `string`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when.script` {#rule-document-rule-when-script}

The file name of the script beside the authored document, which `ocx patch push` inlines.

A plain file name: no separator, no `:`, no `..`, not a symlink. The published form keeps it as a display name.

- Type: `string`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when.script_source` {#rule-document-rule-when-script-source}

The script text, as the published form stores it.

`ocx patch push` inlines the script file's bytes unchanged, so line endings are published as authored and are not normalised.

- Type: `string`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## `rule.when.values` {#rule-document-rule-when-values}

The values to compare with; a list means any of. At most 256 entries of at most 512 bytes each.

Required for `literal`, `glob` and `version`; forbidden for `present`, `always` and `script`.

On `package:digest` only `literal` is allowed, with `sha256`, `sha384` or `sha512` and the full-length
lowercase hex: `sha256:` plus 64 digits, `sha384:` plus 96, `sha512:` plus 128. In a `glob`, `?`
matches one character and `[set]` matches one character of the set.

- Type: `string or array`
- See: [Patch packages for your infrastructure](../guides/patch-packages.mdx)

## Version matcher {#rule-document-version-matcher}

An entry of `values` under `match = "version"`, and the `ocx` key of `requires`, is a version line or a range.

```text
entry      = line | range
line       = version
range      = comparator *( 1*SP comparator )
comparator = op version
op         = ">=" | ">" | "<=" | "<"
version    = [variant-]major[.minor[.patch[-prerelease][_build]]]
```

- A list of entries means any of. A space inside a range means all of.
- No other operator exists: `~`, `^`, `!=`, `||`, `,`, `*` and `=` are refused.
- A bound denotes its whole line, so `>=17` admits `17.0.0-rc1` and `<17` excludes every `17.x`.
- A candidate with a missing minor or patch reads it as `0`.
- The candidate variant must equal the entry variant, and every comparator of one range states the same variant.
- Prerelease and build ids compare part by part between dots. Two numbers compare as numbers, a number sorts before text, and digits inside text compare as numbers, so `rc2` sorts before `rc10`.
- Entries are not trimmed. A refused entry is cannot-evaluate with the reason `invalid_value`.

The test vectors every implementation must reproduce:

| Entry | Candidate | Result | Note |
| --- | --- | --- | --- |
| `17` | `17.0.9-rc1` | yes | line covers prereleases (owner decision) |
| `17` | `17` | yes |  |
| `17.0` | `17.1.0` | no |  |
| `17.0` | `17` | yes | candidate padded to `17.0.0` |
| `17.0.9` | `17.0.9_9` | yes |  |
| `17.0.9_9` | `17.0.9_10` | no | point |
| `17.0.9-rc1` | `17.0.9-rc1_5` | yes |  |
| `>=17` | `17.0.0-rc1` | yes |  |
| `>=17` | `16.0.2` | no |  |
| `<17` | `17.0.0-rc1` | no | the `<17` boundary |
| `<17` | `16.99.99_5` | yes |  |
| `>17` | `17.9.9` | no |  |
| `>17` | `18.0.0-rc1` | yes |  |
| `<=17` | `17.9.9_9` | yes |  |
| `>=17.0.9` | `17.0.9-rc1` | yes | compared on (17,0,9) only |
| `>=17.0.9-rc2` | `17.0.9-rc10` | yes | digits inside text compare as a number |
| `>=17.0.9-rc2` | `17.0.9-rc1` | no |  |
| `<17.0.9_9` | `17.0.9` | yes | bare release before builds |
| `<17.0.9_9` | `17.0.9_10` | no |  |
| `>=21 <25` | `24.0.1` | yes | AND |
| `>=21 <25` | `25.0.0-rc1` | no |  |
| `["17", ">=21 <25"]` | `21.0.1` | yes | list OR |
| `17` | `debug-17.0.1` | no | variant differs |
| `debug-17` | `debug-17.0.1` | yes |  |
| `17` | `8u412-b08` | no | unparseable → ordinary no |
| `17` | *(annotation absent)* | no | ordinary no |
| `>>17` | any | cannot-evaluate (`invalid_value`) | refused at publish |
| `!=17.0.1` | any | cannot-evaluate (`invalid_value`) | not in `api = 1` |
| `>=17.0.1` | `17` | no | candidate padded to `17.0.0` |
| `<17.0.1` | `17` | yes |  |
| `17.0.9-rc1` | `17.0.9` | no | line states the prerelease |
| `17.0.9_9` | `17.0.9-rc1_9` | no | a stated build also states "no prerelease" |
| `<=17.0.9-rc2` | `17.0.9-rc2_5` | yes | compared on (17,0,9,rc2) |
| `<=17.0.9-rc2` | `17.0.9-rc3` | no |  |
| `>17.0.9-rc2` | `17.0.9-rc2_5` | no | equal on stated components |
| `debug-17` | `debug-17.0.1_3` | yes | variant and build |
| `>=debug-17` | `debug-17.0.1` | yes |  |
| `<18` | `debug-17.0.1` | no | variant differs |
| `>=debug-17 <18` | any | cannot-evaluate (`invalid_value`) | mixed variants in one range, refused at publish |
| `" 17"` | `17` | cannot-evaluate (`invalid_value`) | no trimming, refused at publish |
| `17` | `17.0.0-alpha.1` | yes | a prerelease may have dotted parts |
| `>=17.0.9-rc.2` | `17.0.9-rc.10` | yes | dotted parts compare one by one |
| `>=17.0.9_9` | `17.0.9_9.1` | yes | equal start, so the longer build is newer |
| `>=17.0.9_1a` | `17.0.9_9` | no | a number is lower than text |
| `17.0.9_9` | `17.0.9+9` | yes | `+` reads as the build separator |
| `17` | `17.99999999999999999999` | no | a component beyond `u64` is not a version |
| `>=0.6.6_20261112175442` | `0.6.6_20261112175443` | yes | a build's digit run is compared numerically at any length |
| `0.6.6_20261112175442` | `0.6.6_20261112175442` | yes | a timestamp build is a valid version |
| `>=0.7.0` (`requires.ocx`) | OCX `0.7.0-rc1` | yes | compared on (0,7,0): a prerelease of the line passes its gate |
| `>=0.7.0` (`requires.ocx`) | OCX `0.7.0-dev+20261204120000` | yes | a development build |
| `>=0.7.0` (`requires.ocx`) | OCX `0.6.9` | no |  |
| `>=0.7.0-rc2` (`requires.ocx`) | OCX `0.7.0-rc1` | no | a stated prerelease is compared |
| `>=0.7` (`requires.ocx`) | OCX `0.7.1` | yes |  |
| `0.7` (`requires.ocx`, line) | OCX `0.8.0` | no | a line admits only its own versions |
