from __future__ import annotations

import dataclasses
import functools
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any, ClassVar

from src import conformance

# ---------------------------------------------------------------------------
# Platform helpers
# ---------------------------------------------------------------------------


def ocx_command() -> Path:
    """The ``ocx`` under test: ``OCX_COMMAND``, else the prebuilt ``test/bin/ocx``."""
    if env_path := os.environ.get("OCX_COMMAND"):
        return Path(env_path)
    binary = Path(__file__).resolve().parents[1] / "bin" / "ocx"
    return binary.with_suffix(".exe") if sys.platform == "win32" else binary


@functools.cache
def current_platform() -> str:
    """The host platform in OCI format (e.g. ``linux/amd64``), as the binary under test reports it.

    Never from Python: on Windows ``platform.machine()`` asks WMI and, on a timeout, falls back to
    ``PROCESSOR_ARCHITECTURE`` and caches that per process. An x64 interpreter emulated on an arm64
    runner then answers ``amd64`` in one xdist worker, which publishes fixtures the arm64 ``ocx`` never selects.
    """
    with tempfile.TemporaryDirectory() as home:
        about = OcxRunner(ocx_command(), Path(home), "localhost:0").json("--offline", "about")
    host = about["platforms"][0]
    return f"{host['os']}/{host['architecture']}"


def registry_dir(registry: str) -> str:
    """Filesystem-safe registry name (mirrors ocx's relaxed-slug: keep ``[a-zA-Z0-9._-]``)."""
    return re.sub(r"[^a-zA-Z0-9._-]", "_", registry)


# ---------------------------------------------------------------------------
# PackageInfo
# ---------------------------------------------------------------------------


@dataclasses.dataclass
class PackageInfo:
    """Metadata for a test package that has been pushed to the registry."""

    repo: str
    tag: str
    short: str
    fq: str
    content_dir: Path
    marker: str
    platform: str


# ---------------------------------------------------------------------------
# OcxRunner
# ---------------------------------------------------------------------------


class OcxRunner:
    """Wraps the ocx binary with per-test environment isolation.

    Each instance carries its own minimal environment so tests never
    leak host state into ocx.
    """

    limited: ClassVar[Callable[..., subprocess.CompletedProcess[str]] | None] = None
    """Runs ``(command, env=, stdin=)`` under a time limit; ``test/conftest.py`` sets it for the modules that ask."""

    def __init__(self, binary: Path, ocx_home: Path, registry: str):
        self.binary = binary
        self.registry = registry
        self.ocx_home = ocx_home
        self.env: dict[str, str] = {
            "OCX_HOME": str(ocx_home),
            "OCX_DEFAULT_REGISTRY": registry,
            "OCX_INSECURE_REGISTRIES": registry,
            "PATH": os.environ.get("PATH", ""),
            "HOME": os.environ.get("HOME", str(Path.home())),
            # Point `dirs::config_dir()` at an empty per-runner directory so
            # the host's own `~/.config/ocx/config.toml` (the user config tier)
            # never merges into a test run. `HOME` stays real — several suites
            # override it themselves for shell-activation work — and this is
            # the narrower lever that closes the config-tier leak without
            # touching them.
            "XDG_CONFIG_HOME": str(ocx_home / "xdg"),
        }
        # Windows needs these for subprocess spawning and executable resolution
        for key in ("SYSTEMROOT", "TEMP", "TMP", "PATHEXT"):
            if key in os.environ:
                self.env[key] = os.environ[key]

    def run(
        self,
        *args: str,
        format: str | None = "json",
        check: bool = True,
        log_level: str | None = None,
        env_overrides: dict[str, str] | None = None,
        env_overlay: dict[str, str] | None = None,
        stdin: str | None = None,
    ) -> subprocess.CompletedProcess[str]:
        """Run ocx with the given arguments.

        ``env_overrides`` / ``env_overlay`` add or override entries on top of
        the runner's isolated environment for a single invocation without
        mutating ``self.env`` — use this for per-test secrets like
        ``OCX_IDENTITY_TOKEN`` so each call site does not have to spell out the
        full ``{**ocx.env, ...}`` merge. (Two aliases exist for historical
        reasons; both are applied.) ``stdin`` is forwarded to the subprocess as
        ``input=`` so callers can drive flows that read from standard input
        (e.g. the ``--identity-token-stdin`` sign path).
        """
        cmd: list[str] = [str(self.binary)]
        if format:
            cmd += ["--format", format]
        if log_level:
            cmd += ["--log-level", log_level]
        cmd += list(args)
        env = {**self.env, **(env_overrides or {}), **(env_overlay or {})}
        # `input=None` INHERITS fd 0 — it does not close it. A test that passes
        # no `stdin` therefore handed every ocx subprocess the developer's
        # terminal, and any command that reads it from a background process
        # group takes SIGTTIN: the whole run stops with `suspended (tty input)`
        # and no test names itself. `capture_output` covers only fd 1 and 2, so
        # nothing above closed this. Tests that genuinely drive stdin pass
        # `stdin=` and get `input=` as before; everything else gets /dev/null,
        # which is what a CI runner already provides and what makes a local run
        # behave the same way.
        streams: dict[str, Any] = {"input": stdin} if stdin is not None else {"stdin": subprocess.DEVNULL}
        if self.limited is not None:
            result = self.limited(cmd, env=env, stdin=stdin)
            # The line ends that the text mode below gives.
            result.stdout, result.stderr = (text.replace("\r\n", "\n") for text in (result.stdout, result.stderr))
        else:
            # ocx writes UTF-8 on every platform; `text=True` alone decodes with the locale's
            # codepage, which on Windows turns tree glyphs and other non-ASCII output into mojibake.
            result = subprocess.run(
                cmd,
                capture_output=True,
                encoding="utf-8",
                env=env,
                check=False,
                **streams,
            )
        if format == "json":
            conformance.observe(args, result.stdout, result.returncode)
        if check and result.returncode != 0:
            raise AssertionError(
                f"ocx {' '.join(args)} failed (rc={result.returncode})\n"
                f"stderr: {result.stderr.strip()}"
            )
        return result

    def json(self, *args: str, **kwargs: Any) -> Any:
        """Run ocx and parse stdout as JSON."""
        result = self.run(*args, format="json", **kwargs)
        return json.loads(result.stdout)

    def plain(self, *args: str, **kwargs: Any) -> subprocess.CompletedProcess[str]:
        """Run ocx without ``--format`` (plain text output)."""
        return self.run(*args, format=None, **kwargs)
