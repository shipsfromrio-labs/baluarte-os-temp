import sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine, BootFailed
from test_machine_disk import GIB, empty, written

image = sys.argv[1]
def show(machine, command, seconds=60):
    try:
        code, output = machine.run(command, seconds)
    except BootFailed:
        code, output = "HUNG", machine.shell.text[-1500:]
    print(f"$ {command}\n{output}\n[{code}]", flush=True)
with tempfile.TemporaryDirectory(dir=".") as folder:
    folder = Path(folder).resolve()
    disk, copies = written(image, folder), empty(folder, 6 * GIB)
    with Machine([(disk, "virtio"), (copies, "nvme")]) as machine:
        print("=====", machine.ready(), flush=True)
        show(machine, "echo kept > /home/kept; baluarte backup prepare nvme0n1 --erase nvme0n1", 300)
        machine.run("systemctl --no-block poweroff"); machine.process.wait(120)
    for with_copies in (True, False, True):
        disk.unlink(); disk = written(image, folder)
        with Machine([(disk, "virtio")] + ([(copies, "nvme")] if with_copies else [])) as machine:
            print("===== new machine, copies:", with_copies, machine.ready(), flush=True)
            show(machine, "cut -d' ' -f1 /proc/uptime; ls -ld /home /var/home /root /srv; cat /run/baluarte/state; findmnt /var; lsblk -o NAME,SIZE,FSTYPE,LABEL,PARTLABEL,MOUNTPOINTS; systemctl --failed --no-legend --plain; systemctl list-jobs --no-pager")
            time.sleep(5)
            show(machine, "ls -ld /home /var/home; cat /run/baluarte/state; findmnt /var; systemctl is-system-running; journalctl -b --no-pager -o short-monotonic | grep -v 'kernel:' | head -n 170")
