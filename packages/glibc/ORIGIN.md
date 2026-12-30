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
| `dbfe61f`, `d873791` | CVE-2026-136270: programs with more rights than their caller ignore `OUTPUT_CHARSET`; its test |
| `9bbe41b`, `30ff431` | only tests |
| `7a7432b` | CVE-2026-145112: a double free in `re_copy_regs` |
| `31160cc`, `b29d2e0` | `pow` and `powf` for ARM, which we do not build |
| `833a517` | `regexec` returns the right error when memory ends |
| `7635c22`, `130a7a7` | CVE-2026-148716: long answers with `RES_NOAAAA`; a leak and an assertion there |
| `cea36da` | CVE-2026-146837: `catopen` refuses a `LANG` that names a path |

The release `0.1` sorts after Arch's r95 and before any package that Arch makes of this commit or a later one.
Then `packages/build.sh` stops, and this folder goes. It does not notice a fix that Arch would patch into r95.
