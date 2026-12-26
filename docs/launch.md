# Launch checklist

For the owner. Steps 1, 2, 3, 5, 6 and 7 were done on 2026-12-26. The environment of step 4 exists and holds no
secret, so no agent can run.

1. Create the repository, public, with this history.
2. Protect `main`: pull requests only, the check `gate` required, no force pushes.
3. In the Actions settings, allow GitHub Actions to create pull requests, and make the default token
   read-only.
4. Create the environment `agent`, limited to `main`, with one secret, `ANTHROPIC_API_KEY`. Make the key in
   a [workspace](https://platform.claude.com/docs/en/manage-claude/workspaces) that holds nothing else, and
   set that workspace's monthly spend limit first: it is the limit that holds if everything here fails.
   `engine.toml` caps each run below it.
5. Turn on private vulnerability reports and secret scanning.
6. Run `probe` and read the summary. Without KVM, stop here and review ADR 0002.
   [KVM is there](notes/2026-12-26-runner.md).
7. Create the issues that `python engine/guard.py backlog` prints, and the labels `ready` and `owner`.
8. Set the repository variable `ENGINE_ENABLED` to `true` and disable the workflow `dispatch`, so that
   nothing starts by itself. Start `agent` by hand on one ready issue and read what it left.
9. Only then enable `dispatch`.

To stop everything: set `ENGINE_ENABLED` to `false`, which prevents new runs, and cancel the runs in
progress. If in doubt, revoke the key.
