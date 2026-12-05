# Patch and config latency harness

Measures the latency rows of ADR `adr_patch_config_v2.md` section 13.1 against one built `ocx` binary.
Standard library plus the acceptance suite's own fixtures (`test/src`). Not part of the cached suite.

## Run

```sh
cargo build --profile dist -p ocx --bin ocx
uv run --directory test python manual/patch-latency/run.py \
  --bin target/dist/ocx --work .tmp/patch-latency --out .tmp/patch-latency.json
```

Run it from the repository root. The scratch directory must not exist yet or must be disposable.
Every variant gets its own `OCX_HOME` under `--work`. `~/.ocx` is never read or written.
A throwaway zot starts on a free port (`test/src/zot.py`, `OCX_TEST_ZOT` overrides the binary) and stops at exit.

## Method

- Variants run interleaved in shuffled order each round, so load drift reaches every variant alike.
- 3 warm-up rounds are discarded, then 250 are recorded (`--warmup`, `--rounds`).
- CPU is `ru_utime + ru_stime` from `wait4`. Wall is spawn to reap. Verdicts rest on added CPU.
- Each row reports p50 and p95 per variant, the added value over the row's baseline, and an A/A control: the baseline run a second time. The A/A added value is the noise floor.
- A row is timed only when the 1-minute load average is at most `--max-load` (default 3.0). `--on-busy wait|skip|run` picks what happens otherwise. Exit status 3 means a row was skipped.

## Rows

| Row | Baseline | Variants |
|---|---|---|
| `config` | `ocx env`, no managed config | managed chains of 1, 4 and 16 documents of about 8 KiB |
| `launcher` | `launcher exec`, no rule sets | 2 sets of 256 rules, 4 of 128, 4 of 256 |
| `reconcile` | `self activate --reconcile` in a consented project | the same three shapes |
| `matching` | one-rule set, 50 locked packages | one set of 50 rules, with and without indexable glob prefixes |
| `starlark` | `launcher exec`, no rule sets | 10 declarative rules, and 8 declarative plus 2 script rules |

The in-process benchmarks are Rust tests, run with `--release`:

```sh
cargo test --release -p ocx_package_manager --lib -- --ignored --nocapture rule_set_read_time matching_time_for_fifty_packages_and_fifty_rules
```

## Limits

`--limit ROW:VARIANT=MS` fails the run (exit 4) when that variant's added CPU p95 over the row baseline exceeds MS.
The `patch-latency` job in `.github/workflows/deep-repo.yml` passes the amended budgets of ADR section 13.1 this way.

`--reference-base ROW=MS` holds the limits of ROW at a reference machine speed: when this run's base CPU p50 for the row is slower than MS, each limit of the row is scaled by `base p50 / MS`. A faster machine is held to the stated numbers (the factor never drops below 1). The summary prints the base, the reference and the factor per row, and `OVER LIMIT` names the effective and the stated limit. A row that is not measured, a value that is not above zero, or a row with no base measurement is a usage error (exit 2). The job passes the base figures of `verify-deep.yml` run 47491753329.
