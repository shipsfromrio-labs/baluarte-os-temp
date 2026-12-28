"""Run with: python -m unittest discover -s engine"""

import contextlib
import importlib
import io
import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

engine_pass = importlib.import_module("pass")  # the name is a word of the language

GIVEN = "bp_" + "a" * 43


class Both(BaseHTTPRequestHandler):
    """GitHub and the one who gives the passes, at the same address."""

    def do_GET(self):
        self.server.asked.append((self.path, self.headers["Authorization"]))
        self.answer(200, {"value": f"identity-{len(self.server.asked)}"})

    def do_POST(self):
        self.server.calls.append((self.command, self.path, self.headers["Authorization"]))
        self.answer(*self.server.answers.pop(0))

    do_DELETE = do_POST

    def answer(self, status, body=None, location=None):
        data = json.dumps(body).encode() if body is not None else b""
        self.send_response(status)
        if location:
            self.send_header("Location", location)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, format, *args):
        pass


class Pass(unittest.TestCase):
    def setUp(self):
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Both)
        self.server.asked, self.server.calls, self.server.answers = [], [], []
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        self.env = {
            "ACTIONS_ID_TOKEN_REQUEST_URL": f"{self.url}/identity?version=1",
            "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "of-the-job",
            "ENGINE_URL": f"{self.url}/",
        }

    def get(self, *answers):
        self.server.answers = list(answers)
        return engine_pass.get(self.env, pause=0)

    def refused(self, reason, *answers):
        with self.assertRaisesRegex(engine_pass.NoPass, reason) as caught:
            self.get(*answers)
        self.assertNotIn("127.0.0.1", str(caught.exception))
        return len(self.server.calls)

    def test_trades_the_identity_for_a_pass(self):
        self.assertEqual(self.get((200, {"pass": GIVEN, "expires": 1})), GIVEN)
        self.assertEqual(self.server.asked, [("/identity?version=1&audience=baluarte-engine", "Bearer of-the-job")])
        self.assertEqual(self.server.calls, [("POST", "/pass", "Bearer identity-1")])

    def test_a_refusal_is_final(self):
        self.assertEqual(self.refused("status 401", (401, {})), 1)
        self.assertEqual(self.refused("status 503", (503, {})), 2)

    def test_tries_again_after_a_fault_on_the_way_with_a_new_identity(self):
        self.assertEqual(self.get((502, {}), (200, {"pass": GIVEN})), GIVEN)
        self.assertEqual([call[2] for call in self.server.calls], ["Bearer identity-1", "Bearer identity-2"])
        self.server.calls.clear()
        self.assertEqual(self.refused("status 502", *[(502, {})] * 9), engine_pass.TRIES)

    def test_follows_no_redirect(self):
        self.refused("status 302", *[(302, {}, f"{self.url}/elsewhere")] * 9)
        self.assertNotIn("/elsewhere", [asked[0] for asked in self.server.asked])

    def test_refuses_an_answer_that_is_not_a_pass(self):
        for body in ({"pass": "short"}, {"pass": GIVEN + "\nX-Other: 1"}, {"pass": 1}, {}, [], "text"):
            with self.subTest(body):
                self.refused("not a pass", (200, body))

    def test_refuses_plain_http_and_a_job_without_identity(self):
        self.env["ENGINE_URL"] = "http://example.com"
        self.refused("not https")
        self.env["ENGINE_URL"] = self.url
        del self.env["ACTIONS_ID_TOKEN_REQUEST_TOKEN"]
        self.refused("may not ask")

    def test_closes(self):
        self.server.answers = [(204,)]
        engine_pass.close(self.env, pause=0)
        self.assertEqual(self.server.calls, [("DELETE", "/pass", "Bearer identity-1")])
        self.server.answers = [(401, {})]
        with self.assertRaises(engine_pass.NoPass):
            engine_pass.close(self.env, pause=0)

    def test_the_agent_gets_the_pass_and_nothing_of_the_job(self):
        env = self.env | {"PATH": "/bin", "GITHUB_OUTPUT": "x", "GITHUB_ENV": "x", "GITHUB_SHA": "abc"}
        self.assertEqual(
            engine_pass.agent_env(env, GIVEN),
            {"PATH": "/bin", "GITHUB_SHA": "abc", "ANTHROPIC_API_KEY": GIVEN, "ANTHROPIC_BASE_URL": self.url},
        )

    def test_a_run_without_a_pass_does_not_start_the_command(self):
        self.server.answers = [(503, {})]
        with contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(engine_pass.main(["run", "no-such-command"], self.env), 1)
        self.assertEqual(said.getvalue(), "::warning title=pass::run: status 503\n")


if __name__ == "__main__":
    unittest.main()
