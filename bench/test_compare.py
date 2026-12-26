import random
import unittest

import compare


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

    def test_the_times_of_every_shell_are_read(self):
        self.assertAlmostEqual(compare.seconds("0m0.012s_0m0.034s_1m0.500s_0m0.100s_"), 60.646)
        self.assertAlmostEqual(compare.seconds("0m0.010000s_0m0.020000s_0m0.300000s_0m0.400000s_"), 0.73)


if __name__ == "__main__":
    unittest.main()
