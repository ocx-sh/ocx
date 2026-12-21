# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Argv building, refusals, discovery, the child environment and secret names of the generated SDK.

Ported from the `argv_and_refusals`, `discovery`, `child_environment` and `secret_names` modules of
`tests/sdk_rust.rs`. Argv is built through the generated `wire.Argv`, like the Rust tests, so those checks run on every
platform. The fake child, a POSIX script, only proves the argv reaches it and that a refusal never does.
"""

import os
import sys
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path
from typing import Any
from unittest import mock

import harness  # registered by run.py
from helpers import SKIP_WINDOWS, client, temp_directory
from ocx_sdk_golden import (
    AddArgs,
    BinaryNotFoundError,
    DecodeError,
    DirenvExportArgs,
    EnvArgs,
    ExecArgs,
    InvalidArgumentError,
    LoginArgs,
    Ocx,
    OcxError,
    PackageExecArgs,
    PackageInstallArgs,
    PackageSignArgs,
    PullArgs,
    Secret,
    SelfSetupArgs,
    contract,
    env,
    runtime,
    spawn,
    wire,
)

EXECUTABLE = "ocx.exe" if sys.platform == "win32" else "ocx"


def commands(log: Path) -> list[str]:
    """Every logged invocation except the handshake, one space-joined argv per entry."""
    lines = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
    return [line for line in lines if line != "--format=json version"]


def build(args: Any) -> list[str]:
    """The argv words `args` builds, through the generated builder and without spawning anything."""
    argv = wire.Argv()
    args.push(argv)
    return list(argv.finish().arguments)


def refusal_of(args: Any) -> str:
    """The argument name the builder refuses `args` for."""
    argv = wire.Argv()
    args.push(argv)
    try:
        argv.finish()
    except wire.Refused as refused:
        return refused.arg
    raise AssertionError("the argument was not refused")


class ArgvBuilder(unittest.TestCase):
    """What reaches argv, and what is refused, through the generated `wire.Argv`; no child, so it runs everywhere."""

    def test_an_identifier_that_reads_as_an_option_is_refused(self) -> None:
        """An identifier that reads as an option is refused."""
        self.assertEqual(refusal_of(PackageInstallArgs(["--env=X=1"])), "packages")

    def test_a_hyphen_value_passes_only_where_the_grammar_allows_it(self) -> None:
        """A hyphen value passes only where the grammar allows it."""
        self.assertEqual(build(PackageExecArgs(["cmake:3"], ["--version"]))[-1], "--version")
        # The same token as the *package* positional, where the grammar does not allow it.
        self.assertEqual(refusal_of(PackageExecArgs(["--version"], ["true"])), "packages")

    def test_a_flag_value_is_one_token_and_never_an_option(self) -> None:
        """A flag value is one token and never an option."""
        self.assertEqual(
            build(PackageInstallArgs(["cmake:3"], platform="--evil x")), ["--platform=--evil x", "cmake:3"]
        )

    def test_a_repeatable_flag_sends_every_value_as_its_own_occurrence(self) -> None:
        """A repeatable flag sends every value as its own occurrence."""
        words = build(ExecArgs(["true"], env=["A=1", "B=2"], groups=["ci", "lint"]))
        for flag in ("--env=A=1", "--env=B=2", "--group=ci", "--group=lint"):
            self.assertIn(flag, words)
        self.assertEqual(build(PullArgs(groups=["ci"])), ["--group=ci"])

    def test_a_terminated_positional_is_closed_with_the_terminator_before_the_next_one(self) -> None:
        """A terminated positional is closed with the terminator before the next one."""
        self.assertEqual(
            build(PackageExecArgs(["cmake:3"], ["--env=LD_PRELOAD=x", "--", "sh"])),
            ["cmake:3", "--", "--env=LD_PRELOAD=x", "--", "sh"],
        )

    def test_an_empty_flag_value_is_sent_and_an_absent_one_is_not(self) -> None:
        """An empty flag value is sent and an absent one is not."""
        self.assertEqual(build(PackageInstallArgs(["cmake:3"], platform="")), ["--platform=", "cmake:3"])
        self.assertEqual(build(PackageInstallArgs(["cmake:3"])), ["cmake:3"])

    def test_a_pair_sends_the_flag_its_negative_or_nothing(self) -> None:
        """A pair sends the flag for true, its negative for false and neither for unset."""
        self.assertEqual(build(AddArgs(["cmake:3"], pull=True)), ["--pull", "cmake:3"])
        self.assertEqual(build(AddArgs(["cmake:3"], pull=False)), ["--no-pull", "cmake:3"])
        self.assertEqual(build(AddArgs(["cmake:3"])), ["cmake:3"])

    def test_true_sends_an_optional_value_flag_bare(self) -> None:
        """`True` sends a flag whose value is optional alone, a value sends it with `=`, `None` sends nothing."""
        self.assertEqual(build(EnvArgs(ci=True)), ["--ci"])
        self.assertEqual(build(EnvArgs(ci="github")), ["--ci=github"])
        self.assertEqual(build(EnvArgs()), [])
        with self.assertRaises(TypeError):
            build(EnvArgs(ci=False))  # type: ignore[arg-type]

    def test_a_bare_flag_refuses_an_empty_string_and_a_value_outside_its_set(self) -> None:
        """A bare-capable choice flag keeps the accepted-values check for a value that is sent."""
        self.assertEqual(refusal_of(EnvArgs(ci="")), "ci")  # type: ignore[arg-type]
        self.assertEqual(refusal_of(EnvArgs(ci="x")), "ci")  # type: ignore[arg-type]

    def test_self_setup_keeps_its_boolean_and_its_path_field(self) -> None:
        """`--no-profile` stays one boolean and `--profile` one repeatable path flag."""
        self.assertEqual(build(SelfSetupArgs(no_profile=True)), ["--no-profile"])
        self.assertEqual(build(SelfSetupArgs(profile=["a", "b"])), ["--profile=a", "--profile=b"])
        self.assertEqual(build(SelfSetupArgs()), [])

    def test_the_negative_field_is_gone(self) -> None:
        """The negative side of a pair is no keyword of the arguments class."""
        with self.assertRaises(TypeError):
            AddArgs(["cmake:3"], no_pull=True)  # type: ignore[call-arg]

    def test_a_choice_outside_the_set_is_refused(self) -> None:
        """A choice value outside the accepted set is refused at run time, whatever the annotation says."""
        self.assertEqual(refusal_of(DirenvExportArgs(lazy_mode="sometimes")), "lazy-mode")  # type: ignore[arg-type]
        self.assertEqual(build(DirenvExportArgs(lazy_mode="never")), ["--lazy-mode=never"])

    def test_a_choice_alias_is_exported_and_names_its_values(self) -> None:
        """Each choice type is an exported alias whose members are the accepted values."""
        import ocx_sdk_golden

        alias = ocx_sdk_golden.LazyModeChoice
        self.assertEqual(alias.__value__.__args__, ("never", "always"))
        self.assertIn("LazyModeChoice", vars(ocx_sdk_golden)["__all__"])

    def test_a_lone_negative_switch_is_unchanged(self) -> None:
        """A `--no-X` switch without a positive twin stays one boolean."""
        self.assertEqual(build(PackageSignArgs("cmake:3", no_tty=True)).count("--no-tty"), 1)
        self.assertNotIn("--no-tty", build(PackageSignArgs("cmake:3")))

    def test_an_empty_command_word_passes_and_an_empty_identifier_is_refused(self) -> None:
        """An empty command word passes and an empty identifier is refused."""
        self.assertEqual(build(PackageExecArgs(["cmake:3"], ["sh", ""])), ["cmake:3", "--", "sh", ""])
        self.assertEqual(refusal_of(PackageInstallArgs([""])), "packages")


@SKIP_WINDOWS
class ArgvThroughTheChild(unittest.TestCase):
    """The same argv as it reaches the fake child, and a refusal that never does."""

    def run_client(self, call: Callable[[Ocx], object]) -> tuple[list[str], InvalidArgumentError | None]:
        """Run `call` on the fake child; return its logged commands and the refusal it raised, if any."""
        ocx, log = client(temp_directory(self))
        refused = None
        try:
            call(ocx)
        except InvalidArgumentError as error:
            refused = error
        except OcxError:
            pass  # the reply does not matter, only what was sent
        return commands(log), refused

    def test_the_built_argv_is_what_the_child_receives(self) -> None:
        """The built argv is what the child receives, an empty word kept."""
        sent, refused = self.run_client(lambda ocx: ocx.package_exec(PackageExecArgs(["cmake:3"], ["sh", ""])))
        self.assertIsNone(refused)
        self.assertEqual(len(sent), 1, sent)
        self.assertTrue(sent[0].endswith(" cmake:3 -- sh "), repr(sent[0]))

    def test_a_refused_identifier_never_reaches_the_child(self) -> None:
        """A refused identifier never reaches the child."""
        for packages in (["--env=X=1"], [""]):
            args = PackageInstallArgs(packages)
            with self.subTest(packages=packages):
                sent, refused = self.run_client(lambda ocx, args=args: ocx.package_install(args))
                self.assertIsNotNone(refused)
                assert refused is not None
                self.assertEqual(refused.arg, "packages")
                self.assertEqual(sent, [], "a refused argument must not reach the child")

    def test_a_hyphen_package_is_refused_before_the_child_runs(self) -> None:
        """A hyphen token as the package positional is refused before the child runs."""
        sent, refused = self.run_client(lambda ocx: ocx.package_exec(PackageExecArgs(["--version"], ["true"])))
        assert refused is not None
        self.assertEqual(refused.arg, "packages")
        self.assertEqual(sent, [])


class SecretRedaction(unittest.TestCase):
    """A stdin secret never shows in a `repr`."""

    def test_debug_of_an_args_struct_hides_the_secret(self) -> None:
        """Debug of an args struct hides the secret."""
        args = LoginArgs(username="alice", password_stdin=Secret(b"hunter2"))
        shown = repr(args)
        self.assertIn("<redacted>", shown)
        self.assertNotIn("hunter2", shown)


class Discovery(unittest.TestCase):
    """`Ocx.discover` reads `OCX_BINARY_PIN`, then the absolute entries of `PATH`."""

    @staticmethod
    def discover(path: str, pin: str | None = None) -> Path:
        """The binary `Ocx.discover` finds under exactly this `PATH` and pin."""
        environment = {"PATH": path} | ({"OCX_BINARY_PIN": pin} if pin is not None else {})
        with mock.patch.dict(os.environ, environment, clear=True):
            return Ocx.discover().binary

    @staticmethod
    def plant(directory: Path, name: str) -> Path:
        """An empty executable file called `name` in `directory`."""
        file = directory / name
        file.write_bytes(b"")
        file.chmod(0o755)
        return file

    def test_windows_resolves_ocx_exe_and_never_a_bare_ocx(self) -> None:
        """Windows resolves ocx exe and never a bare ocx."""
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            self.plant(directory, "ocx")
            if sys.platform == "win32":
                with self.assertRaises(BinaryNotFoundError):
                    self.discover(str(directory))
                self.plant(directory, "ocx.exe")
            self.assertEqual(self.discover(str(directory)), directory / EXECUTABLE)

    def test_the_pin_wins_over_path(self) -> None:
        """The pin wins over path."""
        with tempfile.TemporaryDirectory() as on_path, tempfile.TemporaryDirectory() as pinned:
            self.plant(Path(on_path), EXECUTABLE)
            pin = self.plant(Path(pinned), "pinned-ocx")
            self.assertEqual(self.discover(on_path, str(pin)), pin)

    def test_an_empty_or_relative_path_entry_is_never_searched(self) -> None:
        """An empty or relative path entry is never searched."""
        # The planted file lives in a temp dir, reached by a relative entry that climbs out of the working directory.
        # No relative path crosses Windows drives, so the temp dir moves under the working directory when they differ.
        cwd = Path.cwd()
        same_drive = os.path.splitdrive(cwd)[0].lower() == os.path.splitdrive(tempfile.gettempdir())[0].lower()
        with tempfile.TemporaryDirectory(dir=None if same_drive else cwd) as temporary:
            directory = Path(temporary).resolve()
            self.plant(directory, EXECUTABLE)
            relative = Path(os.path.relpath(directory, cwd))
            self.assertTrue((cwd / relative / EXECUTABLE).is_file(), "the relative entry reaches the file")
            self.assertEqual(self.discover(str(directory)), directory / EXECUTABLE)
            skipped = os.pathsep.join(["", ".", str(relative)])
            with self.assertRaises(BinaryNotFoundError):
                self.discover(skipped)

    def test_the_first_path_entry_wins(self) -> None:
        """The first path entry wins."""
        with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as second:
            for directory in (first, second):
                self.plant(Path(directory), EXECUTABLE)
            self.assertEqual(self.discover(os.pathsep.join([first, second])), Path(first) / EXECUTABLE)


class ChildEnvironment(unittest.TestCase):
    """What `spawn.child_environment` hands the child."""

    def test_every_parent_variable_stays_the_callers_replace_and_the_pin_is_last(self) -> None:
        """Every parent variable stays the callers replace and the pin is last."""
        parent = [
            ("PATH", "/bin"),
            ("OCX_HOME", "/inherited"),
            ("__OCX_TESTING_X", "1"),
            ("__ocx_plumbing", "1"),
            ("ocx_binary_pin", "/other/ocx"),
            ("HOME", "/home/a"),
        ]
        caller = [("OCX_HOME", "/chosen")]
        child = spawn.child_environment(parent, caller, "/the/ocx")
        self.assertEqual(
            child,
            [
                ("PATH", "/bin"),
                ("__OCX_TESTING_X", "1"),
                ("__ocx_plumbing", "1"),
                ("HOME", "/home/a"),
                ("OCX_HOME", "/chosen"),
                ("OCX_BINARY_PIN", "/the/ocx"),
            ],
        )

    def test_a_caller_entry_matches_other_letter_cases_on_windows_only(self) -> None:
        """A caller entry matches other letter cases on windows only."""
        for value in (None, "chosen"):
            with self.subTest(value=value):
                parent = [("Ocx_Identity_Token", "ambient")]
                caller = [("OCX_IDENTITY_TOKEN", value)]
                child = spawn.child_environment(parent, caller, "/the/ocx")
                kept = ("Ocx_Identity_Token", "ambient") in child
                self.assertEqual(kept, sys.platform != "win32", child)


class SecretNames(unittest.TestCase):
    """`env.is_secret` and the redaction of a client's `repr`."""

    def test_a_placeholder_name_matches_every_concrete_registry_and_only_those(self) -> None:
        """A placeholder name matches every concrete registry and only those."""
        for secret in (
            "OCX_AUTH_ghcr_io_TOKEN",
            "OCX_AUTH_GHCR_IO_TOKEN",
            "ocx_auth_ghcr_io_token",
            "OCX_AUTH_a_TOKEN",
            "OCX_KEY_PASSWORD",
        ):
            with self.subTest(secret=secret):
                self.assertTrue(env.is_secret(secret), f"{secret} leaks")
        for public in (
            "OCX_AUTH__TOKEN",
            "OCX_AUTH_ghcr_io_USER",
            "OCX_AUTH_ghcr_io_TOKEN_EXTRA",
            "OCX_HOME",
            "NOT_OCX_AUTH_ghcr_io_TOKEN",
        ):
            with self.subTest(public=public):
                self.assertFalse(env.is_secret(public), f"{public} is redacted without being secret")

    def test_debug_of_a_client_redacts_a_registry_token_whatever_the_registry(self) -> None:
        """Debug of a client redacts a registry token whatever the registry."""
        client = (
            Ocx(harness.FAKE_OCX)
            .with_secret_env("OCX_AUTH_ghcr_io_TOKEN", "hunter2")
            .with_env("OCX_HOME", "/visible/home")
        )
        shown = repr(client)
        self.assertNotIn("hunter2", shown)
        self.assertIn("/visible/home", shown)
        # `with_env` on a secret name is redacted too: redaction follows the name, not the builder.
        by_name = Ocx(harness.FAKE_OCX).with_env("OCX_AUTH_ghcr_io_TOKEN", "hunter2")
        self.assertNotIn("hunter2", repr(by_name))


class NameConstants(unittest.TestCase):
    """A name constant is the variable; a pattern fills the one segment it is given."""

    def test_a_name_constant_is_the_variable_and_a_pattern_fills_the_segment_it_is_given(self) -> None:
        """A name constant is the variable and a pattern fills the segment it is given."""
        self.assertEqual(str(env.OCX_OFFLINE), "OCX_OFFLINE")
        token = env.OCX_AUTH_REGISTRY_TOKEN.fill("ghcr_io")
        self.assertEqual(str(token), "OCX_AUTH_ghcr_io_TOKEN")
        self.assertEqual(str(env.OCX_AUTH_REGISTRY_USER.fill("ghcr_io")), "OCX_AUTH_ghcr_io_USER")
        self.assertEqual(str(env.OCX_AUTH_REGISTRY_TYPE.fill("ghcr_io")), "OCX_AUTH_ghcr_io_TYPE")
        # Verbatim: the SDK does not compute the slug, so it changes neither the case nor the characters.
        self.assertEqual(str(env.OCX_AUTH_REGISTRY_TOKEN.fill("GHCR.io")), "OCX_AUTH_GHCR.io_TOKEN")
        self.assertEqual(str(env.OCX_AUTH_REGISTRY_TOKEN.fill("")), "OCX_AUTH__TOKEN")
        # The filled name is a secret one for the token, a public one for the user name.
        self.assertTrue(env.is_secret(str(token)))
        self.assertFalse(env.is_secret(str(env.OCX_AUTH_REGISTRY_USER.fill("ghcr_io"))))
        self.assertEqual(env.OCX_AUTH_REGISTRY_TOKEN.pattern, "OCX_AUTH_{REGISTRY}_TOKEN")


class RetrySets(unittest.TestCase):
    """The retry classification names only commands of the contract."""

    def test_the_retry_sets_name_only_commands_of_the_contract(self) -> None:
        """The retry sets name only commands of the contract."""
        for name, members in (("PASSTHROUGH", contract.PASSTHROUGH), ("MUTATING", contract.MUTATING)):
            with self.subTest(name):
                self.assertTrue(members)
                for command in members:
                    self.assertIn(command, contract.COMMANDS)
        self.assertIn("exec", contract.PASSTHROUGH)
        self.assertIn("launcher exec", contract.PASSTHROUGH)
        self.assertIn("package push", contract.MUTATING)
        self.assertNotIn("exec", contract.MUTATING)


class RefusedValues(unittest.TestCase):
    """A lone string is no list of values, and a path that is bytes is no text."""

    def test_a_bare_string_where_a_sequence_is_expected_is_refused_not_split(self) -> None:
        """A string, bytes or path object passed as the whole list is refused, whichever builder method takes it."""
        for whole in ("abc", b"abc", Path("abc")):
            for method in ("flag", "positional", "operand"):
                with self.subTest(whole=whole, method=method):
                    argv = wire.Argv()
                    arguments: tuple[Any, ...] = (
                        ("x", whole, wire.Presence.OPTIONAL)
                        if method != "positional"
                        else ("x", whole, wire.Presence.OPTIONAL, wire.Hyphen.REFUSE)
                    )
                    getattr(argv, method)(*arguments)
                    with self.assertRaises(wire.Refused) as caught:
                        argv.finish()
                    self.assertEqual(caught.exception.reason, "expected a sequence of values, not a string")

    def test_a_path_that_is_bytes_is_refused_and_never_written_as_a_repr(self) -> None:
        """`os.fspath` may return bytes; the value is refused instead of becoming `b'...'`."""

        class BytesPath:
            def __fspath__(self) -> bytes:
                return b"abc"

        argv = wire.Argv()
        argv.flag("x", [BytesPath()], wire.Presence.OPTIONAL)  # type: ignore[list-item]
        with self.assertRaises(wire.Refused):
            argv.finish()


class Hardening(unittest.TestCase):
    """Decode, binary and platform edges that need no child."""

    def test_nan_and_infinity_are_no_json(self) -> None:
        """Python's parser takes `NaN`; the SDK refuses it, as it does any other non-JSON stdout."""
        for text in (b"NaN", b"[Infinity]", b'{"a": -Infinity}'):
            with self.subTest(text=text), self.assertRaises(DecodeError):
                runtime._json(text)

    def test_a_document_nested_past_the_recursion_limit_is_a_decode_error(self) -> None:
        """The depth bomb is a `DecodeError`, from a report and from the error document check alike."""
        bomb = b"[" * 200_000 + b"]" * 200_000
        with self.assertRaises(DecodeError):
            runtime._json(bomb)
        with self.assertRaises(DecodeError):
            runtime.error_document(bomb)

    def test_an_integer_too_large_for_a_number_is_malformed(self) -> None:
        """`float` overflows on a huge integer; the decode reports it as a malformed document."""
        with self.assertRaises(wire.Malformed):
            wire.expect_float(10**400)
        self.assertEqual(wire.expect_float(3), 3.0)

    def test_variable_names_match_exactly_on_posix_and_ignoring_case_on_windows(self) -> None:
        """Only Windows reads `Path` as `PATH`."""
        with tempfile.TemporaryDirectory() as temporary:
            Discovery.plant(Path(temporary), EXECUTABLE)
            found = [("Path", temporary)]
            if sys.platform == "win32":
                self.assertEqual(runtime._locate(found, EXECUTABLE), Path(temporary) / EXECUTABLE)
            else:
                with self.assertRaises(BinaryNotFoundError):
                    runtime._locate(found, EXECUTABLE)

    def test_a_batch_file_is_refused_on_windows_in_any_letter_case(self) -> None:
        """`.bat` and `.cmd` go through cmd.exe, which reads the arguments again."""
        for name in ("ocx.bat", "ocx.CMD", "ocx.Bat"):
            with self.subTest(name=name), self.assertRaises(InvalidArgumentError):
                runtime._refuse_batch_file(Path(name), windows=True)
        runtime._refuse_batch_file(Path("ocx.bat"), windows=False)
        runtime._refuse_batch_file(Path("ocx.exe"), windows=True)


if __name__ == "__main__":
    unittest.main()
