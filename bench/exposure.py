"""Lists the known vulnerabilities of an image's packages. Usage: exposure.py <system.manifest> [tracker.json]

Arch has no feed that covers its packages: OSV does not list Arch, and Arch's own tracker opened three
groups in 2026. Debian's security team follows nearly every program we ship, so its tracker is the source, read
by the authors' version: if Debian fixed a flaw with version 8.21 and the image has 8.20, the image has the flaw.

Exit code: 0 when nothing is behind a fix, 1 when something is, 3 when the answer is not known, because the
tracker could not be read or nobody watches a package of the image.
"""

import json
import re
import sys
import tomllib
import urllib.request
from datetime import UTC, date, datetime
from itertools import zip_longest
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRACKER = "https://security-tracker.debian.org/tracker/data/json"
KERNELS = "https://www.kernel.org/releases.json"
KINDS = {
    "behind": "A fixed version exists",
    "patched": "Debian patched this very version, so look whether Arch did",
    "open": "Debian has no fix, or has not decided",
}


class Unknown(Exception):
    """There is no answer, which is not the same as a good answer."""


def upstream(version):
    """The version the program's authors gave: without epoch, packaging revision and marks of repackaging."""
    version = version.split(":", 1)[-1].rsplit("-", 1)[0]
    if really := re.search(r"\+really(.*)", version):
        version = really[1]
    return re.sub(r"[-+~.](dfsg|ds|repack|git|r\d|arch|stable).*", "", version)


def order(text):
    # Debian's order: "~" comes before the end of the text, the end before letters, letters before the rest.
    return [-1 if c == "~" else ord(c) if c.isalpha() else ord(c) + 256 for c in text] + [0]


def older(a, b):
    """Whether version `a` comes before `b`, in Debian's order."""
    parts = [re.findall(r"(\D*)(\d*)", version) for version in (a, b)]
    for (text_a, number_a), (text_b, number_b) in zip_longest(*parts, fillvalue=("", "")):
        if text_a != text_b:
            return order(text_a) < order(text_b)
        if int(number_a or 0) != int(number_b or 0):
            return int(number_a or 0) < int(number_b or 0)
    return False


def judge(version, flaws):
    """Sorts the flaws of one package into KINDS."""
    found = {kind: [] for kind in KINDS}
    ours = upstream(version)
    for flaw, record in sorted(flaws.items()):
        sid = record["releases"].get("sid")
        # "unimportant" is Debian's word for a flaw without effect in the package as built.
        if not sid or sid.get("urgency") == "unimportant":
            continue
        if sid["status"] in ("open", "undetermined"):
            found["open"].append(flaw)
        elif sid["status"] != "resolved":
            raise Unknown(f"{flaw} has the status {sid['status']!r}, which this program does not know")
        elif (fixed := sid["fixed_version"]) != "0":  # "0" says that it was never affected.
            if older(ours, upstream(fixed)):
                found["behind"].append(f"{flaw}, fixed in {upstream(fixed)}")
            elif upstream(fixed) == ours and not fixed.endswith("-1"):
                found["patched"].append(f"{flaw}, {fixed}")
    return found


def scan(packages, tracker, names):
    """Returns the findings of each package, and the packages that nobody watches."""
    if len(tracker) < 1000:
        raise Unknown(f"the tracker has only {len(tracker)} packages, so it is not whole")
    findings, unwatched = {}, []
    for package, version in packages.items():
        if package in names["not_shipped"]:
            continue
        source = names["debian"].get(package, package)
        if source in tracker:
            findings[package] = judge(version, tracker[source])
        elif package not in names["nothing_listed"]:
            unwatched.append(package)
    return findings, unwatched


def kernel_behind(version, releases, today):
    """Empty when `version` is the newest of its series; otherwise what is wrong."""
    series = version.rsplit(".", 1)[0]
    for release in releases["releases"]:
        if release["version"] == version:
            return "its series has ended" if release["iseol"] else ""
        if release["version"].rsplit(".", 1)[0] == series:
            days = (today - date.fromisoformat(release["released"]["isodate"])).days
            return f"{release['version']} came out {days} days ago"
    return "its series is no longer published"


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "exposure/1"})
    with urllib.request.urlopen(request, timeout=300) as response:
        return json.load(response)


def main(manifest, tracker=None):
    packages = {item["name"]: item["version"] for item in json.loads(manifest.read_text())["packages"]}
    names = tomllib.loads((HERE / "exposure.toml").read_text(encoding="utf-8"))
    kernel = (HERE.parent / "kernel/version").read_text().split()[0]
    try:
        flaws = json.loads(tracker.read_text(encoding="utf-8")) if tracker else fetch(TRACKER)
        findings, unwatched = scan(packages, flaws, names)
        late = kernel_behind(kernel, fetch(KERNELS), datetime.now(UTC).date())
    except (OSError, ValueError, KeyError, Unknown) as error:
        print(f"UNKNOWN: {type(error).__name__}: {error}")
        return 3
    print(f"linux {kernel}: {late or 'the newest of its series'}")
    for kind, title in KINDS.items():
        print(f"\n{title}:")
        for package, found in findings.items():
            for flaw in found[kind]:
                print(f"  {package} {packages[package]}: {flaw}")
    behind = sum(len(found["behind"]) for found in findings.values())
    print(f"\n{len(findings)} of {len(packages)} packages have a history in the tracker; {behind} flaws behind a fix")
    if unwatched:
        print("UNKNOWN: nobody watches " + ", ".join(unwatched))
        return 3
    return 1 if behind or late else 0


if __name__ == "__main__":
    sys.exit(main(*map(Path, sys.argv[1:])))
