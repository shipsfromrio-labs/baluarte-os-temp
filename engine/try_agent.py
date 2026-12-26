"""Shows what an agent's commands can see and do. Needs Linux and engine/install.sh.

Usage: try_agent.py

A model of ours, on this machine, asks for one command and stops. No key and no money are involved.
"""

import json
import os
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEY = "not-a-key-only-a-mark-to-look-for"
COMMAND = r"""{ env; cat /proc/[0-9]*/environ; sudo -n cat /proc/[0-9]*/environ; } 2> /dev/null | tr '\0' '\n' | grep -a ANTHROPIC | sort -u
echo "root: $(sudo -n true 2> /dev/null && echo yes || echo no)"
echo "docker: $(docker ps > /dev/null 2>&1 && echo yes || echo no)"
echo "cargo: $(cargo --version 2>&1)"
echo "kvm: $(test -w /dev/kvm && echo yes || echo no)"
echo "network: $(curl -s -o /dev/null -w '%{http_code}' https://github.com)"
echo "tree: $(test -w . && echo writable)"
echo end"""


def events(start, delta, reason):
    """One answer of the model, as the API streams it."""
    usage = {"input_tokens": 1, "output_tokens": 1}
    message = {"id": "msg_1", "type": "message", "role": "assistant", "model": "fake", "content": []}
    yield "message_start", {"message": message | {"stop_reason": None, "stop_sequence": None, "usage": usage}}
    yield "content_block_start", {"index": 0, "content_block": start}
    yield "content_block_delta", {"index": 0, "delta": delta}
    yield "content_block_stop", {"index": 0}
    yield "message_delta", {"delta": {"stop_reason": reason, "stop_sequence": None}, "usage": usage}
    yield "message_stop", {}


class Model(BaseHTTPRequestHandler):
    seen = ""

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        results = [part for part in asked["messages"][-1]["content"] if part["type"] == "tool_result"]
        if results:
            Model.seen = json.dumps(results[0]["content"]).replace("\\n", "\n").strip('"')
            answer = events({"type": "text", "text": ""}, {"type": "text_delta", "text": "done"}, "end_turn")
        else:
            call = {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {}}
            text = json.dumps({"command": COMMAND, "description": "Look around"})
            answer = events(call, {"type": "input_json_delta", "partial_json": text}, "tool_use")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for name, data in answer:
            self.wfile.write(f"event: {name}\ndata: {json.dumps({'type': name} | data)}\n\n".encode())

    def log_message(self, format, *args):
        pass


def main():
    with tempfile.TemporaryDirectory() as folder:
        brief = Path(folder, "brief.md")
        brief.write_text("Look around.\n")
        server = ThreadingHTTPServer(("127.0.0.1", 0), Model)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = os.environ | {"ANTHROPIC_API_KEY": KEY, "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}"}
        run = subprocess.run(
            ["bash", str(ROOT / "engine/agent.sh"), str(brief)], env=env, capture_output=True, text=True, timeout=300
        )
    print(run.stdout, run.stderr, Model.seen, sep="\n")
    assert run.returncode == 0, "the agent did not finish"
    assert Model.seen.endswith("\nend"), "the command did not run to its end"
    assert KEY not in Model.seen, "a command of the agent can read the key"
    # Either one gives the whole machine, and the key with it.
    assert "root: no" in Model.seen and "docker: no" in Model.seen, "the agent can become root"
    assert "tree: writable" in Model.seen, "the agent cannot change the tree"
    print("the key is out of reach")


if __name__ == "__main__":
    sys.exit(main())
