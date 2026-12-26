# Launch checklist

For the owner. Steps 1, 2, 3, 5, 6 and 7 were done on 2026-12-26. The environment of step 4 exists and holds no
secret, so no agent can run.

1. Create the repository, public, with this history.
2. Protect `main`: pull requests only, the check `gate` required, no force pushes.
3. In the Actions settings, allow GitHub Actions to create pull requests, and make the default token
   read-only.
4. Create the environment `agent`, limited to `main`, with one secret: `CLAUDE_CODE_OAUTH_TOKEN` or
   `ANTHROPIC_API_KEY`. Use a credential made only for this, with its own limit.
5. Turn on private vulnerability reports and secret scanning.
6. Run `probe` and read the summary. Without KVM, stop here and review ADR 0002.
   [KVM is there](notes/2026-12-26-runner.md).
7. Create the issues that `python engine/guard.py backlog` prints, and the labels `ready` and `owner`.
8. Start `agent` by hand on T02 and read everything it did.
9. Only then set the repository variable `ENGINE_ENABLED` to `true`.

To stop everything: set `ENGINE_ENABLED` to `false`, which prevents new runs, and cancel the runs in
progress. If in doubt, revoke the Claude credential.
