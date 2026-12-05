"""Config-chain graphs, host config and facts writers, and legacy payloads for the v2 acceptance modules.

A graph is a dict `{"leaf": ["unit", "org"], "unit": ["org"], "org": []}`: each
key is a `config.v2` document, each value its `extends` list in order. An entry
`"org@pin"` extends the base by digest instead of by tag, so a pin shows up in
`ocx config why`.
"""

from __future__ import annotations

import graphlib
import json
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

from src import documents
from src.runner import OcxRunner


@dataclass
class Chain:
    """A pushed graph: node name -> reference/digest, plus the repository prefix used."""

    prefix: str
    references: dict[str, str] = field(
        default_factory=dict
    )  # name -> `registry/repo:tag`
    digests: dict[str, str] = field(default_factory=dict)  # name -> manifest digest

    def ref(self, name: str) -> str:
        return self.references[name]


def _nodes(graph: Mapping[str, Sequence[str]]) -> dict[str, list[str]]:
    return {name: [b.split("@")[0] for b in bases] for name, bases in graph.items()}


def build_chain(
    ocx: OcxRunner,
    prefix: str,
    graph: Mapping[str, Sequence[str]],
    directory: Path,
    *,
    versions: Mapping[str, str] | None = None,
    rolling: Sequence[str] = (),
    bodies: Mapping[str, str] | None = None,
) -> Chain:
    """Push every node of `graph` bases first (cycles raise). `versions` name each node's primary tag (default `1.0.0`).

    `rolling` lists nodes pushed with `--cascade` (their major/minor tags then
    move on each push). `bodies` adds raw TOML per node, appended after the
    generated `extends`.
    """
    chain = Chain(prefix)
    registry = ocx.registry
    for name in graphlib.TopologicalSorter(_nodes(graph)).static_order():
        tag = (versions or {}).get(name, "1.0.0")
        repo = f"{prefix}_{name}"
        extends = []
        for base in graph[name]:
            base_name, _, pin = base.partition("@")
            base_repo = repo_of(chain, base_name)
            suffix = (
                f"@{chain.digests[base_name]}"
                if pin
                else f":{tag_of(chain, base_name)}"
            )
            extends.append(f"{registry}/{base_repo}{suffix}")
        toml = (f"extends = {json.dumps(extends)}\n" if extends else "") + (
            bodies or {}
        ).get(name, "")
        ref = f"{registry}/{repo}:{tag}"
        documents.push_config_v2(
            ocx, ref, toml, _scratch(directory, name), cascade=name in rolling
        )
        chain.references[name] = ref
        chain.digests[name] = _digest(registry, repo, tag)
    return chain


def repo_of(chain: Chain, name: str) -> str:
    return chain.references[name].split("/", 1)[1].rsplit(":", 1)[0]


def tag_of(chain: Chain, name: str) -> str:
    return chain.references[name].rsplit(":", 1)[1]


def _scratch(directory: Path, name: str) -> Path:
    path = directory / name
    path.mkdir(parents=True, exist_ok=True)
    return path


def _digest(registry: str, repo: str, tag: str) -> str:
    from src.registry import fetch_manifest_digest

    return fetch_manifest_digest(registry, repo, tag)


def diamond(leaf: str = "leaf") -> dict[str, list[str]]:
    """The classic diamond: leaf -> (left, right) -> base."""
    return {"base": [], "left": ["base"], "right": ["base"], leaf: ["left", "right"]}


# --- host config and facts ---------------------------------------------------


def toml_facts(facts: Mapping[str, str]) -> str:
    return "[facts]\n" + "".join(f"{k} = {json.dumps(v)}\n" for k, v in facts.items())


def toml_sources(sources: Sequence[str]) -> str:
    return f"[patches]\nsources = {json.dumps(list(sources))}\n"


def write_home_config(ocx: OcxRunner, body: str) -> Path:
    """Write `$OCX_HOME/config.toml` (the host-local tier facts are honoured in)."""
    path = ocx.ocx_home / "config.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")
    return path


def write_facts(
    ocx: OcxRunner, facts: Mapping[str, str], sources: Sequence[str] = ()
) -> Path:
    """Host facts (and optionally rule-set sources) in the `$OCX_HOME` config tier."""
    return write_home_config(
        ocx, toml_facts(facts) + (toml_sources(sources) if sources else "")
    )


def seed_managed(ocx: OcxRunner, reference: str) -> None:
    """Point the host at a managed-config seed (`OCX_MANAGED_CONFIG`) for every later call."""
    ocx.env["OCX_MANAGED_CONFIG"] = reference


# --- legacy line -------------------------------------------------------------


def legacy_payload(successor: str | None = None, extra: str = "") -> str:
    """A legacy `config.toml` payload; `successor` adds `[[successor]]`, the pointer to the v2 line."""
    body = extra
    if successor:
        body += f'\n[[successor]]\nsource = "{successor}"\n'
    return body or "# legacy managed config\n"


def push_legacy_line(
    ocx: OcxRunner,
    ref: str,
    directory: Path,
    *,
    successor: str | None = None,
    extra: str = "",
    **kwargs,
):
    """Push a legacy package-line config (`config push --legacy-package`)."""
    return documents.push_config_v2(
        ocx, ref, legacy_payload(successor, extra), directory, legacy=True, **kwargs
    )
