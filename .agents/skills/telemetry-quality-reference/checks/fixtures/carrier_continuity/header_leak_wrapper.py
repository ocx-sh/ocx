#!/usr/bin/env python3
"""Fixture: a wrapper that forwards the whole environment, exporter headers included."""

import os
import subprocess

subprocess.run(["stubchild"], env=dict(os.environ), check=False)  # noqa: S607
