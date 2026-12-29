# What the runs left

The numbers in the scoreboard and in the notes name runs of GitHub Actions. On 2026-12-28 the account that held this
repository was suspended, and the links to those runs stopped working. These are the results that had been downloaded
before, under the number of the run. Nothing was changed; `sha256sum -c SHA256SUMS` compares them with the day they
were put here, not with the day they were made.

| Run | Files | What it measured |
| --- | ---: | --- |
| 52093006877 | 6 | Settings of the kernel, one machine |
| 52148934257 | 5 | Settings of the kernel, one machine |
| 52156656769 | 1 | The log of a run of `ci`: signed boot, isolation, update |
| 52163308488 | 11 | Ours against the others, before the kernel was changed |
| 52202440354 | 24 | Commands on busy CPUs, eight machines |
| 52217643211 | 12 | The same, on the machines with Intel |
| 52224042399 | 18 | The same, in turns |
| 52228751062 | 13 | Gentoo as our base |
| 52237028831 | 20 | The bases, two machines |
| 52281241935 | 18 | Another scheduler, six machines |
| 52282111840 | 11 | Ours against Ubuntu, Debian, Flatcar and Fedora CoreOS: 13 lines of the scoreboard |
| 52282442255 | 1 | The log of a run of `packages`: the same bytes, and days of exposure |
| 52290215635 | 22 | The bases, a whole comparison |
| 52301106826 | 24 | The compiler and the checked calls, eight machines |
| 52307235040 | 20 | Arch and Debian as our base, four machines |
| 52308862881 | 11 | Fedora, Alma, Gentoo and MicroOS |
| 52316523212 | 18 | What each fix for the processor costs |
| 52321134421 | 37 | The checker of kernel hardening on ours and on five others |
| 52328520701 | 11 | CachyOS with and without its scheduler |
| 52329130204 | 18 | The locks of pull request 72, six machines |
| 52330260350 | 18 | Fewer returns: -O3 and one piece, six machines |
| 52335434936 | 13 | The checker on the image with pull requests 70 and 72 |

`machine.txt` names the processor, and `compare.json`, `work.json` and `rounds.json` hold every sample.

**Without a result here:** 51979025318, 52023688329, 52038096435, 52039501246, 52071897321, 52078496015, 52081190183,
52104370589, 52119672529, 52156681293, 52191934557, 52224941467 and 52244385503. For these only the text that names
them is left. The power cuts of 51991547517 and 52081063015 are in [`docs/notes`](../../docs/notes).
