"""What stays mounted when a machine stops, what a machine in a cloud does with the answers, and a service of a box."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import test_machine_login as login
from machine import Machine


def say(machine, command, seconds=120):
    code, output = machine.run(command, seconds)
    print(f"$ {command}\n{output[-9000:]}\n[{code}]", flush=True)


def stop(folder):
    disk = folder / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")]) as machine:
        print("===== stop", machine.ready(), flush=True)
        say(machine, "cat /proc/self/mountinfo")
        machine.run("systemctl log-level debug; echo 8 > /proc/sys/kernel/printk; echo on > /proc/sys/kernel/printk_devkmsg")
        machine.run("systemctl --no-block reboot")
        print("=====", machine.ready(), flush=True)
        text = machine.console.text
        start = text.find("systemd-shutdown[1]")
        print(text[max(start - 2000, 0) : start + 14000])


def cloud(folder):
    key = folder / "key"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "test", "-f", key], check=True)
    public = key.with_suffix(".pub").read_text(encoding="utf-8").strip()
    data = [{"name": "baluarte.user", "text": "bia"}, {"name": "network.dns", "text": "192.0.2.1"}]
    answers = folder / "cloud.json"
    answers.write_text(json.dumps({
        "/1.0/meta-data/public-keys/0/openssh-key": f"{public}\n",
        "/1.0/meta-data/hostname": "web-1.internal",
        "/openstack/latest/user_data": json.dumps({"systemd.credentials": data}),
    }), encoding="utf-8")
    log = folder / "asked"
    program = folder / "serve.sh"
    program.write_text(f"#!/bin/bash\nexec {sys.executable} {Path(login.__file__).resolve()} --cloud {answers} 2>> {log}\n")
    program.chmod(0o755)
    port = login.free_port()
    card = f"virtio-net-pci,net=169.254.169.0/24,guestfwd=tcp:{login.CLOUD_IP}:80-cmd:{program}"
    maker = ["-smbios", "type=1,manufacturer=OpenStack Foundation"]
    with Machine(login.copy(Path(sys.argv[1]), folder, "cloud"), card=card, ssh=port, extra=maker) as machine:
        print("===== cloud", machine.ready(), flush=True)
        say(machine, "sleep 10; systemctl list-jobs --no-pager; ip addr; ip route; networkctl --no-pager")
        say(machine, "systemctl list-units --all --no-pager '*imds*' '*setup*' '*ssh*'")
        say(machine, "journalctl -b --no-pager -o short-monotonic -u 'systemd-imds*' -u 'setup*' -u 'ssh*' -u systemd-networkd")
        say(machine, "for u in setup-cloud.service systemd-imds-import.service systemd-imds-early-network.service; do "
                     "systemctl cat $u; systemctl status --no-pager -l $u; done")
        say(machine, "find /run/credstore /run/baluarte-cloud /run/systemd/imds; head -c 400 /run/baluarte-cloud/*; "
                     "cat /etc/hostname; hostnamectl --no-pager; getent passwd 1000; ls -la /home/*/.ssh")
        say(machine, f"curl -v --max-time 5 http://{login.CLOUD_IP}/1.0/meta-data/hostname")
        print(log.read_text() if log.exists() else "nothing on stderr")


with tempfile.TemporaryDirectory(dir=".") as name:
    for step in (stop, cloud):
        try:
            step(Path(name).resolve())
        except Exception as problem:  # noqa: BLE001
            print("PROBLEM", repr(problem)[-3000:], flush=True)
