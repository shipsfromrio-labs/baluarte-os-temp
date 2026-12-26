"""Compares two lists of image/list.sh, from two machines that built the same image. Usage: same.py <list> <list>

Exit code: 0 when every line is the same, 1 when something differs.
"""

import sys
from pathlib import Path


def read(text):
    lines = [line.split(" ", 2) for line in text.splitlines()]
    return {name: (kind, content) for kind, content, name in lines}


def differ(one, other):
    """The names that are not the same in both, or are in only one."""
    return sorted(name for name in one.keys() | other.keys() if one.get(name) != other.get(name))


def main(paths):
    one, other = (read(Path(path).read_text(encoding="utf-8")) for path in paths)
    if not one or not other:
        sys.exit("a list is empty, so nothing was compared")
    names = differ(one, other)
    every = len(one.keys() | other.keys())
    print(f"{every - len(names)} of {every} the same, {100 * (every - len(names)) / every:.2f}%")
    print(*names[:100], sep="\n")
    return bool(names)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
