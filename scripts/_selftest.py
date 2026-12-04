"""The loud-exit check the gate scripts' self-tests share."""

from __future__ import annotations

from collections.abc import Callable


def make_expect(label: str) -> Callable[[bool, str], None]:
    """A loud exit — a bare `assert` vanishes under `python3 -O`."""

    def expect(condition: bool, problem: str) -> None:
        if not condition:
            raise SystemExit(f"{label}: {problem}")

    return expect
