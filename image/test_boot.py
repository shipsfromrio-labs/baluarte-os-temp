"""Boots the image and checks that everything in it started. Usage: test_boot.py <image>"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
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
# image/mkosi.conf leaves out libraries. None of them may be one that a program or a library of the image needs.
BROKEN = """echo without: $(find /usr/bin /usr/lib -type f \\( -perm /111 -o -name '*.so*' \\) \
  -exec ldd {} + 2> /dev/null | sed -n 's/^\\s*\\(.*\\) => not found$/\\1/p' | sort -u)
"""
rest = compare.SURFACE + BROKEN + "uname -r; systemctl --failed --no-legend --plain"
result = vm.boot(sys.argv[1], START + SHARE + rest)
waited, *used, ports, setuid, modules, broken, result.output = result.output.split("\n", 7)
shares = [int(time) / SECONDS / 1e9 for time in used]
surface = [ports, setuid, modules]
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(f"systemd got ready in {int(waited) / 1000:.0f} ms")
print(f"one process got {shares[0]:.2f} of a CPU against eight, and {shares[1]:.2f} against eight that start commands")
print(*surface, broken, result.output, sep="\n")
bad = result.state != "running" or int(waited) > 300_000 or shares[0] < 0.8 or shares[1] < 0.7
# The kernel starts quietly, so whatever systemd says on the console went wrong.
said = [line for line in result.console.splitlines() if "systemd" in line]
print(*said, sep="\n")
sys.exit(bad or bool(said) or broken != "without:" or surface != ["ports 0", "setuid 0", "modules 0"])
