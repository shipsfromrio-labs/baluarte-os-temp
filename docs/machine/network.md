# Networks

A machine asks for an address on every network card, over IPv4 and IPv6, and has a [firewall](watch.md) that lets in
SSH and nothing else until you open a port. This page is for everything beyond that.

## A private network (VPN)

Whoever runs a network with [WireGuard](https://www.wireguard.com), a company, a provider or you on another machine,
gives you a file. This joins it, now and at every start:

```
run0 baluarte vpn add office office.conf
run0 baluarte vpn list                  # office: 10.99.0.2/24, heard 12 s ago
run0 baluarte vpn remove office         # leaves it, and forgets its key
```

If the file says that everything goes through the network (`AllowedIPs = 0.0.0.0/0, ::/0`), everything does, also what
your boxes send. Only the network on your own cable stays as it was. Without the other side nothing gets out then, and
nothing goes around it either.

The file can also ask to run commands as root, with `PostUp` and the like. That never happens here: such a file is
refused, and the message names the line. What is in most of them, rules for a firewall or for names, this system does by
itself. The key ends up in a file that only root and systemd-networkd read. Delete the one that you were given.

To write the files of both sides yourself, `baluarte vpn key` makes a pair of keys. The side that waits for others needs
`ListenPort = 51820`, and the line `51820/udp` in `/etc/baluarte/open-ports`, followed by
`run0 systemctl reload firewall`. Other machines in the private network meet the same firewall as everybody else.

## A fixed address

systemd-networkd reads files in `/etc/systemd/network`. The one with the lowest number that fits a card counts, and ours
is number 89. `ip link` names the cards. This is `/etc/systemd/network/50-cable.network`:

```ini
[Match]
Name=enp3s0

[Network]
Address=192.168.1.10/24
Gateway=192.168.1.1
DNS=192.168.1.1
```

`run0 networkctl reload` makes it count, and `networkctl status enp3s0` shows what became of it. Whoever does this over
SSH should have another way in, in case of a typing error.

Two networks on one cable (VLAN) take one more file, `50-guests.netdev`, and the line `VLAN=guests` under `[Network]` in
the file above. Then `guests` is a card like the others, with a `.network` file of its own:

```ini
[NetDev]
Name=guests
Kind=vlan

[VLAN]
Id=20
```

## Why it is like this

- The usual tool, `wg-quick`, is a script that runs what the file says, as root. We leave it out. NetworkManager reads
  such files too, and is as large as everything here that has to do with networks. systemd-networkd is there already and
  knows WireGuard. `vpn` only translates, and refuses what it does not know instead of leaving it out in silence.
- WireGuard is in the kernel, and has about 4,000 lines. OpenVPN and IPsec are far larger. For a network that only
  speaks those, put their program in a [box](programs.md); it then serves that box alone.
- Tailscale and others that build on WireGuard bring their own program, which wants to change the network of the
  machine. A box does not allow it. Their mode without a network card (`tailscaled --tun=userspace-networking`)
  does not need it.

## What does not work yet

- Wi-Fi: [hardware.md](hardware.md).
- Bonds of several cards, and a bridge that a virtual machine or a box shares with your cable.
