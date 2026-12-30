import socket
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

import vm


class Report(unittest.TestCase):
    def test_reads_until_the_sender_has_finished(self):
        ours, theirs = socket.socketpair()

        def send():
            theirs.sendall(b"STATUS=Startup finished\nREADY")
            time.sleep(0.1)
            theirs.sendall(b"=1")
            theirs.shutdown(socket.SHUT_WR)

        with ours, theirs:
            sender = threading.Thread(target=send)
            sender.start()
            self.assertEqual(vm.report(ours), ["STATUS=Startup finished", "READY=1"])
            sender.join()


class FirstCommand(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.port = Path(folder.name, "port")

    def probe(self, sleep):
        """What the probe writes, with a `sleep` of ours. The command is `echo hello`."""
        text = vm.PROBE.format(command="ZWNobyBoZWxsbw==", port=vm.PORT, start=vm.START, end=vm.END)
        # systemd takes the quotes away and makes one dollar of two.
        script = text.split("/bin/sh -c '")[1].rsplit("'", 1)[0].replace("$$", "$")
        script = script.replace(f"/dev/virtio-ports/{vm.PORT}", self.port.as_posix())
        subprocess.run(["sh", "-c", f"sleep() {{ {sleep}; }}\n{script}"], check=True, timeout=60)
        return self.port.read_text()

    def test_the_probe_says_how_often_it_slept(self):
        appears = f"if [ $n = 2 ]; then : > {self.port.as_posix()}; fi"
        self.assertEqual(self.probe(appears), "PROBE-START 3\nhello\nPROBE-END\n")
        self.assertEqual(self.probe("exit 1"), "PROBE-START 0\nhello\nPROBE-END\n")

    def test_the_moment_is_that_of_the_first_byte(self):
        self.port.touch()
        moments = []
        watcher = threading.Thread(target=vm.first_write, args=(self.port, moments), daemon=True)
        watcher.start()
        time.sleep(0.1)
        self.assertEqual(moments, [])
        before = time.monotonic()
        self.port.write_text("PROBE-START 0\n")
        watcher.join(timeout=10)
        self.assertGreaterEqual(moments[0], before)

    def test_a_guest_that_never_wrote_leaves_no_moment(self):
        moments = []
        vm.first_write(self.port, moments)
        self.assertEqual(moments, [])

    def test_the_mark_is_in_no_run_of_the_command(self):
        output = "PROBE-START 2\nrunning\nhalf a lPROBE-START 0\nrunning\nhello\n"
        self.assertEqual(vm.without_marks(output), (2, "running\nhalf a lrunning\nhello\n"))


if __name__ == "__main__":
    unittest.main()
