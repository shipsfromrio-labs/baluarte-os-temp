"""Fails if the final configuration differs from what the fragments asked for.

`make olddefconfig` drops, without a word, every option whose dependencies are missing.
When two fragments name the same option, the later one counts, as in scripts/kconfig/merge_config.sh. Each such change
is printed, so that nobody takes back unseen what another file asked for.
Usage: check_config.py <.config> <fragment>...
"""

import re
import sys
from pathlib import Path

LINE = re.compile(r"^(?:(CONFIG_\w+)=(.*)|# (CONFIG_\w+) is not set)$")


def options(path):
    found = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if match := LINE.match(line):
            found[match[1] or match[3]] = match[2] if match[1] else "n"
    return found


def merge(fragments):
    """What the fragments ask for together, and a line for each option that a later one changed."""
    wanted, changes = {}, []
    for path in map(Path, fragments):
        for name, value in options(path).items():
            before, file = wanted.get(name, (value, path.name))
            if before != value:
                changes.append(f"{name}: {file} says {before}, and {path.name} changes it to {value}")
            wanted[name] = value, path.name
    return {name: value for name, (value, _) in wanted.items()}, changes


def differences(final, wanted):
    return [(name, value, final.get(name, "n")) for name, value in wanted.items() if final.get(name, "n") != value]


def main(final, *fragments):
    wanted, changes = merge(fragments)
    wrong = differences(options(final), wanted)
    for line in [*changes, *(f"{name}: asked for {value}, got {got}" for name, value, got in wrong)]:
        print(line)
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
