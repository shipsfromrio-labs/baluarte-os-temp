# Rules

The agents that build this system work without someone watching each step. These rules are what
makes that acceptable. A rule marked **code** is enforced by `engine/guard.py` or by the workflow
itself. A rule marked **review** still depends on a reader, and turning it into code is always
welcome work.

## What the owner alone decides

1. Architecture (`docs/adr/`), the scoreboard, and the kernel's security options: an agent may propose
   a change, and only the owner merges it. **code**
2. These rules, the engine, the workflows and the licences: an agent's patch that touches them is
   refused. **code**
3. Releases, signing keys, spending, accounts and anything said in the project's name. No workflow
   holds a signing key. **code**

## What an agent may work on

4. Only an open issue with the label `ready`, written by the owner or by the project's own bot,
   whose dependencies are closed. **code**
5. The brief holds the title and the body of that issue, and no comments. **code** The agent does not go
   looking for comments, issues or pull requests from strangers. **review**
6. One issue, one branch, one pull request. Two agents never hold the same issue. **code**
7. An issue that failed three times, or whose pull request the owner closed, stops there. A run that got no
   pass to the model did not try the issue, and does not count. **code**

## What a change must prove

8. The agent hands over a patch, never a push. The patch is checked and tested in jobs that hold no
   secret, and the job that opens the pull request does not run the agent's code. **code**
9. A change never edits a benchmark and the code it measures at the same time. **code**
10. A speed claim needs at least 10 alternating pairs on the same machine, against the best rival in
    the scoreboard, with the raw numbers in the pull request. **review**
11. "Not measured" is a valid answer. A number without the run that produced it is not. **review**
12. Security never pays for speed in silence: turning a control off needs its measured cost, a reason
    and an end date, and the owner's approval. **review**
13. Before writing something new, the agent looks at how two or three other systems do it and names
    them in the pull request. Copied code keeps its licence and its authors. **review**

## What the machines are for

14. Runners build, test and measure this project, and nothing else: no servers, no remote desktops, no
    mining, no work for another project. **review**
15. No job exists to keep a machine busy. If no issue is ready, nothing runs. **code**
16. The engine stops by itself when `main` is red, when the day's budget is spent, or when the
    repository variable `ENGINE_ENABLED` is anything but `true`. **code**
17. Parallelism grows by the steps in `engine.toml`, and only the owner moves to the next one. **code**

## Known gaps

- No key to the model is kept here. Each run trades the identity GitHub gives it for a pass that is good for that
  run and a small sum, and gives it back at the end (`engine/pass.py`). While the agent works, the pass is in the
  memory of its program, on a machine with network access. Read, Edit and commands do not reach it in
  `engine/try_agent.py`; that is a test and not a proof, and the maker of the program says its sandbox is not a
  security boundary. A stolen pass is worth what is left of its sum, until the run ends.
- The job of the agent may ask GitHub for its identity (`id-token: write`), and GitHub gives that to every step.
  The agent's own commands do not get it, but the steps after the agent run on a machine and a repository it has
  changed. So nothing may ever trust `agent.yml` or the environment `agent`: no cloud, no package registry, no
  signature. The one exception is whoever gives the pass, and it gives one per run. **review**
- What an agent reads can leave the machine: its commands have network access. Briefs are trusted (rules 4 and
  5), web pages are not.
- The engine's own tests run in CI, but `agent.yml` and `dispatch.yml` have not run on GitHub yet.
