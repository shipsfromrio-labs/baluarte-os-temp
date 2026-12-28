import socket
import threading
import time
import unittest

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


if __name__ == "__main__":
    unittest.main()
