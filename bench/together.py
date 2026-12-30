"""Puts one comparison made on several machines together, in the form that score.py reads.

Usage: together.py <folder with one folder for each machine> <rounds each machine had to do> <folder to write>

Each machine counts once, with the median of its rounds: see docs/method.md. A machine that did not do all of its
rounds is left out and named. All of them have to have measured the same images, ours and the rivals'.
"""

import json
import re
import shutil
import statistics
import sys
from pathlib import Path

import compare
import judge

# With fewer, the interval is so wide that it says little.
FEWEST = 5
PARTS = ("compare.json", "work.json")


def together(machines):
    """The summary of compare.py, with the machine as the unit. `machines` holds the rounds of each."""
    reference, *rivals = machines[0][0]
    lines = []
    for metric in machines[0][0][reference]:

        def middle(name):
            return statistics.median(statistics.median(turn[name][metric] for turn in rounds) for rounds in machines)

        lines.append({"metric": metric, "name": reference, "median": middle(reference)})
        for name in rivals:
            apart = [
                statistics.median(turn[name][metric] - turn[reference][metric] for turn in rounds)
                for rounds in machines
            ]
            _, low, high = judge.interval(apart)
            lines.append({"metric": metric, "name": name, "median": middle(name), "low": low, "high": high,
                          "verdict": compare.verdict(low, high)})  # fmt: skip
    return lines


def ordered(turn, names):
    """Every round lists the systems in the order they ran. This gives them all the order of the summary."""
    return {name: turn[name] for name in names}


def read(folder):
    """What the machine wrote of the two parts. One that ended early may have written only the first, or none."""
    return [json.loads(path.read_text(encoding="utf-8")) for path in (folder / part for part in PARTS) if path.exists()]


def whole(parts, rounds):
    return len(parts) == len(PARTS) and all(len(part["rounds"]) >= rounds for part in parts)


def measured(folder):
    """What ran on this machine: our image, and what each rival had published when the machine fetched it."""
    ours = re.findall(r"^([0-9a-f]{64}) .*baluarte\.raw$", (folder / "machine.txt").read_text("utf-8"), re.MULTILINE)
    rivals = {}
    for file in sorted(folder.glob("*.json")):
        if file.name not in PARTS:
            record = json.loads(file.read_text(encoding="utf-8"))
            rivals[file.stem] = record.get("sum") or record["packages"]
    return json.dumps([ours, rivals], sort_keys=True)


def main():
    source, rounds, target = Path(sys.argv[1]), int(sys.argv[2]), Path(sys.argv[3])
    machines = {}
    for folder in sorted(path for path in source.iterdir() if path.is_dir()):
        parts = read(folder)
        gave_up = [part["stopped"] for part in parts if "stopped" in part]
        # Only the rivals have a list of failures, because ours has to start every time. Without this, a machine on which
        # it does not would only be one machine less.
        if any(name not in parts[0]["failures"] for name in gave_up):
            raise SystemExit(f"our own system gave up on {folder.name}. Find out why before anything else")
        if whole(parts, rounds):
            machines[folder] = parts
        else:
            print(f"left out, because it did not finish: {folder.name}", *(f"({name} gave up)" for name in gave_up))
    if len(machines) < FEWEST:
        raise SystemExit(f"{len(machines)} machines finished, and fewer than {FEWEST} say little about the next one")
    if len({measured(folder) for folder in machines}) > 1:
        raise SystemExit("the machines did not measure the same images")

    target.mkdir()
    first = next(iter(machines))
    for file in first.iterdir():
        if file.name == "machine.txt" or (file.suffix == ".json" and file.name not in PARTS):
            shutil.copy(file, target)
    for number, part in enumerate(PARTS):
        # The summary says which system is the reference; the rounds do not.
        names = list(dict.fromkeys(line["name"] for line in machines[first][number]["summary"]))
        each = [[ordered(turn, names) for turn in parts[number]["rounds"]] for parts in machines.values()]
        failures = {
            name: [reason for parts in machines.values() for reason in parts[number]["failures"][name]]
            for name in names[1:]
        }
        for name, reasons in failures.items():
            if reasons:
                print(f"{part}: {name} did not start {len(reasons)} times")
        result = {
            "machines": len(each),
            "rounds": [turn for turns in each for turn in turns],
            "summary": together(each),
            "failures": failures,
        }
        (target / part).write_text(json.dumps(result, indent=1), encoding="utf-8")
    print(f"{len(machines)} machines")


if __name__ == "__main__":
    main()
