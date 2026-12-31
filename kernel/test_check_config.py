import contextlib
import io
import re
import tempfile
import unittest
from pathlib import Path

import check_config

HERE = Path(__file__).resolve().parent


class Check(unittest.TestCase):
    def check(self, final, **fragments):
        with tempfile.TemporaryDirectory() as folder:
            files = {"final": final, **fragments}
            for name, text in files.items():
                Path(folder, f"{name}.config").write_text(text, encoding="utf-8")
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                code = check_config.main(*(Path(folder, f"{name}.config") for name in files))
            return code, output.getvalue()

    def test_an_edition_changes_the_base_and_that_is_said(self):
        base, edition = "# CONFIG_VT is not set\nCONFIG_NET=y\n", "CONFIG_VT=y\nCONFIG_NET=y\n"
        code, output = self.check("CONFIG_VT=y\nCONFIG_NET=y\n", base=base, machine=edition)
        self.assertEqual(code, 0)
        self.assertEqual(output, "CONFIG_VT: base.config says n, and machine.config changes it to y\n")

    def test_an_edition_does_not_win_against_security(self):
        fragments = {
            "base": "CONFIG_NET=y\n",
            "machine": "CONFIG_DEVMEM=y\n",
            "security": "# CONFIG_DEVMEM is not set\n",
        }
        code, output = self.check("CONFIG_NET=y\n# CONFIG_DEVMEM is not set\n", **fragments)
        self.assertEqual(code, 0)
        self.assertIn("CONFIG_DEVMEM: machine.config says y, and security.config changes it to n", output)
        code, output = self.check("CONFIG_NET=y\nCONFIG_DEVMEM=y\n", **fragments)
        self.assertEqual(code, 1)
        self.assertIn("CONFIG_DEVMEM: asked for n, got y", output)

    def test_an_option_that_kconfig_dropped(self):
        # Kconfig leaves out the line of an option whose dependencies are missing.
        code, output = self.check("CONFIG_NET=y\n", base="CONFIG_NET=y\n", machine="CONFIG_IGB=y\n")
        self.assertEqual((code, output), (1, "CONFIG_IGB: asked for y, got n\n"))


class Build(unittest.TestCase):
    def test_security_is_the_last_word(self):
        script = (HERE / "build.sh").read_text(encoding="utf-8")
        self.assertEqual(re.findall(r'"\$here/(\S+)\.config"', script), ["base", "$EDITION", "$EXTRA", "security"])

    def test_no_fragment_asks_for_what_security_refuses(self):
        security = check_config.options(HERE / "security.config")
        for file in HERE.glob("*.config"):
            asked = check_config.options(file)
            against = {name: value for name, value in asked.items() if security.get(name, value) != value}
            self.assertEqual(against, {}, file.name)


if __name__ == "__main__":
    unittest.main()
