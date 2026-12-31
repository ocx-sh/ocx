# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Any command line loses only ``--use-version`` and its value on the way to another OCX.

The lines come from a fixed seed. A second reading of the argument rule, made from the text of the
design, says here what each has to do, so that the two readings cannot share a mistake.
``OCX_USE_VERSION`` names one stand-in and ``--use-version`` another, which shows the choice that won.
The installed OCX answers a line itself, and is compared with a direct start, when the line has the
word ``self``, selects the global tier or says ``--use-version none``.
"""

from __future__ import annotations

import collections
import concurrent.futures
import dataclasses
import os
import random
import re
import sys
from collections.abc import Sequence
from pathlib import Path

import pytest

from src.runner import OcxRunner
from src.use_version import (
    install_version,
    ocx_image,
    program_files,
    recorded,
    run_limited,
    write_record,
    write_stand_in,
)

pytestmark = pytest.mark.command("version")

SEED = 20261230
GENERATED_LINES = 600
LINE_VARIABLE = "USE_VERSION_TEST_LINE"
# No build of OCX and no error of one exits with this.
STAND_IN_EXIT = 7
CRASH_EXIT = 101

# The root options that take a value as the next word, `--use-version` aside.
TABLE = {
    "config",
    "project",
    "format",
    "jobs",
    "index",
    "blob-dir",
    "cache-dir",
    "log-level",
    "color",
}
SHORT_TABLE = {"c", "l"}

FLAG = "sha256:<flag>"  # stands for the digest of the flag's stand-in until it is published
BAD_VALUES = ("latest!", "two words", "-", "line\nbreak")
ODD_VALUES = (
    "",
    "-",
    "a b",
    "q\"uo'te",
    "line\nbreak",
    "=x",
    "été",
    "self",
    "launcher",
)
if sys.platform != "win32":
    ODD_VALUES += ("\udcff\udcfe",)  # two bytes that are not UTF-8
PLAIN_VALUES = ("pull", "json", "plain", "warn", "nowhere", "3")
# No word here is a command that changes the machine, so a line may run for real. `update`, `setup`
# and `activate` are left out: behind `self` they would reach the user's shell and the network.
WORDS = (
    "pull",
    "version",
    "exec",
    "status",
    "package",
    "launcher",
    "help",
    "run",
    "successor",
    "no-such-command",
)


@dataclasses.dataclass(frozen=True)
class Reading:
    kept: list[str]
    chosen: list[str | None]
    """The values of ``--use-version`` that were read; ``None`` for one without a value."""
    word: str | None
    global_tier: bool
    stop: int
    """Index of the command word or of ``--``; the number of words when there is neither."""
    joined: bool
    """A table option without a value now stands directly ahead of a word it did not stand ahead of."""

    @property
    def answers(self) -> str:
        """``refused``, ``installed``, ``flag`` or ``variable``."""
        own = self.word == "self" or self.global_tier
        if self.chosen:
            value = self.chosen[0]
            if (
                len(self.chosen) > 1
                or value is None
                or value == ""
                or value in BAD_VALUES
            ):
                return "refused"
            if value == "none":
                return "installed"
            assert value.startswith("sha256:"), (
                f"the generator gave --use-version the value {value!r}"
            )
            return "refused" if own else "flag"
        return "installed" if own else "variable"


def read_line(words: Sequence[str]) -> Reading:
    """Left to right. ``--`` ends the reading and ``--name=value`` is one option.

    ``--name`` of the closed table takes the next word unless that starts with ``-`` and is longer
    than ``-``; any other ``--name`` is a switch. In ``-abc`` the letters ``c`` and ``l`` take the rest
    or the next word, ``g`` selects the global tier, any other letter is a switch. The first other word
    is the command word and nothing after it is read; a lone ``-`` has no letters, so it is one.
    """
    kept: list[str] = []
    chosen: list[str | None] = []
    word = None
    global_tier = joined = bare = False
    index = 0

    def next_is_value() -> bool:
        following = words[index + 1] if index + 1 < len(words) else None
        return following is not None and not (
            following.startswith("-") and len(following) > 1
        )

    while index < len(words):
        token = words[index]
        if token == "--":
            break
        size = 1
        leaves_bare = False
        if token.startswith("--"):
            name, equals, value = token[2:].partition("=")
            takes = not equals and (name in TABLE or name == "use-version")
            if takes and next_is_value():
                size, value = 2, words[index + 1]
            if name == "use-version":
                chosen.append(value if equals or size == 2 else None)
                joined = joined or (bare and index + size < len(words))
                index += size
                continue
            leaves_bare = takes and size == 1
            global_tier = global_tier or token == "--global"
        elif token.startswith("-") and len(token) > 1:
            for position, letter in enumerate(token[1:], start=1):
                if letter in SHORT_TABLE:
                    if position == len(token) - 1:
                        if next_is_value():
                            size = 2
                        else:
                            leaves_bare = True
                    break
                global_tier = global_tier or letter == "g"
        else:
            word = token
            break
        bare = leaves_bare
        kept += words[index : index + size]
        index += size
    return Reading(
        kept + list(words[index:]),
        chosen,
        word,
        global_tier,
        min(index, len(words)),
        joined,
    )


def check_reading() -> None:
    """The examples of the design, so that a wrong expectation is seen as one of this file."""
    examples: list[tuple[str, list[str | None], str | None, bool]] = [
        ("pull", [], "pull", False),
        ("--use-version 0.9.1 pull", ["0.9.1"], "pull", False),
        ("--use-version=0.9.1 --new-switch pull", ["0.9.1"], "pull", False),
        ("--new-flag=x --use-version 0.9.1 pull", ["0.9.1"], "pull", False),
        ("--new-flag x --use-version 0.9.1 pull", [], "x", False),
        ("-gq pull", [], "pull", True),
        ("-qc FILE pull", [], "pull", False),
        ("-c=FILE pull", [], "pull", False),
        ("--project - pull", [], "pull", False),
        ("--project --offline pull", [], "pull", False),
        ("update -g ci", [], "update", False),
        ("exec -- tool --use-version 1", [], "exec", False),
        ("-- version", [], None, False),
        ("--global self update", [], "self", True),
    ]
    for line, chosen, word, global_tier in examples:
        reading = read_line(line.split())
        assert (reading.chosen, reading.word, reading.global_tier) == (
            chosen,
            word,
            global_tier,
        ), line
    limit = read_line(["--project", "--use-version", "0.9.1", "pull"])
    assert (limit.kept, limit.joined) == (["--project", "pull"], True)


Item = tuple[str, list[str]]


def value(rng: random.Random) -> str:
    return rng.choice(ODD_VALUES if rng.random() < 0.6 else PLAIN_VALUES)


def known_option(rng: random.Random, switches: Sequence[str]) -> Item:
    shape = rng.randrange(6)
    if shape < 2:
        return "known", [rng.choice(switches)]
    name = rng.choice(sorted(TABLE))
    given = value(rng)
    kind = "odd value" if given in ODD_VALUES else "known"
    if shape == 2:
        return kind, [f"--{name}", given]
    if shape == 3:
        return kind, [f"--{name}={given}"]
    short = rng.choice(("-c", "-l", "-qc", "-ql"))
    if shape == 4:
        return kind, [short, given]
    # An attached value: an empty one would leave the letter to take the next word.
    return kind, [short + (rng.choice(("", "=")) + given or "=")]


def unknown_option(rng: random.Random) -> Item:
    spelling = rng.choice(("--new-flag", "--new-flag=x", "--new-flag x", "-X"))
    if spelling == "--new-flag x":
        return spelling, ["--new-flag", rng.choice(("x", value(rng)))]
    if spelling == "-X":
        return spelling, [rng.choice(("-X", "-qX", "-Xq"))]
    if spelling == "--new-flag=x":
        return spelling, [f"--new-flag={rng.choice(('x', value(rng)))}"]
    return spelling, [spelling]


def use_version(rng: random.Random) -> Item:
    roll = rng.random()
    if roll < 0.04:
        # Without a value: what follows starts with `-`, so it is not taken as one.
        return "use-version bare", ["--use-version", "--offline"]
    if roll < 0.08:
        given = ""
    elif roll < 0.14:
        given = rng.choice(BAD_VALUES)
    elif roll < 0.28:
        given = "none"
    else:
        given = FLAG
    if rng.random() < 0.5:
        return "use-version separate", ["--use-version", given]
    return "use-version equals", [f"--use-version={given}"]


def generate_line(rng: random.Random, switches: Sequence[str]) -> list[Item]:
    def option() -> Item:
        roll = rng.random()
        if roll < 0.45:
            return known_option(rng, switches)
        if roll < 0.90:
            return unknown_option(rng)
        return "bare option", [
            rng.choice(("--project", "--config", "--format", "-c", "-ql"))
        ]

    ahead = [option() for _ in range(rng.choice((0, 0, 1, 1, 1, 2, 2, 3)))]
    if rng.random() < 0.08:
        ahead.insert(
            rng.randint(0, len(ahead)),
            ("global", [rng.choice(("--global", "-g", "-qg", "-gq"))]),
        )
    if rng.random() < 0.55:
        ahead.insert(rng.randint(0, len(ahead)), use_version(rng))
        if rng.random() < 0.06:
            ahead.append(use_version(rng))

    ending = rng.random()
    if ending < 0.10:
        return ahead  # no command word
    if ending < 0.20:
        head: Item = ("--", ["--"])
    elif ending < 0.30:
        head = ("word", ["self"])
    else:
        odd = rng.random() < 0.2
        head = (
            "odd value" if odd else "word",
            [rng.choice(ODD_VALUES if odd else WORDS)],
        )

    def after() -> Item:
        roll = rng.random()
        if roll < 0.25:
            return use_version(rng)
        if roll < 0.55:
            return option()
        if roll < 0.65:
            return "--", ["--"]
        if roll < 0.80:
            return "word", [rng.choice(WORDS)]
        return "odd value", [rng.choice(ODD_VALUES)]

    return [*ahead, head, *(after() for _ in range(rng.choice((0, 0, 1, 2, 3))))]


# The lines the design words, ahead of the generated ones.
NAMED_LINES: tuple[list[str], ...] = (
    [],
    ["--new-flag=x", "--use-version", FLAG, "pull"],
    ["--use-version", FLAG, "--new-flag=x", "pull"],
    ["--new-flag", "x", "--use-version", FLAG, "pull"],
    ["--project", "--use-version", FLAG, "pull"],
    ["--use-version", FLAG, "exec", "--", "tool", "--use-version", "1"],
    ["--", "version"],
)

# Lower than what the seed gives, high enough that a generator that lost a kind is seen.
LEAST = {
    "handed over": 350,
    "answered by the installed OCX": 60,
    "refused": 45,
    "none": 15,
    "self": 20,
    "global": 15,
    "known ahead": 80,
    "--new-flag ahead": 25,
    "--new-flag=x ahead": 25,
    "--new-flag x ahead": 25,
    "-X ahead": 25,
    "unknown after": 30,
    "use-version separate ahead": 60,
    "use-version equals ahead": 60,
    "use-version after": 40,
    "--": 40,
    "odd value": 80,
    "command word": 250,
    "bare option joined": 5,
}


def tally(
    lines: Sequence[list[str]], items: Sequence[list[Item]]
) -> collections.Counter[str]:
    """What the lines hold. Kinds of options count among the handed over lines only."""
    counts: collections.Counter[str] = collections.Counter()
    for words, parts in zip(lines, items, strict=True):
        reading = read_line(words)
        answers = reading.answers
        if answers == "refused":
            counts["refused"] += 1
            continue
        if answers == "installed":
            counts["answered by the installed OCX"] += 1
            counts["none"] += bool(reading.chosen)
            counts["self"] += reading.word == "self"
            counts["global"] += reading.global_tier
            continue
        counts["handed over"] += 1
        counts["command word"] += reading.word is not None
        counts["bare option joined"] += reading.joined
        seen = set()
        start = 0
        for kind, part in parts:
            place = "ahead" if start < reading.stop else "after"
            start += len(part)
            if kind in ("--", "odd value"):
                seen.add(kind)
            elif kind.startswith("use-version"):
                seen.add(f"{kind} ahead" if place == "ahead" else "use-version after")
            elif kind.startswith(("--new-flag", "-X")):
                seen.add(f"{kind} ahead" if place == "ahead" else "unknown after")
            else:
                seen.add(f"{kind} {place}")
        counts.update(seen)
    return counts


def help_options(help_text: str) -> tuple[set[str], set[str], list[str]]:
    """The long and short names that take a value, and the switches, as ``ocx --help`` lists them."""
    longs: set[str] = set()
    shorts: set[str] = set()
    switches: list[str] = []
    for short, name, takes in re.findall(
        r"^ {2,6}(?:-(\w), )?--([a-z-]+)( <)?", help_text, re.MULTILINE
    ):
        if takes:
            longs.add(name)
            shorts.update(short)
        else:
            switches += [f"--{name}", *([f"-{short}"] if short else [])]
    return longs, shorts, switches


@pytest.mark.requires_testing_build
def test_generated_lines_arrive(ocx: OcxRunner, tmp_path: Path) -> None:
    """Only ``--use-version`` and its value ahead of the command word are removed.

    A handed over line starts the chosen stand-in once, with exactly the other words, and prints
    nothing of its own. A wrong ``--use-version`` is refused with 64 and starts nothing.
    """
    check_reading()
    work = tmp_path / "work"
    work.mkdir()
    (tmp_path / "home").mkdir()
    base = {
        **ocx.env,
        "HOME": str(tmp_path / "home"),
        "OCX_CEILING_PATH": str(tmp_path),
    }

    shown = run_limited([ocx.binary, "--help"], env=base, cwd=work)
    assert shown.returncode == 0, shown.stderr
    longs, shorts, switches = help_options(shown.stdout)
    assert (longs - {"use-version"}, shorts) == (TABLE, SHORT_TABLE), (
        "the root options of `ocx --help`"
    )
    # The global tier has its own share of the lines.
    switches = [switch for switch in switches if switch not in ("--global", "-g")]
    assert {
        "--offline",
        "--frozen",
        "--quiet",
        "--remote",
        "--json",
        "--help",
        "--version",
    } <= set(switches)

    rng = random.Random(SEED)
    items = [[("named", line)] for line in NAMED_LINES]
    items += [generate_line(rng, switches) for _ in range(GENERATED_LINES)]
    lines = [[word for _, part in parts for word in part] for parts in items]
    counts = tally(lines, items)
    short_of = {
        kind: (counts[kind], least)
        for kind, least in LEAST.items()
        if counts[kind] < least
    }
    assert not short_of, (
        f"seed {SEED}: too few lines of these kinds (seen, at least): {short_of}"
    )

    with ocx_image(ocx, tmp_path / "image") as image:
        image.apply(ocx)
        logs: dict[str, Path] = {}
        digests: dict[str, str] = {}
        for name, version in (("flag", "0.9.1"), ("variable", "0.9.2")):
            # It answers no version query, so a `version` line is recorded like any other.
            program, logs[name] = write_stand_in(
                tmp_path / name,
                version=None,
                exit_code=STAND_IN_EXIT,
                log=tmp_path / f"{name}.jsonl",
            )
            published = image.publish(version, program_files(program))
            install_version(ocx, image.ref(version))
            write_record(ocx.ocx_home, published.digest, published.leaf, version)
            digests[name] = published.digest

        env = {**ocx.env, **{key: base[key] for key in ("HOME", "OCX_CEILING_PATH")}}
        chosen_env = {**env, "OCX_USE_VERSION": digests["variable"]}

        def typed(words: Sequence[str]) -> list[str]:
            return [word.replace(FLAG, digests["flag"]) for word in words]

        def run(index: int):
            reading = read_line(lines[index])
            result = run_limited(
                [ocx.binary, *typed(lines[index])],
                env={**chosen_env, LINE_VARIABLE: str(index)},
                cwd=work,
            )
            direct = None
            # Words that still choose a version are read again by a direct start: nothing to compare.
            if reading.answers == "installed" and not read_line(reading.kept).chosen:
                direct = run_limited(
                    [ocx.binary, *typed(reading.kept)], env=env, cwd=work
                )
            return reading, result, direct

        with concurrent.futures.ThreadPoolExecutor(min(8, os.cpu_count() or 1)) as pool:
            outcomes = list(pool.map(run, range(len(lines))))

    started: dict[str, list[tuple[str, list[str]]]] = collections.defaultdict(list)
    for name, log in logs.items():
        for call in recorded(log, queries=True):
            started[call["env"].get(LINE_VARIABLE, "none")].append((name, call["argv"]))

    problems: list[str] = []
    arrived = 0
    for index, (reading, result, direct) in enumerate(outcomes):
        line = typed(lines[index])
        answers = reading.answers
        calls = started.pop(str(index), [])
        # A log level of debug or trace may name the version on stderr.
        quiet = not any(level in word for word in line for level in ("debug", "trace"))
        if answers == "refused":
            expected: object = (64, [])
            seen: object = (result.returncode, calls)
        elif answers == "installed" and direct is None:
            expected = ([], False)
            seen = (calls, result.returncode == CRASH_EXIT)
        elif answers == "installed":
            assert direct is not None
            # A crash is no answer, also when a direct start crashes the same way.
            crashed = CRASH_EXIT in (direct.returncode, result.returncode)
            expected = (
                direct.returncode,
                direct.stdout,
                direct.stderr if quiet else "",
                [],
                False,
            )
            seen = (
                result.returncode,
                result.stdout,
                result.stderr if quiet else "",
                calls,
                crashed,
            )
        else:
            expected = (STAND_IN_EXIT, "", "", [(answers, typed(reading.kept))])
            seen = (
                result.returncode,
                result.stdout,
                result.stderr if quiet else "",
                calls,
            )
            arrived += seen == expected
        if seen != expected:
            problems.append(
                f"seed {SEED}, line {index} ({answers}): {line!r}\n  expected {expected!r}\n"
                f"  got      {seen!r}\n  stderr   {result.stderr[:400]!r}"
            )

    assert not problems, (
        f"{len(problems)} of {len(lines)} lines went wrong, {arrived} handed over\n"
        + "\n".join(problems[:5])
    )
    assert not started, f"seed {SEED}: starts that belong to no line: {dict(started)!r}"
    assert arrived == counts["handed over"]
