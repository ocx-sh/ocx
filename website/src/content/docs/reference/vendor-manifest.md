---
title: "Vendor manifest"
---
<!-- doc_type: reference -->

The `manifest.json` that [`ocx vendor`][cmd-vendor] and [`ocx package vendor`][cmd-package-vendor] write at the top of the output directory, and the path rules every field in it obeys. Schema: [`https://ocx.sh/schemas/vendor-manifest/v1.json`][schema-vendor-manifest], usage: [Vendor packages][guide-vendor].

## Conventions {#vendor-manifest-conventions}

The manifest is the [`ocx inspect`][cmd-inspect] report for the selection, plus a `schema_version` field and a `vendor` object. Report fields keep the meaning and shape they have in that report.

- Unset optional fields are omitted, enums are open and keys are snake_case.
- Object keys follow declaration order and every list is sorted by the key the tables state, so equal content gives equal bytes.
- A consumer reads `manifest.json` and nothing else. The file names under `l/` and `p/` are not an interface.

## Path rules {#vendor-manifest-paths}

Every path field of the `vendor` object obeys these rules, enforced when the manifest is written.

- Relative to the output directory, separated by `/`, with no leading `/`.
- No empty, `.` or `..` segment.
- For a `windows/*` platform: no `:`, `\`, control character (U+0000 to U+001F) or any of `<>"|?*`.
- For a `windows/*` platform: no segment that is a device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`, with any extension) and no segment ending in `.` or a space.
- A value that breaks a rule exits 65 (see [Errors](#vendor-manifest-errors)).

## Top-level fields {#vendor-manifest-fields}

| Field | Type | Description |
|---|---|---|
| `schema_version` | integer, always `1` | Changes only for a breaking change to the document. |
| `platform` | object | The platform of the run, as in the inspect report. |
| `packages` | object[] | The inspect report's package rows for the selection, with the closure of each. |
| `env` | object[] | The project's composed `[env]` rows, as in the inspect report. Reported, not applied: see [Environment](#vendor-manifest-env). |
| `vendor` | object | What the run wrote to disk. Absent after `--manifest-only`, because nothing is on disk. |

After `--manifest-only` the document equals the `ocx --format json inspect --resolve --closure` report for the same selection, with `schema_version` added.

## Environment {#vendor-manifest-env}

Package variables reach a launcher through its record, not through the manifest. The top-level `env` rows hold the project's own `[env]` entries, which a vendored launcher does not apply.

The manifest reports them so a consumer can see what `ocx exec` would add. A `path` entry there resolves against the project root of the vendoring host, which a moved directory does not have.

## Vendor object {#vendor-manifest-vendor}

| Field | Type | Description |
|---|---|---|
| `link_modes` | object | The link modes applied: `symlink` and `hardlink`, each `keep`, `copy` or `skip`. |
| `packages` | object[] | One row per package of the closure. With [site patches][guide-vendor-patches] baked in, it also holds one row per applied companion and per package of a companion's closure. |
| `launchers` | object[] | One row per name on the interface surface. |

### Packages {#vendor-manifest-packages}

| Field | Type | Description |
|---|---|---|
| `identifier` | string | The package as resolved, `registry/repository[:tag]`. |
| `pinned_identifier` | string | The identifier pinned by digest, `registry/repository[:tag]@sha256:<hex>`. |
| `digest` | string | The platform manifest digest, `sha256:<hex>`. |
| `package_dir` | string | `p/<HEX16>`, the first 16 hex characters of the package's platform manifest digest. |
| `content_dir` | string | `<package_dir>/c`. |
| `entrypoints_dir` | string, optional | `<package_dir>/e`, the package's entry-point launchers. Omitted when the package has none. |
| `symlinks` | `{path, link_target}`[], sorted by `path` | Every symlink of the content. `link_target` is the link text. |
| `hardlinks` | `{files}`[], sorted | One row per file with two or more names. `files` lists every name, sorted. |
| `patches` | `{identifier, pinned_identifier, digest}`[], optional | The site-patch companions applied to this package. Omitted when none applied. |

Both lists are written in every link mode, including `skip`, so a consumer can recreate the links it asked not to receive.

### Launchers {#vendor-manifest-launchers}

The rows list the launchers written. The array is empty for a target platform with no launcher blob.

| Field | Type | Description |
|---|---|---|
| `name` | string | The exposed name. |
| `launcher_path` | string | `l/<name>`; ends in `.exe` for a Windows platform. |
| `record_path` | string | `l/<name>.launch`, the record the launcher reads. A consumer that copies the launcher places this file beside it under its basename. |

## Link modes {#vendor-manifest-link-modes}

`--link-mode` sets both kinds, and `--symlink-mode` and `--hardlink-mode` override it per kind. The default is `keep`.

| Mode | Symlinks | Hard links |
|---|---|---|
| `keep` | Written as links. | The first name of a group is written as a file, and the other names link to it. |
| `copy` | Each link is replaced by what it resolves to; a directory link is copied recursively. | Each name is written as its own file. |
| `skip` | No link is written. | The first name of each group is written. Another name is written too, as its own file, when a symlink kept in `keep` mode resolves to it. |

No output file shares an inode with the OCX store. A symlink that dangles or leaves its own package is refused in every mode.

Under `copy`, one package's link copies together hold at most 8 times its own entries and 8 times its own bytes. Past either limit the run exits 65 with `vendor_path_unrepresentable`, which `--symlink-mode keep` or `skip` avoids.

## Errors {#vendor-manifest-errors}

| Condition | Exit code | `error.detail` |
|---|---|---|
| The output directory exists and is not an empty directory, or is a symlink | 64 | `vendor_output_not_empty` |
| A link flag is combined with `--manifest-only` | 64 | usage error |
| The home or the output directory is not valid UTF-8 | 65 | `vendor_path_unrepresentable` |
| A launcher or link target breaks the path rules, a symlink dangles or leaves its package, two package digests share a `<HEX16>`, or a tool name ends in `.launch` | 65 | `vendor_path_unrepresentable` |
| `ocx vendor`: a selected binding has no build for the target platform, or its `platforms` list skips a named one there | 78 | existing resolution slug, or `tool_skipped_on_platform` |
| `ocx package vendor`: `-p` names a platform for which an identifier has no build | 79 | existing resolution slug |

Exit codes shared with every command are in [Exit codes][exit-codes].

## Example {#vendor-manifest-example}

The `vendor` object and the top-level fields of `ocx vendor -o out -p linux/amd64 jq`, with a made-up digest and made-up links. The report rows under `packages` are shortened here, and the [inspect report][cmd-inspect] defines them.

```json title="vendor manifest"
{
  "schema_version": 1,
  "platform": {"architecture": "amd64", "os": "linux"},
  "packages": [ "…the inspect report's rows for jq…" ],
  "env": [],
  "vendor": {
    "link_modes": {"symlink": "keep", "hardlink": "keep"},
    "packages": [
      {
        "identifier": "ocx.sh/jqlang/jq:1.8.1",
        "pinned_identifier": "ocx.sh/jqlang/jq:1.8.1@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988",
        "digest": "sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988",
        "package_dir": "p/1f2e3d4c5b6a7988",
        "content_dir": "p/1f2e3d4c5b6a7988/c",
        "symlinks": [{"path": "p/1f2e3d4c5b6a7988/c/bin/jq-1.8", "link_target": "jq"}],
        "hardlinks": [{"files": ["p/1f2e3d4c5b6a7988/c/share/man/man1/jq.1", "p/1f2e3d4c5b6a7988/c/share/man/man1/jq-1.8.1"]}]
      }
    ],
    "launchers": [
      {"name": "jq", "launcher_path": "l/jq", "record_path": "l/jq.launch"}
    ]
  }
}
```

<!-- commands -->
[cmd-vendor]: ./command-line/commands.md#vendor
[cmd-package-vendor]: ./command-line/package-publishing.md#package-vendor
[cmd-inspect]: ./command-line/commands.md#inspect

<!-- external -->
[schema-vendor-manifest]: https://ocx.sh/schemas/vendor-manifest/v1.json

<!-- internal -->
[guide-vendor]: ../guides/vendor.mdx
[guide-vendor-patches]: ../guides/vendor.mdx#vendor-patches
[exit-codes]: ./exit-codes.md
