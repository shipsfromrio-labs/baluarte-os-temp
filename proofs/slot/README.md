# Which system starts after an interrupted update

**This is a model that checks the design. It is not a program that the image uses.** In the image systemd-boot
chooses the entry and systemd-sysupdate writes the slots. The model says in 14 steps what they do to the disk, and
the proof is about those steps. A mistake in systemd, or a step that the model gets wrong, is not caught here.

It is written in [Guizo](https://github.com/cfigueiroa/guizo) and checked by its compiler 0.1.0-alpha.6, an
**alpha release** that no person has audited. [`slot/`](../../slot) is the same model in Rust, without a proof.

## The theorem

Take a disk with one version that has proved itself, whole, in one slot, and anything in the other slot that an
update may have left there. Let any steps of updates follow, in any order and as many as you like: deleting an old
entry, writing the slot, writing the kernel image, giving it its name, counting an attempt, keeping the new version,
repairing. Let the power go between any two of them, or in the middle of a rename. Then the entry that the boot
loader puts first is a whole kernel image, and both partitions of its slot are complete. A step whose time has not
come, such as naming the kernel image before the slot is complete, changes nothing.

In the files this is `always_starts` in [`proofs/Safety.antt`](proofs/Safety.antt), and `an_intact_slot` in the
contract of `starts_after` in [`src/main.rt`](src/main.rt). "Anything that an update may have left" is `safe` in
[`specs/Lib.antt`](specs/Lib.antt). A disk as the image is made is safe, which is the contract of `fresh`.

It does not say that the new version works, only that it is complete. Nor does it say which of the two starts.

## Where the steps come from

The choice is that of systemd 263, the version in the image, read at commit `43cffb16c8aa`:

| What the model says | Where systemd does it |
| --- | --- |
| An entry with no attempt left comes last. Among the others the newest version comes first | `boot_entry_compare`, `src/boot/boot.c` |
| In that order, the first entry with an attempt left that matches `preferred` in `loader.conf` starts | `config_select_default_entry`, the same file |
| A name that begins with a dot is no entry | `config_load_type2_entries`, the same file |
| A name without `+` has no counter | `boot_entry_parse_tries`, the same file |
| An attempt is counted by a rename, before the kernel starts | `boot_entry_bump_counters`, the same file |
| The old entry goes, and only then is the slot written | `context_vacuum` and `context_acquire`, `src/sysupdate/sysupdate.c` |
| The kernel image gets its name last | `context_install`, the same file, in the order of `sysupdate.d` |

Three states come from [the power cuts](../../docs/notes/2026-12-26-prototype.md#updates-and-power-cuts) and from
`repair-entries`, not from reading: the kernel image under `.sysupdate.pending.*`, an empty file under the final
name, and the contents under a short name such as `BALUAR~2.EFI`.

## What the proof assumes

No axiom is added. What has to be trusted is this:

- **The tools.** Guizo's compiler, its proof checker and its library. Its own pages list false statements that the
  checker is known to accept.
- **What is proved is the compiler's intermediate code**, for `starts_after` and what it calls. That this code says
  what the source says is trusted, and so is the step to the executable. `main`, which reads the cases and prints
  the answers, has no contract. The comparison with the Rust twin runs through all three.
- **The model.** That these steps are what systemd, the firmware and FAT do. Only a reader compared them.
- **The order on the disk.** Each step is there in full before the next one begins. systemd-sysupdate calls `sync`
  between deleting, writing and naming. A disk that loses what it said it had flushed is outside the model.
- **The kept slot.** Nothing writes to the slot of the version that proved itself, nor to its entry.
- **Updates start from a kept version.** See the second point below.
- **Whole means whole.** The model has one bit for each partition and three states for a file. dm-verity and the
  signature, which find a changed block, are not in it.
- **Versions are numbers**, and all entries have the same `ID`. systemd compares versions as text.
- **Nobody chooses by hand.** No default entry, no one-time entry and no key pressed in the menu.

Also left out: a broken partition table or FAT, `fsck` emptying one of two names, the firmware, the state partition,
and that a kernel which hangs before systemd needs the host.

## What the model showed

Both points were read in the sources and in the model, and then tried in a virtual machine.

- **A cut during the rename ended the trial before it began.** Under the short name the kernel image has no counter.
  The boot loader started the new version without counting, `trial.timer` did not run, and `repair-entries` then
  gave it the name of a version that proved itself. It was complete, so the theorem held. If it did not work, the
  machine did not go back by itself. Now `preferred baluarte_*` in `loader.conf` makes the boot loader pass over such a
  name, and `repair-entries` deletes the file. The model has this rule since then, and the test
  `a_version_that_lost_its_counter_does_not_start` of the Rust twin shows it.
  The cause is that a rename on FAT is not atomic. The image mounts the partition with `dirsync`, which puts the
  writes of Linux in order. The boot loader's own rename, at each attempt, goes through the firmware instead.
- **An update during a trial would write over the version that works.** `ProtectVersion=%A` protects what is
  running, which is then the new version. The model has no such step, so the theorem says nothing about it.
  [In a virtual machine](https://github.com/cfigueiroa/baluarte-os/actions/runs/52224941467) the entry of the version
  that worked was gone afterwards, and the update reported success. So `update.service` has to wait for the end of a
  trial, and nothing here proves that it does.

## Checking it

`proofs/slot/check.sh` needs `guizo` and `cargo`. It proves the model, gives it and the Rust twin the same random
cases with [`compare.py`](compare.py), and then puts in four mistakes. The proof must refuse three, and the
comparison must find the fourth. [`proofs.yml`](../../.github/workflows/proofs.yml) runs it for every pull request
that changes the model, its twin, or the files of the image that the model is about.

[Run 52224309991](https://github.com/cfigueiroa/baluarte-os/actions/runs/52224309991) of 2026-12-28 proved the model.
Both programs printed the same 471,679 lines for 20,000 cases. Half of the cases began with a disk as the image is
made, and none of those ever started a broken slot. These were refused:

| Mistake | Who refused it |
| --- | --- |
| The kernel image is written when only one of the two partitions is complete | The theorem, at the step `Full` |
| The boot loader does not put entries without attempts last | The theorem, at the choice |
| The program does not count an attempt, and its description does | The contract of `step` |
| The Rust twin does not count an attempt | The comparison, in its fifth case |
