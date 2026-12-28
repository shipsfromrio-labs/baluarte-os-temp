"""Boots the image and checks that everything in it started. Usage: test_boot.py <image>"""

import re
import sys
from fnmatch import fnmatch
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "bench"))
import compare  # noqa: E402
import vm  # noqa: E402

# Between these two moments systemd only prepares itself. It takes 40 ms, and 700 when it waits for an answer
# from the console.
STAMPS = ["SecurityFinishTimestampMonotonic", "GeneratorsStartTimestampMonotonic"]
START = f"""echo $(($(systemctl show --value --property={STAMPS[1]}) - $(systemctl show --value --property={STAMPS[0]})))
"""
# Two services compete for the two CPUs. One has a single process that counts. The other tries to take more than its
# half: with eight processes that count, and with eight that do nothing but start short commands, each of which
# comes to a CPU as if it had never run. The single process gets about 0.2 of a CPU when every process counts the
# same, 0.7 when a service counts more for each CPU it keeps busy, and nearly a whole one when each has its half.
# Against eight that start commands the first run gave 0.85, so that contest asks for less.
SECONDS = 4
COUNT = "while :; do :; done"
SHARE = f"""share() {{
systemd-run --quiet --unit=many bash -c "for i in 1 2 3 4 5 6 7 8; do $1 & done; wait"
systemd-run --quiet --unit=one bash -c "{COUNT}"
sleep {SECONDS}
systemctl show --value --property=CPUUsageNSec one
systemctl stop one many
}}
share "{COUNT}"
share "while :; do /usr/bin/true; done"
"""
# image/mkosi.conf leaves out libraries, and nothing in the image may need one of them. Some programs of the packages
# need others that were never there, like the one of git for the passwords of a desktop.
LEFT_OUT = re.findall(r"^ +/usr/lib/(lib\S+)$", (HERE / "mkosi.conf").read_text(encoding="utf-8"), re.MULTILINE)
BROKEN = """echo without: $(find /usr/bin /usr/lib -type f \\( -perm /111 -o -name '*.so*' \\) \
  -exec ldd {} + 2> /dev/null | sed -n 's/^\\s*\\(.*\\) => not found$/\\1/p' | sort -u)
"""
rest = compare.SURFACE + BROKEN + "uname -r; systemctl --failed --no-legend --plain"
result = vm.boot(sys.argv[1], START + SHARE + rest)
waited, *used, ports, setuid, modules, broken, result.output = result.output.split("\n", 7)
shares = [int(time) / SECONDS / 1e9 for time in used]
surface = [ports, setuid, modules]
missed = [name for name in broken.split()[1:] if any(fnmatch(name, pattern) for pattern in LEFT_OUT)]
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(f"systemd got ready in {int(waited) / 1000:.0f} ms")
print(f"one process got {shares[0]:.2f} of a CPU against eight, and {shares[1]:.2f} against eight that start commands")
print(*surface, broken, f"left out and needed: {missed}", result.output, sep="\n")
bad = result.state != "running" or int(waited) > 300_000 or shares[0] < 0.8 or shares[1] < 0.7
# The kernel starts quietly, so whatever systemd says on the console went wrong.
said = [line for line in result.console.splitlines() if "systemd" in line]
print(*said, sep="\n")
sys.exit(bad or bool(said) or bool(missed) or not LEFT_OUT or surface != ["ports 0", "setuid 0", "modules 0"])
