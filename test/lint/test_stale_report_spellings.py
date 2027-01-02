# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The hand-written docs hold no retired report spelling.

One table of rows ``(files, pattern, why, sample)``: a row bans a regex in the files its glob
matches under ``website/src/content/docs``. The ``sample`` is a planted line the pattern must hit,
so a pattern that matches nothing cannot pass. A floor on files read keeps a glob that matches
nothing from passing too.
"""

from __future__ import annotations

import re

import pytest

from src.helpers import PROJECT_ROOT

_DOCS = PROJECT_ROOT / "website" / "src" / "content" / "docs"

# Every hand-written page. Generated pages state config-file wording that is true, so they are not swept.
WIDE = "**/*.md*"
_GENERATED = ("reference/command-line/", "reference/environment.md", "changelog.md")

# Files at the time of writing: 32 guides and 120 hand-written pages. GUIDE_FLOOR sits two below the guide count,
# WIDE_FLOOR ten below the page count.
GUIDE_GLOB = "guides/*.md*"
GUIDE_FLOOR = 30
WIDE_FLOOR = 110

ROWS: tuple[tuple[str, str, str, str], ...] = (
    (
        WIDE,
        r"\bverified_by\b",
        "the signer list of a layer or rule set is `signer_identities`",
        "listed under `verified_by`, as the signer",
    ),
    (
        WIDE,
        r"deduplicated\[\]",
        "`config why` names the list `deduplicated_repositories`",
        "`pins[]` and `deduplicated[]` belong to `config why`",
    ),
    (
        "guides/*.md*",
        r"`drift` field",
        "a config layer entry carries `status`; `drift` is only the top-level flag",
        "Its `drift` field reads `unchanged`",
    ),
    (
        "guides/*.md*",
        r"`reason` says",
        "a blocked successor carries `message`, not `reason`",
        "Every candidate needs a higher version. `reason` says which version.",
    ),
    (
        WIDE,
        r"JSON (of|record of) kind",
        "the launch-record tag key is `type`",
        "Its record is JSON of kind `direct`.",
    ),
    (
        "guides/*.md*",
        r"logs a warning and is read as",
        "an unrecognized `OCX_` value exits 78 naming the variable",
        "such as `skip` logs a warning and is read as `false`",
    ),
    (
        "guides/*.md*",
        r"A bad value in an environment variable is logged at debug level",
        "an invalid `OCX_` variable of the update section exits 78",
        "A bad value in an environment variable is logged at debug level.",
    ),
    (
        WIDE,
        r"\baliases_written\b",
        'the bare-track key of a push report is `default_tags_written`',
        'reports the bare track as `aliases_written`.',
    ),
    (
        WIDE,
        r"\brekor_log_index\b",
        'a signature entry carries `transparency_log_index`',
        'neither `signed_at` nor `rekor_log_index`,',
    ),
    (
        WIDE,
        r"\bsidecar_(tag|digest|conflicts|requires_signature)\b|\bcopied_sidecar_count\b",
        'reports name the tag `cosign_tag`, `cosign_tag_digest`, `cosign_tag_conflicts`, `copied_cosign_tag_count`',
        'Accepts with `--key`, `discovery_method` `sidecar_tag`',
    ),
    (
        WIDE,
        r"summary\.verification",
        'the listing root carries `verification`',
        "The listing's own `summary.verification` field",
    ),
    (
        "integration/registry-auth-recipes.mdx",
        r"unless you pass `--no-verify`",
        '`login` probes unless you pass `--no-probe`',
        'first unless you pass `--no-verify`.',
    ),
    (
        WIDE,
        r"select\(\.namespace",
        'an integration row carries `integration_key`',
        '`.integrations[] | select(.namespace=="x")`',
    ),
    (
        WIDE,
        r"same `namespace`",
        'an integration row carries `integration_key`',
        'two rows with the same `namespace` and',
    ),
    (
        "publishing/announce.mdx",
        r"dropped the connection after accepting",
        'a connection dropped after it was accepted exits 75',
        '5xx other than 502, dropped the connection after accepting it, or',
    ),
    (
        "reference/env-composition.md",
        r"declare the same namespace",
        'the declared key is the integration key',
        'Two packages that declare the same namespace produce',
    ),
    (
        "reference/env-composition.md",
        r"namespaces within one package",
        'the declared key is the integration key',
        "and namespaces within one package's contribution are",
    ),
    (
        WIDE,
        r"\breason_kind\b",
        'a refused row names its stable slug `detail`',
        'each refused row carries `reason_kind` and `message`',
    ),
    (
        WIDE,
        r"only on `cached` rows",
        'a pull dry run reports `unchanged`, not `cached`',
        'present only on `cached` rows.',
    ),
    (
        WIDE,
        r"Reported as `absent`",
        'a pruned-tag report says `unchanged`',
        'Reported as `absent` |',
    ),
    (
        WIDE,
        r"(record|is) of kind",
        'the launch-record tag key is `type`',
        'a `NAME.launch` record of kind `deferred`, which',
    ),
    (
        WIDE,
        r"of kind `toolchain`",
        'the launch-record tag key is `type`',
        'a record `<name>.launch` of kind `toolchain`, the',
    ),
    (
        WIDE,
        r"record: kind <code>",
        'the launch-record tag key is `type`',
        'its record: kind <code>toolchain</code>, the tier',
    ),
    (
        WIDE,
        r"as kind `launchers`",
        'the clean report kind is `launcher`',
        'reports each retired directory as kind `launchers`.',
    ),
    (
        WIDE,
        r"\bbundle_digest\b",
        'an attestation report names the payload digest `payload_digest`',
        'the leg reports a `bundle_digest` per tag',
    ),
    (
        "explanation/configuration.mdx",
        r"logs a warning and uses its default",
        "a public `OCX_*` boolean outside both lists exits 78 naming the variable",
        "Every other boolean variable logs a warning and uses its default.",
    ),
    (
        "explanation/toolchain-activation.mdx",
        r"falls through to the next rung",
        "an unrecognized `OCX_TOOLCHAIN_ACTIVATE` or `OCX_TOOLCHAIN_PINNED` value exits 78",
        "it warns on stderr and falls through to the next rung, exit 0:",
    ),
    (
        "explanation/toolchain-activation.mdx",
        r"parse leniently",
        "the two variables are strict: an unparseable value exits 78",
        "Both variables parse leniently, on purpose.",
    ),
    (
        "explanation/deferred-packages.mdx",
        r"ignored with a warning",
        "an unrecognized `OCX_LAZY_MODE` value exits 78 naming the variable",
        "An unrecognized value is ignored with a warning, the same as",
    ),
    (
        "integration/github-actions.mdx",
        r"ignored with a warning",
        "a negative or non-numeric `OCX_JOBS` exits 78 naming the variable",
        "A negative or non-numeric value is ignored with a warning, and",
    ),
    (
        "explanation/managed-configuration.md",
        r"never fails a command either",
        "an invalid `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE` or `OCX_UPDATE_CHECK_INTERVAL` exits 78",
        "[`[update]`][config-update] never fails a command either. An",
    ),
)


def _files(glob: str) -> list:
    found = sorted(_DOCS.glob(glob))
    if glob == WIDE:
        found = [p for p in found if not str(p.relative_to(_DOCS)).startswith(_GENERATED)]
    return found


def _hits(rows: tuple[tuple[str, str, str, str], ...]) -> tuple[list[str], dict[str, int]]:
    hits: list[str] = []
    read: dict[str, set] = {}
    for glob, pattern, why, _ in rows:
        rx = re.compile(pattern)
        for path in _files(glob):
            read.setdefault(glob, set()).add(path)
            for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                if rx.search(line):
                    hits.append(f"{path.relative_to(_DOCS)}:{n}: /{pattern}/ ({why})")
    return hits, {glob: len(files) for glob, files in read.items()}


@pytest.mark.parametrize("row", ROWS, ids=[r[1] for r in ROWS])
def test_pattern_hits_its_planted_sample(row: tuple[str, str, str, str]) -> None:
    assert re.search(row[1], row[3]), f"pattern {row[1]!r} misses its own sample"


def test_guides_hold_no_retired_report_spelling() -> None:
    hits, read = _hits(ROWS)
    assert read[GUIDE_GLOB] >= GUIDE_FLOOR, f"the guides rows read {read[GUIDE_GLOB]} files; the floor is {GUIDE_FLOOR}"
    assert read[WIDE] >= WIDE_FLOOR, f"the wide rows read {read[WIDE]} files; the floor is {WIDE_FLOOR}"
    assert not hits, "retired report spellings in the docs:\n" + "\n".join(hits)


_CONFIG_CONTROLS = ("integration/proxy-and-ca.mdx", "explanation/managed-configuration.md")


def test_config_value_lines_stay_unmatched() -> None:
    """A config-value sentence ("ignored with a warning") is true as written: no row may cover its file."""
    for page in _CONFIG_CONTROLS:
        lines = [
            line for line in (_DOCS / page).read_text(encoding="utf-8").splitlines()
            if re.search(r"ignored with a warning", line, re.IGNORECASE)
        ]
        assert lines, f"{page} lost its control sentence; pick another"
        for glob, pattern, _, _ in ROWS:
            if any(re.search(pattern, line, re.IGNORECASE) for line in lines):
                assert _DOCS / page not in _files(glob), f"{glob} /{pattern}/ covers {page}, where the sentence is true"


# Required sentences: `(file, pattern, why)`. The first row is the one under test; the second
# names a page that must not hold it, so the check can go red.
REQUIRED: tuple[tuple[str, str, str], ...] = (
    (
        "guides/pin-signer-identity.mdx",
        r"warns on stderr",
        "a project `ocx.toml` warns about an unknown key under `[trust]`",
    ),
    (
        "guides/pin-signer-identity.mdx",
        r"In a project `ocx\.toml`, OCX warns on stderr and names each unknown key under `\[trust\]`",
        "the warning is tied to the project `ocx.toml` and the `[trust]` table",
    ),
    (
        "guides/pin-signer-identity.mdx",
        r"the user and system `config\.toml` files stay quiet",
        "the user and system config files stay quiet",
    ),
)
_CONTROL_FILE = "guides/authenticate.mdx"


def _missing(rows: tuple[tuple[str, str, str], ...]) -> list[str]:
    return [
        f"{file}: /{pattern}/ ({why})"
        for file, pattern, why in rows
        if not re.search(pattern, (_DOCS / file).read_text(encoding="utf-8"))
    ]


def test_the_trust_guide_says_ocx_warns_about_an_unknown_trust_key() -> None:
    assert not _missing(REQUIRED), "required sentence missing:\n" + "\n".join(_missing(REQUIRED))
    # Negative control: the same pattern is absent from another guide, so the check can go red.
    control = tuple((_CONTROL_FILE, p, w) for _, p, w in REQUIRED)
    assert _missing(control), f"{_CONTROL_FILE} holds the pattern; the control cannot go red"
