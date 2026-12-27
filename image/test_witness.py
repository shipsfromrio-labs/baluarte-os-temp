"""Runs programs that are not part of the system and reads what the witness says. Usage: test_witness.py <image>"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))
import vm  # noqa: E402

# What the witness must name, and how it is started. `sleep` stays long enough for its user and service to be read.
PLANTED = {
    "/var/planted": "/var/planted 0.3",
    "/run/with space": "'/run/with space' 0.3",
    "/dev/shm/here": "(cd /dev/shm && ./here 0.3)",
    "/var/renamed": "bash -c 'exec -a /usr/bin/sleep /var/renamed 0.3'",
    "/var/service": "systemd-run --quiet --wait --unit=suspect /var/service 0.3",
    "/var/user": "setpriv --reuid 1000 --regid 1000 --clear-groups /var/user 0.3",
    # In a folder that nobody outside this one process can see.
    "/mnt/hidden": "unshare --mount sh -c 'mount -t tmpfs none /mnt; cp /usr/bin/sleep /mnt/hidden; /mnt/hidden 0.3'",
}
SCRIPT = "/var/script"
MANY = 200

guest = [f"cp /usr/bin/sleep '{path}'" for path in PLANTED if not path.startswith("/mnt/")]
guest += PLANTED.values()
guest += [
    f"printf '#!/bin/sh\\nsleep 0.3\\n' > {SCRIPT}; chmod +x {SCRIPT}; {SCRIPT}",
    # The system's own, by every name it has. None of them may appear.
    "/usr/bin/true; /bin/true; (cd /usr/bin && ./sleep 0.3)",
    # The same program again and again is one line.
    f"for i in $(seq {MANY}); do /var/planted 0; done",
    "sleep 1; journalctl --unit witness --output cat --no-pager",
]
result = vm.boot(sys.argv[1], "\n".join(guest))
seen = {}
for line in result.output.splitlines():
    if line.startswith("{"):
        entry = json.loads(line)
        seen.setdefault(entry.get("program", "lost"), []).append(entry)
    else:
        print(line)
for name, entries in seen.items():
    print(name, *entries, sep="\n  ")

problems = [f"{path} ran and nobody said so" for path in [*PLANTED, SCRIPT] if path not in seen]
problems += [f"{path} is not something to tell" for path in seen if path not in [*PLANTED, SCRIPT]]
if not problems:
    if seen["/var/service"][0].get("group") != "/system.slice/suspect.service":
        problems.append("the line does not name the service")
    if seen["/var/user"][0].get("user") != 1000:
        problems.append("the line does not name the user")
    # Twice at most: a run that has ended before anybody looks has no service and no user to tell.
    if len(seen["/var/planted"]) > 2:
        problems.append(f"{len(seen['/var/planted'])} lines for one program")
print(*problems, sep="\n")
sys.exit(bool(problems) or result.state != "running")
