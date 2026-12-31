import sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine, BootFailed
from test_machine_disk import GIB, empty, written

image = sys.argv[1]
with tempfile.TemporaryDirectory(dir=".") as folder:
    folder = Path(folder).resolve()
    disk, copies = written(image, folder), empty(folder, 6 * GIB)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        def show(command, seconds=60):
            try:
                code, output = machine.run(command, seconds)
            except BootFailed:
                code, output = "HUNG", machine.shell.text[-1500:]
            print(f"$ {command}\n{output}\n[{code}]", flush=True)
        print("=====", machine.ready(), flush=True)
        show("free -m; echo kept > /home/kept; echo nave > /etc/hostname; sync")
        show("baluarte backup prepare nvme0n1 --erase nvme0n1; free -m", 300)
        for round in range(3):
            show("touch -d '2 days ago' /var/lib/baluarte/backup/last; sync")
            machine.run("systemctl --no-block reboot")
            machine.shell.wait("^MACHINE-SHELL$", 180)
            print("===== round", round, flush=True)
            for _ in range(6):
                show("cut -d' ' -f1 /proc/uptime; timeout 5 systemctl is-system-running; timeout 5 systemctl list-jobs --no-pager; ls -l /run/dbus; ps ax -o pid,stat,args | grep -E 'dbus|backup|cryptsetup|btrfs|run-sys' | grep -v grep")
                time.sleep(2)
            show("timeout 20 systemctl is-system-running --wait; echo code $?", 60)
            show("timeout 10 systemctl status dbus.socket dbus-broker.service baluarte-backup.service --no-pager -l; journalctl -b --no-pager -o short-monotonic | tail -n 160")
