"""Lists the known vulnerabilities of an image's packages. Usage: exposure.py <system.manifest> [files] [tracker]

Arch has no feed that covers its packages: OSV does not list Arch, and Arch's own tracker opened three
groups in 2026. Debian's security team follows nearly every program we ship, so its tracker is the source, read
by the authors' version: if Debian fixed a flaw with version 8.21 and the image has 8.20, the image has the flaw.
An image of Debian's own packages is read by the whole version, so what Debian patched is known to be there.

A newer version does not always have what an older one got. Debian often patches a version that the authors have left,
and the authors mend an old series after a new one came out. So a fix that Debian got in an older version counts as
ours only when our version came out after it. The day is that of Arch's first package of our version, less EARLY days,
because a package comes some days after the authors' version. The others are listed for somebody to look at.

For each flaw behind a fix it says for how many days the fix has been there, which is since the day that Debian's
archive first had it, and ends with the longest. Few flaws in the tracker have a severity, so all of them count.

A flaw that Debian patched, fixed after our version came out, or has not fixed can be checked by hand and recorded in
exposure.toml, with the reason and a link. The record holds for one version of one package: with any other version the
flaw is listed again. It never takes away a flaw behind a fix. One that Debian fixed and the image has counts as behind
Debian's fix.

Debian does not know every flaw, so for an image from Arch the repositories of Arch's recipes are asked too. A flaw
that a commit after our package names, in its message or in the lines it adds, counts as well. The wait starts on the
day of the message that first names it, and with none, on that of the first commit after our package. It does not count
when those commits also took the name out of the recipe, because then ours had the fix, nor when a record says that ours
does not have the flaw. The two sources only add up: what one says is behind a fix counts, whatever the other says, and
the longest wait is the longest of both. What neither names is not seen.

`files` is what image/list.sh prints. With it, a flaw does not count when the image left out every file that has it,
which exposure.toml names.

Exit code: 0 when nothing is behind a fix, 1 when something is, 3 when the answer is not known, because one
of the two could not be read or nobody watches a package of the image.
"""

import fnmatch
import json
import lzma
import re
import sys
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from contextlib import suppress
from datetime import UTC, date, datetime, timedelta
from email.utils import parsedate_to_datetime
from itertools import zip_longest
from pathlib import Path

HERE = Path(__file__).resolve().parent
TRACKER = "https://security-tracker.debian.org/tracker/data/json"
KERNELS = "https://www.kernel.org/releases.json"
ARCHIVE = "https://snapshot.debian.org/mr/package"
INDEX = "https://snapshot.debian.org/archive/debian/{day}T000000Z/dists/{release}/main/binary-amd64/Packages.xz"
CHANGES = "https://metadata.ftp-master.debian.org/changelogs/{area}/{folder}/{source}/unstable_changelog"
ARCH = "https://archive.archlinux.org/packages/{letter}/{package}/"
PACKAGING = "https://gitlab.archlinux.org/api/v4/projects/archlinux%2Fpackaging%2Fpackages%2F{name}/repository/compare"
FLAW = re.compile(r"CVE-\d+-\d+")
# On 2026-12-30 no margin listed 54 flaws, 14 days 57, 30 days 87 and 90 days 165. Without the days it was 1,643.
EARLY = timedelta(days=14)
KINDS = {
    "behind": "A fixed version exists",
    "later": "Arch's packaging names it after our package",
    "patched": "Debian patched this very version, so look whether Arch did",
    "late": "Debian fixed an older version, but only after ours came out, so look whether ours has the fix",
    "open": "Debian has no fix, or has not decided",
}
COUNTED = ("behind", "later")
VERDICTS = {
    "patched": "Arch patched it",
    "included": "the authors' version has the fix",
    "absent": "the code with the flaw is not in the image",
    "present": "the image has it",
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


def older_package(a, b):
    """Whether Debian's package version `a` comes before `b`: first the epoch, then the program, then the packaging."""

    def split(version):
        epoch, _, rest = version.rpartition(":")
        program, _, packaging = rest.rpartition("-")
        return (epoch or "0", program, packaging) if program else (epoch or "0", rest, "0")

    for part_a, part_b in zip(split(a), split(b), strict=True):
        if older(part_a, part_b) or older(part_b, part_a):
            return older(part_a, part_b)
    return False


def judge(version, flaws, from_debian=False):
    """Sorts the flaws of one package into KINDS. In "late" is every fix in an older version, until `keep_late`."""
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
            if from_debian:
                if older_package(version, fixed):
                    found["behind"].append(f"{flaw}, fixed in {fixed}")
            elif older(ours, upstream(fixed)):
                found["behind"].append(f"{flaw}, fixed in {upstream(fixed)}")
            elif upstream(fixed) == ours and not fixed.endswith("-1"):
                found["patched"].append(f"{flaw}, {fixed}")
            elif older(upstream(fixed), ours):
                found["late"].append(f"{flaw}, {fixed}")
    return found


def changes(text):
    """The versions in a changelog of Debian, with the day of each and whether it went to unstable."""
    entries, version = {}, None
    for line in text.splitlines():
        if entry := re.match(r"\S+ \(([^)]+)\) ([^;]*);", line):
            version, unstable = entry[1], "unstable" in entry[2].split()
        elif version and (signed := re.match(r" -- .*>  (.+)", line)):
            # Some old entries have no real date. They count as entries that the changelog lacks.
            with suppress(ValueError, TypeError):
                entries.setdefault(version, (parsedate_to_datetime(signed[1].strip()).date(), unstable))
            version = None
    if not entries:
        raise Unknown("a changelog of Debian has no versions")
    return entries


def fixed_by(fixed, entries):
    """The day by which Debian had a fix.

    A changelog can lack a version, for example when the next series began in experimental. The fix was then there by
    the next version in unstable, which came later. One in experimental can be newer by number and older by day.
    """
    if fixed in entries:
        return entries[fixed][0]
    later = [day for version, (day, unstable) in entries.items() if unstable and not older_package(version, fixed)]
    # With none, the fix is newer than the changelog, and so than everything in it.
    return min(later, default=date.max)


def came_out(package, version, index):
    """The day of Arch's first package of the authors' version that is in `version`."""
    days = []
    link = re.compile(r'<a href="([^"]+)-[^-"]+\.pkg\.tar\.\w+">[^<]*</a>\s+(\d\d-\w{3}-\d{4})')
    for name, day in link.findall(index):
        name = urllib.parse.unquote(name)
        if name.startswith(f"{package}-") and upstream(name.removeprefix(f"{package}-")) == upstream(version):
            days.append(datetime.strptime(day, "%d-%b-%Y").date())
    if not days:
        raise Unknown(f"the archive of Arch does not have {package} {version}")
    return min(days)


def keep_late(findings, packages, names, ask, read):
    """Takes out of "late" the fixes that are older than our version, which has them. `read` gets text, `ask` JSON."""
    known = {}
    for package, found in findings.items():
        if not found["late"]:
            continue
        source = names["debian"].get(package, package)
        if source not in known:
            folder = source[:4] if source.startswith("lib") else source[0]
            area = names.get("area", {}).get(source, "main")
            known[source] = changes(read(CHANGES.format(area=area, folder=folder, source=source)))
        index = read(ARCH.format(letter=package[0], package=urllib.parse.quote(package)))
        since = came_out(package, packages[package], index) - EARLY
        young = {fixed for fixed in (text.split(", ")[1] for text in found["late"])
                 if fixed_by(fixed, known[source]) >= since}  # fmt: skip
        for fixed in sorted(young - known[source].keys()):
            # The changelog only says by when, so the archive says the day. If it does not know it, the fix stays.
            url = f"{ARCHIVE}/{source}/{urllib.parse.quote(fixed, safe='')}/srcfiles?fileinfo=1"
            with suppress(urllib.error.HTTPError, Unknown):
                if first_seen(ask(url)) < since:
                    young.remove(fixed)
        found["late"] = [text for text in found["late"] if text.split(", ")[1] in young]


def named_since(answer):
    """The flaws that Arch's packaging names in what changed after our package, with the day of each."""
    commits, files = answer["commits"], answer["diffs"]
    # GitLab can stop at 100 commits, and does not say so.
    cut = len(commits) >= 100 or answer["compare_timeout"]
    if cut or any(file["collapsed"] or file["too_large"] for file in files):
        raise Unknown("the answer is not whole")
    lines = [line for file in files for line in file["diff"].splitlines()]
    new, old = ({flaw for line in lines if line[:1] == sign for flaw in FLAW.findall(line)} for sign in "+-")
    dated = [(datetime.fromisoformat(commit["committed_date"]).astimezone(UTC).date(), commit["message"])
             for commit in commits]  # fmt: skip
    days = {flaw: min(day for day, _ in dated) for flaw in new}
    for day, message in sorted(dated, reverse=True):
        days |= dict.fromkeys(FLAW.findall(message), day)
    return {flaw: day for flaw, day in days.items() if flaw not in old}


def add_later(findings, packages, names, today, ask):
    """Puts what Arch's packaging names after our packages in "later", and returns the days as `waits` does."""
    known, days = {}, {}
    for package, version in packages.items():
        if package in names["not_shipped"]:
            continue
        name = names["arch"].get(package, package)
        # A package of our own came from one of Arch's, and Arch does not have ours.
        base = HERE.parent / "packages" / name / "base"
        tag = (base.read_text().strip() if base.exists() else version).replace(":", "-")
        if (name, tag) not in known:
            try:
                url = f"{PACKAGING.format(name=name)}?from={urllib.parse.quote(tag)}&to=main"
                known[name, tag] = named_since(ask(url))
            except (OSError, Unknown) as error:
                raise Unknown(f"Arch's packaging, asked about {name} {tag}: {error}") from error
        for flaw, day in sorted(known[name, tag].items()):
            findings.setdefault(package, {kind: [] for kind in KINDS})["later"].append(flaw)
            days[package, flaw] = (today - day).days
    return days


def debian_sources(packages, index):
    """The source packages of an image from Debian, with their versions, from the archive's index of that day."""
    known = {}
    for entry in index.split("\n\n"):
        lines = [line for line in entry.splitlines() if line.startswith(("Package: ", "Source: ", "Version: "))]
        if fields := dict(line.split(": ", 1) for line in lines):
            source, _, version = fields.get("Source", fields["Package"]).partition(" (")
            known[fields["Package"], fields["Version"]] = source, version.rstrip(")") or fields["Version"]
    if missing := [name for name, version in packages.items() if (name, version) not in known]:
        raise Unknown("the archive of that day does not have " + ", ".join(missing))
    return dict(known[package] for package in packages.items())


def scan(packages, tracker, names, from_debian=False):
    """Returns the findings of each package, and the packages that nobody watches."""
    if len(tracker) < 1000:
        raise Unknown(f"the tracker has only {len(tracker)} packages, so it is not whole")
    findings, unwatched = {}, []
    for package, version in packages.items():
        if package in names["not_shipped"]:
            continue
        source = names["debian"].get(package, package)
        if source in tracker:
            findings[package] = judge(version, tracker[source], from_debian)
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


def leave_out(findings, places, files):
    """Takes out the flaws that none of the image's files can have, and returns them."""
    there = {line.rsplit(" .", 1)[-1] for line in files}
    if "/usr/lib/os-release" not in there:
        raise Unknown("the list of files is not that of an image")
    gone = []
    for found in findings.values():
        for kind in COUNTED:
            for text in list(found.get(kind, [])):
                place = places.get(text.split(",")[0])
                if place and not any(fnmatch.filter(there, pattern) for pattern in place.split()):
                    found[kind].remove(text)
                    gone.append(f"{text}: {place} is not in the image")
    return gone


def looked_at(findings, records, packages, from_debian=False):
    """Puts the flaws that somebody checked in this very version of the package where they belong, and says why."""
    checked = []
    for record in records:
        flaw, package, version = record["flaw"], record["package"], record["version"]
        verdict, why, link = record["verdict"], record["why"], record["link"]
        if verdict not in VERDICTS or not why or not link.startswith("https://"):
            raise Unknown(f"the record of {flaw} needs a known verdict, a reason and a link")
        # A record is about Arch's package. Debian's can have the same version and other patches.
        if from_debian or packages.get(package) != version:
            continue
        # What is in "later" counts already.
        for kind in ("patched", "late", "open", *(["later"] if verdict != "present" else [])):
            listed = findings.get(package, {}).get(kind, [])
            for text in [text for text in listed if text.split(",")[0] == flaw]:
                listed.remove(text)
                if verdict == "present":
                    if kind == "open":
                        raise Unknown(f"the record of {flaw} says that the image is behind a fix, and there is none")
                    findings[package]["behind"].append(text)
                checked.append(f"{package} {version}: {flaw}, {VERDICTS[verdict]}: {why} {link}")
    return checked


def first_seen(files):
    """The day the archive first had one version of a source package."""
    # Only the .dsc is of this version alone. The authors' archive is the same in every revision of Debian's.
    copies = [copy for copies in files["fileinfo"].values() for copy in copies]
    days = [copy["first_seen"][:8] for copy in copies if copy["name"].endswith(".dsc")]
    if not days:
        raise Unknown("the archive has no file of a version that the tracker names")
    return datetime.strptime(min(days), "%Y%m%d").date()


def waits(findings, tracker, names, today, ask):
    """For how many days each flaw behind a fix has had one, as the text of the finding and the number."""
    days = {}
    for package, found in findings.items():
        source = names["debian"].get(package, package)
        for text in found["behind"]:
            fixed = tracker[source][text.split(",")[0]]["releases"]["sid"]["fixed_version"]
            url = f"{ARCHIVE}/{source}/{urllib.parse.quote(fixed, safe='')}/srcfiles?fileinfo=1"
            days[package, text] = (today - first_seen(ask(url))).days
    return days


def fetch(url, read=json.load):
    request = urllib.request.Request(url, headers={"User-Agent": "exposure/1"})
    with urllib.request.urlopen(request, timeout=300) as response:
        return read(response)


def read_text(url):
    return fetch(url, lambda file: file.read().decode("utf-8", "replace"))


def main(manifest, files=None, tracker=None):
    image = json.loads(manifest.read_text())
    packages = {item["name"]: item["version"] for item in image["packages"]}
    from_debian = image["config"]["distribution"] == "debian"
    names = tomllib.loads((HERE / "exposure.toml").read_text(encoding="utf-8"))
    kernel = (HERE.parent / "kernel/version").read_text().split()[0]
    day = (HERE.parent / "image/snapshot").read_text().strip().replace("/", "")
    try:
        if from_debian:
            index = INDEX.format(day=day, release=image["config"]["release"])
            packages = debian_sources(packages, fetch(index, lambda file: lzma.decompress(file.read()).decode()))
        flaws = json.loads(tracker.read_text(encoding="utf-8")) if tracker else fetch(TRACKER)
        findings, unwatched = scan(packages, flaws, names, from_debian)
        keep_late(findings, packages, names, fetch, read_text)
        watched, today = len(findings), datetime.now(UTC).date()
        since = {} if from_debian else add_later(findings, packages, names, today, fetch)
        checked = looked_at(findings, names.get("looked_at", []), packages, from_debian)
        gone = leave_out(findings, names["only_in"], files.read_text(encoding="utf-8").splitlines()) if files else []
        late = kernel_behind(kernel, fetch(KERNELS), today)
        days = waits(findings, flaws, names, today, fetch)
        days |= {(package, flaw): since[package, flaw] for package in findings for flaw in findings[package]["later"]}
    except (OSError, ValueError, KeyError, Unknown) as error:
        print(f"UNKNOWN: {type(error).__name__}: {error}")
        return 3
    print(f"linux {kernel}: {late or 'the newest of its series'}")
    for kind, title in KINDS.items():
        print(f"\n{title}:")
        for package, found in findings.items():
            for flaw in found[kind]:
                ago = f", {days[package, flaw]} days ago" if kind in COUNTED else ""
                print(f"  {package} {packages[package]}: {flaw}{ago}")
    print("\nLeft out with the file that has them:", *gone, sep="\n  ")
    print("\nChecked by hand in this version:", *checked, sep="\n  ")
    behind = len({(package, text.split(",")[0]) for package, text in days})
    print(f"\n{watched} of {len(packages)} packages have a history in the tracker; {behind} flaws behind a fix")
    if unwatched:
        print("UNKNOWN: nobody watches " + ", ".join(unwatched))
        return 3
    print(f"exposure {max(days.values(), default=0)}")
    return 1 if behind or late else 0


if __name__ == "__main__":
    sys.exit(main(*map(Path, sys.argv[1:])))
