# A second source for known flaws (2026-12-30)

`bench/exposure.py` asked only Debian's tracker, and answered 0 days for the image of 785f9f1. That image has
CVE-2026-35100 in libssh2, which Debian's tracker does not have. Its authors fixed it on 2026-03-06, and Arch put the
fix in a package on 2026-12-30.

We asked other sources about the 92 packages of that image, on 2026-12-30:

| Source | Has it | What else it names that Debian does not | Key and limits |
| --- | --- | --- | --- |
| Arch's recipes, by what changed after our package | yes | nothing | none; 81 requests, of 600 in ten minutes |
| Arch's security tracker | no | nothing; 8 open groups are about older versions | none; one file |
| OSV, by repository and version | no | see below | none; 26 of 81 recipes name no git repository |
| NVD, by name and version | no | 24 from 2026, 23 of them about other programs | none; 5 requests in 30 seconds |
| GitHub's advisories | no | cannot say: those of C programs name no package | none; 60 requests an hour |
| Alpine's database | no | nothing | none; 38 of 81 recipes have no entry |

OSV names CVE-2026-154165 in expat 2.11.0, which has no fix yet, and five crashes that a fuzzer found in libssh2, which
we did not look at. It also names ten flaws of libssh2 that Arch patched, because it only knows the authors' versions.
NVD named 683 flaws. The version we asked about did not filter them: many are over ten years old. The one of 2026 that
is not about another program is about systemd 259, and we did not look whether 263 has it.

The number is not published: cve.org, Red Hat and SUSE do not have it either. The only place we found it is Arch's own
recipe, so that is the source.

It is a narrow one. In 2026 the messages of these recipes named 16 flaws, in three packages, and Debian knows the other
15. It does not see a flaw that Arch fixes without its number, or has not fixed.

What counts as a day of exposure is written at the top of `bench/exposure.py`. Nothing that counted before stopped
counting. For CVE-2026-35100 the wait starts on 2026-12-30, when Arch had the fix, and not in March, when it entered the
authors' repository without a release. For Debian's fixes it is the same: the day of the archive, not of the authors.

Today the answer is 0 days still, but with one flaw behind a fix. It grows by one a day until the image has the package.
The image from Debian is not asked about at Arch, so its number still has one source.
