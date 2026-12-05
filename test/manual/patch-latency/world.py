"""Fixtures of the patch/config latency rows: a throwaway zot, one `OCX_HOME` per variant, published documents.

Everything lives under the work directory the caller names; `~/.ocx` is never read or written.
"""

from __future__ import annotations

import hashlib
import subprocess
from pathlib import Path

from src import chains, documents, zot
from src.documents import condition, rule, rule_set
from src.helpers import make_package, make_package_with_entrypoints, write_ocx_toml
from src.runner import OcxRunner

VERSION = documents.VERSION_ANNOTATION

#: Two script matchers; the second burns a 1000-iteration loop first.
SCRIPT_PLAIN = f'def match(ctx):\n    return match_version(ctx.package.annotations.get("{VERSION}"), ["17", ">=21 <25"])\n'
SCRIPT_LOOP = (
    "def match(ctx):\n    for _ in range(1000):\n        pass\n"
    f'    return match_version(ctx.package.annotations.get("{VERSION}"), ["17", ">=21 <25"])\n'
)


class World:
    def __init__(self, binary: Path, work: Path) -> None:
        self.binary = binary
        self.work = work
        self.stack = zot.start(names=("registry",))
        self.registry = f"localhost:{self.stack.ports['registry']}"
        self.publisher = self.home("publisher")
        self.scratch = work / "scratch"
        self.scratch.mkdir(parents=True, exist_ok=True)
        self._entry = None
        self._many: list = []

    def close(self) -> None:
        self.stack.stop()

    def home(self, name: str) -> OcxRunner:
        path = self.work / "homes" / name
        path.mkdir(parents=True, exist_ok=True)
        return OcxRunner(self.binary, path, self.registry)

    # -- packages and projects ------------------------------------------------

    def entry_package(self):
        """One package with an entry point, for `launcher exec` and the one-tool projects."""
        if self._entry is None:
            self._entry = make_package_with_entrypoints(
                self.publisher, "p3_entry", self.scratch, entrypoints=["hello"], bins=["hello"]
            )
        return self._entry

    def many_packages(self, count: int = 50):
        while len(self._many) < count:
            n = len(self._many)
            self._many.append(
                make_package(self.publisher, f"p3_many_{n}", "1.0.0", self.scratch, cascade=False, bins=[f"b{n}"])
            )
        return self._many[:count]

    def project(self, name: str, packages) -> Path:
        directory = self.work / "projects" / name
        directory.mkdir(parents=True, exist_ok=True)
        tools = "".join(f'tool{i} = "{pkg.fq}"\n' for i, pkg in enumerate(packages))
        write_ocx_toml(directory, f"[tools]\n{tools}")
        return directory

    def lock_and_pull(self, ocx: OcxRunner, project: Path) -> None:
        """Lock (which stamps shell consent for the directory) and pull, in `ocx`'s home."""
        for command in (["lock"], ["pull", "-g", "all"]):
            subprocess.run(
                [str(ocx.binary), *command],
                cwd=project,
                env=ocx.env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                check=True,
            )

    # -- documents ------------------------------------------------------------

    def publish_config_chain(self, prefix: str, length: int, size: int = 15, width: int = 500) -> str:
        """A linear chain of `length` `config.v2` documents of about 8 KiB each; returns the leaf reference."""
        graph = {f"d{i}": ([f"d{i - 1}"] if i else []) for i in range(length)}
        bodies = {}
        for i in range(length):
            facts = "".join(f'd{i}_k{k} = "{filler(f"{prefix}{i}-{k}", width)}"\n' for k in range(size))
            bodies[f"d{i}"] = "[facts]\n" + facts
        chain = chains.build_chain(self.publisher, prefix, graph, self.scratch / prefix, bodies=bodies)
        return chain.ref(f"d{length - 1}")

    def publish_rule_sets(self, prefix: str, documents_: list[tuple[str, dict[str, str]]]) -> list[str]:
        """Push each (TOML, scripts) as `<prefix>_<n>:1.0.0`; returns the references."""
        refs = []
        for n, (toml, scripts) in enumerate(documents_):
            ref = f"{self.registry}/{prefix}_{n}:1.0.0"
            documents.push_rule_set(self.publisher, ref, toml, self.scratch / f"{prefix}_{n}", scripts=scripts)
            refs.append(ref)
        return refs


def point_at_sources(ocx: OcxRunner, sources: list[str]) -> None:
    """Name rule-set sources in the home's config tier and pin them with one `patch sync`."""
    chains.write_facts(ocx, {}, sources)
    ocx.run("patch", "sync", format=None)


def filler(seed: str, length: int) -> str:
    """`length` hex characters that do not compress, distinct per seed."""
    text, block = "", hashlib.sha256(seed.encode()).hexdigest()
    while len(text) < length:
        text += block
        block = hashlib.sha256(block.encode()).hexdigest()
    return text[:length]


def declarative_rules(salt: str, count: int, registry: str, *, indexable: bool = False) -> list[str]:
    """Rules whose two `when` matchers are both evaluated and never match.

    A `version` matcher on the version annotation that admits every package, then an identifier glob that never
    matches. `indexable` gives that glob a literal prefix, which a field index can use; the default
    (`*/nomatch…`) has none, which is the shape the measurements of ADR 13.1 used.
    """
    rules = []
    for n in range(count):
        pattern = f"{registry}/nomatch{salt}x{n}*" if indexable else f"*/nomatch{salt}x{n}"
        rules.append(
            rule(
                f"r{salt}x{n}",
                [f"{registry}/companion/c{n}:1", f"{registry}/companion/d{n}:2"],
                [
                    condition(f"annotation:{VERSION}", "version", [">=1.0 <3", "4", "5.1.2"]),
                    condition("package:identifier", "glob", [pattern, f"ghcr.io/x/p{n}"]),
                ],
                unless=[condition("fact:team", "literal", ["a", "b"])],
                mode="optional",
            )
        )
    return rules


def rule_document(salt: str, count: int, registry: str, *, indexable: bool = False) -> tuple[str, dict[str, str]]:
    return rule_set(*declarative_rules(salt, count, registry, indexable=indexable)), {}


def scripted_document(registry: str) -> tuple[str, dict[str, str]]:
    """10 rules, 2 of them script matchers (never matching), 8 declarative."""
    rules = declarative_rules("sl", 8, registry)
    for n, name in enumerate(("m1", "m2")):
        rules.append(rule(f"script{n}", [f"{registry}/companion/s{n}:1"], [condition(None, "script", script=f"{name}.star")], mode="optional"))
    return rule_set(*rules), {"m1.star": SCRIPT_PLAIN, "m2.star": SCRIPT_LOOP}
