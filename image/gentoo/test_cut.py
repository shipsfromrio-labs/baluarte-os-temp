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

    def test_refuses_to_give_an_empty_index(self):
        with self.assertRaises(ValueError):
            cut(INDEX, 100, "https://host/packages")


if __name__ == "__main__":
    unittest.main()
