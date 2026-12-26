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
result = vm.boot(sys.argv[1], START + compare.SURFACE + "uname -r; systemctl --failed --no-legend --plain")
waited, *surface, result.output = result.output.split("\n", 4)
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(f"systemd got ready in {int(waited) / 1000:.0f} ms")
print(*surface, result.output, sep="\n")
sys.exit(result.state != "running" or int(waited) > 300_000 or surface != ["ports 0", "setuid 0", "modules 0"])
