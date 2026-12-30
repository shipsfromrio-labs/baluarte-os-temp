"""Boots the image and checks that everything in it started. Usage: test_boot.py <image>"""

import json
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
# QEMU's network gives the machine an address, a router (10.0.2.2, which the kernel writes backwards) and a server for
# names, and leads nowhere. So this shows that the machine asks, and that programs find what it was told, but not that a
# name gets an answer. The start waits for none of it: a network that says nothing must not hold up a machine. This runs
# before SURFACE, which then counts the ports of a machine that is on a network.
NETWORK = r"""for i in $(seq 100); do grep -qsx 'nameserver 10[.]0[.]2[.]3' /etc/resolv.conf && break; sleep 0.1; done
echo network: waited for $(systemctl is-active network-online.target), \
router $(sed -n 's/^[^\t]*\t00000000\t\([0-9A-F]*\)\t.*/\1/p' /proc/net/route), \
names $(grep -osx 'nameserver 10[.]0[.]2[.]3' /etc/resolv.conf)
"""
ONLINE = "network: waited for inactive, router 0202000A, names nameserver 10.0.2.3"
# image/mkosi.conf leaves out libraries, and nothing in the image may need one of them. Some programs of the packages
# need others that were never there, like the one of git for the passwords of a desktop.
LEFT_OUT = re.findall(r"^ +/usr/lib/(lib\S+)$", (HERE / "mkosi.conf").read_text(encoding="utf-8"), re.MULTILINE)
BROKEN = """echo without: $(find /usr/bin /usr/lib -type f \\( -perm /111 -o -name '*.so*' \\) \
  -exec ldd {} + 2> /dev/null | sed -n 's/^\\s*\\(.*\\) => not found$/\\1/p' | sort -u)
"""
# A login asks for the modules that these files name, and one that is not there is an error in the journal at best. A
# "-" before the line says that the module may be missing.
MODULES = """echo modules without: $(grep -ohE '^[^-#].*[^a-z0-9_]pam_[a-z0-9_]+[.]so' /etc/pam.d/* /usr/lib/pam.d/* \
  | grep -oE 'pam_[a-z0-9_]+[.]so' | sort -u | while read -r name; do
  [ -n "$(find /usr/lib -path "*/security/$name")" ] || echo "$name"; done)
"""
# Other libraries are opened only when a program comes to need them, so ldd says nothing about them, no package has to
# ask for them, and what is missing shows on the day that somebody needs it. The programs name them in notes of JSON
# (https://uapi-group.org/specifications/specs/elf_dlopen_metadata/), each with a zero before and after it. grep reads
# them, because systemd-analyze needs one of these libraries itself.
OPENED = """echo $(find /usr/lib -name '*.so*' -printf '%f ')
find /usr/bin /usr/lib -type f \\( -perm /111 -o -name '*.so*' \\) \
  -exec grep -azH '^\\[{.*"soname"' {} + | tr '\\0\\n' '  '; echo
"""
# What the image does without, although programs in it say that they need it or should have it.
WITHOUT = {
    "apparmor": "the kernel is built without it",
    "archive": "nothing here imports or exports a system as a tar file",
    "bpf": "no service here limits itself to some network cards or some kinds of file system",
    "cryptsetup": "the kernel opens and checks the disk by itself",
    "microhttpd": "nobody reads the journal of this machine over HTTP",
    "tpm": "the kernel has no driver for one",
}
# When a library is missing, systemd starts a service without the limits that needed it, and says so to nobody. So one
# service shows that its limits are real: system calls are filtered, and it cannot reach even its own machine. Over UDP,
# because a connection that may not leave is tried again for minutes.
LOCKED = """systemd-run --quiet --collect --pipe --wait -p SystemCallFilter=~reboot -p IPAddressDeny=any \
  bash -c 'grep ^Seccomp: /proc/self/status; echo > /dev/udp/127.0.0.1/9' 2>&1 | tr '\\n\\t' '  '; echo
"""
# What the kernel says about the check of its own calls. Which of its ways it takes depends on the processor.
CALLS = "echo $(dmesg | grep -o 'Using .*CFI.*')\n"
# Our settings of the kernel, and what the running system has. A file of systemd that is read later can undo ours.
OURS = (HERE / "mkosi.extra/usr/lib/sysctl.d/60-baluarte.conf").read_text(encoding="utf-8")
SETTINGS = dict(re.findall(r"^([\w.]+) = (\S+)$", OURS, re.MULTILINE))
READ = f"echo $(cd /proc/sys; cat {' '.join(name.replace('.', '/') for name in SETTINGS)})\n"
# The kernel starts the program that keeps what a crashed one left, and no other. So two programs crash, the second
# after somebody has named another program for it: both are kept, and the other program never ran.
CRASHES = r"""crash() {
(bash -c 'kill -SEGV $$') 2> /dev/null
for i in $(seq 50); do [ "$(ls /var/lib/systemd/coredump | wc -l)" -ge "$1" ] && break; sleep 0.1; done
}
crash 1
printf '#!/usr/bin/bash\ntouch /run/other-ran\n' > /run/other
chmod +x /run/other
sed 's,^|[^ ]*,|/run/other,' /proc/sys/kernel/core_pattern > /run/pattern
cat /run/pattern > /proc/sys/kernel/core_pattern
crash 2
echo "crashes kept $(ls /var/lib/systemd/coredump | wc -l), others started $(ls /run/other-ran 2> /dev/null | wc -l)"
"""


def absent(here, notes):
    """The features with no library, of those that a program requires or recommends, and one such program for each."""
    found = {}
    for program, note in re.findall(r"(/usr/\S+?):(\[\{.*?\}\])", notes):
        for wanted in json.loads(note):
            names = wanted["soname"]
            if wanted.get("priority", "recommended") != "suggested" and not here & set(names):
                found.setdefault(wanted.get("feature", names[0]), program)
    return found


rest = NETWORK + compare.SURFACE + BROKEN + MODULES + OPENED + LOCKED + CALLS + READ + CRASHES
result = vm.boot(sys.argv[1], START + SHARE + rest + "uname -r; systemctl --failed --no-legend --plain")
lines = result.output.split("\n", 15)
waited, *used, network, ports, setuid, modules, broken, logins, here, notes, locked, calls, has, crashes, last = lines
lacks = absent(set(here.split()), notes)
unexplained = {feature: program for feature, program in lacks.items() if feature not in WITHOUT}
shares = [int(time) / SECONDS / 1e9 for time in used]
surface = [ports, setuid, modules]
undone = [name for name, value in zip(SETTINGS, has.split(), strict=True) if value != SETTINGS[name]]
missed = [name for name in broken.split()[1:] if any(fnmatch(name, pattern) for pattern in LEFT_OUT)]
print(f"{result.state}: ready in {result.ready_ms:.0f} ms, {result.ready_cpu_ms:.0f} ms of CPU")
print(f"systemd got ready in {int(waited) / 1000:.0f} ms")
print(f"one process got {shares[0]:.2f} of a CPU against eight, and {shares[1]:.2f} against eight that start commands")
print(network, *surface, broken, logins, f"left out and needed: {missed}", sep="\n")
print(f"{notes.count('soname')} notes on libraries to open; not here: {lacks}; without a reason: {unexplained}")
print(f"a service with limits says: {locked}")
print(f"the kernel says of its calls: {calls}")
print(f"{len(SETTINGS)} settings of ours, and not as we set them: {undone}")
print(crashes)
print(last)
bad = result.state != "running" or int(waited) > 300_000 or shares[0] < 0.8 or shares[1] < 0.7
# The kernel starts quietly, so whatever systemd says on the console went wrong.
said = [line for line in result.console.splitlines() if "systemd" in line]
print(*said, sep="\n")
bad = bad or logins != "modules without:" or bool(missed) or not LEFT_OUT or bool(unexplained) or not notes.strip()
bad = bad or "Seccomp: 2" not in locked or "Operation not permitted" not in locked or not calls
bad = bad or network != ONLINE or not SETTINGS or bool(undone) or crashes != "crashes kept 2, others started 0"
sys.exit(bad or bool(said) or surface != ["ports 0", "setuid 0", "modules 0"])
