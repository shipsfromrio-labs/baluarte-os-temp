"""When our own packages end. Runs inside the image builder, whose vercmp is the one that pacman goes by."""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
OURS = "2.44+r108+gcea36da5af2b"


class Expiry(unittest.TestCase):
    def check(self, base, ours=OURS):
        """Runs build.sh --check on a recipe of ours, on a day when Arch has the version `base`."""
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            shutil.copy(HERE / "build.sh", folder)
            if ours:
                (folder / "thing").mkdir()
                (folder / "thing/PKGBUILD").write_text(f"pkgver={ours}\npkgrel=0.1\n")
            (folder / "bin").mkdir()
            pacman = folder / "bin/pacman"
            pacman.write_text(f"#!/bin/sh\n[ -n '{base}' ] && echo '{base}'\n")
            pacman.chmod(0o755)
            env = os.environ | {"PATH": f"{folder / 'bin'}:{os.environ['PATH']}"}
            return subprocess.run(
                ["bash", folder / "build.sh", "--check"], env=env, capture_output=True, text=True, check=False
            )

    def test_stays_while_arch_is_older(self):
        for base in ("2.44+r95+ga19add984c22-1", "2.44+r95+ga19add984c22-2", "2.44+r107+gffffffffffff-1"):
            done = self.check(base)
            self.assertEqual((done.returncode, done.stderr), (0, ""), base)

    def test_ends_when_arch_has_the_same_or_newer(self):
        for base in (f"{OURS}-1", "2.44+r109+g000000000000-1", "2.45-1", "2.45+r3+g000000000000-1"):
            done = self.check(base)
            self.assertEqual(done.returncode, 1, base)
            self.assertIn(f"Arch has thing {base}", done.stderr)
            self.assertIn("remove packages/thing", done.stderr)

    def test_stops_when_arch_does_not_answer(self):
        self.assertNotEqual(self.check("").returncode, 0)

    def test_no_recipe_is_fine(self):
        self.assertEqual(self.check("1-1", ours=None).returncode, 0)


if __name__ == "__main__":
    unittest.main()
