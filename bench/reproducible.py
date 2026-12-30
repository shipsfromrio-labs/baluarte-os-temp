"""Counts the packages of an image that others built again, byte for byte. Usage: reproducible.py <system.manifest>

Arch publishes packages, and rebuilders make them again from the same sources and compare. This asks them, one after
the other, about the very versions in the image. Arch's own forgets a version on the day that Arch has a newer one, and
the image keeps the versions of its snapshot. So the next one is asked about what the ones before do not know, and only
about that: other bytes stay other bytes, whoever comes next. That holds as long as the first one answers. When it does
not, the next one is asked about everything, and what the first would have called other bytes may count as the same.
A version that nobody finished building counts as not reproduced.

Exit code: 0 with an answer, however bad, and 3 when no rebuilder gives one.
"""

import json
import sys
import urllib.request
from pathlib import Path

# Arch's own first. The other belongs to a university in Lucerne.
REBUILDERS = ["https://reproducible.archlinux.org", "https://reproducible.crypto-lab.ch"]
STATES = {"GOOD": "The same bytes", "BAD": "Other bytes", "UNKWN": "Not built again yet"}


class Unknown(Exception):
    """There is no answer, which is not the same as a good answer."""


def judge(packages, rebuilt):
    """Sorts the packages of the image into STATES."""
    if len(rebuilt) < 10_000:
        raise Unknown(f"the rebuilder lists only {len(rebuilt)} packages, so the list is not whole")
    states = {(item["name"], item["version"]): item["status"] for item in rebuilt}
    found = {state: [] for state in STATES}
    for name, version in packages.items():
        state = states.get((name, version), "UNKWN")
        if state not in found:
            raise Unknown(f"{name} has the state {state!r}, which this program does not know")
        found[state].append(name)
    return found


def fetch(rebuilder):
    rebuilt = []
    for suite in ("core", "extra"):
        url = f"{rebuilder}/api/v0/pkgs/list?distro=archlinux&suite={suite}"
        request = urllib.request.Request(url, headers={"User-Agent": "reproducible/1"})
        with urllib.request.urlopen(request, timeout=300) as answer:
            rebuilt += json.load(answer)
    return rebuilt


def main(manifest):
    packages = {item["name"]: item["version"] for item in json.loads(manifest.read_text())["packages"]}
    found, left = {state: [] for state in STATES}, packages
    answered = False
    for rebuilder in REBUILDERS:
        if not left:
            break
        try:
            answer = judge(left, fetch(rebuilder))
        except (OSError, ValueError, KeyError, TypeError, Unknown) as error:
            print(f"{rebuilder} gives no answer: {type(error).__name__}: {error}")
            continue
        answered = True
        print(f"asked {rebuilder} about {len(left)}: {len(answer['GOOD'])} the same, {len(answer['BAD'])} other")
        found["GOOD"] += answer["GOOD"]
        found["BAD"] += answer["BAD"]
        left = {name: packages[name] for name in answer["UNKWN"]}
    if not answered:
        print("UNKNOWN: no rebuilder answered")
        return 3
    found["UNKWN"] = list(left)
    for state, title in STATES.items():
        names = "" if state == "GOOD" else " ".join(["", *found[state]])
        print(f"{title}: {len(found[state])}{names}")
    print(f"reproducible {100 * len(found['GOOD']) / len(packages):.1f}")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1])))
