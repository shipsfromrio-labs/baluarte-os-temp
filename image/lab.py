"""Asks a machine why it has no partition for its state, and why it can make no user."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

from machine import Machine

STEPS = [
    "rpm -q systemd; pacman -Q systemd btrfs-progs; systemctl --version | head -1; mkfs.btrfs --version",
    "zcat /proc/config.gz | grep -E 'WRITE_MOUNTED|BTRFS|BLK_DEV_LOOP'; cat /proc/filesystems | grep -v nodev",
    "ls /run/systemd/journal; systemctl status systemd-journald.socket --no-pager",
    "cat /run/baluarte/repart/state.conf",
    "mkdir -p /run/try; SYSTEMD_LOG_LEVEL=debug systemd-repart --dry-run=no --seed=random "
    "--definitions=/run/baluarte/repart /dev/vda; echo code $?",
    "lsblk; blkid",
    "dmesg | tail -5",
    "mount -t btrfs /dev/vda6 /run/try; echo code $?; umount /run/try",
    "ls -la /home /var/home /etc/passwd /etc/shadow /etc /run/credentials/@system; mount | grep -E ' /(etc|var|home)'",
    "which openssl useradd passwd mkpasswd chown chmod ssh-keygen localectl timedatectl hostnamectl",
    "/usr/lib/baluarte/setup --help",
    "journalctl -b --no-pager -o short-monotonic | grep -v kernel | tail -80",
]

with tempfile.TemporaryDirectory(dir=".") as folder:
    disk = Path(folder) / "disk.raw"
    shutil.copy(sys.argv[1], disk)
    os.truncate(disk, 8 << 30)
    with Machine([(disk, "virtio")]) as machine:
        print("=====", machine.ready(), flush=True)
        for step in STEPS:
            code, output = machine.run(step)
            print(f"$ {step}\n{output}\n[{code}]", flush=True)
