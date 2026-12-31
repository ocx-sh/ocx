# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Fixtures for starting a home launcher against a stand-in ``ocx``.

A home launcher (``package``, ``deferred`` or ``toolchain`` kind) builds a frozen argv for
``ocx`` and replaces itself with it. The stand-in is that ``ocx``: it appends one JSON line per
start to a log (argv, environment, working directory, standard input) and exits with a set code.
``write_stub_ocx`` writes it as a script (POSIX only). Windows refuses a batch file, so
``build_recorder`` compiles the same program as a native ``.exe``. Both take the same settings and
record the same fields, which ``stub_calls`` reads back.
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from src.helpers import make_package_with_entrypoints
from src.runner import OcxRunner

DEPTH_VAR = "__OCX_LAUNCHER_DEPTH"

_GENERATION = re.compile(r"[0-9a-f]{16}")

_STUB_PY = """\
import json, os, select, sys, time

argv = [os.fsencode(arg) for arg in sys.argv[1:]]
env = dict(os.environb)
env.pop(b"PYTHONCOERCECLOCALE", None)


def text(data):
    try:
        return data.decode()
    except UnicodeDecodeError:
        return {"hex": data.hex()}


def read_input():
    if os.isatty(0):
        return None
    data, deadline = b"", time.monotonic() + 10
    while (left := deadline - time.monotonic()) > 0 and select.select([0], [], [], left)[0]:
        chunk = os.read(0, 65536)
        if not chunk:
            break
        data += chunk
    return data


query = VERSION is not None and argv in ([b"--format", b"json", b"version"], [b"version"])
# A query must not take input meant for the next start, and neither must a program that hands it on.
received = None if query or INSTALLED is not None else read_input()
line = json.dumps({
    "argv": [text(arg) for arg in argv],
    "env": {os.fsdecode(key): text(value) for key, value in env.items()},
    "cwd": text(os.getcwdb()),
    "stdin": None if received is None else text(received),
}) + "\\n"
log = os.open(LOG, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o644)
os.write(log, line.encode())
os.close(log)
if query:
    print(VERSION if argv[0] == b"version" else json.dumps({"schema_version": 2, "version": VERSION}))
    sys.exit(0)
if INSTALLED is not None:
    env.pop(b"__OCX_HANDOVER", None)
    os.execve(INSTALLED, [INSTALLED, *argv], env)
sys.exit(int(env.get(b"RECORDER_EXIT") or EXIT))
"""


def python_script(path: Path, source: str) -> Path:
    """Write an executable Python program that gets its environment exactly as it was sent.

    A shell between would add ``PWD``; Python in the C locale adds ``LC_CTYPE`` unless told not to
    (the variable that tells it is the one extra, and the program drops it).
    """
    python = os.path.realpath(sys.executable)
    first = f"#!/usr/bin/env -S PYTHONCOERCECLOCALE=0 {python} -s -S -P\n"
    assert " " not in python and len(first) < 256, f"the interpreter path does not fit a shebang line: {python}"
    path.write_text(first + source, encoding="utf-8")
    path.chmod(0o755)
    return path


def write_stub_ocx(
    directory: Path,
    name: str = "ocx",
    *,
    version: str | None = None,
    exit_code: int = 0,
    log: Path | None = None,
    installed: Path | None = None,
) -> tuple[Path, Path]:
    """Write the stand-in ``ocx`` as ``directory/name``; return ``(stub, log)``.

    ``version`` answers ``--format json version`` and ``version`` (exit 0); ``None`` treats them
    like any call. Every other call exits ``exit_code``, or ``$RECORDER_EXIT`` when set. With
    ``installed`` it records, drops the handover marker and becomes that program.
    """
    directory.mkdir(parents=True, exist_ok=True)
    log = log or directory / "stub-calls.jsonl"
    constants = (
        f"VERSION = {version!r}\nEXIT = {exit_code!r}\nLOG = {os.fsencode(log)!r}\n"
        f"INSTALLED = {None if installed is None else os.fsencode(installed)!r}\n"
    )
    return python_script(directory / name, constants + _STUB_PY), log


def _decoded(value: Any) -> Any:
    """``value`` with each ``{"hex": …}`` back as text, bytes that are not UTF-8 as surrogates."""
    if isinstance(value, dict):
        if value.keys() == {"hex"}:
            return bytes.fromhex(value["hex"]).decode("utf-8", "surrogateescape")
        return {key: _decoded(item) for key, item in value.items()}
    return [_decoded(item) for item in value] if isinstance(value, list) else value


def stub_calls(log: Path) -> list[dict]:
    """Every start the stand-in recorded, in order; empty when it never ran.

    ``argv``, ``env``, ``cwd`` and ``stdin`` (``None``: a terminal, a version query or a program
    that hands on), plus ``depth``, ``global`` and ``project`` read from ``env``.
    """
    if not log.exists():
        return []
    # Not ``splitlines``: the compiled stand-in writes U+2028 as it is.
    calls = [_decoded(json.loads(line)) for line in log.read_text(encoding="utf-8").split("\n") if line]
    for call in calls:
        env = call["env"]
        call["depth"], call["global"], call["project"] = (
            env.get(key) for key in (DEPTH_VAR, "OCX_GLOBAL", "OCX_PROJECT")
        )
    return calls


def launcher_env(ocx: OcxRunner, **extra: str | None) -> dict[str, str]:
    """The runner env without a depth counter; ``extra`` sets a variable, ``None`` removes it."""
    env = dict(ocx.env)
    env.pop(DEPTH_VAR, None)
    for key, value in extra.items():
        if value is None:
            env.pop(key, None)
        else:
            env[key] = value
    return env


def run_launcher(
    launcher: Path, *args: str, env: dict[str, str], cwd: Path | None = None
) -> subprocess.CompletedProcess[str]:
    """Start a launcher file directly, bounded so a loop fails instead of hanging."""
    return subprocess.run(
        [str(launcher), *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        env=env,
        timeout=30,
        check=False,
    )


def only_generation(parent: Path) -> Path:
    """The single ``<G>`` (16 hex) child of a ``launchers/`` directory."""
    children = sorted(parent.iterdir()) if parent.is_dir() else []
    assert len(children) == 1 and _GENERATION.fullmatch(children[0].name), (
        f"{parent} must hold exactly one 16-hex generation directory; got {[c.name for c in children]}"
    )
    return children[0]


@dataclass(frozen=True)
class InstalledLauncher:
    launcher: Path
    package_root: Path

    @property
    def record(self) -> Path:
        return self.launcher.with_suffix(".launch")


def install_entrypoint_package(
    ocx: OcxRunner,
    repo: str,
    tmp_path: Path,
    name: str = "hello",
    *,
    entrypoint: dict | None = None,
) -> InstalledLauncher:
    """Publish and install a package with one entry point; return its launcher file.

    ``entrypoint`` is the entry point's value object (``command``, ``args``); omitted, it
    dispatches to the package binary of the same name.
    """
    pkg = make_package_with_entrypoints(
        ocx,
        repo,
        tmp_path,
        entrypoints={name: entrypoint} if entrypoint is not None else [name],
        bins=[name],
    )
    ocx.plain("package", "install", "--select", pkg.short)
    root = Path(ocx.json("package", "which", pkg.short)["items"][0]["path"])
    launcher = only_generation(root / "launchers") / (
        name + ".exe" if sys.platform == "win32" else name
    )
    assert launcher.is_file(), f"the package must publish a launcher at {launcher}"
    return InstalledLauncher(launcher=launcher, package_root=root)


_RECORDER_RS = r'''
use std::io::{IsTerminal, Read, Write};
use std::time::{Duration, Instant};
fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
fn value(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => q(s),
        Err(_) => format!("{{\"hex\":\"{}\"}}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
    }
}
fn read_input() -> String {
    if std::io::stdin().is_terminal() {
        return "null".into();
    }
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 65536];
        while let Ok(read @ 1..) = std::io::stdin().read(&mut chunk) {
            if send.send(chunk[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let (mut data, deadline) = (Vec::new(), Instant::now() + Duration::from_secs(10));
    while let Ok(chunk) = receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        data.extend(chunk);
    }
    value(&data)
}
fn main() {
    let me = std::env::current_exe().expect("own path");
    let config = std::fs::read_to_string(me.with_extension("cfg")).unwrap_or_default();
    let mut config = config.lines().map(str::to_owned);
    let mut setting = || config.next().unwrap_or_default();
    let (version, exit, log, installed) = (setting(), setting(), setting(), setting());
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let words: Vec<&[u8]> = args.iter().map(|a| a.as_encoded_bytes()).collect();
    let text = words == [b"version".as_slice()];
    let query = !version.is_empty() && (text || words == [b"--format".as_slice(), b"json", b"version"]);
    let input = if query || !installed.is_empty() { "null".into() } else { read_input() };
    let argv: Vec<String> = words.iter().map(|a| value(a)).collect();
    // `=C:` and its like are not variables a caller sets.
    let env: Vec<String> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v))
        .filter(|(k, _)| !k.starts_with('='))
        .map(|(k, v)| {
            // OCX names are upper-cased for the readers of this file; the rest stay as they arrived.
            let upper = k.to_uppercase();
            let k = if upper.starts_with("OCX_") || upper.starts_with("__OCX_") { upper } else { k };
            format!("{}:{}", q(&k), value(v.as_encoded_bytes()))
        })
        .collect();
    let cwd = std::env::current_dir().expect("working directory");
    let line = format!(
        "{{\"argv\":[{}],\"env\":{{{}}},\"cwd\":{},\"stdin\":{input}}}\n",
        argv.join(","),
        env.join(","),
        value(cwd.as_os_str().as_encoded_bytes()),
    );
    let log = if log.is_empty() { me.with_extension("log") } else { log.into() };
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).expect("open the log");
    // One write, so lines of programs that run at once stay whole.
    f.write_all(line.as_bytes()).expect("write the log");
    if query {
        if text {
            println!("{version}");
        } else {
            println!("{{\"schema_version\": 2, \"version\": {}}}", q(&version));
        }
        return;
    }
    if !installed.is_empty() {
        // Windows has no `exec`: wait and pass the exit code on.
        let status = std::process::Command::new(installed)
            .args(&args)
            .env_remove("__OCX_HANDOVER")
            .status()
            .expect("start the installed ocx");
        std::process::exit(status.code().unwrap_or(1));
    }
    let code = std::env::var("RECORDER_EXIT").ok().or(Some(exit)).and_then(|v| v.parse().ok()).unwrap_or(0);
    std::process::exit(code);
}
'''


# The first `rustc` call may make the `rustup` proxy install a toolchain, and two installs into one
# `RUSTUP_HOME` collide, so one process at a time compiles, whatever the program; the rest wait.
_BUILD_LOCK = "ocx-native-build.lock"
_BUILD_WAIT = 1500  # seconds a waiter gives the builder: a cold toolchain install plus the compile
_BUILD_STALE = 1200  # a lock file older than this belongs to a builder that died


def _take_over_stale(lock: Path) -> None:
    """Remove ``lock`` if it is stale; of several waiters that all saw it stale, only one gets to."""
    private = lock.with_name(f"{lock.name}.{os.getpid()}.stale")
    try:
        os.rename(lock, private)  # one rename of a given file succeeds; the others find it gone
    except OSError:
        return
    if time.time() - private.stat().st_mtime > _BUILD_STALE:
        private.unlink()
        return
    # A fresh lock another waiter created in between: put it back (a link never replaces) and keep waiting.
    with contextlib.suppress(OSError):
        os.link(private, lock)
    private.unlink(missing_ok=True)


def _wait_for_exclusive_build(lock: Path, exe: Path) -> str | None:
    """Take ``lock`` (exclusive create) and return its owner token; ``None`` when ``exe`` appeared while waiting."""
    token = f"{os.getpid()}-{time.time_ns()}"
    deadline = time.monotonic() + _BUILD_WAIT
    while not exe.is_file():
        try:
            fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
            with os.fdopen(fd, "w", encoding="utf-8") as handle:
                handle.write(token)
            return token
        except (FileExistsError, PermissionError):  # Windows refuses a name whose file is being removed
            with contextlib.suppress(OSError):
                if time.time() - lock.stat().st_mtime > _BUILD_STALE:
                    _take_over_stale(lock)
                    continue
        assert time.monotonic() < deadline, f"another process holds {lock} and never published {exe}"
        time.sleep(0.5)
    return None


def _release_build_lock(lock: Path, token: str) -> None:
    """Remove ``lock`` only if it is still ours: a waiter may have taken over a lock it judged stale."""
    with contextlib.suppress(OSError):
        if lock.read_text(encoding="utf-8") == token:
            lock.unlink()


def compile_native(stem: str, source: str) -> Path:
    """Compile a Rust program once per machine; return the shared ``<stem>.exe``. Needs ``rustc`` on ``PATH``.

    The build sits in a source-hash directory under the temp directory, so every xdist worker and module
    shares it, and one process compiles at a time (a rustup toolchain install must not run twice at once).
    The compile writes a private name and publishes with one rename.
    """
    rustc = shutil.which("rustc")
    assert rustc, f"the {stem} is compiled with rustc, which is not on PATH"
    key = hashlib.sha256(source.encode()).hexdigest()[:16]
    root = Path(tempfile.gettempdir()) / f"ocx-{stem}-{key}"
    exe = root / f"{stem}.exe"
    if exe.is_file():
        return exe
    root.mkdir(parents=True, exist_ok=True)
    lock = root.parent / _BUILD_LOCK
    token = _wait_for_exclusive_build(lock, exe)
    if token is None:
        return exe
    written = root / f"{stem}-{os.getpid()}.rs"
    staged = root / f"{stem}-{os.getpid()}.exe.tmp"
    try:
        if exe.is_file():
            return exe
        written.write_text(source, encoding="utf-8")
        built = subprocess.run(
            [rustc, "--edition", "2021", "-O", "--crate-type", "bin", "-o", str(staged), str(written)],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            timeout=_BUILD_STALE - 60,
            check=False,
        )
        assert built.returncode == 0, f"compiling the {stem} failed:\n{built.stderr}"
        os.replace(staged, exe)
        return exe
    finally:
        written.unlink(missing_ok=True)
        staged.unlink(missing_ok=True)
        _release_build_lock(lock, token)


def build_recorder() -> Path:
    """Compile the stand-in ``ocx``, the Windows counterpart of ``write_stub_ocx``; return ``recorder.exe``.

    Without settings it appends to ``<exe>.log`` beside the file it ran as and exits
    ``$RECORDER_EXIT`` (default 0). Copy it with ``recorder_copy``, never run it in place.
    """
    return compile_native("recorder", _RECORDER_RS)


def recorder_copy(
    recorder: Path,
    directory: Path,
    name: str = "ocx.exe",
    *,
    version: str | None = None,
    exit_code: int = 0,
    log: Path | None = None,
    installed: Path | None = None,
) -> tuple[Path, Path]:
    """Copy the recorder to ``directory/name``; return ``(exe, its log)``.

    The settings are those of ``write_stub_ocx``, written to ``<exe stem>.cfg`` beside the copy.
    """
    directory.mkdir(parents=True, exist_ok=True)
    exe = directory / name
    # Named in the settings, or a copy that was packed and installed would write beside itself.
    log = log or exe.with_suffix(".log")
    shutil.copy2(recorder, exe)
    exe.with_suffix(".cfg").write_text(
        f"{version or ''}\n{exit_code}\n{log}\n{installed or ''}\n", encoding="utf-8"
    )
    return exe, log
