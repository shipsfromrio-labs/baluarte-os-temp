"""Looks at the keyboard of the console after each of eight starts."""

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402
from test_machine_disk import written  # noqa: E402

UNIT = "systemd-vconsole-setup.service"
SEE = f"""systemctl show --value --property=ActiveState {UNIT}; cat /proc/uptime"""
wrong = 0
with tempfile.TemporaryDirectory() as place:
    disk = written(Path(sys.argv[1]).resolve(), Path(place))
    for turn in range(8):
        with Machine([(disk, "nvme")], card="e1000e") as machine:
            state = machine.ready()
            seen = [machine.run(SEE)[1].split() for _ in range(40)]
            machine.run("sleep 5")
            last = machine.run(SEE)[1].split()
            wrong += last[0] != "active"
            print(turn, state, [one[:2] for one in seen if one[0] != "active"][:4], last, flush=True)
            if turn == 0 or last[0] != "active" or any(one[0] != "active" for one in seen):
                print(machine.run(f"journalctl -b -o short-monotonic --no-pager -u {UNIT}; "
                                  "journalctl -b -o short-monotonic --no-pager -k | grep -i -E 'fb|drm|console'")[1])
            machine.run("sync")
print(f"{wrong} wrong")
sys.exit(bool(wrong))
