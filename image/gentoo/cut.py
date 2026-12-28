"""Cuts the index of Gentoo's binary host at a date. Usage: cut.py <Packages> <YYYY/MM/DD> <address> <out>

The host publishes one index that changes all the time and keeps no index of past days. It does keep older builds
for some months, and says when each was made. Without the later ones, the index is close to the one of that day.
It also holds several builds of one version, for other profiles and with more options, often the newest ones. Of each
version one build stays: one with what a system with systemd needs, and then with the fewest other options, because
a keyring or X would bring much behind them.
"""

import sys
from datetime import datetime, timezone
from pathlib import Path


# What the profile of a system with systemd turns on. su of util-linux and Python 3.14 are its defaults too.
WANTED = {"systemd", "udev", "su", "stack-realign", "python_single_target_python3_14"}


def rank(fields):
    """Smaller is better: more of WANTED, fewer other options, built with pgo, newer."""
    use = set(fields.get("USE", "").split())
    return -len(use & WANTED), len(use - WANTED - {"pgo"}), "pgo" not in use, -int(fields["BUILD_TIME"])


def cut(text, limit, address):
    """The index with one build of each version made before `limit` (seconds since 1970), fetched from `address`."""
    head, *entries = text.strip("\n").split("\n\n")
    best = {}
    for entry in entries:
        fields = dict(line.split(": ", 1) for line in entry.split("\n") if ": " in line)
        if int(fields["BUILD_TIME"]) >= limit or "selinux" in fields.get("USE", "").split():
            continue
        if fields["CPV"] not in best or rank(fields) < best[fields["CPV"]][0]:
            best[fields["CPV"]] = rank(fields), entry
    kept = [entry for _, entry in best.values()]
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
