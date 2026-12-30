# Research: locks, renames and times on NFS and SMB

Measured on 2026-12-29 with two clients on one server, for the shared runner cache.
Environment: Ubuntu 24.04.5 VM, kernel 6.8.0-155-generic, 4 vCPU, 4 GB, qemu TCG (timings are slow-machine values).
nfs-utils 2.6.4, Samba 4.19.5, mount.cifs 7.0, Python 3.12. Server in root netns, clients in netns `ca` / `cb` with own UTS and mount namespaces.
`/proc/fs/nfsd/clients` showed two clients: `Linux NFSv4.2 client-ca` (10.77.0.11) and `client-cb` (10.77.0.12).

Mounts (effective): nfs42 `vers=4.2,hard,timeo=600,retrans=2,local_lock=none`; nfs3 `vers=3,hard,local_lock=none`; nolock `vers=3,hard,nolock,local_lock=all`;
smb `vers=3.1.1,cache=strict,soft,nounix,serverino,mapposix,actimeo=1,closetimeo=1,echo_interval=60` (cifs default is **soft**); local ext4.
Server: exports `rw,sync,no_subtree_check,no_root_squash`; grace-time and lease-time 10 s; nfsd delegations at default.

## Surprises first
- SMB: rename over a file that the *renaming client* has open (locked or not) fails `EACCES` **and deletes the destination** after close. Only `f.new` remains.
- NFSv4.2: a sole opener gets a delegation. Its flock succeeds with the server stopped, and the process then survives SIGKILL > 15 s (D state). A harness must have the second client hold the file open to force server traffic.
- SMB locks are mandatory: the other client cannot even `read()` a locked file (`EACCES`).
- NFSv3 `nolock`: flock is per client only. No cross-client exclusion.

## Q1 exclusive lock on `r+b`, B tries non-blocking (flock and lockf gave the same result)
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local |
|---|---|---|---|---|---|
| B non-blocking | EAGAIN | EAGAIN | succeeds | EACCES | EAGAIN |
| B read while locked | ok | ok | ok | EACCES (also via new open) | ok |
| B gets it after SIGKILL of A, flock / lockf | 57 / 67 ms | 32 / 29 ms | 18 / 19 ms (never excluded) | 40 / 34 ms | 43 / 22 ms |

Release times include process exit.

## Q2 exclusive lock on O_RDONLY
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local |
|---|---|---|---|---|---|
| flock | EBADF | succeeds | succeeds | succeeds | succeeds |
| lockf | EBADF | EBADF | EBADF | EBADF | EBADF |
| flock excludes B | - | yes (EAGAIN) | no | yes (EACCES) | yes (EAGAIN) |

## Q3 file replaced by rename while A holds the lock (flock = lockf)
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local |
|---|---|---|---|---|---|
| Renamer on B: rename | ok | ok | ok | ok (see note) | ok |
| then B locks new file (both "hold") | yes | yes | yes | yes in q3s (A lock or plain open); EACCES in first q3 run | yes |
| Renamer on A: rename | ok | ok | ok | **EACCES, destination lost** | ok |
| then B, immediately | **old file, EAGAIN**; new file after 11 / 24 / 21 s | new, locks: both hold | new, both hold | open gives ENOENT | new, both hold |
| A old fd still readable | yes | yes | yes | yes | yes |
| Server side while A holds | `.nfsXXXX` (renamer on A) | `.nfsXXXX` | `.nfsXXXX` | `f` + `f.new` | `f` |

Note, unresolved SMB discrepancy: the first q3 run (renamer = third process on B, **while B itself had an fd open** on the file and A held the lock) gave `EACCES` on rename, B lock and B read. That is the same rule as renamer-on-A: the renaming client (B) had the destination open. q3s "renamer on cb" had no fd open on B at rename time and succeeded. That explanation is inferred, not separately tested. The first-run server state was not checked.

## Q4 B reads 200 MB in 64 KiB chunks; A renames parent directory, then deletes it (1 MiB read before)
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local |
|---|---|---|---|---|---|
| A rename + rmtree | ok | ok | ok | ok | ok |
| Continue at once | all bytes, hash ok | ESTALE after 1114112 bytes | ESTALE after 1114112 | all bytes, hash ok | all bytes, hash ok |
| Continue after 65 s | all bytes, hash ok | ESTALE after 1048576 | ESTALE after 1048576 | all bytes, hash ok | all bytes, hash ok |
| fstat afterwards | ok | ESTALE | ESTALE | ok | ok |

## Q5 utime by A, when B sees new mtime (same for utime(None) and explicit)
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local |
|---|---|---|---|---|---|
| B `stat`, freshly created file (polled; cached 1.5 s before) | 1.5 s | 1.5 s | 1.5 s | 1.0 s | 0.02 s |
| B `stat`, after 75 s of polling an unchanged file | 18 s | 18 s | 18 s | 0.0 s | 0.0 s |
| B open+fstat, polled every 20 ms | 0.06 s | 0.05 s | 0.05 s | **not in 90 s** | 0.1 s |
| B open+fstat, first try after 4 s | seen | seen | seen | seen | seen |
| Clock used by utime(None) (tcpdump) | server (`SET_TO_SERVER_TIME4`) | server (`set to server time`) | not captured | **client** (explicit FILETIME in SET_INFO) | kernel |
| Explicit time on wire | `SET_TO_CLIENT_TIME4` | not decoded | not captured | FILETIME | - |

SMB 20 ms case: reopen within `closetimeo=1` likely reuses the cached handle (inferred). The 18 s aged value is one sample inside the 3-60 s attribute cache window. Skewed clocks: not measured (one kernel).

## Q6 server stopped, then flock LOCK_EX|LOCK_NB (nfsd or smbd stopped; file also held open by client A)
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 |
|---|---|---|---|---|
| hard: call | blocked > 45 s | blocked > 45 s (> 60 s in run 1) | returns ok at once | blocked > 45 s |
| hard: state / SIGKILL | D `rpc_wait_bit_killable` / dies | same / dies | - | S `cifs_wait_for_server_reconnect` / dies |
| soft: call | EIO after 15.3 s | **still blocked > 100 s** | ok at once | EHOSTDOWN after 10.4 s |
| soft: SIGKILL | **survived 15 s** (process that got EIO, D state at exit) | dies | dies | dies |
| detached thread in call, `os._exit` | process gone | gone | gone | gone |
| same, normal return from main | gone | gone | gone | gone |

NFS soft = `soft,timeo=50,retrans=2`; SMB soft = cifs `soft` (no timeo). "gone" = checked 25 s after start; exact exit latency not measured. For nolock and NFS soft/EIO rows the thread was not blocked at exit.
lockf: hard run 1 only (nfs3 blocked > 60 s, SIGKILL dies; nolock at once); lockf soft and lockf SMB not measured. local: no server.
NFSv4.2 with delegation (run 1, no second opener): flock and lockf return ok at once; process exit then hangs, SIGKILL survived 15 s.

## Q7 read only
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB 3.1.1 | local (ro bind) |
|---|---|---|---|---|---|
| `ro` mount: open r+b / utime now / explicit | EROFS / EROFS / EROFS | same | same | same | same |
| ro export, rw mount: open r+b | EROFS | EACCES | EACCES | EACCES | - |
| ro export, rw mount: utime now / explicit | EROFS / EROFS | EROFS / EROFS | EROFS / EROFS | EACCES / EACCES | - |
| open rb + read | ok | ok | ok | ok | ok |

## Q8 uid 1001 on a 0644 file owned by uid 1000
| | NFS 4.2 | NFS 3 | NFS 3 nolock | SMB (root creds mount) | SMB (user u2 creds) | local |
|---|---|---|---|---|---|---|
| utime now | EACCES | EACCES | EACCES | EACCES | EACCES | EACCES |
| utime explicit | EPERM | EPERM | EPERM | EPERM | **EACCES** | EPERM |
| open r+b | EACCES | EACCES | EACCES | EACCES | EACCES | EACCES |

SMB root-creds errors come from the client's faked mode (0755 root); u2 creds errors come from the server.

## Time per part
Container build 1.3 min; image download + VM start about 3 min; apt in VM 15 min (TCG); setup.sh 80 s (10 s without apt).
Probes: q1-q3 2 min; q4 2.8 min; q7/q8/extras 3 min; q5 variants 6 min; q6 6 min (one run lost: NFS mount hung > 300 s after killing a run mid server stop; VM reboot fixed it).

## Harness notes
- `setup.sh` is not idempotent (rerun needs a fresh boot). Do not restart a harness over a half-stopped NFS server.
- Run order: `setup.sh`, copy `agent.py` to `/usr/local/share/`, `FNS=flock python3 probe.py q1 q2 q2x q3 q3x q3s q4 q5 q5b q6 q7 q8`. `q5c` writes pcaps.
- `probe.py` was edited between runs; the final file was not re-run end to end.
- Not tested: GitHub `ubuntu-24.04` runner (Azure kernel modules-extra, firewall, preinstalled services).
- Raw output: `logs/results.jsonl` (run 1 of q6 not kept; its values above come from the session output).

## Set-up script

Run as root on a fresh throwaway machine only.

```bash
#!/bin/bash
# Run as root on Ubuntu 24.04 (VM or ubuntu-24.04 runner). Server in root netns, two clients in ca/cb.
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq "linux-modules-extra-$(uname -r)" nfs-kernel-server nfs-common samba cifs-utils >/dev/null
modprobe -a nfsd nfs nfsv3 cifs
# server tree
mkdir -p /srv/share /srv/ro /srv/local && chmod 777 /srv/share /srv/ro /srv/local
id u1 2>/dev/null || useradd -u 1001 -M u1
id u2 2>/dev/null || useradd -u 1002 -M u2
printf '/srv/share 10.77.0.0/24(rw,sync,no_subtree_check,no_root_squash,fsid=11)\n/srv/ro 10.77.0.0/24(ro,sync,no_subtree_check,no_root_squash,fsid=12)\n' > /etc/exports
# short grace/lease so server restarts do not stall tests
printf '[nfsd]\nvers3=y\ngrace-time=10\nlease-time=10\n' > /etc/nfs.conf.d/probe.conf
cat > /etc/samba/smb.conf <<EOF
[global]
  server min protocol = SMB3_11
[share]
  path = /srv/share
  read only = no
[ro]
  path = /srv/ro
  read only = yes
EOF
for u in root u2; do printf 'pw\npw\n' | smbpasswd -s -a $u; done
# network
ip link add br0 type bridge; ip addr add 10.77.0.1/24 dev br0; ip link set br0 up
n=11
for c in ca cb; do
  ip netns add $c
  ip link add v-$c type veth peer name eth0 netns $c
  ip link set v-$c master br0 up
  ip -n $c addr add 10.77.0.$n/24 dev eth0; ip -n $c link set eth0 up; ip -n $c link set lo up
  n=$((n+1))
done
systemctl restart rpcbind nfs-server rpc-statd smbd
# client holders: own net, uts, mount namespaces; own /run and /var/lib/nfs for rpcbind + statd (NFSv3 locks)
for c in ca cb; do
  ip netns exec $c unshare --uts --mount --propagation private bash -c "
    hostname client-$c
    mount -t tmpfs tmpfs /run
    mount -t tmpfs tmpfs /var/lib/nfs; mkdir -p /var/lib/nfs/sm /var/lib/nfs/sm.bak; chown -R statd /var/lib/nfs
    mkdir -p /run/sendsigs.omit.d /run/rpcbind
    rpcbind && rpc.statd --no-notify
    echo \$\$ > /tmp/holder-$c.pid
    exec sleep infinity" </dev/null >/tmp/holder-$c.log 2>&1 &
done
sleep 3
cat > /usr/local/bin/in-client <<'EOF'
#!/bin/sh
c=$1; shift
exec nsenter -t "$(cat /tmp/holder-$c.pid)" -n -u -m -- "$@"
EOF
chmod +x /usr/local/bin/in-client
# mounts
S=10.77.0.1
for c in ca cb; do
  in-client $c bash -euxc "
    mkdir -p /tmp/m; mount -t tmpfs tmpfs /tmp/m
    mkdir /tmp/m/{nfs42,nfs3,nfs3nolock,smb,local}
    mount -t nfs -o vers=4.2,hard $S:/srv/share /tmp/m/nfs42
    mount -t nfs -o vers=3,hard,nosharecache $S:/srv/share /tmp/m/nfs3
    mount -t nfs -o vers=3,hard,nolock,nosharecache $S:/srv/share /tmp/m/nfs3nolock
    mount -t cifs -o vers=3.1.1,username=root,password=pw //$S/share /tmp/m/smb
    mount --bind /srv/local /tmp/m/local"
done
```

## Client agent

```python
import sys, json, os, errno, fcntl, time, shutil, stat, signal
g = dict(globals())
for line in sys.stdin:
    code = json.loads(line)
    try:
        try: c = compile(code, "x", "eval")
        except SyntaxError: c = compile(code, "x", "exec")
        r = {"ok": eval(c, g)}
    except OSError as e:
        r = {"err": errno.errorcode.get(e.errno, str(e.errno))}
    except Exception as e:
        r = {"err": repr(e)}
    print(json.dumps(r, default=repr), flush=True)
```
