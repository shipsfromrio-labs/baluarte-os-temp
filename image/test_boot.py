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
# Two services compete for the two CPUs, one with eight processes and one with a single one. The single one gets
# about 0.2 of a CPU when every process counts the same, and more than half of one when every service does.
SECONDS = 4
BUSY = "for i in $(seq 2 $0); do while :; do :; done & done; while :; do :; done"
SHARE = f"""for n in 8 1; do systemd-run --quiet --unit=busy$n sh -c '{BUSY}' $n; done
sleep {SECONDS}
systemctl show --value --property=CPUUsageNSec busy1
systemctl stop busy1 busy8
"""
result = vm.boot(sys.argv[1], START + SHARE + compare.SURFACE + "uname -r; systemctl --failed --no-legend --plain")
waited, used, *surface, result.output = result.output.split("\n", 5)
share = int(used) / SECONDS / 1e9
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(f"systemd got ready in {int(waited) / 1000:.0f} ms")
print(f"one process against eight of another service got {share:.2f} of a CPU")
print(*surface, result.output, sep="\n")
bad = result.state != "running" or int(waited) > 300_000 or share < 0.5
sys.exit(bad or surface != ["ports 0", "setuid 0", "modules 0"])
