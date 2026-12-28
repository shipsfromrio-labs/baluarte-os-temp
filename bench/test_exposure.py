import tomllib
import unittest
from datetime import date
from itertools import pairwise
from pathlib import Path

import exposure

NAMES = {"debian": {"xz": "xz-utils"}, "nothing_listed": ["tzdata"], "not_shipped": ["perl"]}
TOML = Path(__file__).with_name("exposure.toml")
PADDING = {f"package{number}": {} for number in range(1000)}


def flaw(status, fixed=None, **more):
    return {"releases": {"sid": {"status": status, "fixed_version": fixed, **more}}}


class Exposure(unittest.TestCase):
    def test_versions_are_ordered_as_debian_does(self):
        for old, new in [("8.9", "8.10"), ("1.0~rc2", "1.0"), ("1.0", "1.0.1"), ("9.0", "9.0a"), ("5.3.20", "5.3.21")]:
            self.assertTrue(exposure.older(old, new), (old, new))
            self.assertFalse(exposure.older(new, old), (new, old))
        self.assertFalse(exposure.older("2.44", "2.44"))

    def test_only_the_version_of_the_authors_counts(self):
        for version, expected in [
            ("1:1.3.1+dfsg-2", "1.3.1"),
            ("2.44+r95+ga19add984c22-1", "2.44"),
            ("5.6.1+really5.4.5-1", "5.4.5"),
            ("8.21.0~rc2-1", "8.21.0~rc2"),
            ("4.20.5.arch1-1", "4.20.5"),
            ("2.1.13-stable-1", "2.1.13"),
        ]:
            self.assertEqual(exposure.upstream(version), expected)

    def test_an_old_package_is_caught_under_its_debian_name(self):
        tracker = PADDING | {"xz-utils": {"CVE-1": flaw("resolved", "5.8.6-1"), "CVE-2": flaw("resolved", "5.8.5-1")}}
        findings, unwatched = exposure.scan({"xz": "5.8.5-1", "tzdata": "2026f-1", "perl": "5.44.0-1"}, tracker, NAMES)
        self.assertEqual(findings["xz"], {"behind": ["CVE-1, fixed in 5.8.6"], "patched": [], "open": []})
        self.assertEqual(unwatched, [])

    def test_a_patch_in_debian_and_a_flaw_without_a_fix_are_told_apart(self):
        flaws = {"CVE-1": flaw("resolved", "1.7-3"), "CVE-2": flaw("open"), "CVE-3": flaw("resolved", "0"),
                 "CVE-4": flaw("open", urgency="unimportant")}  # fmt: skip
        self.assertEqual(exposure.judge("1.7-1", flaws), {"behind": [], "patched": ["CVE-1, 1.7-3"], "open": ["CVE-2"]})

    def test_the_version_of_a_debian_package_is_read_whole(self):
        ordered = ["9.0-1", "1:1.0-1", "1:1.0-2", "1:1.0-2+b1", "1:1.0+dfsg-1", "1:1.0.1-1"]
        for old, new in pairwise(ordered):
            self.assertTrue(exposure.older_package(old, new), (old, new))
            self.assertFalse(exposure.older_package(new, old), (new, old))
        self.assertFalse(exposure.older_package("17-20261212-2", "17-20261212-2"))
        flaws = {"CVE-1": flaw("resolved", "1.7-3"), "CVE-2": flaw("resolved", "1.7-2"), "CVE-3": flaw("open")}
        self.assertEqual(
            exposure.judge("1.7-2", flaws, from_debian=True),
            {"behind": ["CVE-1, fixed in 1.7-3"], "patched": [], "open": ["CVE-3"]},
        )

    def test_a_debian_package_is_found_under_its_source(self):
        index = """Package: bsdutils
Source: util-linux (2.42.4-1)
Version: 1:2.42.4-1
Description: tools
 Version: 3

Package: mount
Source: util-linux
Version: 2.42.4-1

Package: bash
Version: 5.3-2
"""
        image = {"bsdutils": "1:2.42.4-1", "mount": "2.42.4-1", "bash": "5.3-2"}
        self.assertEqual(exposure.debian_sources(image, index), {"util-linux": "2.42.4-1", "bash": "5.3-2"})
        with self.assertRaises(exposure.Unknown):
            exposure.debian_sources({"bash": "5.3-1"}, index)

    def test_no_answer_is_never_a_good_answer(self):
        with self.assertRaises(exposure.Unknown):
            exposure.scan({"xz": "5.8.5-1"}, {}, NAMES)
        with self.assertRaises(exposure.Unknown):
            exposure.judge("1.0-1", {"CVE-1": flaw("a new word")})
        self.assertEqual(exposure.scan({"new": "1-1"}, PADDING, NAMES)[1], ["new"])

    def test_a_flaw_leaves_only_with_its_program(self):
        text, programs = "CVE-1, fixed in 2", {"CVE-1": "/usr/bin/a"}
        system = "f:644:0:0 00 ./usr/lib/os-release"
        for program, left in [("a", [text]), ("ab", [])]:
            findings = {"a": {"behind": [text]}}
            gone = exposure.leave_out(findings, programs, [system, f"f:755:0:0 00 ./usr/bin/{program}"])
            self.assertEqual((findings["a"]["behind"], len(gone)), (left, 1 - len(left)))
        with self.assertRaises(exposure.Unknown):
            exposure.leave_out({"a": {"behind": [text]}}, programs, [])

    def test_a_checked_flaw_stays_out_only_in_the_version_that_was_checked(self):
        record = {"flaw": "CVE-1", "package": "a", "version": "1-1", "verdict": "patched", "why": "w",
                  "link": "https://example.org"}  # fmt: skip

        def found():
            kinds = {"behind": ["CVE-1, fixed in 2"], "patched": ["CVE-1, 1-2", "CVE-11, 1-2"], "open": ["CVE-1"]}
            return {"a": kinds, "b": {"behind": [], "patched": ["CVE-1, 1-2"], "open": []}}

        findings = found()
        checked = exposure.looked_at(findings, [record], {"a": "1-1", "b": "1-1"})
        self.assertEqual(findings["a"], {"behind": ["CVE-1, fixed in 2"], "patched": ["CVE-11, 1-2"], "open": []})
        self.assertEqual(findings["b"], found()["b"])
        self.assertEqual(len(checked), 2)
        for version in ["1-2", "2-1", "1:1-1"]:
            findings = found()
            self.assertEqual(exposure.looked_at(findings, [record], {"a": version}), [])
            self.assertEqual(findings, found())
        findings = found()
        self.assertEqual(exposure.looked_at(findings, [record], {"a": "1-1"}, from_debian=True), [])
        self.assertEqual(findings, found())

    def test_a_flaw_that_debian_patched_and_arch_did_not_is_behind(self):
        record = {"flaw": "CVE-1", "package": "a", "version": "1-1", "verdict": "present", "why": "w",
                  "link": "https://example.org"}  # fmt: skip
        findings = {"a": {"behind": [], "patched": ["CVE-1, 1-2", "CVE-11, 1-2"], "open": []}}
        exposure.looked_at(findings, [record], {"a": "1-1"})
        self.assertEqual(findings["a"], {"behind": ["CVE-1, 1-2"], "patched": ["CVE-11, 1-2"], "open": []})
        with self.assertRaises(exposure.Unknown):
            exposure.looked_at({"a": {"behind": [], "patched": [], "open": ["CVE-1"]}}, [record], {"a": "1-1"})

    def test_a_record_without_a_reason_is_no_answer(self):
        record = {"flaw": "CVE-1", "package": "a", "version": "1-1", "verdict": "absent", "why": "w",
                  "link": "https://example.org"}  # fmt: skip
        for key, value in [("verdict", "fine"), ("why", ""), ("link", "trust me")]:
            with self.assertRaises(exposure.Unknown):
                exposure.looked_at({}, [record | {key: value}], {})
        exposure.looked_at({}, tomllib.loads(TOML.read_text(encoding="utf-8"))["looked_at"], {})

    def test_the_wait_starts_when_the_fix_entered_the_archive(self):
        tracker = PADDING | {"xz-utils": {"CVE-1": flaw("resolved", "1:5.8.6+dfsg-1"), "CVE-2": flaw("open")}}
        findings, _ = exposure.scan({"xz": "5.8.5-1"}, tracker, NAMES)
        asked = []

        def archive(url):
            asked.append(url)
            seen = [("20260810T143018Z", "xz_5.8.6.orig.tar.xz"), ("20261220T010203Z", "xz_5.8.6-1.dsc")]
            seen.append(("20261216T235959Z", "xz_5.8.6-1.dsc"))
            return {"fileinfo": {str(at): [{"first_seen": day, "name": name}] for at, (day, name) in enumerate(seen)}}

        days = exposure.waits(findings, tracker, NAMES, date(2026, 12, 26), archive)
        self.assertEqual(days, {("xz", "CVE-1, fixed in 5.8.6"): 10})
        self.assertIn("/xz-utils/1%3A5.8.6%2Bdfsg-1/", asked[0])
        with self.assertRaises(exposure.Unknown):
            exposure.waits(findings, tracker, NAMES, date(2026, 12, 26), lambda url: {"fileinfo": {}})

    def test_the_kernel_must_be_the_newest_of_a_living_series(self):
        def releases(version, ended=False):
            return {"releases": [{"version": version, "iseol": ended, "released": {"isodate": "2026-12-23"}}]}

        today = date(2026, 12, 26)
        self.assertEqual(exposure.kernel_behind("7.3.11", releases("7.3.11"), today), "")
        self.assertIn("3 days", exposure.kernel_behind("7.3.10", releases("7.3.11"), today))
        self.assertIn("ended", exposure.kernel_behind("7.3.11", releases("7.3.11", ended=True), today))
        self.assertIn("no longer", exposure.kernel_behind("7.2.9", releases("7.3.11"), today))


if __name__ == "__main__":
    unittest.main()
