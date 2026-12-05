#!/usr/bin/env python3
"""Fixture: a wrapper that scrubs the environment, so the child starts a new trace."""

import os
import subprocess

subprocess.run(["stubchild"], env={"PATH": os.environ["PATH"]}, check=False)  # noqa: S607
