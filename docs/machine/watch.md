# What your machine tells you

```
baluarte status          how it is, and the one thing to do next
baluarte history         what ran, from where, and which addresses it reached
```

Ask as root, with `run0 baluarte status`: anybody else sees less, and "not known" for the rest. `--json` is for
programs, and there `null` is what is not known. `baluarte history` takes the options of `journalctl`, like
`--since=yesterday` or `--follow`.

## Signals

A signal is something that almost never happens by accident. `baluarte status` shows those of the last 24 hours.

| Signal | What happened |
| --- | --- |
| `temporary-program` | root ran a program from `/tmp`, `/var/tmp` or `/dev/shm` |
| `ssh-key-added` | a new key opens this machine |
| `account-added` | there is a new account, or somebody new in the group `wheel` |
| `service-added` | a unit in `/etc/systemd/system` is new, or not as it was |
| `cloud-secrets` | a program that is not of the system asked the cloud for the secrets of the machine, and was refused |
| `many-refusals` | cells refused 500 things or more in a minute |
| `update-came-back` | a new version failed three times, and the one before runs again |
| `update-refused` | an update was not signed by the project |

What you do yourself also shows: add a key, and the signal says so. One that you cannot explain is the one that counts.
The machine looks at accounts, keys and units every 5 seconds. What comes and goes faster than that is not seen.

They are entries of the journal, so other programs can read them:
`journalctl --namespace=watch MESSAGE_ID=ID --output=json`, with the field `BALUARTE_SIGNAL`.

## The record

It names each program that did not come with the system: its hash, the user, and the service, session, box or cell that
ran it. It also names each address that a program reached over TCP. The same thing is written once an hour. What a
program was told on its command line is never written, because passwords pass there.

It does not see:

- scripts that you hand to an interpreter, like `python file.py`, and programs that a box or a container has in its own
  `/usr`;
- UDP, which is also names and HTTP/3;
- the user and the hash of a program that ended within a few milliseconds. Such a program of root in `/tmp` gives no
  signal;
- anything after root has decided to hide it. This is a record and not a wall: send it to another machine if that
  matters to you.

After 2000 lines in an hour, a user is silent until the next hour, and the record says so. Signals still come.

## Logs

The journal takes at most 1 GiB and three months, and a service gets about 8000 lines in 10 minutes. A service that
needs more sets `LogRateLimitBurst=`. The record has 256 MiB of its own, where only root writes. When the disk is full,
the oldest logs go first.

To notice later whether somebody changed old entries, run `run0 journalctl --setup-keys` and keep the key that it shows
on another machine. `journalctl --verify` asks for it. That is for the main journal, and the record has no such key yet.

## Firewall

Nothing comes in but SSH while it is on, answers, pings and what a network needs. Everything goes out. To open a port:

```
echo 443/tcp | run0 tee --append /etc/baluarte/open-ports
run0 systemctl reload firewall
```

A line is a port or a range, `60000-61000/udp`. A line that is neither is left out, and `reload` says so. For a program
in a box, `baluarte box publish` is enough, and nothing goes here.

Rules of your own go in another table of `nftables`, which this one does not touch. A port has to be open in every
table, so yours can close more and cannot open what is closed here.

At a cloud, one address gives the keys of the machine to whoever asks. Only root may ask here, and not boxes, cells or
users. Names and the time come from the same address at some clouds, and stay open.

## Disks

`status` asks each NVMe and SATA disk how it is, but not those behind USB. When one says that it is failing, that is the
first thing you read: copy what matters to another disk that day. "Worn" is how much of what its maker promised was
written, and only NVMe says it. Many disks go on past 100%, and some fail without a word, so a copy elsewhere is still
yours to keep. A disk that sleeps is not woken up.

## Processor

`status` names the flaws of your processor that nothing covers. "No microcode" means that the kernel brings no fix for
this processor, so the firmware of the board is what to update. In a virtual machine only the owner of the host can do
that.

## How others do it

[NixOS](https://github.com/NixOS/nixpkgs/blob/master/nixos/modules/services/networking/firewall.nix) also starts with
the firewall on and opens the port of SSH together with SSH.
[Talos](https://docs.siderolabs.com/talos/v1.11/networking/ingress-firewall) has one that accepts everything until it is
told otherwise.
[Amazon](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/instance-metadata-limiting-access.html) shows the same rule
for its address, by user, and leaves it to each person. systemd can close the address with a route
([`systemd.imds.network=locked`](https://github.com/systemd/systemd/blob/v263/man/systemd-imdsd%40.service.xml)), but
only at clouds that it recognises. The rule here does not ask which cloud it is.
