import unittest

import rivals

OLD, NEW, LONG = "a" * 64, "b" * 64, "c" * 128


class Sum(unittest.TestCase):
    def test_both_ways_to_write_a_list(self):
        self.assertEqual(rivals.published_sum(f"{OLD}  other.qcow2\n{NEW} *disk.qcow2\n", "disk.qcow2"), NEW)
        text = f"# disk.qcow2: 5 bytes\nSHA256 (other.qcow2) = {OLD}\nSHA256 (disk.qcow2) = {NEW}\n"
        self.assertEqual(rivals.published_sum(text, "disk.qcow2"), NEW)

    def test_the_strongest_one(self):
        self.assertEqual(rivals.published_sum(f"{OLD}  disk.qcow2\n{LONG}  disk.qcow2\n", "disk.qcow2"), LONG)

    def test_the_name_has_to_be_the_whole_name(self):
        others = (f"{OLD}  my-disk.qcow2\n", f"{OLD}  disk.qcow2.asc\n", f"SHA256 (disk-qcow2) = {OLD}\n")
        for text in (*others, f"MD5 (disk.qcow2) = {OLD}\n"):
            with self.subTest(text=text), self.assertRaises(SystemExit):
                rivals.published_sum(text, "disk.qcow2")


class Newest(unittest.TestCase):
    PAGE = '''<a href="disk-20261220.qcow2" title="disk-20261220.qcow2">x</a> <a href="disk-20261213.qcow2">x</a>
        <a href="disk-20261227.qcow2.asc">x</a> <a href="./sum-1">x</a>'''

    def test_the_last_of_those_that_fit(self):
        self.assertEqual(rivals.newest(self.PAGE, "disk-*.qcow2"), "disk-20261220.qcow2")
        self.assertEqual(rivals.newest(self.PAGE, "sum-*"), "sum-1")

    def test_nothing_fits(self):
        with self.assertRaises(SystemExit):
            rivals.newest(self.PAGE, "image-*.qcow2")


class Made(unittest.TestCase):
    def test_the_record_carries_the_version_of_every_package(self):
        listed = '{"manifest_version": 1, "packages": [{"name": "linux", "version": "7.4-6", "type": "pacman"}]}'
        self.assertEqual(rivals.versions(listed), {"linux": "7.4-6"})


if __name__ == "__main__":
    unittest.main()
