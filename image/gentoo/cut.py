"""Cuts the index of Gentoo's binary host at a date. Usage: cut.py <Packages> <YYYY/MM/DD> <address> <out>

The host publishes one index that changes all the time and keeps no index of past days. It does keep older builds
for some months, and says when each was made. Without the later ones, the index is close to the one of that day.
It also holds builds of the SELinux profile, often the newest of their version. Those are left out too.
"""

import sys
from datetime import datetime, timezone
from pathlib import Path


def cut(text, limit, address):
    """The index with the builds made before `limit` (seconds since 1970) without SELinux, fetched from `address`."""
    head, *entries = text.strip("\n").split("\n\n")
    kept = []
    for entry in entries:
        fields = dict(line.split(": ", 1) for line in entry.split("\n") if ": " in line)
        if int(fields["BUILD_TIME"]) < limit and "selinux" not in fields.get("USE", "").split():
            kept.append(entry)
    if not kept:
        raise ValueError("no build is older than the date")
    lines = [line for line in head.split("\n") if not line.startswith(("PACKAGES:", "URI:", "TIMESTAMP:"))]
    lines += [f"PACKAGES: {len(kept)}", f"TIMESTAMP: {limit}", f"URI: {address}"]
    return "\n\n".join(["\n".join(sorted(lines)), *kept]) + "\n\n"


def main(index, day, address, out):
    limit = int(datetime.strptime(day, "%Y/%m/%d").replace(tzinfo=timezone.utc).timestamp())
    Path(out).write_text(cut(Path(index).read_text(encoding="utf-8"), limit, address), encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:])
