import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import vm
import work

SAID = """wall 10656000
0m0.010s 0m0.020s
0m15.000s 0m4.000s
stolen 3
spawn half 0.512 slow 0.913
half 4.451
slow 6.880
crowd half 9.114 slow 14.020
starts half 3.207 slow 5.330
loads 4
"""
END = re.search(r"^end\(\) \{.*?^\}\n", work.INSIDE, re.MULTILINE | re.DOTALL)[0]


class Work(unittest.TestCase):
    def measure(self, said):
        with mock.patch("vm.boot", return_value=vm.Result(1, 1, 1, 0, output=said)):
            return work.measure("image", "disk")

    def test_the_quiet_start_and_the_sandboxed_one_do_not_mix(self):
        numbers = self.measure(SAID)
        self.assertEqual(numbers["spawn_same_wall_us"], 512)
        self.assertEqual((numbers["toolcall_half_us"], numbers["toolcall_slow_us"]), (4451, 6880))
        self.assertEqual((numbers["toolcall_crowd_half_us"], numbers["toolcall_starts_half_us"]), (9114, 3207))

    def test_a_system_that_did_not_start_the_program_did_not_finish(self):
        with self.assertRaisesRegex(SystemExit, "did not finish"):
            self.measure(re.sub("spawn .*", "spawn", SAID))

    def test_a_load_that_was_not_measured_did_not_finish(self):
        for load in ("crowd", "starts", "loads"):
            with self.assertRaisesRegex(SystemExit, "did not finish"):
                self.measure(re.sub(f"{load} .*", load, SAID))

    def test_every_load_ends_before_the_next_one_begins(self):
        steps = re.findall(r"^(?:for .* do |echo .*)?\b(load|sandboxed \d+|end)\b(?!\()", work.INSIDE, re.MULTILINE)
        self.assertEqual(steps, ["load", "sandboxed 1000", "end", *["load", "sandboxed 300", "end"] * 2])

    def end(self, running, stop):
        """What `end` says and leaves behind, with two loads and a folder in the place of /proc."""
        with tempfile.TemporaryDirectory() as folder:
            for number in range(running):
                (Path(folder) / str(number)).mkdir()
                (Path(folder) / str(number) / "comm").write_text("busy\n", newline="\n")
            script = f"set -e; loads=2; systemctl() {{ {stop}\n}}\n{END}end; echo left *".replace("/proc", ".")
            command = [shutil.which("bash"), "-c", script]
            return subprocess.run(command, cwd=folder, capture_output=True, text=True, timeout=30)

    def test_a_load_is_over_when_its_last_process_is(self):
        self.assertEqual(self.end(2, "rm -r 0; (sleep 0.5; rm -r 1) > /dev/null &\n").stdout, "left *\n")

    def test_a_load_that_died_early_measured_nothing(self):
        said = self.end(1, "rm -r 0")
        self.assertEqual((said.returncode, said.stdout), (1, "a load died\n"))

    def test_nothing_else_runs_while_the_program_starts(self):
        build, alone, load = (work.INSIDE.index(text) for text in ("build second", "busy exit", "busy load"))
        self.assertTrue(build < alone < load)


if __name__ == "__main__":
    unittest.main()
