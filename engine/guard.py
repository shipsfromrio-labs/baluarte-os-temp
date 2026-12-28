"""The engine's decisions: which issues run, and which patches are acceptable.

Everything here is a plain function over data, so it is tested without GitHub. The workflows run it
from the trusted checkout, never from a tree an agent has changed.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
from datetime import datetime, timedelta, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TASK = re.compile(r"^\[(T\d+)\] ")
DEPENDS = re.compile(r"^Depends-on: (.+)$", re.MULTILINE)
RUN_TITLE = re.compile(r"^agent #(\d+)$")
SPECIAL_MODE = re.compile(
    rb"^(?:new file mode|new mode|deleted file mode|old mode|index [0-9a-f.]+) ?(?:120000|160000)\r?$",
    re.MULTILINE,
)
# git reports only the new name of a rename, so the old one would go unchecked.
MOVED = re.compile(rb"^(?:rename|copy) (?:from|to) ", re.MULTILINE)


class Refused(Exception):
    """The input breaks a rule."""


def load(name):
    return tomllib.loads((ROOT / name).read_text(encoding="utf-8"))


def login(author):
    return author["login"] if isinstance(author, dict) else author


def labels(issue):
    return {label["name"] for label in issue.get("labels", [])}


# Patches


def matches(path, rules):
    return any(path.startswith(rule) if rule.endswith("/") else path == rule for rule in rules)


def path_tier(path, config):
    parts = path.split("/")
    if path.startswith("/") or "\\" in path or any(p in ("", "..") or p.startswith(".") for p in parts):
        raise Refused(f"path not allowed: {path!r}")
    if matches(path, config["paths"]["owner"]):
        return "owner"
    if matches(path, config["paths"]["open"]):
        return "open"
    raise Refused(f"path not allowed: {path!r}")


def patch_tier(paths, config):
    """Returns `open` or `owner`, or refuses the patch."""
    if not paths:
        raise Refused("the patch changes no file")
    tiers = {path_tier(path, config) for path in paths}
    bench = [p for p in paths if p.startswith("bench/")]
    measured = [p for p in paths if not p.startswith(("bench/", "docs/"))]
    if bench and measured:
        raise Refused("a patch may not change a benchmark and the code it measures")
    return "owner" if "owner" in tiers else "open"


def patch_paths(patch):
    # Below the top of a repository, git leaves out what the patch does elsewhere, without a word.
    command = ["git", "apply", "--numstat", "-z", str(Path(patch).resolve())]
    out = subprocess.run(command, cwd=ROOT, capture_output=True, check=False)
    if out.returncode != 0:
        raise Refused("git cannot read the patch")
    paths = []
    for entry in out.stdout.split(b"\0"):
        if not entry:
            continue
        fields = entry.split(b"\t", 2)
        if len(fields) != 3 or not fields[2]:
            raise Refused("git cannot name a file of the patch")
        try:
            paths.append(fields[2].decode("utf-8"))
        except UnicodeDecodeError as error:
            raise Refused("a path is not valid UTF-8") from error
    return paths


def check_patch(patch, config):
    data = Path(patch).read_bytes()
    if not data.strip():
        raise Refused("the patch is empty")
    if len(data) > config["max_patch_bytes"]:
        raise Refused(f"the patch is larger than {config['max_patch_bytes']} bytes")
    if SPECIAL_MODE.search(data):
        raise Refused("the patch touches a symbolic link or a submodule")
    if MOVED.search(data):
        raise Refused("renames must be written as a removal and an addition")
    return patch_tier(patch_paths(patch), config)


# Issues


def check_issue(issue, config):
    if issue["state"].upper() != "OPEN":
        raise Refused("the issue is not open")
    if login(issue["author"]) not in config["trusted_authors"]:
        raise Refused("the issue was not written by a trusted author")
    if "ready" not in labels(issue):
        raise Refused("the issue is not labelled ready")


def brief(issue, config):
    check_issue(issue, config)
    return f"# {issue['title']}\n\n{issue['body']}\n"


def closed_tasks(issues):
    found = (TASK.match(i["title"]) for i in issues if i["state"].upper() == "CLOSED")
    return {match.group(1) for match in found if match}


def dependencies(body):
    match = DEPENDS.search((body or "").replace("\r\n", "\n"))
    return {d.strip() for d in match.group(1).split(",")} if match else set()


def tried(run, number, proposed):
    """A run that ended well and opened no pull request got no pass: no agent ran, and nothing was spent."""
    if run["status"] != "completed":
        return True
    return run["conclusion"] != "skipped" and (run["conclusion"] != "success" or number in proposed)


def pick(issues, runs, pulls, main_green, enabled, config, now):
    """Returns the issue numbers to start now, and the reason when there are none."""
    step = config["steps"][str(config["step"])]
    if not enabled:
        return [], "the engine is switched off"
    if not main_green:
        return [], "main is not green"

    # Closed ones count too: an owner who closed a pull request does not want it written again.
    proposed = {int(m.group(1)) for p in pulls if (m := re.match(r"^agent/(\d+)$", p["headRefName"]))}
    active, attempts, today = set(), {}, 0
    for run in runs:
        match = RUN_TITLE.match(run["displayTitle"])
        if not match:
            continue
        number = int(match.group(1))
        if not tried(run, number, proposed):
            continue
        attempts[number] = attempts.get(number, 0) + 1
        if run["status"] != "completed":
            active.add(number)
        if now - datetime.fromisoformat(run["createdAt"]) < timedelta(days=1):
            today += 1

    slots = min(step["parallel"] - len(active), step["runs_per_day"] - today)
    if slots <= 0:
        return [], "no free slot or the day's budget is spent"

    done = closed_tasks(issues)
    ready = []
    for issue in sorted(issues, key=lambda i: i["number"]):
        number = issue["number"]
        try:
            check_issue(issue, config)
        except Refused:
            continue
        if number in active or number in proposed:
            continue
        if attempts.get(number, 0) >= config["max_attempts_per_issue"]:
            continue
        if dependencies(issue["body"]) <= done:
            ready.append(number)
    return ready[:slots], "" if ready else "no issue is ready"


# The agent's run


def limits(config):
    return f"{config['model']} {config['max_turns']} {config['max_usd']}"


def report(result):
    """Returns what may be said in public about a run, or refuses one that did not finish."""
    said = f"{result['num_turns']} turns, ${result['total_cost_usd']:.2f}"
    if result["subtype"] != "success" or result["is_error"]:
        reason = result["subtype"] if result["subtype"] != "success" else result.get("terminal_reason", "error")
        raise Refused(f"the agent did not finish: {reason}, {said}")
    return said


# Backlog


def check_backlog(tasks):
    known = set()
    for task in tasks:
        missing = {"id", "title", "who", "goal", "accept"} - task.keys()
        if missing:
            raise Refused(f"{task.get('id', '?')}: missing {sorted(missing)}")
        if task["id"] in known:
            raise Refused(f"{task['id']}: repeated")
        if task["who"] not in ("agent", "owner"):
            raise Refused(f"{task['id']}: who must be agent or owner")
        # Dependencies come first in the file, so the order is always buildable.
        unknown = set(task.get("depends", [])) - known
        if unknown:
            raise Refused(f"{task['id']}: depends on {sorted(unknown)}, not listed before it")
        known.add(task["id"])


def issue_from(task):
    accept = "\n".join(f"- [ ] {item}" for item in task["accept"])
    body = f"{task['goal'].strip()}\n\n## Done when\n\n{accept}\n"
    if task.get("depends"):
        body += f"\nDepends-on: {', '.join(task['depends'])}\n"
    return {
        "title": f"[{task['id']}] {task['title']}",
        "body": body,
        "label": "ready" if task["who"] == "agent" else "owner",
    }


# Command line


def output(name, value):
    print(f"{name}={value}")
    if path := os.environ.get("GITHUB_OUTPUT"):
        with open(path, "a", encoding="utf-8") as file:
            file.write(f"{name}={value}\n")


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check-patch").add_argument("patch")
    commands.add_parser("brief").add_argument("issue")
    commands.add_parser("limits")
    commands.add_parser("report").add_argument("result")
    commands.add_parser("backlog")
    chooser = commands.add_parser("pick")
    for name in ("issues", "runs", "pulls"):
        chooser.add_argument(f"--{name}", required=True)
    chooser.add_argument("--main-green", required=True)
    args = parser.parse_args()

    config = load("engine.toml")
    try:
        if args.command == "check-patch":
            tier = check_patch(args.patch, config)
            merge = tier == "open" and config["steps"][str(config["step"])]["automerge"]
            output("tier", tier)
            output("automerge", str(merge).lower())
        elif args.command == "brief":
            sys.stdout.write(brief(read_json(args.issue), config))
        elif args.command == "limits":
            print(limits(config))
        elif args.command == "report":
            try:
                result = read_json(args.result)
            except ValueError as error:
                raise Refused("the agent left no result") from error
            print(report(result))
        elif args.command == "backlog":
            tasks = load("backlog.toml")["task"]
            check_backlog(tasks)
            print(json.dumps([issue_from(task) for task in tasks], indent=2))
        else:
            chosen, reason = pick(
                read_json(args.issues),
                read_json(args.runs),
                read_json(args.pulls),
                args.main_green == "true",
                os.environ.get("ENGINE_ENABLED") == "true",
                config,
                datetime.now(timezone.utc),
            )
            output("issues", " ".join(map(str, chosen)))
            output("reason", reason)
    except Refused as error:
        print(f"::error title=refused::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
