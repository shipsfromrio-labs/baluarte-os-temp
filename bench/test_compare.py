import contextlib
import io
import json
import random
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import compare
import vm


def rounds(shift, noise, count=12):
    """Rounds where the host's mood changes a lot, and `new` differs from `old` by `shift`."""
    source = random.Random(1)
    result = []
    for _ in range(count):
        mood = source.uniform(1000, 5000)
        result.append({"old": {"boot": mood}, "new": {"boot": mood + shift + source.uniform(-noise, noise)}})
    return result


def verdict_of(data):
    return compare.summary(data, ["old", "new"])[1]["verdict"]


class Compare(unittest.TestCase):
    def test_a_real_gain_survives_a_noisy_host(self):
        self.assertEqual(verdict_of(rounds(shift=-200, noise=50)), "better")

    def test_a_real_loss_is_reported(self):
        self.assertEqual(verdict_of(rounds(shift=200, noise=50)), "worse")

    def test_noise_alone_is_a_tie(self):
        self.assertEqual(verdict_of(rounds(shift=0, noise=300)), "tie")

    def compare_with(self, *broken, out=None):
        """Two systems in one round; each start of an image in `broken` takes one of its names off and fails."""
        broken = list(broken)

        def measure(image):
            if image in broken:
                broken.remove(image)
                raise vm.BootFailed("it never got ready\nand more")
            return {"boot": 1.0}

        options = SimpleNamespace(images=["ours=a", "rival=b"], pairs=1, out=out)
        with contextlib.redirect_stdout(io.StringIO()) as output, contextlib.redirect_stderr(io.StringIO()):
            compare.take_turns(options, measure)
        return output.getvalue()

    def test_a_rival_that_does_not_start_is_tried_again_and_told(self):
        self.assertEqual(self.compare_with("b", "b").count("rival did not start once: it never got ready\n"), 2)
        self.assertNotIn("did not start", self.compare_with())
        with self.assertRaises(vm.BootFailed):
            self.compare_with("b", "b", "b")

    def test_the_numbers_say_which_system_gave_up(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaises(vm.BootFailed):
                self.compare_with("b", "b", "b", out=f"{folder}/out.json")
            result = json.loads(Path(folder, "out.json").read_text())
        self.assertEqual((result["stopped"], len(result["failures"]["rival"])), ("rival", 3))

    def test_ours_has_to_start_every_time(self):
        with self.assertRaises(vm.BootFailed):
            self.compare_with("a")

    def test_the_first_command_and_the_end_of_the_boot_are_two_numbers(self):
        said = "MemAvailable 1048576\nprocesses 9\nsystem_us 5\nspawn 0m0.1s_\nstolen 3\nports 0\nsetuid 0\nmodules 0\n"
        booted = vm.Result(ready_ms=9000, ready_cpu_ms=1, first_command_ms=2000, first_command_waits=3, output=said)
        with mock.patch("vm.boot", return_value=booted):
            numbers = compare.measure("image", 1024)
        self.assertEqual((numbers["ready_ms"], numbers["first_command_ms"]), (9000, 2000))
        self.assertEqual(numbers["first_command_waits"], 3)
        # Three ticks are 30 ms, for 2000 processes.
        self.assertEqual(numbers["spawn_stolen_us"], 15)

    def test_the_stolen_time_is_the_eighth_number_of_the_first_line(self):
        with tempfile.TemporaryDirectory() as folder:
            stat = Path(folder, "stat")
            # user nice system idle iowait irq softirq steal guest guest_nice
            stat.write_text("cpu  11 12 13 14 15 16 17 18 19 20\ncpu0 1 2 3 4 5 6 7 8 9 10\n", newline="\n")
            script = compare.STOLEN.replace("/proc/stat", stat.as_posix()) + "stolen"
            said = subprocess.run(["sh", "-c", script], check=True, text=True, stdout=subprocess.PIPE).stdout
        self.assertEqual(said, "18\n")

    def test_the_times_of_every_shell_are_read(self):
        self.assertAlmostEqual(compare.seconds("0m0.012s_0m0.034s_1m0.500s_0m0.100s_"), 60.646)
        self.assertAlmostEqual(compare.seconds("0m0.010000s_0m0.020000s_0m0.300000s_0m0.400000s_"), 0.73)


if __name__ == "__main__":
    unittest.main()
