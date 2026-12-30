import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import reproducible

PADDING = [{"name": f"package{number}", "version": "1-1", "status": "GOOD"} for number in range(10_000)]


def package(name, version, status):
    return {"name": name, "version": version, "status": status}


def run(packages, answers):
    """The exit code and the output, with `answers` instead of the rebuilders; an exception is raised."""
    with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()) as output:
        manifest = Path(folder, "manifest")
        manifest.write_text(json.dumps({"packages": [{"name": n, "version": v} for n, v in packages.items()]}))
        with mock.patch.object(reproducible, "fetch", side_effect=answers):
            return reproducible.main(manifest), output.getvalue()


class Reproducible(unittest.TestCase):
    def test_only_the_very_version_counts(self):
        rebuilt = [*PADDING, package("a", "1-1", "GOOD"), package("a", "1-2", "BAD"), package("b", "1-1", "GOOD")]
        found = reproducible.judge({"a": "1-2", "b": "1-2", "c": "1-1"}, rebuilt)
        self.assertEqual(found, {"GOOD": [], "BAD": ["a"], "UNKWN": ["b", "c"]})

    def test_what_nobody_built_lowers_the_number(self):
        rebuilt = [*PADDING, package("a", "1-1", "GOOD"), package("b", "1-1", "UNKWN")]
        code, output = run({"a": "1-1", "b": "1-1"}, [rebuilt, PADDING])
        self.assertEqual(code, 0)
        self.assertIn("reproducible 50.0", output)
        self.assertIn("Not built again yet: 1 b", output)

    def test_the_next_rebuilder_is_asked_when_one_fails_or_has_half_a_list(self):
        rebuilt = [*PADDING, package("a", "1-1", "GOOD")]
        for first in (OSError("502"), PADDING[:9]):
            code, output = run({"a": "1-1"}, [first, rebuilt])
            self.assertEqual(code, 0)
            self.assertIn(f"asked {reproducible.REBUILDERS[1]}", output)

    def test_the_next_one_answers_only_for_what_the_first_does_not_know(self):
        first = [*PADDING, package("a", "1-2", "GOOD"), package("b", "1-1", "BAD"), package("c", "1-1", "GOOD")]
        second = [*PADDING, package("a", "1-1", "GOOD"), package("b", "1-1", "GOOD"), package("c", "1-1", "BAD")]
        code, output = run({"a": "1-1", "b": "1-1", "c": "1-1", "d": "1-1"}, [first, second])
        self.assertEqual(code, 0)
        self.assertIn("The same bytes: 2\n", output)
        self.assertIn("Other bytes: 1 b\n", output)
        self.assertIn("Not built again yet: 1 d\n", output)
        self.assertIn("reproducible 50.0", output)

    def test_what_the_first_said_stands_when_the_next_fails(self):
        first = [*PADDING, package("a", "1-1", "GOOD")]
        code, output = run({"a": "1-1", "b": "1-1"}, [first, OSError("502")])
        self.assertEqual(code, 0)
        self.assertIn("reproducible 50.0", output)

    def test_no_answer_is_never_a_number(self):
        code, output = run({"a": "1-1"}, [OSError("502"), [*PADDING, package("a", "1-1", "a new word")]])
        self.assertEqual(code, 3)
        self.assertNotIn("reproducible 1", output)


if __name__ == "__main__":
    unittest.main()
