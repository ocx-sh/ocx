# `network-drive/`: two clients on one NFS or SMB drive

One server and two clients, each client with its own network, host name, mounts, connections, `rpc.statd` and
file cache. Drives: `nfs4`, `nfs3`, `smb`, `nfs3-nolock`.

On a developer host:

```sh
task network-drive:vm                              # or: test/manual/network-drive/vm.sh
task network-drive:vm -- --ocx test/bin/ocx        # copy a binary under test into the machine
task network-drive:vm -- --break-proof nfs3        # one proof expects the wrong result: exit 1
task network-drive:vm -- --ocx test/bin/ocx --drive smb --case "held lock"   # a part; both may repeat
```

`vm.sh` needs only Docker. It emulates an Ubuntu 24.04 machine in a container without special rights and
downloads the official cloud image (checksum verified) into the Docker volume `ocx-netdrive-images`. The
machine is always emulated, even where `/dev/kvm` exists. Boot and `apt-get` take about 15 minutes, and all
cases on all drives about an hour more.
`--ocx` needs a build with the feature `__testing`.

On a machine that is thrown away afterwards, such as a hosted CI runner, as root:

```sh
sudo python3 test/manual/network-drive/run.py --throwaway-machine --ocx PATH
```

**Never pass `--throwaway-machine` on a machine you keep.** The runner installs packages, overwrites
`/etc/samba/smb.conf` and starts NFS and SMB servers. It refuses to run without the flag (exit 64).

## Set-up proof

Before any case, each drive shows that the two clients are two: client 2 reads a file client 1 wrote, and
client 2 is refused a lock client 1 holds. On `nfs3-nolock` client 2 gets the lock. A failed proof marks
every case of that drive `not run`. Client 2 keeps the file open while client 1 locks it, because the only
opener of an NFS 4 file gets a delegation and then locks without asking the server.

## Cases

`cases.py` holds them; `CASES` there is the list. A case gets a `Context` (the mounted drive, both clients, the `ocx` path, the
machine to stop and start the server) and fails by raising. The share is empty and freshly mounted at
`/mnt/drive` for each case. `/mnt` is a `tmpfs` of the client's own.
