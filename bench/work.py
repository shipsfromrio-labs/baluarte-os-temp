"""Does what agents do inside several images, in turns, and says which differences are real.

Three things: build a Rust project, start a short program, and start a sandboxed command while other work takes every
CPU. The other work is of three kinds, one after another. Our kernel was tuned with the first, and not with the others.

Usage: work.py [--pairs 10] [--out file] name=image[:qcow2] name=image[:qcow2] ...

Build first: cargo build --release --examples

Every system gets the same programs, sources and libraries, from this host and on a disk it cannot write, and
builds in memory. So what differs is what the system adds: its kernel, and what else it runs. The project is a
library, which asks for no linker, and no system has to bring one. The sandbox is bubblewrap, for the same reason:
it runs on all of them. The C library is the exception: each program here runs with the one of the system.
"""

import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import compare
import vm

PROGRAM = Path(__file__).resolve().parent.parent / "target/release/examples/busy"
# The versions are part of the metric: with others, old and new numbers do not compare.
PROJECT = """[package]
name = "project"
version = "0.0.0"
edition = "2021"

[lib]
path = "lib.rs"

[dependencies]
aho-corasick = "=1.1.3"
memchr = "=2.7.4"
regex = "=1.11.1"
regex-automata = "=0.4.9"
regex-syntax = "=0.8.5"
"""
VENDORED = """[source.crates-io]
replace-with = "vendored"

[source.vendored]
directory = "/run/files/vendor"
"""
# The first build only brings the compiler into memory, which would time the disk of the host.
# The libraries are only for what came with them: the programs of the system have their own.
# In bash, because the shell of some of these systems is a smaller one.
INSIDE = (
    """bash <<'END-OF-SCRIPT'
set -e
"""
    + compare.STOLEN
    + """mkdir -p /run/files /run/build
mount -o ro /dev/vdb /run/files
mount -t tmpfs tmpfs /run/build
export HOME=/run/build PATH=/run/files/toolchain/bin:$PATH
cp -r /run/files/project /run/build/
cd /run/build/project
build() { LD_LIBRARY_PATH=/run/files/libraries cargo build --release --offline --quiet --target-dir "../$1"; }
build first
before=$(stolen)
start=${EPOCHREALTIME/./}
bash -c "$(declare -f build); build second && times"
echo wall $((${EPOCHREALTIME/./} - start))
echo stolen $(($(stolen) - before))
# The same program on every system, started by itself, before our load. compare.py starts the system's own.
echo spawn $(LD_LIBRARY_PATH=/run/files/libraries /run/files/busy time 1000 /run/files/busy exit)
loads=$((2 * $(nproc)))
load() { systemd-run --quiet --unit="busy-$1" /bin/bash -c "$2"; }
sandboxed() {
  sleep 1
  LD_LIBRARY_PATH=/run/files/libraries /run/files/busy time "$1" /run/files/bwrap --unshare-all --uid 1000 --gid 1000 \
    --die-with-parent --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 \
    --proc /proc --dev /dev --tmpfs /tmp -- /usr/bin/true
}
# A load that died early would have left the command alone, and one that lives on would be there for the next.
end() {
  [ "$(grep -lsx busy /proc/[0-9]*/comm | wc -l)" -ge "$loads" ] || { echo "a load died"; exit 1; }
  systemctl stop "busy-*.service"
  while grep -qsx busy /proc/[0-9]*/comm; do sleep 0.1; done
}
# In a service of its own, as the work of another agent would be.
load one "exec /run/files/busy load $loads"
sandboxed 1000
end
# The same work, of as many agents as there are programs.
for ((n = 0; n < loads; n++)); do load "$n" "exec /run/files/busy load 1"; done
echo crowd $(sandboxed 300)
end
# One agent whose programs are short, and wait in between.
load starts "for ((n = 0; n < $loads; n++)); do /run/files/busy starts & done; wait"
echo starts $(sandboxed 300)
end
# Only a script that came this far says so.
echo loads $loads
END-OF-SCRIPT
"""
)


def run(*command, **options):
    return subprocess.run(command, check=True, text=True, stdout=subprocess.PIPE, **options).stdout


def make_disk(folder):
    """A disk with the compiler and the sandbox of this host, what they need, and the project with its sources."""
    content = folder / "content"
    project = content / "project"
    (project / ".cargo").mkdir(parents=True)
    (project / "Cargo.toml").write_text(PROJECT)
    (project / "lib.rs").write_text("pub use regex::Regex;\n")
    run("cargo", "vendor", "--quiet", str(content / "vendor"), cwd=project)
    (project / ".cargo/config.toml").write_text(VENDORED)

    toolchain = Path(run("rustc", "--print", "sysroot").strip())
    for part in ("bin/cargo", "bin/rustc", "lib"):
        target = content / "toolchain" / part
        target.parent.mkdir(parents=True, exist_ok=True)
        (shutil.copytree if (toolchain / part).is_dir() else shutil.copy2)(toolchain / part, target)
    shutil.copy2(PROGRAM, content)
    shutil.copy2("/usr/bin/bwrap", content)
    (content / "libraries").mkdir()
    # Every system has its own C library, and no program can bring another.
    for library in re.findall(r"=> (/\S+)", run("ldd", str(toolchain / "bin/rustc"), "/usr/bin/bwrap")):
        if not re.search(r"/lib(c|m|dl|rt|pthread)\.so|/toolchain|librustc_driver", library):
            shutil.copy2(library, content / "libraries")

    disk = folder / "work.img"
    size = sum(file.stat().st_size for file in content.rglob("*") if file.is_file()) // 2**20 * 5 // 4 + 64
    run("mke2fs", "-q", "-t", "ext4", "-d", str(content), str(disk), f"{size}M")
    return disk


def measure(image, disk):
    path, _, disk_format = image.partition(":")
    result = vm.boot(path, INSIDE, memory=4096, timeout=600, disk_format=disk_format or "raw", disks=[disk])
    names = "wall|stolen|spawn half|half|slow|crowd half|starts half|loads"
    said = dict(re.findall(rf"^({names}) ([\d.]+)", result.output, re.MULTILINE))
    if len(said) < 8:
        raise SystemExit(f"{image} did not finish the work:\n{result.output}\n{result.console[-3000:]}")
    return {
        "build_ms": int(said["wall"]) / 1000,
        "build_cpu_ms": compare.seconds(result.output) * 1000,
        "build_stolen_ms": int(said["stolen"]) * 10,
        # By the clock, which counts what the host stole on every system alike. CPU time does not.
        "spawn_same_wall_us": float(said["spawn half"]) * 1000,
        "toolcall_half_us": float(said["half"]) * 1000,
        "toolcall_slow_us": float(said["slow"]) * 1000,
        # Only the middle one: the slowest 1% of 300 are three.
        "toolcall_crowd_half_us": float(said["crowd half"]) * 1000,
        "toolcall_starts_half_us": float(said["starts half"]) * 1000,
    }


def main():
    options = compare.arguments().parse_args()
    print(run("rustc", "--version").strip(), run("bwrap", "--version").strip(), sep="\n")
    with tempfile.TemporaryDirectory() as folder:
        disk = make_disk(Path(folder))
        compare.take_turns(options, lambda image: measure(image, disk))


if __name__ == "__main__":
    sys.stdout.reconfigure(line_buffering=True)
    main()
