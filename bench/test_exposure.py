import unittest
from datetime import date

import exposure

NAMES = {"debian": {"xz": "xz-utils"}, "nothing_listed": ["tzdata"], "not_shipped": ["perl"]}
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

    def test_no_answer_is_never_a_good_answer(self):
        with self.assertRaises(exposure.Unknown):
            exposure.scan({"xz": "5.8.5-1"}, {}, NAMES)
        with self.assertRaises(exposure.Unknown):
            exposure.judge("1.0-1", {"CVE-1": flaw("a new word")})
        self.assertEqual(exposure.scan({"new": "1-1"}, PADDING, NAMES)[1], ["new"])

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
