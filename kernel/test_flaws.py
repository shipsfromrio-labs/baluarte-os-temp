import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import flaws

# CVE-2025-38352, as published, without the branches in between.
TIMERS = """# dyad version: 1.2.0
# 	getting vulnerable:fixed pairs for git id f90fff1e152dedf52b932240ebbd670d83330eca
2.6.36:0bdd2ed4:6.12.34:c29d5318
2.6.36:0bdd2ed4:6.15.3:460188bc
2.6.36:0bdd2ed4:6.16:f90fff1e
"""
# Came with 7.4-rc1 and was taken over by 7.3.5, where nobody fixed it yet.
TAKEN_OVER = "7.3.5:bbbb:0:0\n7.4:aaaa:7.4:cccc\n"


def record(files, severity):
    return {
        "cveMetadata": {"cveID": "CVE-2026-1", "state": "PUBLISHED"},
        "containers": {
            "cna": {
                "title": "timers: fix a race",
                "affected": [{"programFiles": files}],
                "metrics": [{"cvssV3_1": {"baseSeverity": severity}, "scenarios": [{"lang": "en"}]}],
            },
            "adp": [{"metrics": [{"other": {"type": "ssvc"}}, {"cvssV3_1": {"baseSeverity": "MEDIUM"}}]}],
        },
    }


class Versions(unittest.TestCase):
    def test_a_branch_has_the_main_line_before_it_and_nothing_of_its_sisters(self):
        for version, other, answer in [
            ("7.3.11", "7.3", True),
            ("7.3.11", "7.3-rc4", True),
            ("7.3.11", "2.6.36", True),
            ("7.3.11", "7.3.11", True),
            ("7.3.11", "7.3.12", False),
            ("7.3.11", "7.4-rc1", False),
            ("7.3.11", "6.12.34", False),
            ("7.3.9", "7.3.10", False),
        ]:
            with self.subTest(version=version, other=other):
                self.assertEqual(flaws.contains(version, other), answer)

    def test_a_real_flaw(self):
        dyads = flaws.pairs(TIMERS)
        self.assertEqual(flaws.fixes("6.12.33", dyads), {"6.12.34", "6.15.3", "6.16"})
        self.assertIsNone(flaws.fixes("6.12.34", dyads))
        # 6.14 never got the fix: the way out is the main line.
        self.assertEqual(flaws.first_fix("6.14.9", flaws.fixes("6.14.9", dyads)), "6.16")
        self.assertEqual(flaws.first_fix("6.12.33", flaws.fixes("6.12.33", dyads)), "6.12.34")
        self.assertIsNone(flaws.fixes("7.3.11", dyads))

    def test_a_flaw_that_a_branch_took_over(self):
        dyads = flaws.pairs(TAKEN_OVER)
        self.assertIsNone(flaws.fixes("7.3.4", dyads))
        self.assertEqual(flaws.fixes("7.3.11", dyads), set())
        self.assertIsNone(flaws.first_fix("7.3.11", set()))

    def test_a_flaw_of_unknown_age_is_in_everything_before_the_fix(self):
        dyads = flaws.pairs("0:0:7.3.12:dddd\n")
        self.assertEqual(flaws.fixes("7.3.11", dyads), {"7.3.12"})
        self.assertIsNone(flaws.fixes("7.3.12", dyads))

    def test_a_line_that_nobody_expects_stops_the_check(self):
        with self.assertRaises(ValueError):
            flaws.pairs("7.3:aaaa:7.4\n")


class Report(unittest.TestCase):
    def run_main(self, records, sources=2000, looked_at=""):
        with tempfile.TemporaryDirectory() as folder:
            year = Path(folder, "cve/published/2026")
            year.mkdir(parents=True)
            for name, (dyad, files, severity) in records.items():
                (year / f"{name}.dyad").write_text(dyad)
                (year / f"{name}.json").write_text(json.dumps(record(files, severity)))
            names = ["kernel/fork.c", *(f"fs/{number}.c" for number in range(sources))]
            Path(folder, "sources").write_text("\n".join(names))
            Path(folder, "looked_at").write_text(looked_at)
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                code = flaws.main("7.3.11", Path(folder, "sources"), folder, Path(folder, "looked_at"))
            return code, output.getvalue()

    def test_only_files_that_we_compile_count(self):
        ours, other = "7.3:aaaa:7.3.12:bbbb\n", "7.3:aaaa:7.4:bbbb\n"
        records = {
            "CVE-2026-1": (ours, ["kernel/fork.c", "drivers/x.c"], "LOW"),
            "CVE-2026-2": (ours, ["drivers/x.c"], "HIGH"),
            "CVE-2026-3": (other, [], "CRITICAL"),
        }
        with mock.patch.object(flaws, "RECORDS", 3):
            code, output = self.run_main(records)
        self.assertEqual(code, 0)
        self.assertNotIn("CVE-2026-2", output)
        # The worst first.
        self.assertLess(output.index("CVE-2026-3"), output.index("CVE-2026-1"))
        self.assertIn("2 known flaws", output)
        self.assertIn("1 more", output)
        self.assertIn("1 of them are gone", output)

    def test_a_flaw_that_somebody_did_not_find_here_is_named_and_not_counted(self):
        records = {"CVE-2026-1": ("7.0:aaaa:7.1.4:bbbb\n", ["kernel/fork.c"], "HIGH")}
        with mock.patch.object(flaws, "RECORDS", 1):
            for since, count in [("7.3", 0), ("7.4", 1)]:
                looked_at = f'[CVE-2026-1]\nsince = "{since}"\nwhy = "gone"\n'
                output = self.run_main(records, looked_at=looked_at)[1]
                self.assertIn(f"{count} known flaws", output)
                self.assertEqual("not here: CVE-2026-1, gone" in output, count == 0)

    def test_no_answer_is_not_a_good_answer(self):
        self.assertEqual(self.run_main({})[0], 3)
        with mock.patch.object(flaws, "RECORDS", 0):
            self.assertEqual(self.run_main({}, sources=10)[0], 3)
            self.assertEqual(self.run_main({})[0], 0)


if __name__ == "__main__":
    unittest.main()
