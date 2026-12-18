# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Type-checking alias of the golden module `runtime`; run.py loads the real package under this name."""

from python.runtime import *  # noqa: F403
from python.runtime import _json as _json
from python.runtime import _locate as _locate
from python.runtime import _refuse_batch_file as _refuse_batch_file
