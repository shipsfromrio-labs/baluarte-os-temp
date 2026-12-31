"""Does what docs/machine/everyday.md says, and looks whether it is still so after a restart.

Usage: test_machine_everyday.py <image>
"""

import re
import sys
import tempfile
from pathlib import Path

from machine import Machine
from test_machine_disk import WRONG, expect, restart, written

PAGE = Path(__file__).resolve().parent.parent / "docs/machine/everyday.md"


def blocks():
    """The two files of the page for something that runs by itself."""
    return re.findall(r"^```ini\n(.*?)^```$", PAGE.read_text(encoding="utf-8"), re.MULTILINE | re.DOTALL)


def tab(machine, typed):
    """What a terminal shows when bia types this and Tab. Then the line is said instead of done."""
    keys = f"sleep 2; printf '{typed}\\t'; sleep 2; printf '\\001echo said \\005\\nexit\\n'; sleep 1"
    return machine.run(f"({keys}) | setpriv --reuid=bia --regid=bia --init-groups env HOME=/home/bia TERM=vt100 "
                       "script --quiet --command 'bash -i' /dev/null")[1]  # fmt: skip


def tries(machine):
    expect("the machine starts", (state := machine.ready()) == "running", state)
    machine.check("useradd --create-home --groups wheel ana && useradd --create-home bia")
    machine.check("echo 'bia:a long password' | chpasswd")
    expect("somebody is added", "wheel" in machine.check("id ana") and "wheel" not in machine.check("id bia"))
    machine.check("hostnamectl hostname ship && timedatectl set-timezone America/Sao_Paulo")
    machine.check("echo '192.0.2.7 printer' >> /etc/hosts")
    for name in ("nano", "top", "systemd-cgtop", "scp", "tmux", "less"):
        expect(f"there is {name}", machine.run(f"command -v {name}")[0] == 0)
    top = machine.check("top -b -n 1 | head -n 8")
    expect("top shows the processes", "PID" in top, top)
    expect("the disk has a size", re.search(r"\d+G ", said := machine.check("df -h /var")), said)
    expect("networkctl shows an address", "10.0.2.15" in (said := machine.check("sleep 5; networkctl status")), said)

    # What Tab does, for somebody who is not root.
    for typed, whole in {
        "baluarte wi": "baluarte wifi",
        "baluarte box sa": "baluarte box save",
        "baluarte compose sh": "baluarte compose show",
        "run0 baluarte wifi jo": "run0 baluarte wifi join",
        "systemctl daemon-rel": "systemctl daemon-reload",
    }.items():
        said = tab(machine, typed)
        # The shell tells the terminal that the line is over, and what it says comes right after that.
        done = re.search(rf"^(\x1b\[\?2004l)?\r?said {whole} *\r?$", said, re.MULTILINE)
        expect(f"Tab completes `{typed}`", done, repr(said))

    service, timer = blocks()
    machine.check(f"cat > /etc/systemd/system/tidy.service <<'END'\n{service}END\n"
                  f"cat > /etc/systemd/system/tidy.timer <<'END'\n{timer}END\n"
                  "systemctl daemon-reload && systemctl enable --now tidy.timer")  # fmt: skip
    listed = machine.check("systemctl list-timers --no-pager")
    expect("the timer waits for four in the morning", re.search(r"04:00:00 -03.*tidy\.service", listed), listed)
    machine.check("install -d -o ana -g ana /home/ana/downloads && cd /home/ana/downloads && "
                  "touch new && touch -d '40 days ago' old && chown ana: new old && systemctl start tidy")  # fmt: skip
    left = machine.check("ls /home/ana/downloads")
    expect("what it starts does its work", left == "new", left)
    # systemd waits up to a minute more, to do several such things at once.
    machine.check("systemd-run --quiet --on-active=1s touch /run/later")
    expect(
        "something runs once, later",
        machine.run("for i in $(seq 90); do [ ! -e /run/later ] || exit 0; sleep 1; done; exit 1")[0] == 0,
    )

    expect("it starts again", (state := restart(machine)) == "running", state)
    said = machine.check(
        "uname -n; date +%Z; getent hosts printer; id -un bia; systemctl is-enabled tidy.timer"
    ).split()
    expect("all of it stays", said == ["ship", "-03", "192.0.2.7", "printer", "bia", "enabled"], said)
    failed = machine.check("systemctl --failed --no-legend --plain")
    expect("nothing failed", not failed, failed)


def main():
    with tempfile.TemporaryDirectory() as folder:
        with Machine([(written(sys.argv[1], Path(folder)), "virtio")]) as machine:
            tries(machine)
    print(f"{len(WRONG)} wrong")
    sys.exit(bool(WRONG))


if __name__ == "__main__":
    main()
