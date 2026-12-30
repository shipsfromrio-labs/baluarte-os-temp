"""Times several images side by side and says which differences are real.

Usage: compare.py [--pairs 10] [--memory 1024] name=image[:qcow2] name=image[:qcow2] ...

The first image is the reference. Each round boots every image once, in a new random order, so a busy
minute on the host hurts all of them alike. Differences are taken inside each round; the interval comes
from resampling the rounds.
"""

import argparse
import json
import random
import re
import statistics
import sys

import vm

# What an attacker finds in a fresh system: sockets that listen, programs that run as somebody else,
# and files that can become part of the kernel. Not `find` or `ss`, which some of these systems do not have.
SURFACE = r"""echo ports $(cat /proc/net/tcp /proc/net/tcp6 /proc/net/udp /proc/net/udp6 | grep -Ec ' (0A|07) [0-9A-F]+:')
echo setuid $(ls -lR /usr | grep -Ec '^-(..[sS]|.....[sS])')
echo modules $(ls -R /usr/lib/modules 2> /dev/null | grep -c '[.]ko')
"""
# The time that the host kept from the guest, in ticks of 10 ms. Some kernels, ours among them, take it off the CPU time
# of their programs, and others leave it in: when there is much of it, CPU times do not compare.
STOLEN = "stolen() { read -r _ _ _ _ _ _ _ _ ticks _ < /proc/stat; echo $ticks; }\n"
# What the guest reports about itself once it has booted. The sleep lets the last services settle.
INSIDE = (
    STOLEN
    + r"""sleep 3
while read -r name value unit; do echo "$name" "$value"; done < /proc/meminfo
echo processes $(ls -d /proc/[0-9]* | wc -l)
echo system_us $(systemctl show --property=FinishTimestampMonotonic --value)
before=$(stolen)
echo spawn $(bash -c 'i=0; while [ $i -lt SPAWNS ]; do /usr/bin/true; i=$((i+1)); done; times' | tr " \n" __)
echo stolen $(($(stolen) - before))
"""
    + SURFACE
)
SPAWNS = 2000


def seconds(times):
    """The sum of what the shell's `times` prints: user and system, of the shell and of its children."""
    return sum(int(minutes) * 60 + float(rest) for minutes, rest in re.findall(r"(\d+)m([\d.]+)s", times))


def measure(image, memory):
    path, _, disk_format = image.partition(":")
    result = vm.boot(
        path, INSIDE.replace("SPAWNS", str(SPAWNS)), memory=memory, timeout=300, disk_format=disk_format or "raw"
    )
    inside = dict(line.replace(":", "").split() for line in result.output.splitlines() if line.count(" ") == 1)
    return {
        "ready_ms": result.ready_ms,
        "ready_cpu_ms": result.ready_cpu_ms,
        # The earliest moment that a shell in the guest reaches us, which waits for no network.
        "first_command_ms": result.first_command_ms,
        "first_command_waits": result.first_command_waits,
        # From the kernel's first moment on: leaves out the firmware, which is the host's and not ours.
        "system_ms": int(inside["system_us"]) / 1000,
        # Everything the system keeps for itself, the kernel's own share included.
        "memory_mib": memory - int(inside["MemAvailable"]) / 1024,
        "processes": int(inside["processes"]),
        **{name: int(inside[name]) for name in ("ports", "setuid", "modules")},
        # What the shell pays to start one short process and to see it end.
        "spawn_cpu_us": seconds(inside["spawn"]) * 1e6 / SPAWNS,
        "spawn_stolen_us": int(inside["stolen"]) * 10_000 / SPAWNS,
    }


def interval(differences, rounds=10_000):
    """The 95% interval of the median, by resampling."""
    source = random.Random(0)
    medians = sorted(statistics.median(source.choices(differences, k=len(differences))) for _ in range(rounds))
    return medians[int(rounds * 0.025)], medians[int(rounds * 0.975)]


def verdict(low, high):
    if low <= 0 <= high:
        return "tie"
    return "worse" if low > 0 else "better"


def summary(rounds, names):
    reference = names[0]
    lines = []
    for metric in rounds[0][reference]:
        base = statistics.median(r[reference][metric] for r in rounds)
        lines.append({"metric": metric, "name": reference, "median": base})
        for name in names[1:]:
            low, high = interval([r[name][metric] - r[reference][metric] for r in rounds])
            median = statistics.median(r[name][metric] for r in rounds)
            lines.append({"metric": metric, "name": name, "median": median, "low": low, "high": high,
                          "verdict": verdict(low, high)})  # fmt: skip
    return lines


def arguments():
    parser = argparse.ArgumentParser()
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--out")
    parser.add_argument("images", nargs="+")
    return parser


def patiently(measure, image, failures):
    """Tries a rival that does not start up to twice more: one bad start would end a comparison of two hours."""
    for left in (2, 1, 0):
        try:
            return measure(image)
        except vm.BootFailed as error:
            failures.append(str(error).splitlines()[0])
            if not left:
                raise


def take_turns(options, measure):
    """Measures every image once in each round, and prints what the rounds say together."""
    images = dict(argument.split("=", 1) for argument in options.images)
    rounds = []
    ours, *rivals = images
    failures = {name: [] for name in rivals}

    def save(**more):
        if options.out:
            with open(options.out, "w", encoding="utf-8") as file:
                said = summary(rounds, list(images)) if rounds else []
                json.dump({"rounds": rounds, "summary": said, "failures": failures, **more}, file, indent=1)

    for number in range(options.pairs):
        turn = {}
        for name in random.sample(list(images), len(images)):
            try:
                # Ours has to start every time: when it does not, that is the result.
                turn[name] = measure(images[name]) if name == ours else patiently(measure, images[name], failures[name])
            except (Exception, SystemExit):
                # A system that gives up is a result too, and whoever reads the numbers has to see which one it was.
                save(stopped=name)
                raise
        rounds.append(turn)
        print(number + 1, json.dumps(rounds[-1]), file=sys.stderr, flush=True)
        result = summary(rounds, list(images))
        # After every round, because one machine that does not come up ends the whole comparison.
        save()
    for name, reasons in failures.items():
        for reason in reasons:
            print(f"{name} did not start once: {reason}")
    for line in result:
        extra = f"  {line['low']:+9.0f} .. {line['high']:+9.0f}  {line['verdict']}" if "verdict" in line else ""
        print(f"{line['metric']:<20}{line['name']:<12}{line['median']:>9.0f}{extra}")


def main():
    parser = arguments()
    parser.add_argument("--memory", type=int, default=1024)
    options = parser.parse_args()
    take_turns(options, lambda image: measure(image, options.memory))


if __name__ == "__main__":
    main()
