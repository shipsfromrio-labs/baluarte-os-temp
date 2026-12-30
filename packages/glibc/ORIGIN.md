# Where this comes from

This is Arch's own recipe for `2.44+r95+ga19add984c22-1`, from
[its repository](https://gitlab.archlinux.org/archlinux/packaging/packages/glibc), commit
`2110e5d0435a8cbaacdedcd59f4fc832fbdfbaaf`, without the files that only Arch's own tools read. Its licences are in
`REUSE.toml` and `LICENSES/`. Four values in `PKGBUILD` differ, and nothing else: `pkgver`, `_commit`, `pkgrel` and
the checksum of the source.

The commit is `cea36da5af2b359541efc2401dc256b8458af2ef`, of 2026-12-18, on the authors' branch for 2.44. It is 13
after Arch's:

| Commit | What it does |
| --- | --- |
| `437d009` | `sem_open` gives the caller's cancellation state back |
| `72f64a8` | CVE-2026-146838: `MB_CUR_MAX` of the character sets CP1255 and CP1258 |
| `dbfe61f`, `d873791` | CVE-2026-136270: programs that gain rights ignore `OUTPUT_CHARSET`; its test |
| `9bbe41b`, `30ff431` | only tests |
| `7a7432b` | CVE-2026-145112: a double free in `re_copy_regs` |
| `31160cc`, `b29d2e0` | `pow` and `powf` for ARM, which we do not build |
| `833a517` | `regexec` returns the right error when memory ends |
| `7635c22`, `130a7a7` | CVE-2026-148716: long answers with `RES_NOAAAA`; a leak and an assertion there |
| `cea36da` | CVE-2026-146837: `catopen` refuses a `LANG` that names a path |

The release `0.1` sorts after Arch's r95 and before any package that Arch makes of this commit or a later one.
Then `packages/build.sh` stops, and this folder goes. It also stops when Arch has any other package than the one named
in `base`, because Arch can patch a fix into r95: then somebody has to look.

## What ran, on 2026-12-30

`packages/build.sh` does not run the authors' tests. By hand, the tests of the four folders with the code of the fixes
ran on this commit and then on Arch's, in the same container, as root:

| Folder | Ours | r95 |
| --- | --- | --- |
| `catgets` | 12 passed | 11 passed |
| `intl` | 18 passed | 17 passed |
| `resolv` | 59 passed, 4 failed | 58 passed, 4 failed |
| `posix`, with `regex` | 186 passed, 4 failed | 184 passed, 4 failed |

The five more that pass are the tests that came with the fixes. The eight that fail are the same on both, with the
same message, so they do not come from these commits:

- `bug-ga2`, `tst-vfork3`, `tst-wordexp-tilde`, `tst-getaddrinfo-eai-again`, `tst-leaks2` and `tst-resolv-no-search`
  did not start: they mount a system of their own, and the container did not let them. They say nothing either way.
- `tst-spawn-cgroup` does not find the control groups that it expects in a container.
- `tst-resolv-ai_idn-latin1` fails with the converters of the build folder, and passes with those of the package.

`nptl/tst-sem20` passed too. A locale of CP1255 made with this package says that its longest character has 3 bytes, and
one of CP1258 says 2. Without the two lines of the fix both say 1. The rest of the authors' tests did not run.

With 3 CPUs of a busy machine the package took 45 minutes, with the source already fetched: 1 to prepare, 14 for
the 64-bit half, 15 for the 32-bit half and the locales, and 15 to pack. The image uses only the 64-bit half. Its
system partition went from 84,307,968 to 84,299,776 bytes, and only files of glibc differ. What this does to
speed was not measured.
