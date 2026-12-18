# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Every exception the SDK defines survives pickle with its message and attributes, and `Secret` refuses it.

An error crossing a process boundary (`concurrent.futures.ProcessPoolExecutor`) is pickled; the classes are found by
introspection, so a class added later is covered, or fails here naming the constructor parameter it cannot sample.
"""

import copy
import inspect
import pickle
import unittest

from ocx_sdk_golden import OcxError, Secret, runtime, types, wire


def subclasses(root: type) -> set[type]:
    """Return `root` and every class below it."""
    found = {root}
    for child in root.__subclasses__():
        found |= subclasses(child)
    return found


def exception_classes() -> list[type]:
    """Return every exception class the SDK modules define, sorted by name."""
    classes = subclasses(OcxError) | {wire.Malformed, wire.Refused}
    return sorted(classes, key=lambda cls: cls.__qualname__)


def sample(cls: type, parameter: inspect.Parameter) -> object:
    """Return a value for one constructor parameter, by annotation for scalars and by name for the rest."""
    by_annotation: dict[object, object] = {str: "text", int: 7, float: 1.5, bytes: b"stderr", bool: True}
    if parameter.annotation in by_annotation:
        return by_annotation[parameter.annotation]
    by_name: dict[str, object] = {
        "status": 7,
        "cause": OSError(2, "no such file"),
        "path": ("field", 0),
        "document": types.ErrorDocument.from_json(
            {
                "command": "pull",
                "exit_code": 79,
                "error": {"kind": "not_found", "message": "gone", "retryable": False, "context": {}},
            }
        ),
        "exit_code": types.ExitCode.from_value(79),
        "category": types.ErrorCategory.from_value("not_found"),
        "detail": types.ErrorDetail.from_value("not_found"),
    }
    if parameter.name not in by_name:
        raise AssertionError(f"{cls.__qualname__}({parameter.name}): add a sample for this parameter to this test")
    return by_name[parameter.name]


def build(cls: type) -> BaseException:
    """Return an instance of `cls` built from sampled constructor arguments."""
    arguments = {name: sample(cls, parameter) for name, parameter in inspect.signature(cls).parameters.items()}
    return cls(**arguments)


class ExceptionsSurvivePickle(unittest.TestCase):
    """`pickle.loads(pickle.dumps(error))` gives back the same type, message and attributes."""

    def test_the_introspection_finds_the_error_tree(self) -> None:
        """The walk sees the runtime classes and the per-exit-code ones, so it is not vacuous."""
        names = {cls.__name__ for cls in exception_classes()}
        self.assertTrue({"OcxError", "CommandError", "SpawnError", "Malformed", "Refused", "IoError"} <= names, names)
        self.assertGreater(len(names), 20)

    def test_every_exception_class_round_trips(self) -> None:
        """Each class, built the way its own constructor wants, comes back equal in type, message and attributes."""
        for cls in exception_classes():
            if cls is OcxError or inspect.isabstract(cls):
                error: BaseException = cls("base")
            else:
                error = build(cls)
            with self.subTest(cls=cls.__qualname__):
                back = pickle.loads(pickle.dumps(error))
                self.assertIs(type(back), cls)
                self.assertEqual(str(back), str(error))
                self.assertEqual(back.args, error.args)
                self.assertEqual(
                    {key: repr(value) for key, value in vars(back).items()},
                    {key: repr(value) for key, value in vars(error).items()},
                )
                self.assertEqual(repr(back.__cause__), repr(error.__cause__))

    def test_the_spawn_error_keeps_its_cause(self) -> None:
        """`SpawnError.__cause__` is the original `OSError`, not the formatted message."""
        error = runtime.SpawnError(FileNotFoundError(2, "no such file"))
        back = pickle.loads(pickle.dumps(error))
        self.assertIsInstance(back.__cause__, FileNotFoundError)
        self.assertEqual(back.__cause__.args, (2, "no such file"))


class SecretRefusesSerialisation(unittest.TestCase):
    """A `Secret` never writes its plaintext into a pickle or a copy."""

    def test_pickle_and_copy_raise_a_clear_type_error(self) -> None:
        """Every route that would serialise the value names `Secret` and stops."""
        secret = Secret("hunter2")
        for action in (pickle.dumps, copy.copy, copy.deepcopy):
            with self.subTest(action=action.__name__):
                with self.assertRaisesRegex(TypeError, "Secret"):
                    action(secret)

    def test_the_value_is_still_readable_and_redacted(self) -> None:
        """The refusal changes neither `expose` nor `repr`."""
        secret = Secret("hunter2")
        self.assertEqual(secret.expose(), b"hunter2")
        self.assertEqual(repr(secret), "<redacted>")


if __name__ == "__main__":
    unittest.main()
