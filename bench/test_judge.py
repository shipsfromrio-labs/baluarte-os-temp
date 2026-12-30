import json
import random
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import judge

PLAN = {
    "machines": 12,
    "machines_needed": 10,
    "rounds": 7,
    "primary": "half",
    "least_gain": 0.03,
    "no_worse": {"build": 0.01},
}


def machines(half=1.0, build=1.0, same=1.0, count=12, rounds=7, seed=1):
    """Machines that differ in speed, and in how much the new system helps them."""
    source = random.Random(seed)

    def about(value):
        return value * source.gauss(1, 0.01)

    result = {}
    for number in range(count):
        speed, taste = source.uniform(0.5, 2), source.gauss(1, 0.02)
        result[f"machine-{number}"] = [
            {
                "old": {"half": about(7000 * speed), "build": about(10000 * speed)},
                "same": {"half": about(7000 * speed * same), "build": about(10000 * speed)},
                "new": {"half": about(7000 * speed * half * taste), "build": about(10000 * speed * build)},
            }
            for _ in range(rounds)
        ]
    return result


class Judge(unittest.TestCase):
    def test_a_real_gain_is_found(self):
        self.assertTrue(judge.judge(PLAN, machines(half=0.93))[0])

    def test_two_equal_systems_are_no_gain(self):
        found = void = 0
        for seed in range(200):
            try:
                found += judge.judge(PLAN, machines(seed=seed))[0]
            except judge.Void:
                void += 1
        self.assertEqual(found, 0)
        # Two numbers, each with one chance in a hundred of a false alarm.
        self.assertLess(void, 12)

    def test_a_gain_too_small_to_matter_is_no_gain(self):
        self.assertFalse(judge.judge(PLAN, machines(half=0.985))[0])

    def test_a_gain_that_slows_the_build_is_no_gain(self):
        good, _, worse = judge.judge(PLAN, machines(half=0.93, build=1.03))
        self.assertFalse(good)
        self.assertEqual(worse, ["build"])

    def test_a_plan_can_ask_only_whether_it_costs_nothing(self):
        plan = {name: value for name, value in PLAN.items() if name not in ("primary", "least_gain")}
        self.assertTrue(judge.judge(plan, machines(seed=2))[0])
        good, _, worse = judge.judge(plan, machines(build=1.03, seed=2))
        self.assertEqual((good, worse), (False, ["build"]))

    def test_many_rounds_on_few_machines_say_nothing(self):
        with self.assertRaisesRegex(judge.Void, "3 machines"):
            judge.judge(PLAN, machines(half=0.9, count=3, rounds=100))

    def test_a_machine_that_stopped_early_does_not_count(self):
        data = machines(half=0.93)
        for name in list(data)[:3]:
            data[name] = data[name][:2]
        with self.assertRaisesRegex(judge.Void, "9 machines"):
            judge.judge(PLAN, data)

    def test_a_bench_that_favours_a_name_is_caught(self):
        with self.assertRaisesRegex(judge.Void, "differs from itself"):
            judge.judge(PLAN, machines(half=0.93, same=0.95))

    def run_it(self, change=lambda results: None):
        """The program itself, on a folder as the workflow leaves it."""
        with tempfile.TemporaryDirectory() as folder:
            plan = PLAN | {"question": "?", "then": {"gain": "a", "no_gain": "b", "void": "c"}}
            lines = [f"{name} = {json.dumps(value)}" for name, value in plan.items() if not isinstance(value, dict)]
            for name in ("no_worse", "then"):
                lines += [f"[{name}]", *(f"{key} = {json.dumps(value)}" for key, value in plan[name].items())]
            (Path(folder) / "plan.toml").write_text("\n".join(lines))
            results = {name: {"rounds": rounds, "failures": {}} for name, rounds in machines(half=0.93).items()}
            change(results)
            for name, result in results.items():
                (Path(folder) / "got" / name).mkdir(parents=True)
                text = result if isinstance(result, str) else json.dumps(result)
                (Path(folder) / "got" / name / "work.json").write_text(text)
            command = [sys.executable, str(judge.__file__), f"{folder}/plan.toml", f"{folder}/got"]
            done = subprocess.run(command, capture_output=True, text=True)
            return done.returncode, done.stdout

    def test_the_program_says_gain(self):
        code, said = self.run_it()
        self.assertEqual(code, 0)
        self.assertIn("12 of 12 machines finished", said)

    def test_a_new_system_that_gives_up_is_no_gain(self):
        def change(results):
            results["machine-3"] |= {"rounds": results["machine-3"]["rounds"][:2], "stopped": "new"}

        code, said = self.run_it(change)
        self.assertEqual(code, 1)
        self.assertIn("11 of 12 machines finished", said)
        self.assertIn("gave up on machine-3", said)

    def test_a_broken_file_is_not_an_answer(self):
        def change(results):
            results["machine-3"] = '{"rounds": ['

        self.assertEqual(self.run_it(change)[0], 2)

    def test_the_plans_are_whole(self):
        plans = sorted((Path(judge.__file__).parent / "plans").glob("*.toml"))
        self.assertTrue(plans)
        for file in plans:
            plan = tomllib.loads(file.read_text(encoding="utf-8"))
            self.assertEqual({len(plan["old"]), len(plan["new"])}, {40}, file)
            self.assertLessEqual(plan["machines_needed"], plan["machines"])
            self.assertEqual(set(plan["then"]), {"gain", "no_gain", "void"})


if __name__ == "__main__":
    unittest.main()
