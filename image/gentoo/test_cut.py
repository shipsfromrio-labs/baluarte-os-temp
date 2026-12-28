import unittest

from cut import cut

INDEX = """ARCH: amd64
PACKAGES: 2
TIMESTAMP: 900

BUILD_TIME: 100
CPV: a/old-1

BUILD_TIME: 200
CPV: a/new-2

BUILD_TIME: 100
CPV: a/labels-3
USE: amd64 selinux

"""


class Cut(unittest.TestCase):
    def test_keeps_only_what_was_built_before(self):
        out = cut(INDEX, 200, "https://host/packages")
        self.assertIn("a/old-1", out)
        self.assertNotIn("a/new-2", out)
        self.assertIn("PACKAGES: 1", out)
        self.assertIn("URI: https://host/packages", out)

    def test_leaves_selinux_out(self):
        self.assertNotIn("a/labels-3", cut(INDEX, 200, "https://host/packages"))

    def test_keeps_the_build_with_the_fewest_options(self):
        builds = [("100", "amd64"), ("150", "amd64 keyring"), ("120", "amd64 pgo")]
        index = "ARCH: amd64\n\n" + "".join(f"BUILD_TIME: {t}\nCPV: a/b-1\nUSE: {use}\n\n" for t, use in builds)
        out = cut(index, 200, "https://host/packages")
        self.assertIn("PACKAGES: 1", out)
        self.assertIn("BUILD_TIME: 120", out)

    def test_systemd_counts_before_the_number_of_options(self):
        builds = "BUILD_TIME: 100\nCPV: a/b-1\nUSE: amd64\n\nBUILD_TIME: 90\nCPV: a/b-1\nUSE: amd64 systemd\n\n"
        self.assertIn("BUILD_TIME: 90", cut("ARCH: amd64\n\n" + builds, 200, "https://host/packages"))

    def test_refuses_to_give_an_empty_index(self):
        with self.assertRaises(ValueError):
            cut(INDEX, 100, "https://host/packages")


if __name__ == "__main__":
    unittest.main()
