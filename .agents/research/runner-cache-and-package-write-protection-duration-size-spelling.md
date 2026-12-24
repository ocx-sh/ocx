# Research: Spelling of durations and sizes

## Metadata

**Date:** 2026-12-23
**Domain:** cli, config
**Triggered by:** discussion `.agents/discussions/runner-cache-and-package-write-protection.md`
**Expires:** 2027-12-23

## Direct Answer

GitLab parses durations with its own `gitlab-chronic-duration`. The table below
takes its unit names, joining words and decimals. A prototype without any library
gave the expected result for all 77 durations, `bytesize` 2.9.0 for all 29 sizes.

## What GitLab accepts

Sources: [parser](https://gitlab.com/gitlab-org/gitlab-chronic-duration/-/raw/master/lib/gitlab_chronic_duration.rb),
its spec file in the same repository, and the
[`expire_in` reference](https://docs.gitlab.com/ci/yaml/#artifactsexpire_in).

- Units: `seconds second secs sec s`, `minutes minute mins min m`,
  `hours hour hrs hr h`, `days day dy d`, `weeks week wks wk w`,
  `months month mos mo`, `years year yrs yr y`.
- Case does not matter. Parts may come in any order. `and`, `with`, `plus` and
  commas may join them. A bare number is seconds. `never` is a special value.
- A month is 30 days, a year 365.25 days.
- Decimals are accepted (`2.5 hrs`, `4.5d`).
- Also accepted there, and refused by the proposal: clock
  form (`4:01:01`), spelled numbers (`two hours`), a unit without a number (`day`).
- GitLab's spec also has `3 weeks, plus 2 days` and `3 weeks and, 2 days` (comma
  together with a joining word). The prototype accepts both.

## What the libraries accept alone

- `jiff` "friendly" format: the unit names above (`dy` was not tried). It
  refuses capitals, joining words, a bare number, `12h 1d` (order), repeated
  units, and months or years when a day is fixed to 24 hours.
- `bytesize`: ignores case and spaces by itself. `G`, `GB` are 1000-based, `Gi`,
  `GiB` 1024-based. It refuses `20 gigabytes`. It is not a dependency of OCX yet;
  `jiff` is, but only through another crate.
- Sizes elsewhere: ccache documents `MB` as decimal, `MiB` as binary, and `0` as
  no limit (<https://ccache.dev/manual/latest.html>). GitLab Runner passes Docker
  strings such as `"128m"`. No human-readable size type was found in GitLab itself.

## Method of the prototype

Remove white space, lower the case, split into number and unit, drop joining words
and commas between parts, look the unit up in a fixed table, multiply, add up. A
decimal is accepted when its part is a whole number of seconds. About 25 lines,
and `jiff` is not needed: it refuses decimal days, joining words, capitals and
free order, so using it leaves only the unit table to it.

## Tested durations

- **42 s**: `"42"`, `"42 seconds"`
- **184 s**: `"3 mins 4 sec"`
- **8400 s**: `"2 hrs 20 min"`, `"2h20min"`
- **15638400 s**: `"6 mos 1 day"`
- **1499104800 s**: `"47 yrs 6 mos and 4d"`
- **1987200 s**: `"3 weeks and 2 days"`, `"3weeksand2days"`, `"3 weeks, 2 days"`, `"3 weeks, plus 2 days"`, `"3 weeks and, 2 days"`, `"3 weeks with 2 days"`
- **604800 s**: `"1 week"`, `"1 wk"`
- **1 s**: `"1 second"`
- **10 s**: `"10 secs"`, `"10s"`
- **60 s**: `"1 minute"`
- **300 s**: `"5 minutes"`, `"5min"`, `"5m"`
- **3600 s**: `"1 hour"`, `"1 hr"`, `"1h"`
- **7200 s**: `"2 hours"`
- **86400 s**: `"1 day"`, `"1 days"`, `"1d"`, `"1 Day"`, `"  1   day  "`, `"1\tday"`, `"1 dy"`
- **2592000 s**: `"30 days"`, `"30days"`, `"1 month"`, `"1 mo"`, `"30DAYS"`
- **1209600 s**: `"2 weeks"`, `"2 wks"`, `"2w"`
- **7776000 s**: `"3 months"`
- **31557600 s**: `"1 year"`, `"1 yr"`
- **3900 s**: `"1 hour plus 5 min"`
- **129600 s**: `"12h 1d"`, `"1d 12h"`, `"1.5 days"`
- **0 s**: `"0"`, `"0s"`, `"0 days"`
- **refused**: `""`, `" "`, `"day"`, `"-1 day"`, `"+1 day"`, `"2.5"`, `".5 h"`, `"1. h"`, `"1.2.3 h"`, `"0.5 s"`, `"1,5 days"`, `"1:30:00"`, `"P1D"`, `"5 ms"`, `"5 parsecs"`, `"1 day and"`, `"1 day,"`, `"and 1 day"`, `"days 1"`, `"1 day 5"`, `"99999999999999999999 days"`, `"three weeks"`
- **9000 s**: `"2.5 hrs"`
- **388800 s**: `"4.5d"`
- **30 s**: `"0.5 min"`
- **1499148000 s**: `"47 yrs 6 mos and 4.5d"`

## Tested sizes

- **20000000000 bytes**: `"20GB"`, `"20 GB"`, `"20gb"`, `"20 Gb"`, `"20G"`, `"20 g"`, `"  20   GB "`
- **21474836480 bytes**: `"20 GiB"`, `"20gib"`, `"20Gi"`
- **500000000 bytes**: `"500 MB"`, `"500M"`
- **524288000 bytes**: `"500 MiB"`
- **100000 bytes**: `"100 kB"`, `"100k"`
- **102400 bytes**: `"100 KiB"`
- **1000000000000 bytes**: `"1 TB"`
- **1099511627776 bytes**: `"1TiB"`
- **1500000000 bytes**: `"1.5 GB"`
- **1024 bytes**: `"1024"`, `"1024 B"`
- **0 bytes**: `"0"`
- **refused**: `""`, `"GB"`, `"-1 GB"`, `"1,5 GB"`, `"20 gigabytes"`, `"20 GB 5 MB"`, `"20 XB"`
