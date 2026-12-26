import unittest

import same

LIST = "whole aa baluarte.raw\nf:644:0:0 bb ./etc/built at\nl:777:0:0 usr/bin- ./bin\n"


class Same(unittest.TestCase):
    def test_a_clock_written_into_a_file_is_named(self):
        later = LIST.replace(" bb ", " cc ")
        self.assertEqual(same.differ(same.read(LIST), same.read(later)), ["./etc/built at"])

    def test_a_mode_a_link_and_a_missing_file_count(self):
        for old, new in (("644", "4755"), ("usr/bin-", "usr/sbin-"), ("whole aa baluarte.raw\n", "")):
            self.assertEqual(len(same.differ(same.read(LIST), same.read(LIST.replace(old, new)))), 1)

    def test_the_same_list_has_no_difference(self):
        self.assertEqual(same.differ(same.read(LIST), same.read(LIST)), [])


if __name__ == "__main__":
    unittest.main()
