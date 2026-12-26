"""Fails if the final configuration differs from what a fragment asked for.

`make olddefconfig` drops, without a word, every option whose dependencies are missing.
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


def differences(final, wanted):
    return [(name, value, final.get(name, "n")) for name, value in wanted.items() if final.get(name, "n") != value]


if __name__ == "__main__":
    final, *fragments = map(options, sys.argv[1:])
    wrong = [difference for wanted in fragments for difference in differences(final, wanted)]
    for name, value, got in wrong:
        print(f"{name}: asked for {value}, got {got}")
    sys.exit(1 if wrong else 0)
