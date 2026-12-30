"""The throwaway machine: one NFS and SMB server, and two clients that each have their own network, host name,
mount table, `rpc.statd` and file cache. Everything here needs root and changes the machine it runs on."""

from __future__ import annotations

import json
import os
import secrets
import select
import shutil
import subprocess
from contextlib import contextmanager
from dataclasses import dataclass
from errno import EACCES, EAGAIN
from pathlib import Path
from typing import Self

SERVER = "10.77.0.1"
NETWORK = "10.77.0.0/24"
BRIDGE = "netdrive0"
EXPORT = Path("/srv/ocx-netdrive")
MOUNT = Path("/mnt/drive")  # the same path on both clients, each on its own mount
EXPORTS_FILE = Path("/etc/exports.d/ocx-netdrive.exports")
NFS_CONF = Path("/etc/nfs.conf.d/ocx-netdrive.conf")
SMB_CONF = Path("/etc/samba/smb.conf")
PACKAGES = ("nfs-kernel-server", "nfs-common", "samba", "cifs-utils")

# A client process that runs the lines it is sent, so a test can keep a file open or locked between steps.
AGENT = """
import errno, fcntl, json, os, shutil, sys, time
scope = dict(globals())
for line in sys.stdin:
    code = json.loads(line)
    try:
        try:
            compiled = compile(code, "agent", "eval")
        except SyntaxError:
            compiled = compile(code, "agent", "exec")
        reply = {"ok": eval(compiled, scope)}
    except OSError as error:
        reply = {"errno": error.errno, "error": str(error)}
    except Exception as error:
        reply = {"errno": None, "error": repr(error)}
    print(json.dumps(reply, default=repr), flush=True)
"""


@dataclass(frozen=True)
class Drive:
    name: str
    fstype: str
    options: str
    negotiated: str  # must show up in the mount table, so a fallback to another version is not tested unnoticed
    lock_errno: (
        int | None
    )  # what client 2 gets for a lock client 1 holds; None: it does not see the lock
    service: str

    @property
    def source(self) -> str:
        return f"//{SERVER}/share" if self.fstype == "cifs" else f"{SERVER}:{EXPORT}"


DRIVES = (
    Drive(
        "nfs4", "nfs", "vers=4.2,hard,nosharecache", "vers=4.2", EAGAIN, "nfs-server"
    ),
    Drive("nfs3", "nfs", "vers=3,hard,nosharecache", "vers=3", EAGAIN, "nfs-server"),
    Drive(
        "smb",
        "cifs",
        "vers=3.1.1,username=root,nosharesock",
        "vers=3.1.1",
        EACCES,
        "smbd",
    ),
    Drive(
        "nfs3-nolock",
        "nfs",
        "vers=3,hard,nolock,nosharecache",
        "nolock",
        None,
        "nfs-server",
    ),
)


def sh(
    *command: str, check: bool = True, timeout: float = 300, **options
) -> subprocess.CompletedProcess[str]:
    done = subprocess.run(
        command, capture_output=True, text=True, timeout=timeout, check=False, **options
    )
    if check and done.returncode:
        raise RuntimeError(
            f"{' '.join(command)}: exit {done.returncode}: {(done.stderr or done.stdout).strip()}"
        )
    return done


def attempt(*command: str, **options) -> None:
    """For teardown: every step runs, whatever the one before it did."""
    try:
        sh(*command, check=False, timeout=60, **options)
    except (OSError, subprocess.TimeoutExpired) as error:
        print(f"teardown: {' '.join(command)}: {error}", flush=True)


class Agent:
    def __init__(self, command: list[str]) -> None:
        self.process = subprocess.Popen(
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )

    def __call__(self, code: str, timeout: float = 120):
        """Run `code` in the client process; an `OSError` there is raised here with the same errno."""
        self.send(code)
        return self.receive(timeout)

    def send(self, code: str) -> None:
        self.process.stdin.write(json.dumps(code) + "\n")
        self.process.stdin.flush()

    def receive(self, timeout: float = 120):
        if not select.select([self.process.stdout], [], [], timeout)[0]:
            raise TimeoutError(f"no answer from the client within {timeout} s")
        reply = json.loads(
            self.process.stdout.readline()
            or '{"errno": null, "error": "the client process died"}'
        )
        if "ok" in reply:
            return reply["ok"]
        raise OSError(reply["errno"], reply["error"])

    def close(self) -> None:
        self.process.kill()
        try:
            self.process.wait(10)
        except (
            subprocess.TimeoutExpired
        ):  # a call stuck on a server that does not answer
            print(f"agent {self.process.pid} did not die", flush=True)


class Client:
    def __init__(self, name: str, address: str) -> None:
        self.name = name
        self.address = address
        self.namespace = f"netdrive-{name}"
        self.holder: subprocess.Popen[str] | None = None
        self.agents: list[Agent] = []

    def start(self) -> None:
        link = f"nd-{self.name}"
        sh("ip", "netns", "add", self.namespace)
        sh(
            "ip",
            "link",
            "add",
            link,
            "type",
            "veth",
            "peer",
            "name",
            "eth0",
            "netns",
            self.namespace,
        )
        sh("ip", "link", "set", link, "master", BRIDGE, "up")
        sh(
            "ip",
            "-n",
            self.namespace,
            "addr",
            "add",
            f"{self.address}/24",
            "dev",
            "eth0",
        )
        sh("ip", "-n", self.namespace, "link", "set", "eth0", "up")
        sh("ip", "-n", self.namespace, "link", "set", "lo", "up")
        # NFS 3 locks need a `rpc.statd` per client, with its own /run and state directory.
        script = f"""set -e
            hostname {self.name}
            mount -t tmpfs tmpfs /run
            mount -t tmpfs tmpfs /var/lib/nfs
            mount -t tmpfs tmpfs /mnt
            mkdir -p /var/lib/nfs/sm /var/lib/nfs/sm.bak /run/sendsigs.omit.d /run/rpcbind
            chown -R statd /var/lib/nfs
            rpcbind >/dev/null 2>&1
            rpc.statd --no-notify >/dev/null 2>&1
            echo ready
            exec sleep infinity"""
        command = [
            "ip",
            "netns",
            "exec",
            self.namespace,
            "unshare",
            "--uts",
            "--mount",
            "--propagation",
            "private",
        ]
        self.holder = subprocess.Popen(
            [*command, "bash", "-c", script],
            stdout=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )
        if (
            not select.select([self.holder.stdout], [], [], 120)[0]
            or self.holder.stdout.readline() != "ready\n"
        ):
            raise RuntimeError(f"client {self.name} did not start")

    def command(self, *command: str) -> list[str]:
        """`command` as run on this client, for `subprocess`."""
        return ["nsenter", "-t", str(self.holder.pid), "-n", "-u", "-m", "--", *command]

    def run(self, *command: str, **options) -> subprocess.CompletedProcess[str]:
        return sh(*self.command(*command), **options)

    def agent(self) -> Agent:
        agent = Agent(self.command("python3", "-c", AGENT))
        self.agents.append(agent)
        return agent

    def close_agents(self) -> None:
        while self.agents:
            self.agents.pop().close()

    def stop(self) -> None:
        self.close_agents()
        if self.holder and self.holder.poll() is None:
            attempt(*self.command("umount", "-f", "-l", str(MOUNT)))
        try:
            pids = sh("ip", "netns", "pids", self.namespace, check=False).stdout.split()
        except (OSError, subprocess.TimeoutExpired):
            pids = []
        if pids:
            attempt("kill", "-KILL", *pids)
        if self.holder:
            self.holder.wait(30)
        attempt("ip", "netns", "del", self.namespace)


class Machine:
    """The server and both clients, set up on entry and removed on exit, also after a failure or Ctrl-C."""

    def __init__(self) -> None:
        self.clients = (
            Client("client1", "10.77.0.11"),
            Client("client2", "10.77.0.12"),
        )
        self.password = secrets.token_hex(16)

    def __enter__(self) -> Self:
        try:
            self.install()
            self.serve()
            for client in self.clients:
                client.start()
        except BaseException:
            self.teardown()
            raise
        return self

    def __exit__(self, *_exception) -> None:
        self.teardown()

    def install(self) -> None:
        environment = os.environ | {
            "DEBIAN_FRONTEND": "noninteractive",
            "NEEDRESTART_MODE": "l",
        }
        apt = ("apt-get", "-o", "DPkg::Lock::Timeout=600", "-qq")
        sh(*apt, "update", env=environment, timeout=900)
        # Kernel 7.0 has no such package: its main module package holds the NFS and SMB modules.
        extra = f"linux-modules-extra-{os.uname().release}"
        known = sh("apt-cache", "show", extra, check=False).returncode == 0
        sh(
            *apt,
            "install",
            "-y",
            "--no-install-recommends",
            *([extra] if known else []),
            *PACKAGES,
            env=environment,
            timeout=3600,
        )
        sh("modprobe", "-a", "nfsd", "nfs", "nfsv3", "cifs")

    def serve(self) -> None:
        EXPORT.mkdir(parents=True, exist_ok=True)
        EXPORT.chmod(0o777)
        EXPORTS_FILE.parent.mkdir(exist_ok=True)
        EXPORTS_FILE.write_text(
            f"{EXPORT} {NETWORK}(rw,sync,no_subtree_check,no_root_squash,fsid=11)\n"
        )
        # Short grace and lease, so a test that restarts the server does not wait 90 s.
        NFS_CONF.parent.mkdir(exist_ok=True)
        NFS_CONF.write_text("[nfsd]\nvers3=y\ngrace-time=10\nlease-time=10\n")
        SMB_CONF.write_text(
            f"[global]\n  server min protocol = SMB3_11\n[share]\n  path = {EXPORT}\n  read only = no\n"
        )
        sh("smbpasswd", "-s", "-a", "root", input=f"{self.password}\n{self.password}\n")
        sh("ip", "link", "add", BRIDGE, "type", "bridge")
        sh("ip", "addr", "add", f"{SERVER}/24", "dev", BRIDGE)
        sh("ip", "link", "set", BRIDGE, "up")
        sh("systemctl", "restart", "rpcbind", "nfs-server", "rpc-statd", "smbd")

    def start_server(self, drive: Drive) -> None:
        sh("systemctl", "start", drive.service)

    def stop_server(self, drive: Drive) -> None:
        if drive.service == "smbd":  # the per-connection processes would go on serving
            # systemd reports an error for the helper processes, so look for what is left instead.
            sh("systemctl", "kill", "--signal=KILL", drive.service, check=False)
        sh("systemctl", "stop", drive.service)
        if drive.service == "smbd":
            assert sh("pgrep", "-x", "smbd", check=False).returncode == 1, (
                "smbd still runs"
            )

    @contextmanager
    def mounted(self, drive: Drive):
        """An empty share, mounted at `MOUNT` on both clients."""
        # Empty it, never replace it: the NFS server goes on exporting the directory it first looked up.
        for entry in EXPORT.iterdir():
            if entry.is_dir() and not entry.is_symlink():
                shutil.rmtree(entry)
            else:
                entry.unlink()
        options = drive.options + (
            f",password={self.password}" if drive.fstype == "cifs" else ""
        )
        try:
            for client in self.clients:
                client.run("mkdir", "-p", str(MOUNT))
                client.run(
                    "mount", "-t", drive.fstype, "-o", options, drive.source, str(MOUNT)
                )
            yield
        finally:
            # An unmount with the server down hangs, and a case may have left it down.
            attempt("systemctl", "start", drive.service)
            for client in self.clients:
                client.close_agents()
                attempt(*client.command("umount", "-f", "-l", str(MOUNT)))

    def teardown(self) -> None:
        attempt("systemctl", "start", "nfs-server", "smbd")
        for client in self.clients:
            client.stop()
        attempt("ip", "link", "del", BRIDGE)
        attempt("smbpasswd", "-x", "root")
        attempt("systemctl", "stop", "nfs-server", "smbd", "rpc-statd")
        EXPORTS_FILE.unlink(missing_ok=True)
        NFS_CONF.unlink(missing_ok=True)
        shutil.rmtree(EXPORT, ignore_errors=True)
