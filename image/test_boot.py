"""Boots the image and runs one command in it. Usage: test_boot.py <image>"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import vm  # noqa: E402

result = vm.boot(sys.argv[1], "uname -r; . /usr/lib/os-release; echo $ID; systemctl --failed --no-legend --plain")
print(f"ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(result.output)
kernel, distribution, *failed = result.output.splitlines()
sys.exit(1 if failed else 0)
