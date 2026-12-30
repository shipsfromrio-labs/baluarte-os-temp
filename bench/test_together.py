import contextlib
import io
import json
import random
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import compare
import score
import together

IMAGE = "a" * 64


def machines(shift, between, count=8, rounds=3, seed=1):
    """Machines on which the rival is `shift` slower, more on some than on others."""
    source = random.Random(seed)
    result = []
    for _ in range(count):
        speed, here = source.uniform(1000, 5000), source.gauss(shift, between)
        turns = []
        for _ in range(rounds):
            turn = [("ours", {"ready_ms": speed}), ("rival", {"ready_ms": speed + here + source.uniform(-9, 9)})]
            turns.append(dict(source.sample(turn, 2)))
        result.append(turns)
    return result


class Together(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def write(self, data, image=IMAGE):
        for number, rounds in enumerate(data):
            machine = self.folder / "got" / f"machine-{number}"
            machine.mkdir(parents=True)
            # As compare.py writes it: the reference is the first name of the summary.
            result = {
                "rounds": rounds,
                "summary": compare.summary(rounds, ["ours", "rival"]),
                "failures": {"rival": []},
            }
            for part in together.PARTS:
                (machine / part).write_text(json.dumps(result))
            (machine / "rival.json").write_text('{"bytes": 5000000, "sum": "1"}')
            (machine / "machine.txt").write_text(f"{image}  image/out/baluarte.raw\n 8000000 image/out/update/a.efi\n")

    def run_it(self, rounds=3):
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            with mock.patch("sys.argv", ["", str(self.folder / "got"), str(rounds), str(self.folder / "all")]):
                together.main()
        return said.getvalue()

    def verdict(self):
        return json.loads((self.folder / "all/compare.json").read_text())["summary"][1]["verdict"]

    def test_a_rival_that_is_slower_everywhere_is_worse(self):
        self.write(machines(shift=200, between=50))
        self.run_it()
        self.assertEqual(self.verdict(), "worse")

    def test_a_rival_that_is_slower_on_some_machines_only_is_a_tie(self):
        # Each machine alone is sure of its answer, and they do not agree.
        data = machines(shift=0, between=300, rounds=10)
        alone = {compare.summary(rounds, ["ours", "rival"])[1]["verdict"] for rounds in data}
        self.assertEqual(alone, {"better", "worse"})
        self.write(data)
        self.run_it()
        self.assertEqual(self.verdict(), "tie")

    def test_a_machine_that_stopped_early_is_left_out_and_named(self):
        data = machines(shift=200, between=50)
        data[2] = data[2][:1]
        self.write(data)
        said = self.run_it()
        self.assertIn("did not finish: machine-2", said)
        self.assertIn("7 machines", said)

    def stop(self, name):
        """One machine ends in the middle of its second part, because of `name`."""
        self.write(machines(shift=200, between=50))
        path = self.folder / "got/machine-2" / together.PARTS[1]
        result = json.loads(path.read_text())
        path.write_text(json.dumps(result | {"rounds": result["rounds"][:1], "stopped": name}))

    def test_a_rival_that_gave_up_is_named(self):
        self.stop("rival")
        self.assertIn("did not finish: machine-2 (rival gave up)", self.run_it())

    def test_a_machine_on_which_ours_gave_up_is_not_only_one_less(self):
        self.stop("ours")
        with self.assertRaisesRegex(SystemExit, "our own system gave up on machine-2"):
            self.run_it()

    def test_ours_that_gave_up_before_the_second_part_ends_it_too(self):
        self.write(machines(shift=200, between=50))
        first, second = (self.folder / "got/machine-2" / part for part in together.PARTS)
        result = json.loads(first.read_text())
        first.write_text(json.dumps(result | {"rounds": result["rounds"][:1], "stopped": "ours"}))
        second.unlink()
        with self.assertRaisesRegex(SystemExit, "our own system gave up on machine-2"):
            self.run_it()

    def test_a_few_machines_give_no_answer(self):
        self.write(machines(shift=200, between=50, count=4))
        with self.assertRaisesRegex(SystemExit, "4 machines"):
            self.run_it()

    def test_other_images_do_not_mix(self):
        self.write(machines(shift=200, between=50))
        (self.folder / "got/machine-0/machine.txt").write_text("b" * 64 + "  image/out/baluarte.raw\n")
        with self.assertRaisesRegex(SystemExit, "same images"):
            self.run_it()

    def test_a_rival_that_published_during_the_run_does_not_mix(self):
        self.write(machines(shift=200, between=50))
        (self.folder / "got/machine-0/rival.json").write_text('{"bytes": 5000000, "sum": "2"}')
        with self.assertRaisesRegex(SystemExit, "same images"):
            self.run_it()

    def test_the_scoreboard_says_how_many_machines(self):
        self.write(machines(shift=200, between=50))
        self.run_it()
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            with mock.patch("sys.argv", ["", str(self.folder / "all"), "https://example.org/1", "2026-12-30"]):
                score.main()
        result = tomllib.loads(said.getvalue().split("\n| ")[0])["result"][0]
        self.assertEqual((result["metric"], result["machines"], result["rounds"]), ("boot", 8, 24))


if __name__ == "__main__":
    unittest.main()
