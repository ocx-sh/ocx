---
title: "ocx cache"
---
<!-- doc_type: reference -->

## `ocx cache` {#cache}

Manage the blob cache.

```text
ocx cache [OPTIONS] <COMMAND>
```

## `ocx cache prune` {#cache-prune}

(experimental) Remove what the cache limits do not keep.

Removes blobs not used for longer than the age limit, then the longest unused ones until the rest fits the size limit, and temporary files a download or an earlier prune abandoned. The limits are `[cache] max_age` and `max_size`; `--max-age` and `--max-size` replace them for this run.

Without any limit only the abandoned temporary files go.

A directory with `blobs/` that overlaps the OCX home or a `[blobs] dirs` entry, or that holds no `ocx-cache.json` (an export, for one), is refused, also with `--dry-run`. Under `[cache] read_only` only `--dry-run` works.

With `--format json` the report lists each removal in `items`, with `remaining_count` and `remaining_bytes`.

Exits 75 when another prune holds the cache for 60 s, 77 or 74 when the cache cannot be locked or listed, or when an entry cannot be removed (then after the report), 78 when no cache directory is set, a limit is invalid or the directory is refused, and 81 under `[cache] read_only`. An entry that cannot be listed counts as failed; a dry run reports it and exits 0.

Details: <https://ocx.sh/docs/reference/command-line/cache/#cache-prune>

```text
ocx cache prune [OPTIONS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dry-run` |  | Report what would be removed; delete nothing and take no lock |
| `--max-age` | [`DURATION`](../value-formats.md#duration) | Remove what was not used for longer than this, for example "30 days" [config: cache.max_age] |
| `--max-size` | [`SIZE`](../value-formats.md#size) | Remove the longest unused until the rest fits in this size, for example "20 GB" [config: cache.max_size] |
