---
title: "Value formats"
---
<!-- doc_type: reference -->

Config keys, flags and variables that take a duration, a size or a prune interval read the formats on this page. Letter case is ignored, and a value is ASCII text of at most 100 characters.

An invalid `max_age`, `max_size` or `prune_interval` in a config file does not fail an install. With a writable cache, a command that installed something warns once and does not prune.

[`ocx cache prune`][cmd-cache-prune] exits 78 for an invalid `max_age` or `max_size` that no flag replaces.

## Duration {#duration}

A duration is a number of seconds, or one or more parts that each hold a number and a unit, such as `1d 12h`. Each unit appears at most once, in any order, and each part must come to a whole number of seconds.

| Setting | Extra rule | Invalid value |
|---|---|---|
| [`[cache] max_age`][config-cache], `ocx cache prune --max-age` | more than zero | the flag exits 64 |
| [`[update] interval`][config-update] | `0` checks on every command | one warning, the default applies |
| [`OCX_UPDATE_CHECK_INTERVAL`][env-update-check-interval] | `0` checks on every command | exit 78 |
| [`[managed] interval`][config-managed-interval] | text only, see [older releases](#duration-managed-interval) | exit 78 |
| [`ocx config update --pause`][cmd-config-update] | at most 7 days | exit 64 |
| [`ocx index sign --expires-in`][cmd-index-sign] | needs a unit, at most 366 days | exit 64 |

See [caching on CI runners][guide-ci-cache] for the cache limits.

### Units {#duration-units}

A bare number is seconds and is only valid as the whole value.

| Unit | Spellings | Seconds |
|---|---|---|
| second | `s` `sec` `secs` `second` `seconds` | 1 |
| minute | `m` `min` `mins` `minute` `minutes` | 60 |
| hour | `h` `hr` `hrs` `hour` `hours` | 3600 |
| day | `d` `dy` `day` `days` | 86400 |
| week | `w` `wk` `wks` `week` `weeks` | 604800 |
| month | `mo` `mos` `month` `months` | 2592000 (30 days) |
| year | `y` `yr` `yrs` `year` `years` | 31557600 (365.25 days) |

### Joining Parts {#duration-joining}

Parts may follow each other directly, or be joined by a comma or by `and`, `with` or `plus`, with an optional comma before and after the word. White space between numbers, units and joining words never matters, but it is refused inside a number or a word.

### Decimals {#duration-decimals}

A number may have a fraction after a point, with digits on both sides. `1.5 days` is valid, while `2.5` and `0.5 s` are not whole numbers of seconds.

### Accepted Durations {#duration-accepted}

Values on one line mean the same number of seconds, given on the right.

```text
"42"  "42 seconds"                                       42
"2h20min"  "2 hrs 20 min"                                8400
"1d"  "1 Day"  "1 dy"                                    86400
"30 days"  "30DAYS"  "1 month"                           2592000
"1d 12h"  "12h 1d"  "1.5 days"                           129600
"3 weeks, plus 2 days"  "3weeksand2days"                 1987200
"0"  "0s"  "0 days"                                      0
```

### Refused Durations {#duration-refused}

A refused value is quoted in the message, with an example and the address of this page.

```text
""  "day"  "-1 day"  "+1 day"           no valid number
".5 h"  "1. h"  "1,5 days"              no valid number
"2.5"  "0.5 s"                          not a whole number of seconds
"1 day 5"  "days 1"                     a number without a unit
"1 2 days"                              white space inside a number
"1d 1d"  "5m 5 min"                     a unit twice
"1 day and"  "1 day,"  "and 1 day"      nothing to join
"1d,,2h"  "1d and and 2h"               two joiners
"5 ms"  "5 parsecs"  "three weeks"      unknown unit or number word
"1:30:00"  "P1D"                        another format
"300000000000000d"                      too large
```

### Managed Refresh Interval {#duration-managed-interval}

Older OCX releases read the same [`[managed]`][config-managed-interval] file and accept only one whole number with at most one of `s`, `m`, `h` or `d`. Write `1d`, not `1 day` or `1w`, while such releases read the file.

### Integers in TOML {#duration-integers}

A non-negative integer in a config file is a number of seconds, except for `[managed] interval`, which takes text only. A negative integer, a float, a boolean and a table are invalid.

## Size {#size}

A size is one number with at most one unit, such as `20 GB`, and a bare number is bytes. Letter case and white space around the unit are ignored, so `Mb` means megabytes, not megabits.

| Setting | Extra rule | TOML integer |
|---|---|---|
| [`[cache] max_size`][config-cache] | more than zero | bytes |
| `ocx cache prune --max-size` | more than zero, exit 64 if invalid | — |

See [caching on CI runners][guide-ci-cache] for the cache limits.

### Units {#size-units}

A fraction of a byte is rounded down.

| Unit | Counts in 1000 | Counts in 1024 |
|---|---|---|
| byte | `B` | |
| kilo | `k` `kB` | `Ki` `KiB` |
| mega | `M` `MB` | `Mi` `MiB` |
| giga | `G` `GB` | `Gi` `GiB` |
| tera | `T` `TB` | `Ti` `TiB` |
| peta | `P` `PB` | `Pi` `PiB` |
| exa | `E` `EB` | `Ei` `EiB` |

### Accepted Sizes {#size-accepted}

Values on one line mean the same number of bytes, given on the right.

```text
"1024"  "1024 B"              1024
"100 kB"  "100k"              100000
"100 KiB"                     102400
"1.5 GB"                      1500000000
"1.1 GiB"                     1181116006
"20GB"  "20 gb"  "20G"        20000000000
"20 GiB"  "20Gi"              21474836480
```

### Refused Sizes {#size-refused}

A negative integer, a float, a boolean and a table are also invalid in TOML.

```text
""  "GB"                      no number
"-1 GB"  ".5 GB"  "1. GB"     no valid number
"1,5 GB"  "20 gigabytes"      unknown unit
"20 XB"  "20 G B"             unknown unit
"1 2 GB"  "20 GB 5 MB"        more than one number
"20 EB"                       too large
```

## Prune Interval {#prune-interval}

A prune interval says how often a cache is pruned after an install. It is `always`, `never` or a [duration](#duration), and a duration of zero means `always`.

| Setting | Default | TOML integer |
|---|---|---|
| [`[cache] prune_interval`][config-cache] | `1 day` | seconds, `0` is `always` |

See [caching on CI runners][guide-ci-cache] for the cache limits.

### Accepted Intervals {#prune-interval-accepted}

Letter case is ignored for the two words too.

```text
"always"  "Always"  "0"  "0s"     after every command that installed something
"never"  "NEVER"                  never after an install
"1 day"  "1d"  "86400"            when a day has passed since the last prune
```

### Refused Intervals {#prune-interval-refused}

Any other word is invalid, and so is a value that is not a [duration](#duration).

```text
"sometimes"  "often"  "daily"  "-1"
```

<!-- commands -->
[cmd-cache-prune]: ./command-line/cache.md#cache-prune
[cmd-config-update]: ./command-line/config.md#config-update
[cmd-index-sign]: ./command-line/index-commands.md#index-sign

<!-- environment -->
[env-update-check-interval]: ./environment.md#ocx-update-check-interval

<!-- internal -->
[config-cache]: ./configuration.md#keys-cache
[config-update]: ./configuration.md#keys-update
[config-managed-interval]: ./configuration.md#keys-managed-interval
[guide-ci-cache]: ../guides/cache-on-ci-runners.mdx
