# Wi-Fi

```
run0 baluarte wifi                      # the networks in reach
run0 baluarte wifi join "Our house"     # asks for the password, and joins now and at every start
run0 baluarte wifi forget "Our house"   # leaves it, and forgets the password
```

`*` in the list is where the machine is, and `+` what it joins by itself. A cable, if there is one, goes first, and the
radio takes over when somebody pulls it.

**Nobody has tried this with a real card yet.** The test runs against radios that exist only in the kernel. Which cards
have a driver is in [hardware.md](hardware.md). Tell us what happens with yours: `run0 journalctl -b -k -g wlan`.

## Install without a cable

Start from the stick, join the network there, and then run `baluarte install`: the installed system
knows the network too.

## Which networks

| The network has | What happens |
| --- | --- |
| WPA3, alone or together with WPA2 | joins, only ever with WPA3 |
| WPA2 with a password | joins |
| no password | joins if you add `--open`. Everybody near you can read what no program encrypts |
| no password, but encryption (OWE, "Enhanced Open") | the same `--open`: nobody else can read along, but nobody knows whose it is |
| WEP, or the first WPA | refused. Anybody can open these |
| a name and a password for each person (WPA Enterprise, eduroam) | not possible yet |

A network that does not say its name joins like the others: write the name as its owner told you.

If a network that you joined with WPA3 comes back with WPA2, or without a lock, the machine stays out, and `join` says
so. It may be somebody else with the same name, who wants to hear the password. If its owner did change it,
`forget` it first.

## Where you are

Each country allows other channels and other power. The machine takes the country of its time zone, and without one keeps
to what all countries allow. That can hide a network on a channel above 11, or on 5 or 6 GHz. To say it:

```
run0 baluarte wifi country BR
```

## What others see of this machine

While it looks for networks, its address changes each time. Each network gets an address of its own, always the same one
there. So a router can keep a rule for this machine, and two networks do not find out from it that they see the same
one. `cat /sys/class/net/wlan0/address` shows it, once the machine is in the network.

A network that hides its name is the exception: the machine then has to call for it wherever it is, and everybody near
hears the name. Hiding a name protects nothing.

Others in the same network share one key with it, the one for what goes to all. What one of them sends to this machine
alone under that key is dropped, so an access point that keeps its guests apart does so here too.

## When it does not work

| It says | Look at |
| --- | --- |
| no card for Wi-Fi | `run0 dmesg \| grep -i -e firmware -e wlan`: a card without a driver here says nothing at all |
| a switch or a key turned the radio off | the key with the antenna on a laptop. A key that only sends a message, `join` undoes by itself |
| is the password right? | capitals count. Some networks also only let in devices that their owner has written down |
| nobody there gives it an address | the network works, and its router does not answer: `networkctl status wlan0` |

`run0 journalctl -u 'baluarte-wifi@*'` has the whole story.

## How it is made

`wpa_supplicant` speaks to the network, as on most Linux systems, and systemd-networkd asks for the address, as with a
cable. The usual thing on top is NetworkManager, and most of what it does is there already. `iwd` is smaller than
`wpa_supplicant`, but has the kernel do its cryptography, by a way that we keep closed for every program.

- `wpa_supplicant` reads what strangers send through the air. Here it runs as a user of its own, who can change the
  network of the machine and nothing else: it sees no files of yours, no other processes, and starts no programs. On
  most systems it is root.
- The passwords are in `/var/lib/baluarte/wifi`, for root only. They are on the encrypted disk, if yours is.
- The drivers are in the kernel and look for the small program that each card needs before the disk is open. They find
  nothing, and `lib/baluarte/radio` starts such a card once more when the disk is there.
- Of these files the image keeps only those that a driver here can ask for. The build takes their names from the
  kernel.
- The kernel holds the table of channels for each country, and the build knows its sum.

`image/test_radio.py` is the test. It joins and leaves networks of each kind, with a wrong password, after a restart,
and beside one that only has the same name.

## What does not work yet

- WPA Enterprise, and pages of hotels that want a click first: nothing here opens a page by itself.
- To be an access point for others.
- Bluetooth.
