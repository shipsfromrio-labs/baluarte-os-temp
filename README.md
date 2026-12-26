# Baluarte OS

A Linux system for machines where coding agents do the work, built in the open by coding agents.

**There is nothing to install yet.** This repository holds the design, the rules the agents work under, and
the engine that runs them. No image has been built and no number has been measured.

The idea is an experiment with a clear way to fail: take the best mechanism of each distribution, let agents
assemble and test them around the clock, and keep only what beats the best existing system on a
[public scoreboard](scoreboard.toml).

- [What the system will be](docs/adr/): five decisions, all still proposals
- [What we borrow, and from whom](docs/borrowed.md)
- [The rules the agents work under](RULES.md), and [the code that enforces them](engine/guard.py)
- [The first tasks](backlog.toml)

## How a change happens

1. An issue is ready, and its dependencies are closed.
2. An agent works on it in a fresh runner that cannot push, and hands over a patch.
3. Another job checks which files the patch touches. A third runs the tests. Neither holds a secret.
4. A last job opens the pull request without running the agent's code.
5. Design, security and the engine itself always wait for the owner.

## Licence

MIT or Apache-2.0, at your option. Programs loaded into the kernel are GPL-2.0.
