# 0005: Assume a patient, well-funded attacker

Status: proposed.

## Context

The attacks that matter to a development machine in recent years did not start with a kernel bug. They
started with a fake job test, a poisoned package, a stolen session token or a build that was changed on
the way out. Since 2025 the coding agent itself is used to look for secrets.

## Decision

1. **Every control starts on.** Turning one off needs its measured cost, a reason, an end date and the
   owner's approval, recorded in `kernel/security.config` or beside it.
2. The kernel accepts only signed modules, runs in lockdown, and refuses eBPF from unprivileged users.
3. Mandatory access control is a short list of properties, not a full SELinux policy: a session cannot
   read credentials, load kernel code, change the system or see another session. Landlock, IPE and BPF LSM
   provide them, and each property has a test that tries to break it.
4. Package versions wait some days before we take them, except security fixes.
5. Two builders must agree before a release is signed, and the signing key never enters CI.
6. The project's own engine follows the same rules: see RULES.md. A public repository written by agents is
   a target from its first day.

## Controls turned off

| Control | Cost measured | Why the loss is acceptable | Until |
| --- | --- | --- | --- |
| Clear memory when it is freed (`INIT_ON_FREE`) | 21 of the 28 seconds of CPU of a boot with 1 GiB, in a virtual machine inside another; and every machine takes all its memory from the host at once | memory is still cleared before each use (`INIT_ON_ALLOC`), so old contents are not handed out | the owner's review |

## Alternatives

- SELinux with a complete policy: more precise and proven, and a policy for a system without fixed
  applications is a project of its own. It stays as the reference we compare against.
- A hardened kernel fork: the useful options are upstream, and a fork delays fixes.
