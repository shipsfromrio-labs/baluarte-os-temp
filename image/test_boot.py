"""Boots the image and checks that everything in it started. Usage: test_boot.py <image>"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import vm  # noqa: E402

result = vm.boot(sys.argv[1], "uname -r; systemctl --failed --no-legend --plain")
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(result.output)
sys.exit(result.state != "running")
