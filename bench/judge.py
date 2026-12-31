"""Decides an experiment by the plan that was written before it. Usage: judge.py <plan.toml> <folder of results>

The unit is the machine, not the round: rounds on one machine share its processor and its neighbours, so many
rounds on one machine say a lot about that machine and little about the next. Each machine gives one number, the
median of its rounds, and the interval comes from how much the machines disagree.

Every machine also measures the old system twice, under two names. If the two differ, the bench is at fault, and
there is no verdict. A plan with no `primary` asks only whether the new system costs nothing.
Ends with 0 for a gain, 1 for no gain, and 2 when nothing can be said.
"""

import json
import math
import statistics
import sys
import tomllib
import traceback
from pathlib import Path

# Student's t for 1 to 30 degrees of freedom: the ends of the 95% and of the 99% interval.
T95 = [12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160, 2.145, 2.131,
       2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042]  # fmt: skip
T99 = [63.657, 9.925, 5.841, 4.604, 4.032, 3.707, 3.499, 3.355, 3.250, 3.169, 3.106, 3.055, 3.012, 2.977, 2.947,
       2.921, 2.898, 2.878, 2.861, 2.845, 2.831, 2.819, 2.807, 2.797, 2.787, 2.779, 2.771, 2.763, 2.756, 2.750]  # fmt: skip


class Void(Exception):
    """The experiment did not happen as planned, so it says nothing."""


def interval(values, table=T95):
    """The mean and the ends of its interval."""
    mean = statistics.mean(values)
    half = table[min(len(values) - 1, len(table)) - 1] * statistics.stdev(values) / math.sqrt(len(values))
    return mean, mean - half, mean + half


def differences(machines, metric, name):
    """For each machine, how far `name` is from the old system: 0.05 is about 5% more."""
    return [
        statistics.median(math.log(turn[name][metric] / turn["old"][metric]) for turn in rounds)
        for rounds in machines.values()
    ]


def judge(plan, machines):
    """Whether it is a gain, the numbers behind that, and what is not shown to hold."""
    whole = {name: rounds for name, rounds in machines.items() if len(rounds) >= plan["rounds"]}
    if len(whole) < plan["machines_needed"]:
        raise Void(f"{len(whole)} machines finished, and the plan needs {plan['machines_needed']}")
    primary = plan.get("primary")
    metrics = [*([primary] if primary else []), *plan["no_worse"]]
    for metric in metrics:
        _, low, high = interval(differences(whole, metric, "same"), T99)
        if not low <= 0 <= high:
            raise Void(f"the old system differs from itself in {metric}: {low:+.1%} to {high:+.1%}")
    table = {metric: interval(differences(whole, metric, "new")) for metric in metrics}
    good = True
    if primary:
        mean, _, high = table[primary]
        good = high < 0 and mean <= -plan["least_gain"]
    worse = [metric for metric, margin in plan["no_worse"].items() if table[metric][2] >= margin]
    return good and not worse, table, worse


def read(folder):
    return {file.parent.name: json.loads(file.read_text()) for file in sorted(folder.glob("*/work.json"))}


def main():
    plan = tomllib.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    results = read(Path(sys.argv[2]))
    machines = {name: result["rounds"] for name, result in results.items()}
    print(plan["question"])
    whole = [name for name, rounds in machines.items() if len(rounds) >= plan["rounds"]]
    print(f"{len(whole)} of {plan['machines']} machines finished")
    for name in sorted(machines.keys() - set(whole)):
        print(f"{name} did {len(machines[name])} of {plan['rounds']} rounds, and does not count")
    # A system that needs a second try to start has a fault that no speed makes up for, so it is always shown.
    for machine, result in results.items():
        for name, reasons in result["failures"].items():
            for reason in reasons:
                print(f"{machine}: {name} did not start once: {reason}")
    yes, no = ("gain", "no gain") if "primary" in plan else ("costs nothing", "not shown to cost nothing")
    # Without this, a machine on which the new system hangs would only be one machine less.
    broken = [name for name, result in results.items() if result.get("stopped") == "new"]
    if broken:
        print(f"{no}: the new system gave up on {', '.join(broken)}. Find out why before anything else")
        return 1
    try:
        good, table, worse = judge(plan, machines)
    except Void as reason:
        print(f"void: {reason}\n{plan['then']['void']}")
        return 2
    for metric, (mean, low, high) in table.items():
        limit = "" if metric == plan.get("primary") else f"  may be {plan['no_worse'][metric]:.0%} worse"
        mean, low, high = map(math.expm1, (mean, low, high))
        print(f"{metric:<18}{mean:+7.1%}  {low:+7.1%} .. {high:+7.1%}{limit}")
    for metric in worse:
        print(f"{metric} is not shown to hold")
    print(f"{yes}: {plan['then']['gain']}" if good else f"{no}: {plan['then']['no_gain']}")
    return 0 if good else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception:
        # Python ends with 1 here, and 1 is an answer: no gain.
        traceback.print_exc()
        sys.exit(2)
