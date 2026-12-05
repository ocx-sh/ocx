"""`test/manual/patch-latency/budget.py`: limits held at a reference machine speed. No binary starts."""

from __future__ import annotations

import importlib.util
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
_spec = importlib.util.spec_from_file_location(
    "patch_latency_budget", ROOT / "manual" / "patch-latency" / "budget.py"
)
assert _spec is not None and _spec.loader is not None
budget = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(budget)

ROWS = ["launcher", "reconcile"]


def test_absent_reference_keeps_the_limit() -> None:
    assert budget.effective_limit(8.0, 9.54, None) == 8.0


def test_slower_base_scales_the_limit_up() -> None:
    assert budget.effective_limit(8.0, 9.0, 6.0) == pytest.approx(12.0)


def test_faster_base_never_scales_down() -> None:
    assert budget.effective_limit(8.0, 3.0, 6.0) == 8.0


def test_run_b_reconcile_passes_with_the_fast_reference() -> None:
    assert 8.19 <= budget.effective_limit(8.0, 9.54, 6.96)


def test_doubled_added_cost_is_still_caught_on_the_slow_machine() -> None:
    assert 2 * 8.19 > budget.effective_limit(8.0, 9.54, 6.96)


def test_reference_slower_than_run_b_would_not_pass_it() -> None:
    assert 8.19 > budget.effective_limit(8.0, 9.54, 9.54)


def test_reference_for_unmeasured_row_is_a_usage_error() -> None:
    with pytest.raises(budget.UsageError):
        budget.parse_references(["config=6.0"], ROWS)


@pytest.mark.parametrize(
    "spec", ["launcher=0", "launcher=-1", "launcher=abc", "launcher"]
)
def test_non_positive_or_malformed_reference_is_a_usage_error(spec: str) -> None:
    with pytest.raises(budget.UsageError):
        budget.parse_references([spec], ROWS)


@pytest.mark.parametrize("base", [None, 0.0])
def test_reference_without_a_base_measurement_is_a_usage_error(
    base: float | None,
) -> None:
    with pytest.raises(budget.UsageError):
        budget.effective_limit(8.0, base, 6.96)


def test_parse_accepts_both_rows() -> None:
    assert budget.parse_references(["launcher=6.41", "reconcile=6.96"], ROWS) == {
        "launcher": 6.41,
        "reconcile": 6.96,
    }
