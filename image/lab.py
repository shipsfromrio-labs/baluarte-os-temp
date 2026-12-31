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


SPY = r"""#!/bin/bash
# systemd-shutdown lets a process of root live whose name starts with @.
echo $$ > /sys/fs/cgroup/cgroup.procs
exec > /dev/kmsg 2>&1 < /dev/null
cd /
n=0
while [ $n -lt 25 ]; do
  read -r c < /proc/1/comm
  if [ "$c" != systemd ]; then
    n=$((n + 1))
    while read -r l; do echo "SPY$n map $l"; done < <(grep -H /etc /proc/[0-9]*/maps)
    while read -r l; do echo "SPY$n fd $l"; done < <(ls -l /proc/[0-9]*/fd /proc/[0-9]*/cwd 2> /dev/null | grep -E '^/proc|/etc|/var' | grep -B1 -E -- '-> /(etc|var)')
    [ $n != 3 ] || while read -r l; do echo "SPY$n ns $l"; done < <(readlink /proc/[0-9]*/ns/mnt | sort | uniq -c; ps ax -o pid,args | grep -v '\[')
  fi
  sleep 0.05
done
"""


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
        machine.run("cat > /run/spy << 'END'\n" + SPY + "END\nchmod +x /run/spy; mount -o remount,exec /run")
        machine.run("(exec -a @spy setsid bash /run/spy) > /dev/null 2>&1 < /dev/null &")
        say(machine, "sleep 1; ps ax -o pid,args | grep spy; grep -H /etc /proc/1/maps; ls -l /proc/1/fd | grep /etc")
        machine.run("systemctl --no-block reboot")
        print("=====", machine.ready(), flush=True)
        text = machine.console.text
        start = text.find("systemd-shutdown[1]")
        print(text[max(start - 2000, 0) : start + 24000])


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
    program.write_text(f"#!/bin/bash\necho $(date +%T.%N) >> {log}\nexec {sys.executable} {Path(login.__file__).resolve()} --cloud {answers} 2>> {log}\n")
    program.chmod(0o755)
    port = login.free_port()
    card = f"virtio-net-pci,net=169.254.169.0/24,guestfwd=tcp:{login.CLOUD_IP}:80-cmd:{program}"
    maker = ["-smbios", "type=1,manufacturer=OpenStack Foundation"]
    with Machine(login.copy(Path(sys.argv[1]), folder, "cloud"), card=card, ssh=port, extra=maker) as machine:
        print("===== cloud", machine.ready(), flush=True)
        say(machine, "mkdir -p /run/systemd/system/systemd-imdsd@.service.d; printf '[Service]\\nEnvironment=SYSTEMD_LOG_LEVEL=debug\\n' > "
                     "/run/systemd/system/systemd-imdsd@.service.d/d.conf; systemctl daemon-reload")
        say(machine, "for k in /1.0/meta-data/hostname /1.0/meta-data/public-ipv4 /1.0/meta-data/public-keys/0/openssh-key "
                     f"/openstack/latest/user_data; do curl -sS -w '%{{http_code}} %{{time_total}}\\n' --max-time 5 http://{login.CLOUD_IP}$k; done")
        say(machine, "rm -rf /run/systemd/imds/cache; SYSTEMD_LOG_LEVEL=debug /usr/lib/systemd/systemd-imds --import", 200)
        say(machine, "journalctl -b --no-pager -o short-monotonic | grep -i imds | tail -150")
        print(log.read_text() if log.exists() else "nothing on stderr")


with tempfile.TemporaryDirectory(dir=".") as name:
    for step in (stop, cloud):
        try:
            step(Path(name).resolve())
        except Exception as problem:  # noqa: BLE001
            print("PROBLEM", repr(problem)[-3000:], flush=True)
