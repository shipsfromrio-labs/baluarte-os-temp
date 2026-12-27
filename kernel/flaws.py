"""Lists the known flaws of our kernel. Usage: flaws.py <version> <sources> <vulns>

`vulns` is a clone of https://git.kernel.org/pub/scm/linux/security/vulns.git, where the kernel's own security team
says for each flaw in which release it came in and in which it went out, branch by branch. `sources` is what
kernel/build.sh wrote: every file that the compiler read for this kernel. A flaw in none of them is not in the kernel,
whatever its version says. The rest counts, also when nothing here can reach the function that has it.
What somebody looked at and did not find in our kernel is in flaws.toml, and is printed with the reason.

A flaw is an answer, and the exit code is 0. It is 3 when the answer is not known.
"""

import json
import sys
import tomllib
from collections import Counter
from pathlib import Path

# With half a list or half a clone, every kernel looks clean.
SOURCES, RECORDS = 1000, 10_000
SEVERITIES = ["CRITICAL", "HIGH", "MEDIUM", "LOW", "NONE", "?"]


def release(text):
    """The branch and the patch level: 7.3.11 is ((7, 3), 11), and 7.4-rc2 is already ((7, 4), 0)."""
    numbers = [int(number) for number in text.split("-")[0].split(".")]
    # Until 2.6 a branch had three numbers.
    size = 3 if numbers[0] == 2 else 2
    return tuple(numbers[:size]), numbers[size] if len(numbers) > size else 0


def contains(version, other):
    """Whether `version` has everything that `other` had: a branch starts from the main line, not from its sisters."""
    (branch, patch), (other_branch, other_patch) = release(version), release(other)
    return other_branch <= branch if other_patch == 0 else other_branch == branch and other_patch <= patch


def pairs(text):
    """Reads the lines `release that brought it:commit:release that fixed it:commit`, where 0 is unknown or never."""
    lines = [line.split(":") for line in text.splitlines() if line.strip() and not line.startswith("#")]
    if not all(len(line) == 4 for line in lines):
        raise ValueError("a line does not have four parts")
    return [(commit, came, went) for came, commit, went, _ in lines]


def fixes(version, dyads):
    """None when `version` does not have the flaw; if it has, the releases that no longer do."""
    # When nobody knows which release brought a flaw, every release before the fix has it.
    came = {commit for commit, start, _ in dyads if start == "0" or contains(version, start)}
    gone = {commit for commit, _, went in dyads if went != "0" and contains(version, went)}
    if came <= gone:
        return None
    return {went for commit, _, went in dyads if commit in came - gone and went != "0"}


def first_fix(version, went):
    """The release to move to: the next one of our branch, or else of the main line, or else None."""
    branch = release(version)[0]
    ours = [fix for fix in went if release(fix)[0] == branch]
    main = [fix for fix in went if release(fix)[1] == 0]
    return min(ours or main, key=release, default=None)


def describe(record):
    """Severity, files and title of a CVE record."""
    containers = [record["containers"]["cna"], *record["containers"].get("adp", [])]
    scores = [score for part in containers for metric in part.get("metrics", []) for score in metric.values()]
    found = [score["baseSeverity"] for score in scores if isinstance(score, dict) and "baseSeverity" in score]
    severity = min((word for word in found if word in SEVERITIES), key=SEVERITIES.index, default="?")
    files = {file for product in containers[0].get("affected", []) for file in product.get("programFiles", [])}
    return severity, files, containers[0]["title"]


def flaws(version, sources, folder):
    """The flaws in what we compile, and how many more the version alone would give."""
    found, elsewhere = [], 0
    for file in sorted(folder.glob("*/*.dyad")):
        went = fixes(version, pairs(file.read_text(encoding="utf-8")))
        if went is None:
            continue
        severity, files, title = describe(json.loads(file.with_suffix(".json").read_text(encoding="utf-8")))
        # A record without files says nothing about where the flaw is, so it counts.
        if files and not files & sources:
            elsewhere += 1
        else:
            found.append((file.stem, severity, first_fix(version, went), title))
    return sorted(found, key=lambda flaw: (SEVERITIES.index(flaw[1]), flaw[0])), elsewhere


def main(version, sources, vulns, looked_at=Path(__file__).with_suffix(".toml")):
    sources, folder = set(Path(sources).read_text(encoding="utf-8").split()), Path(vulns, "cve/published")
    records = len(list(folder.glob("*/*.dyad")))
    if len(sources) < SOURCES or records < RECORDS:
        print(f"{len(sources)} files compiled and {records} records read: one of them is not whole")
        return 3
    found, elsewhere = flaws(version, sources, folder)
    looked_at = tomllib.loads(looked_at.read_text(encoding="utf-8"))
    absent = [flaw[0] for flaw in found if flaw[0] in looked_at and contains(version, looked_at[flaw[0]]["since"])]
    found = [flaw for flaw in found if flaw[0] not in absent]
    for name, severity, fix, title in found:
        print(f"{name:<16} {severity:<9} {f'fixed in {fix}' if fix else 'no fix yet':<18} {title}")
    kinds = ", ".join(f"{number} {kind}" for kind, number in Counter(flaw[1].lower() for flaw in found).items())
    branch = release(version)[0]
    waiting = sum(flaw[2] is not None and release(flaw[2])[0] == branch for flaw in found)
    print(f"\nLinux {version}: {len(found)} known flaws in the {len(sources)} files it is made of ({kinds or 'none'})")
    print(f"{waiting} of them are gone in the next releases of this branch")
    print(f"{elsewhere} more in Linux {version}, all in files that this kernel leaves out")
    for name in absent:
        print(f"not here: {name}, {looked_at[name]['why']}")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
