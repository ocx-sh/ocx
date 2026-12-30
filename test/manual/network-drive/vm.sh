#!/usr/bin/env bash
# Usage: vm.sh [run.py options]
# Starts a throwaway Ubuntu 24.04 machine and runs run.py in it. The machine is emulated by QEMU inside a
# container without special rights, so the host's kernel and network stay as they are. It never uses
# /dev/kvm, so it takes several minutes to boot.
set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
tools='ocx-netdrive-qemu'
volume='ocx-netdrive-images' # holds the downloaded machine image between runs
name=ocx-netdrive-vm-$$

ocx=
arguments=()
while (($#)); do
    case $1 in
        --ocx)
            ocx=${2:?--ocx needs a path}
            shift 2
            ;;
        --ocx=*)
            ocx=${1#--ocx=}
            shift
            ;;
        *)
            arguments+=("$1")
            shift
            ;;
    esac
done
if [[ -n $ocx ]]; then
    [[ -f $ocx ]] || {
        echo "vm.sh: no such file: $ocx" >&2
        exit 64
    }
    arguments+=(--ocx /root/ocx)
fi

docker build -q -t "$tools" - >/dev/null <<'DOCKERFILE'
FROM ubuntu:24.04
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl genisoimage ipxe-qemu openssh-client qemu-system-x86 qemu-utils
DOCKERFILE

trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
docker run -d --init --name "$name" --memory 4g --cpus 4 --cap-drop ALL --security-opt no-new-privileges \
    -v "$volume:/cache" "$tools" sleep infinity >/dev/null

echo "vm.sh: starting the machine" >&2
docker exec -i "$name" bash -s <<'BOOT'
set -euo pipefail
url=https://cloud-images.ubuntu.com/noble/current
image=noble-server-cloudimg-amd64.img
cd /cache
if [[ ! -f $image ]]; then
    curl -fsSL --retry 3 -o "$image.part" "$url/$image"
    sum=$(curl -fsSL --retry 3 "$url/SHA256SUMS" | awk -v file="*$image" '$2 == file { print $1 }')
    echo "$sum  $image.part" | sha256sum -c --quiet -
    echo "$sum  $image" >"$image.sha256"
    mv "$image.part" "$image"
fi
sha256sum -c --quiet "$image.sha256"

cd /tmp
qemu-img create -q -f qcow2 -b "/cache/$image" -F qcow2 disk.qcow2 20G
ssh-keygen -q -t ed25519 -N '' -f key
printf 'instance-id: netdrive\nlocal-hostname: netdrive\n' >meta-data
printf '#cloud-config\ndisable_root: false\nusers:\n  - name: root\n    ssh_authorized_keys: ["%s"]\n' \
    "$(cat key.pub)" >user-data
genisoimage -quiet -output seed.iso -volid cidata -joliet -rock user-data meta-data
qemu-system-x86_64 -machine q35 -cpu max -accel tcg,thread=multi,tb-size=512 -smp 4 -m 3072 \
    -display none -serial file:/tmp/serial.log -daemonize -pidfile qemu.pid \
    -drive file=disk.qcow2,if=virtio -drive file=seed.iso,if=virtio,format=raw \
    -netdev user,id=net0,hostfwd=tcp:127.0.0.1:2222-:22 -device virtio-net-pci,netdev=net0

printf '%s\n' 'Host vm' ' HostName 127.0.0.1' ' Port 2222' ' User root' ' IdentityFile /tmp/key' \
    ' BatchMode yes' ' StrictHostKeyChecking no' ' UserKnownHostsFile /dev/null' ' LogLevel ERROR' \
    ' ConnectTimeout 20' ' ServerAliveInterval 60' >ssh.conf
deadline=$((SECONDS + 1200))
until ssh -F ssh.conf vm true 2>/dev/null; do
    if ((SECONDS > deadline)) || ! kill -0 "$(cat qemu.pid)" 2>/dev/null; then
        tail -n 40 serial.log >&2
        echo "vm.sh: the machine did not come up" >&2
        exit 1
    fi
    sleep 5
done
# Exit 2 is "done, with warnings".
ssh -F ssh.conf vm cloud-init status --wait >/dev/null || [[ $? == 2 ]]
BOOT

guest() {
    docker exec -i "$name" ssh -F /tmp/ssh.conf vm "$@"
}
tar -C "$here" -cf - --exclude=__pycache__ . | guest 'mkdir -p /root/netdrive && tar -C /root/netdrive -xf -'
if [[ -n $ocx ]]; then
    guest 'cat >/root/ocx && chmod +x /root/ocx' <"$ocx"
fi

command=(python3 -u /root/netdrive/run.py --throwaway-machine ${arguments[@]+"${arguments[@]}"})
printf -v quoted '%q ' "${command[@]}"
echo "vm.sh: running run.py" >&2
guest "$quoted"
