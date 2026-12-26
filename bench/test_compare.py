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


if __name__ == "__main__":
    unittest.main()
