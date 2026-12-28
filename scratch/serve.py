"""Scratch: what try_agent.py talks to, alive across the steps of a job. Usage: serve.py PORT talk|broken|shut"""

import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "engine"))
import try_agent  # noqa: E402


class WithState(try_agent.Outside):
    def do_GET(self):
        if self.path != "/state":
            return super().do_GET()
        s = self.server
        self.reply(200, {"given": s.given, "closed": s.closed, "live": s.live, "requests": len(s.asked)})


try_agent.Outside = WithState
kind = sys.argv[2]
note = {"type": "tool_use", "name": "Edit"}
note["input"] = {"file_path": str(try_agent.NOTE), "old_string": "", "new_string": "in the tree\n"}
try_agent.outside([[note]], int(sys.argv[1]), shut=kind == "shut", broken=kind == "broken")
print(json.dumps({"serving": kind}), flush=True)
time.sleep(1200)
