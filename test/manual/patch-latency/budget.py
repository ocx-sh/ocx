"""Limit arithmetic of the latency harness: pure, no I/O, so the lint tier can test it."""

from __future__ import annotations


class UsageError(ValueError):
    """A bad `--limit` or `--reference-base`; the harness exits 2."""


def parse_references(specs: list[str], known_rows: list[str]) -> dict[str, float]:
    """`ROW=MS` specs to {row: ms}. A row outside `known_rows` or a value that is not above zero is refused."""
    refs: dict[str, float] = {}
    for spec in specs:
        row, _, value = spec.partition("=")
        if row not in known_rows:
            raise UsageError(
                f"bad --reference-base {spec!r}, row is not measured; expected ROW=MS with ROW in {known_rows}"
            )
        try:
            ms = float(value)
        except ValueError:
            raise UsageError(
                f"bad --reference-base {spec!r}, expected ROW=MS"
            ) from None
        if not ms > 0:
            raise UsageError(f"bad --reference-base {spec!r}, MS must be above zero")
        refs[row] = ms
    return refs


def scale_factor(base_p50: float | None, reference: float | None) -> float:
    """1.0 without a reference; else `max(1.0, base_p50 / reference)`, so a faster machine never loosens a limit."""
    if reference is None:
        return 1.0
    if base_p50 is None or not base_p50 > 0:
        raise UsageError("a row with --reference-base needs a base CPU p50 above zero")
    return max(1.0, base_p50 / reference)


def effective_limit(
    limit: float, base_p50: float | None, reference: float | None
) -> float:
    return limit * scale_factor(base_p50, reference)
