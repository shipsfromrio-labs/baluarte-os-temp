"""Gives the proved model and its Rust twin the same random cases. Usage: compare.py <proved> <twin> [--cases 20000]
[--seed 0]

Half of the cases start from any disk at all, also one that no update leaves. The others start from a disk as the
image is made and go through many steps; there the entry that starts must always lead to a complete slot.
"""

import argparse
import random
import subprocess
import sys

DELETE, ERASE, HASHES, SYSTEM, PART, FULL, NAME, NAME_CUT, NAME_TWICE = range(9)
ATTEMPT, ATTEMPT_CUT, KEEP, KEEP_CUT, REPAIR = range(9, 14)
FIELDS = 13
PENDING, NAMED, SHORT = 8, 9, 12


def any_disk(chance):
    # Few versions, so that two of them are often the same.
    number, bit, file = lambda: chance.randrange(5), lambda: chance.randrange(2), lambda: chance.randrange(3)
    slots = [number(), bit(), number(), bit(), bit(), bit(), number(), bit()]
    return [*slots, file(), file(), bit(), number(), bit()]


def updates(chance):
    """Updates one after another, with cuts, repairs and steps at the wrong time in between."""
    version, events = 1, []
    for _ in range(chance.randrange(1, 5)):
        version += chance.choice([1, 1, 1, -1])
        steps = [DELETE, ERASE, HASHES, SYSTEM, PART, FULL, chance.choice([NAME, NAME, NAME_CUT, NAME_TWICE]), REPAIR]
        steps += [chance.choice([ATTEMPT, ATTEMPT, ATTEMPT_CUT]) for _ in range(chance.randrange(4))]
        steps += [REPAIR, chance.choice([KEEP, KEEP, KEEP_CUT]), REPAIR]
        for step in steps:
            if chance.random() < 0.05:
                break
            if chance.random() < 0.1:
                step = chance.randrange(REPAIR + 1)
            events.append((step, max(version, 0)))
        events.append((REPAIR, 0))
    return events


def case(chance, number):
    if number % 2:
        return any_disk(chance), [(chance.randrange(REPAIR + 1), chance.randrange(5)) for _ in range(20)]
    return [1, 1] + [0] * (FIELDS - 2), updates(chance)


def answers(program, text):
    return subprocess.run([program], input=text, capture_output=True, text=True, check=True).stdout.splitlines()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("proved")
    parser.add_argument("twin")
    parser.add_argument("--cases", type=int, default=20000)
    parser.add_argument("--seed", type=int, default=0)
    options = parser.parse_args()
    chance = random.Random(options.seed)
    cases = [case(chance, number) for number in range(options.cases)]
    lines = [" ".join(map(str, disk + [n for event in events for n in event])) for disk, events in cases]
    text = "\n".join(lines) + "\n"
    proved, twin = answers(options.proved, text), answers(options.twin, text)
    wanted = sum(1 + len(events) for _, events in cases)
    if len(proved) != wanted or len(twin) != wanted:
        sys.exit(f"{wanted} lines wanted, and there are {len(proved)} and {len(twin)}")

    at, started, disks = 0, {"kept": 0, "new": 0}, set()
    cuts = {"a whole kernel image under its pending name": 0, "an empty file under the final name": 0, "a short name": 0}
    for number, (_, events) in enumerate(cases):
        for step in range(1 + len(events)):
            if proved[at] != twin[at]:
                sys.exit(f"case {number}, after step {step}:\n{lines[number]}\nproved: {proved[at]}\ntwin:   {twin[at]}")
            fields = proved[at].split()
            if number % 2 == 0:
                if fields[-1] != "1":
                    sys.exit(f"case {number}, after step {step}: a broken slot starts\n{lines[number]}\n{proved[at]}")
                started["kept" if fields[FIELDS] == fields[0] else "new"] += 1
                for cut, there in zip(cuts, (fields[PENDING] == "2", fields[NAMED] == "1", fields[SHORT] == "1"), strict=True):
                    cuts[cut] += there
                disks.add(tuple(fields[1:2] + fields[3:6] + fields[7:FIELDS]))
            at += 1
    print(f"{options.cases} cases, {wanted} disks: the same lines")
    print(f"from a fresh disk: {started['kept']} times the kept version starts, {started['new']} times the new one")
    for cut, times in cuts.items():
        print(f"{times:>7} of them with {cut}")
    if not all(cuts.values()):
        sys.exit("a state that a power cut leaves was never reached")
    print(f"{len(disks)} kinds of disk apart from their versions, and never a broken slot")


if __name__ == "__main__":
    main()
