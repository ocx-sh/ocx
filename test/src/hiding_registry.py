# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Reverse proxy to a real registry that answers 404 for chosen manifest digests.

zot and `registry:2` refuse to delete a manifest an index still names, so a dangling
index entry (the case `cascade repair` must refuse to publish) cannot be built on
either. This proxy gives the same view: every request is forwarded, except a manifest
request for a hidden digest, which is not found.
"""

from __future__ import annotations

import contextlib
import http.client
import http.server
import threading
from collections.abc import Iterable, Iterator

_HOP_BY_HOP = frozenset({"connection", "keep-alive", "transfer-encoding", "host"})


class _Handler(http.server.BaseHTTPRequestHandler):
    server: _Server

    def log_message(self, format: str, *args: object) -> None:
        pass

    def _forward(self) -> None:
        if any(f"/manifests/{digest}" in self.path for digest in self.server.hidden):
            self.send_response(404)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else None
        headers = {k: v for k, v in self.headers.items() if k.lower() not in _HOP_BY_HOP}
        upstream = http.client.HTTPConnection(self.server.upstream, timeout=10)
        try:
            upstream.request(self.command, self.path, body=body, headers=headers)
            reply = upstream.getresponse()
            payload = reply.read()
            self.send_response(reply.status)
            for key, value in reply.getheaders():
                if key.lower() not in _HOP_BY_HOP | {"content-length"}:
                    self.send_header(key, value)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(payload)
        finally:
            upstream.close()

    do_GET = do_HEAD = do_PUT = do_POST = do_PATCH = do_DELETE = _forward


class _Server(http.server.ThreadingHTTPServer):
    def __init__(self, upstream: str, hidden: Iterable[str]) -> None:
        super().__init__(("localhost", 0), _Handler)
        self.upstream = upstream
        self.hidden = set(hidden)


@contextlib.contextmanager
def hiding_registry(upstream: str, hidden: Iterable[str]) -> Iterator[str]:
    """Serve `upstream` on a loopback port with `hidden` manifest digests answering 404; yields its `host:port`."""
    server = _Server(upstream, hidden)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"localhost:{server.server_address[1]}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join()
