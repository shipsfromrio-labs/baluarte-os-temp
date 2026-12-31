# Getting in

A new machine has no user and no password from the factory. Nobody reaches it over the network until somebody answers
who gets it. There are three ways to answer, and the first one that gives a user counts.

## At the console

On a machine without a user, the screen and the serial line ask for the keyboard, a user name, a password and an SSH
key. For the keyboard a part of its name is enough to see those that there are, and it counts from the next question
on. The key is one line, like `ssh-ed25519 AAAA...`. Leave it empty, and SSH stays off. Whoever sits at the console of a
machine without a user gets it, so do not leave one standing around.

Another keyboard later: put `KEYMAP=de` into `/etc/vconsole.conf`, and `run0 systemctl restart systemd-vconsole-setup`.

`baluarte install` asks before it writes the disk, and then the new system asks nothing.

## From the host of a virtual machine

systemd reads credentials from the firmware. These names count, each with one text:

| Name | What it is |
| --- | --- |
| `baluarte.user` | name of the first user; `baluarte` when there is a key or a password and no name |
| `baluarte.password-hash` | password as in `/etc/shadow`: `openssl passwd -6` makes one |
| `baluarte.ssh-keys` | public keys, one on each line, without options |
| `baluarte.hostname` | name of the machine |
| `baluarte.keymap` | keyboard, like `br-abnt2` |
| `baluarte.timezone` | time zone, like `America/Sao_Paulo` |

With QEMU: `-smbios type=11,value=io.systemd.credential:baluarte.user=ana`, and so on.

An answer that makes no sense is left out, and `journalctl -u setup` says which and why.

## In a cloud

The system takes the key and the name that you give the cloud, through `systemd-imds`. For the other answers, put this
into the user data:

```json
{"systemd.credentials": [
  {"name": "baluarte.user", "text": "ana"},
  {"name": "baluarte.password-hash", "text": "$6$..."}
]}
```

User data is never run as a program. Scripts and files for cloud-init do nothing here.

| Cloud | Key you chose there | Name | User data |
| --- | --- | --- | --- |
| Amazon, Azure, OpenStack, Oracle, Alibaba, Tencent, Hetzner, Vultr | yes, the first one | yes | yes |
| Google | no: use `baluarte.ssh-keys` | yes | in the attribute `systemd-userdata` |
| Scaleway | no: use `baluarte.ssh-keys` | no | yes |

This table is what systemd 263 knows. Our tests play one cloud, OpenStack; none of the real ones has been tried yet.

**Without a password you can log in and cannot become administrator.** A cloud gives only a key, so give the hash of a
password too. Whatever is in the user data, a person with access to your account at the cloud can read.

## SSH

Only a key opens it, and never as root. To add one later, append it to `~/.ssh/authorized_keys`. If it is the first key
of the machine, also start the service: `run0 systemctl start sshd`. The machine has one key of its own, of the kind
ed25519, which stays the same after updates. To change a setting, write it to `/etc/ssh/sshd_config.d/00-mine.conf`.

An address that fails several times is turned away for a while.

## Becoming administrator

`run0` starts a command, or without one a shell, as root. It asks for your password every time. There is no sudo, and
no program here becomes root by itself (set-user-id), so `su` and a plain `passwd` do not work. To change your
password: `run0 passwd ana`. After three wrong passwords in a row the account waits for ten minutes.

## Why it is like this

- systemd has the parts: credentials, `systemd-imds` and `run0`. Ours is one small program, `setup`, which checks the
  answers, applies them and asks at the console. Fedora CoreOS and Flatcar do more with Ignition, in an initrd, which
  this system does not have. Ubuntu runs cloud-init, which also runs scripts. NixOS and GNOME OS have an installer or
  an assistant. Talos and Bottlerocket have no login at all, and that is what our guest edition does.
- Fedora CoreOS and Ubuntu let the first user of a cloud become root without a password. Here agents work under that
  user, and one of them would be root as well.
- `run0` needs polkit, and polkit needs glib and a small interpreter of JavaScript. A program like doas is far smaller,
  and needs the set-user-id bit that this system has nowhere. The worst flaw of polkit was in its own such program,
  `pkexec`, which is not here.
- sshd runs as one service and only when somebody has a key. OpenSSH cannot take a socket from systemd without a patch,
  and starting it for each connection turns off its own defence against many connections at once.
