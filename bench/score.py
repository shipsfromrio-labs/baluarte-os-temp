"""Turns what together.py made of one public run of `compare` into rows of the scoreboard, so nobody copies a number.

Usage: score.py <folder that together.py wrote> <address of the run> <date of the run>
Prints the `[[result]]` tables for scoreboard.toml, and then the same as a table for people.
"""

import json
import re
import sys
from pathlib import Path

# The scoreboard's name for what compare.py and work.py measure, and what a reader is told it is.
METRICS = {
    "boot": ("ready_ms", "Power-on until ready, ms"),
    "boot-cpu": ("ready_cpu_ms", "CPU time of the whole machine until then, ms"),
    "memory": ("memory_mib", "Memory in use, MiB"),
    "spawn": ("spawn_cpu_us", "CPU time to start and end a short process, µs"),
    "spawn-stolen": ("spawn_stolen_us", "Time that the host stole meanwhile, for each process, µs"),
    "ports": ("ports", "Listening sockets, TCP and UDP"),
    "setuid": ("setuid", "Programs that run as somebody else"),
    "modules": ("modules", "Files the kernel can load into itself"),
    "build": ("build_ms", "Build a fixed Rust project, ms"),
    "build-cpu": ("build_cpu_ms", "CPU time of that build, ms"),
    "build-stolen": ("build_stolen_ms", "Time that the host stole during that build, ms"),
    "toolcall-half": ("toolcall_half_us", "Sandboxed command on busy CPUs, the middle one, µs"),
    "toolcall": ("toolcall_slow_us", "Sandboxed command on busy CPUs, slowest 1%, µs"),
    "toolcall-crowd": ("toolcall_crowd_half_us", "The middle one, when each busy program is a service of its own, µs"),
    "toolcall-starts": ("toolcall_starts_half_us", "The middle one, beside programs that start others and sleep, µs"),
}
SIZE = "Download, MB"


def rows(compare, rivals, machine):
    """One row for each metric: our number, and each rival's with the interval of its distance to ours."""
    by = {(line["metric"], line["name"]): line for line in compare["summary"]}
    names = list(dict.fromkeys(line["name"] for line in compare["summary"]))
    result = []
    for metric, (key, _) in METRICS.items():
        if (key, names[0]) not in by:
            continue
        others = {name: by[key, name] for name in names[1:]}
        result.append(
            {
                "metric": metric,
                "ours": round(by[key, names[0]]["median"]),
                "rivals": {
                    name: {"is": round(line["median"]), "from": round(line["low"]), "to": round(line["high"])}
                    for name, line in others.items()
                },
                "verdicts": {name: line["verdict"] for name, line in others.items()},
            }
        )
    # A download is one number and has no interval. An image that we made was never one.
    ours = sum(int(size) for size in re.findall(r"^\s*(\d+) image/out/update/", machine, re.MULTILINE))
    size = {name: {"is": round(rivals[name]["bytes"] / 1e6)} for name in names[1:] if "bytes" in rivals[name]}
    result.append({"metric": "size", "ours": round(ours / 1e6), "rivals": size, "verdicts": {}})
    return result


def table(row, run, date, rounds, machines=1):
    def inline(values):
        return "{ " + ", ".join(f"{key} = {value}" for key, value in values.items()) + " }"

    lines = ["[[result]]", f'metric = "{row["metric"]}"', f"date = {date}", f'run = "{run}"']
    if row["metric"] != "size":
        lines += [f"machines = {machines}", f"rounds = {rounds}"]
    lines.append(f"ours = {row['ours']}")
    lines += [f"rivals.{name} = {inline(values)}" for name, values in row["rivals"].items()]
    return "\n".join(lines)


def markdown(result):
    names = list(result[0]["rivals"])
    lines = ["| | Ours | " + " | ".join(names) + " |", "| --- | " + " | ".join(["---:"] * (len(names) + 1)) + " |"]
    for row in result:
        title = SIZE if row["metric"] == "size" else METRICS[row["metric"]][1]
        cells = []
        for name in names:
            values = row["rivals"].get(name)
            if not values:
                cells.append("none")
                continue
            text = f"{values['is']:,}"
            if "from" in values:
                text += f" ({values['from']:+,} to {values['to']:+,}"
                text += ", not told apart)" if row["verdicts"][name] == "tie" else ")"
            cells.append(text)
        lines.append(f"| {title} | {row['ours']:,} | " + " | ".join(cells) + " |")
    return "\n".join(lines)


def main():
    folder, run, date = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    compare = json.loads((folder / "compare.json").read_text(encoding="utf-8"))
    # Same images, same order and as many rounds, in the same run.
    if (folder / "work.json").exists():
        compare["summary"] += json.loads((folder / "work.json").read_text(encoding="utf-8"))["summary"]
    names = dict.fromkeys(line["name"] for line in compare["summary"])
    rivals = {name: json.loads((folder / f"{name}.json").read_text(encoding="utf-8")) for name in list(names)[1:]}
    result = rows(compare, rivals, (folder / "machine.txt").read_text(encoding="utf-8"))
    print("\n\n".join(table(row, run, date, len(compare["rounds"]), compare["machines"]) for row in result))
    print()
    print(markdown(result))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
