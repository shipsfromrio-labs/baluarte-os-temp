import tomllib
import unittest

import score

MEDIANS = {
    "ready_ms": (3000, 9000),
    "ready_cpu_ms": (3000, 9000),
    "memory_mib": (200, 300),
    "spawn_cpu_us": (750, 760),
    "spawn_stolen_us": (15, 25),
    "build_stolen_ms": (30, 50),
    "toolcall_half_us": (4000, 4300),
    "toolcall_slow_us": (7000, 7700),
    "toolcall_crowd_half_us": (9000, 4400),
    "toolcall_starts_half_us": (3000, 3300),
}
MACHINE = (
    " 8000000 image/out/update/a.efi\n100000000 image/out/update/b.raw\n400000000 rivals/other.qcow2\n508000000 total\n"
)


def compared():
    lines = []
    for metric, (ours, theirs) in MEDIANS.items():
        low, verdict = (-5, "tie") if metric == "spawn_cpu_us" else (90, "worse")
        rival = {"metric": metric, "name": "other", "median": theirs, "low": low, "high": theirs - ours}
        lines += [{"metric": metric, "name": "ours", "median": ours + 0.4}, rival | {"verdict": verdict}]
    return {"rounds": [{}] * 10, "summary": lines}


class Score(unittest.TestCase):
    def setUp(self):
        self.rows = score.rows(compared(), {"other": {"bytes": 342_000_000}}, MACHINE)

    def test_our_size_counts_our_files_and_theirs_what_they_publish(self):
        size = self.rows[-1]
        self.assertEqual((size["metric"], size["ours"], size["rivals"]), ("size", 108, {"other": {"is": 342}}))

    def test_an_image_we_made_has_no_download(self):
        rows = score.rows(compared(), {"other": {"made": "other/build.sh"}}, MACHINE)
        self.assertEqual(rows[-1]["rivals"], {})
        self.assertTrue(score.markdown(rows).splitlines()[-1].endswith("| 108 | none |"))

    def test_the_tables_are_valid_and_carry_the_run(self):
        text = "\n\n".join(score.table(row, "https://example.org/1", "2026-12-26", 10) for row in self.rows)
        results = tomllib.loads(text)["result"]
        ours = {result["metric"]: result["ours"] for result in results}
        self.assertEqual(list(ours)[:4], ["boot", "boot-cpu", "memory", "spawn"])
        self.assertEqual((ours["spawn-stolen"], ours["build-stolen"]), (15, 30))
        self.assertEqual((ours["toolcall-half"], ours["toolcall"]), (4000, 7000))
        self.assertEqual((ours["toolcall-crowd"], ours["toolcall-starts"]), (9000, 3000))
        self.assertEqual(results[0]["rivals"]["other"], {"is": 9000, "from": 90, "to": 6000})
        self.assertTrue(all(result["run"] == "https://example.org/1" for result in results))

    def test_what_was_not_told_apart_says_so(self):
        lines = score.markdown(self.rows).splitlines()
        self.assertIn("not told apart", next(line for line in lines if "short process" in line))
        self.assertNotIn("not told apart", next(line for line in lines if "Memory" in line))


if __name__ == "__main__":
    unittest.main()
