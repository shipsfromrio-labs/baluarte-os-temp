import re
import unittest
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
"""


class Work(unittest.TestCase):
    def measure(self, said):
        with mock.patch("vm.boot", return_value=vm.Result(1, 1, 1, 0, output=said)):
            return work.measure("image", "disk")

    def test_the_quiet_start_and_the_sandboxed_one_do_not_mix(self):
        numbers = self.measure(SAID)
        self.assertEqual(numbers["spawn_same_wall_us"], 512)
        self.assertEqual((numbers["toolcall_half_us"], numbers["toolcall_slow_us"]), (4451, 6880))

    def test_a_system_that_did_not_start_the_program_did_not_finish(self):
        with self.assertRaisesRegex(SystemExit, "did not finish"):
            self.measure(re.sub("spawn .*", "spawn", SAID))

    def test_nothing_else_runs_while_the_program_starts(self):
        build, alone, load = (work.INSIDE.index(text) for text in ("build second", "busy exit", "busy load"))
        self.assertTrue(build < alone < load)


if __name__ == "__main__":
    unittest.main()
