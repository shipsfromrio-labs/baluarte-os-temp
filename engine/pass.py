"""Trades the identity GitHub gives a run for a pass to the model, and gives the pass back.

Usage: pass.py run COMMAND...   gets a pass and becomes COMMAND, with the pass in ANTHROPIC_API_KEY
       pass.py close            ends the pass of this run

No key is kept in this repository. The pass is good for one run and a small sum, and it is never written to a
file: it goes from this program to the command it becomes. Needs ENGINE_URL and a job with `id-token: write`.
"""

import json
import os
import re
import sys
import time
import urllib.error
import urllib.request

# Whoever checks the identity must ask for this name: a token made for another service does not open this one.
AUDIENCE = "baluarte-engine"
PASS = re.compile(r"bp_[A-Za-z0-9_-]{20,200}")
TRIES = 3
# The agent has no use for these: they speak to GitHub in the name of the job.
KEPT_FROM_THE_AGENT = {"ENGINE_URL", "GITHUB_OUTPUT", "GITHUB_ENV", "GITHUB_PATH", "GITHUB_STATE", "GITHUB_STEP_SUMMARY"}


class NoPass(Exception):
    """No pass was given. The text is public, so it never holds an address, a token or an answer."""


class SameAddress(urllib.request.HTTPRedirectHandler):
    """A redirect would carry the token to an address nobody chose."""

    def redirect_request(self, *args):
        return None


def ask(method, url, token):
    """Returns the status and the body. No answer at all has the status 0."""
    request = urllib.request.Request(url, method=method)
    request.add_header("Authorization", f"Bearer {token}")
    request.add_header("User-Agent", "baluarte-engine")
    try:
        with urllib.request.build_opener(SameAddress).open(request, timeout=30) as answer:
            return answer.status, answer.read(65536)
    except urllib.error.HTTPError as error:
        return error.code, b""
    except (OSError, ValueError):
        return 0, b""


def field(body, name):
    try:
        value = json.loads(body)[name]
    except (ValueError, KeyError, TypeError):
        return ""
    return value if isinstance(value, str) else ""


def engine(env):
    url = env.get("ENGINE_URL", "").rstrip("/")
    if not url.startswith(("https://", "http://127.0.0.1:")):
        raise NoPass("ENGINE_URL is not set, or is not https")
    return url


def identity(env):
    """The token with which GitHub vouches for this run."""
    if not env.get("ACTIONS_ID_TOKEN_REQUEST_URL") or not env.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN"):
        raise NoPass("the job may not ask for its identity")
    url = f"{env['ACTIONS_ID_TOKEN_REQUEST_URL']}&audience={AUDIENCE}"
    return field(ask("GET", url, env["ACTIONS_ID_TOKEN_REQUEST_TOKEN"])[1], "value")


def talk(method, env, good, pause):
    """Sends the identity, again when the network or a server on the way failed. A refusal is final."""
    url = engine(env)
    said = "GitHub did not say who this run is"
    for attempt in range(TRIES):
        time.sleep(pause * attempt)
        token = identity(env)
        if not token:
            continue
        status, body = ask(method, f"{url}/pass", token)
        if status == good:
            return body
        said = f"status {status}"
        if status in (401, 503):
            break
    raise NoPass(said)


def get(env, pause=3):
    given = field(talk("POST", env, 200, pause), "pass")
    if not PASS.fullmatch(given):
        raise NoPass("the answer is not a pass")
    return given


def close(env, pause=3):
    talk("DELETE", env, 204, pause)


def agent_env(env, given):
    kept = {k: v for k, v in env.items() if k not in KEPT_FROM_THE_AGENT and not k.startswith("ACTIONS_")}
    return kept | {"ANTHROPIC_API_KEY": given, "ANTHROPIC_BASE_URL": engine(env)}


def main(args, env):
    if args[:1] not in (["run"], ["close"]) or (args[0] == "run") != (len(args) > 1):
        sys.exit(__doc__)
    try:
        if args[0] == "close":
            close(env)
            return 0
        given = get(env)
    except NoPass as error:
        print(f"::warning title=pass::{args[0]}: {error}", file=sys.stderr)
        return 1
    # The next steps ask this: a run without a pass did not try its issue.
    if path := env.get("GITHUB_OUTPUT"):
        with open(path, "a", encoding="utf-8") as file:
            file.write("pass=true\n")
    os.execvpe(args[1], args[1:], agent_env(env, given))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:], dict(os.environ)))
