"""Starts an encrypted disk again and again in a machine whose TPM does not know it, and looks for the question."""

import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import HELLO, Machine  # noqa: E402
from test_machine_disk import empty, install, stop, written  # noqa: E402
from vm import BootFailed  # noqa: E402

QUESTION = r"(?i)(passphrase|recovery key|password).*:"
EARLY = {"systemd.unit-dropin.state.target": "[Unit]\nWants=test-shell.service\n"}
LOOK = """systemctl list-jobs --no-pager; ls -la /run/systemd/ask-password /dev/tpm* /dev/console; cat /proc/consoles
systemctl status --no-pager systemd-ask-password-console.path systemd-ask-password-console.service state.service
ps axfww 2> /dev/null || true; journalctl -b --no-pager -o short-monotonic | tail -n 150"""
wrong = 0
with tempfile.TemporaryDirectory() as place:
    folder = Path(place)
    stick, disk = written(Path(sys.argv[1]).resolve(), folder), empty(folder)
    with Machine([(stick, "usb"), (disk, "nvme")], tpm=folder / "tpm") as machine:
        machine.ready()
        print(install(machine, encrypt="tpm2")[0])
        stop(machine)
    with Machine([(disk, "nvme")], tpm=folder / "tpm") as machine:
        print(machine.ready())
        stop(machine)
    for turn in range(40):
        again = folder / "again.raw"
        subprocess.run(["cp", "--sparse=always", "--reflink=auto", disk, again], check=True)
        early = turn % 2 == 1
        begin = time.monotonic()
        with Machine([(again, "nvme")], tpm=folder / "other", credentials=EARLY if early else None) as machine:
            try:
                machine.console.wait(QUESTION, 60)
                print(turn, early, f"asked after {time.monotonic() - begin:.1f} s", flush=True)
            except BootFailed as error:
                wrong += 1
                print(turn, early, "NO QUESTION", repr(str(error)[-600:]), flush=True)
                try:
                    if early:
                        machine.shell.wait(f"^{HELLO}$", 5)
                        print(machine.run(LOOK, 30)[1], flush=True)
                    screen = folder / "screen.ppm"
                    machine.ask("screendump", filename=str(screen))
                    machine.ask("human-monitor-command", **{"command-line": "info registers"})
                    print("screen", screen.stat().st_size, flush=True)
                    machine.console.send("\r")
                    time.sleep(3)
                    print("after a key:", repr(machine.console.text[-400:]), flush=True)
                except (BootFailed, OSError, SystemExit) as error:
                    print("and the machine says nothing:", error, flush=True)
        shutil.rmtree(folder / "other")
print(f"{wrong} wrong")
sys.exit(bool(wrong))
