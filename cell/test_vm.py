"""Tests the cell inside our own system. Usage: test_vm.py <image> [vmlinuz] [attempts|orphans|crowd|cost|parts ...]

Build first: image/build.sh, whose cell is the one tested, and cargo build --release --examples
With target/bwrap, `cost` measures bubblewrap beside the cell; image/builder has one.
With `vmlinuz`, the kernel starts without firmware, using the command line that image/assemble.sh wrote.
"""

import shutil
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "bench"))
import vm  # noqa: E402

# Not the one that cargo makes for this machine: that one looks for its libraries at every start.
SHIPPED = "target/image/x86_64-unknown-linux-musl/release/cell"
RUNS = {
    "attempts": "attempts /run/files/escapes.toml",
    "orphans": "orphans 200",
    "crowd": "crowd 12",
    "cost": "cost 300",
    "parts": "parts 300",
}

image, *rest = sys.argv[1:]
kernel = None
if rest and rest[0] not in RUNS:
    kernel = (rest.pop(0), Path(image).with_name("cmdline").read_text().strip())

with tempfile.TemporaryDirectory() as folder:
    for file in (SHIPPED, "target/release/examples/escapes", "cell/escapes.toml"):
        shutil.copy(ROOT / file, folder)
    if (ROOT / "target/bwrap").exists():
        shutil.copy(ROOT / "target/bwrap", folder)
    commands = "; ".join(f"/run/files/escapes {RUNS[name]} 2>&1 || echo FAILED" for name in rest or RUNS)
    result = vm.boot(
        image, f"mkdir /run/files && mount -o ro /dev/vdb /run/files; {commands}", kernel=kernel, files=folder, timeout=600
    )
print(result.output)
sys.exit("FAILED" in result.output)
