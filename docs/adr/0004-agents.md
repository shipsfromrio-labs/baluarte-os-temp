# 0004: The agent session is an object of the system

Status: proposed.

## Context

Coding agents start a new process for almost every step. On Linux a short process costs about 2 ms of CPU
where Windows spends about 90 ms, so Linux already wins the first round. What remains is repeated work:
the same files read again, a full copy of the repository per agent, processes left behind.

## Decision

1. Every session has its own cgroup, and every tool call has a child of it. When the call ends, everything
   it started ends with it. When memory runs out, the guilty call dies and the session stays.
2. Every tool call runs under Landlock, seccomp and namespaces. Files, network and programs are denied
   unless the session's policy lists them.
3. A denial answers in JSON: what was refused, by which rule, and what would be allowed. An agent that
   understands a refusal changes its plan instead of insisting.
4. A session uses credentials through a broker and never reads them.
5. The system's interface is typed and versioned. Reading text meant for people is a bug to fix.
6. A session gets its copy of a repository from a filesystem snapshot, in 100 ms or less.
7. Agents come before interactive users for CPU and memory. Console, SSH and recovery keep a reserved
   share.

## What building the sandbox showed

`cell/` is points 2 and 3, and part of 1. Three things were not obvious:

- Landlock does not see a program run through the dynamic loader or from a memory file. Folders the command
  can write are therefore mounted `noexec`, and memory files are never programs (`vm.memfd_noexec`).
- Landlock refuses in silence, but the kernel has trace events for it. That is how a refusal of a file or a
  port gets its line in the report, without the audit system.
- A call leaves nothing behind because its first process is the init of a PID namespace, not because
  someone looks for leftovers.

Still missing: a session manager that owns the control group, a resolver for policies that allow the
network, and the credentials broker.

## Order

The per-call sandbox (T09) comes first. The scheduler comes later and starts by tuning the kernel's own
EEVDF: replacements loaded through sched_ext gain a lot on some machines and lose on others, and one
study saw [a 99th percentile go from 3.2 to 5.9 ms](https://github.com/kartikeyblaze/p20-sched-ext-study)
under heavier load. Language models inside the kernel are out of scope.

## Alternatives

A microVM per tool call isolates more and costs more. It is the plan for code nobody has read, once the
cheap path is measured.
