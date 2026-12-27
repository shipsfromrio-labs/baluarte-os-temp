"""Lists the known flaws of our kernel. Usage: flaws.py <version> <sources> <vulns>

`vulns` is a clone of https://git.kernel.org/pub/scm/linux/security/vulns.git, where the kernel's own security team
says for each flaw in which release it came in and in which it went out, branch by branch. `sources` is what
kernel/build.sh wrote: every file that the compiler read for this kernel. A flaw in none of them is not in the kernel,
whatever its version says. The rest counts, also when nothing here can reach the function that has it.

Exit code: 0 when the kernel has no known flaw, 1 when it has, 3 when the answer is not known.
"""

import json
import sys
from collections import Counter
from datetime import UTC, datetime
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
    """Severity, day of publication, files and title of a CVE record."""
    containers = [record["containers"]["cna"], *record["containers"].get("adp", [])]
    scores = [score for part in containers for metric in part.get("metrics", []) for score in metric.values()]
    found = [score["baseSeverity"] for score in scores if isinstance(score, dict) and "baseSeverity" in score]
    severity = min((word for word in found if word in SEVERITIES), key=SEVERITIES.index, default="?")
    files = {file for product in containers[0].get("affected", []) for file in product.get("programFiles", [])}
    published = datetime.fromisoformat(record["cveMetadata"]["datePublished"]).date()
    return severity, published, files, containers[0]["title"]


def flaws(version, sources, folder):
    """The flaws in what we compile, and how many more the version alone would give."""
    found, elsewhere = [], 0
    for file in sorted(folder.glob("*/*.dyad")):
        went = fixes(version, pairs(file.read_text(encoding="utf-8")))
        if went is None:
            continue
        severity, published, files, title = describe(json.loads(file.with_suffix(".json").read_text(encoding="utf-8")))
        # A record without files says nothing about where the flaw is, so it counts.
        if files and not files & sources:
            elsewhere += 1
        else:
            found.append((file.stem, severity, first_fix(version, went), published, title))
    return sorted(found, key=lambda flaw: (SEVERITIES.index(flaw[1]), flaw[3])), elsewhere


def main(version, sources, vulns):
    sources, folder = set(Path(sources).read_text(encoding="utf-8").split()), Path(vulns, "cve/published")
    records = len(list(folder.glob("*/*.dyad")))
    if len(sources) < SOURCES or records < RECORDS:
        print(f"{len(sources)} files compiled and {records} records read: one of them is not whole")
        return 3
    found, elsewhere = flaws(version, sources, folder)
    today, branch = datetime.now(UTC).date(), release(version)[0]
    for name, severity, fix, published, title in found:
        where = f"fixed in {fix}" if fix else "no fix yet"
        print(f"{name:<16} {severity:<9} {where:<18} public for {(today - published).days:>4} days  {title}")
    kinds = ", ".join(f"{number} {kind}" for kind, number in Counter(flaw[1].lower() for flaw in found).items())
    print(f"\nLinux {version}: {len(found)} known flaws in the {len(sources)} files it is made of ({kinds or 'none'})")
    print(f"{elsewhere} more in Linux {version}, all in files that this kernel leaves out")
    if waiting := [flaw[3] for flaw in found if flaw[2] and release(flaw[2])[0] == branch]:
        print(f"{len(waiting)} go away with the next release, the oldest public for {(today - min(waiting)).days} days")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
