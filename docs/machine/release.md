# Updates

| Command, as root | What it does |
| --- | --- |
| `baluarte update --check` | says whether there is a newer version |
| `baluarte update` | downloads it, checks it and writes it beside the one that runs |
| `baluarte rollback` | goes back to the other version, and once more forward again |

Nothing changes until you restart. The new version then has three attempts to come up without a failed service, and if
it does not, the machine returns to the old one by itself. Your files and settings are apart from the system, and
neither command touches them: a program that changed its files under the new version finds them changed under the old.

Once a day the machine looks by itself. It downloads a new version, checks it, and says so when somebody logs in.
Installing it and restarting are up to you.

## Settings

Write these lines into `/etc/baluarte/update.conf` to change them:

- `AUTOMATIC=yes` also installs what the daily look finds, and restarts the machine five minutes later.
- `ADDRESS=` and `CHANNEL=` name another server. What comes from there still has to be signed by our key.
- `https_proxy=` is the proxy of your network.

`systemctl disable --now baluarte-update.timer` ends the daily look.

## What the machine believes

It believes a list of files with an Ed25519 signature by a key in `/usr/lib/baluarte/release.pub`, and nothing about the
server or the connection. The list says for which product it is, which version, and when it ends. The machine refuses

- a list or a file that was changed, or signed by somebody else;
- the files of another edition of this system;
- a version that is not newer than the one that runs, and a list older than one it has seen;
- a list that has ended. Whoever stands between you and us can hide a new version, but only until then: three months at
  most. After that, the machine says at every login that it may lack updates.

What downloads and reads all this is not root, sees nothing else of the machine, and writes to one folder. A second
process without a network checks everything again before root touches a file. A download that breaks goes on later from
where it was.

## Why it is made this way

| System | How it does this |
| --- | --- |
| Fedora CoreOS | rpm-ostree checks signatures of GPG; Zincati decides when to restart |
| Flatcar, ChromeOS | update_engine checks a signed payload and writes the other slot; ChromeOS keeps the lowest version it accepts in the TPM |
| Bottlerocket | metadata of [TUF](https://theupdateframework.io/docs/security/), which ends, so that nobody can freeze a machine |
| systemd-sysupdate | checks `SHA256SUMS.gpg` with gpg, or a manifest with a certificate; a file called `BEST-BEFORE-<date>` ends a list |

We took the end date from TUF, the two slots from Flatcar and ChromeOS, and let systemd-sysupdate write the slot. We
check the signature with `ssh-keygen` and not with gpg: it is a small program that is here for logins anyway, it is
already on Linux, macOS and Windows for people who check by hand, and it takes keys that live in hardware.

## Limits of the alpha

- The version is compared with the one that runs. Nothing in the TPM remembers it, so whoever can write to the disk can
  put an old version there.
- `ssh-keygen` checks one signature. It does not ask for two people.
- An update brings whole partitions, some hundreds of megabytes, and not only what changed.
- Two files make the list. In the seconds in which we replace them, a machine may see one old and one new. It refuses
  them, and the next look works.
- There is one way back, to the version before.

## Make a release

`EDITION=machine image/build.sh` builds it, `bench/same.py` compares it with the build of a second machine, and
`image/release.sh image/out-machine <key>` prepares and signs the files, and says where each one goes. It publishes
nothing. Every three months at the latest, the same command on the finished release signs the list with new dates.
