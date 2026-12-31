"""Joins networks of Wi-Fi that a second radio in the same machine makes.

Usage: test_radio.py <image>

Both radios are only in the kernel, mac80211_hwsim, so this wants an image of its own: EDITION=machine EXTRA=radio
image/build.sh. The second one goes to a network namespace, where it is an access point in front of the network card.
What it cannot show is a real card, its driver and its program.
"""

import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

from machine import Machine

WRONG = []
PASSWORD = "three words apart"
WPA3 = f'key_mgmt=SAE\nieee80211w=2\nsae_password="{PASSWORD}"'
WPA2 = f'key_mgmt=WPA-PSK\npsk="{PASSWORD}"'
OPEN = "key_mgmt=NONE"
# The other side of the air. The cable goes there too, so that whoever has an address has it from the radio.
TOWER = """set -e
card=$(cd /sys/class/net && ls -d en*)
systemctl stop baluarte-wifi@wlan1
ip netns add ap
iw phy "$(cat /sys/class/net/wlan1/phy80211/name)" set netns name ap
ip link set "$card" netns ap
ip -n ap link add br0 type bridge
ip -n ap link set "$card" master br0 up
ip -n ap link set br0 up"""


def expect(what, right, detail=""):
    print(f"  {'ok   ' if right else 'WRONG'} {what}" + ("" if right else f": {detail}"), flush=True)
    if not right:
        WRONG.append(what)


def network(machine, lock, name="house", more=""):
    """The access point is this network from now on, and no other. A radio in a bridge cannot change what it is."""
    rsn = "" if lock == OPEN else "proto=RSN\npairwise=CCMP\n"
    text = f"sae_pwe=2\nnetwork={{\nssid={name.encode().hex()}\nmode=2\nfrequency=2412\n{rsn}{lock}\n{more}\n}}\n"
    machine.run("ip -n ap link set wlan1 nomaster; systemctl stop ap")
    machine.check(f"printf %s {shlex.quote(text)} > /run/ap.conf; systemd-run --quiet --collect --unit=ap "
                  "--property=NetworkNamespacePath=/run/netns/ap wpa_supplicant -i wlan1 -D nl80211 -c /run/ap.conf; "
                  "for i in $(seq 100); do ip netns exec ap iw dev wlan1 info | grep ssid && break; sleep 0.1; done; "
                  "ip -n ap link set wlan1 master br0")  # fmt: skip


def join(machine, words, password=PASSWORD):
    return machine.run(f"printf '%s\\n' {shlex.quote(password)} | baluarte wifi join {words}", 200)


def address(machine, wait=60):
    """The one that this machine has over the air, for which it waits."""
    return machine.run(f"for i in $(seq {wait}); do ip -4 -o address show wlan0 | grep -o '10[.]0[.]2[.][0-9]*' | "
                       "head -n 1 | grep . && exit; sleep 1; done; echo none", wait + 30)[1]  # fmt: skip


def is_out(machine, seconds=15):
    """Whether this machine stays out of every network for a while."""
    return "Not connected" in machine.check(f"sleep {seconds}; iw dev wlan0 link")


def tries(machine):
    if (state := machine.ready()) != "running":
        look = "systemctl --failed --no-legend; ls -ld /var /var/run; journalctl -b -p warning --no-pager | tail -n 60"
        state += "\n" + machine.run(look)[1]
    expect("the machine starts", state == "running", state)
    # The radios are there before the state is. What they want must wait for that, and still come.
    asked = "grep '^where=' /run/*/state; systemctl is-active systemd-rfkill.socket baluarte-wifi@wlan1"
    left = machine.check(asked)
    expect("the state is there, and the radios have their services", left == "where=disk\nactive\nactive", left)
    machine.check(TOWER)
    network(machine, WPA3)
    listed = machine.check("baluarte wifi")
    expect("the list has the network and its lock", "house  (WPA3)" in listed, listed)
    who = machine.check("grep -E '^(Uid|CapEff)' /proc/$(systemctl show -P MainPID baluarte-wifi@wlan0)/status")
    expect("what listens to the air is not root", "Uid:\t0" not in who and who.endswith("0003000"), who)

    code, output = join(machine, "house", "three words wrong")
    expect("a wrong password is said", code == 1 and "Is the password right" in output, output)
    left = machine.check("cat /var/lib/baluarte/wifi/networks; ls /var/lib/baluarte/wifi/known")
    expect("and nothing of it stays", not left, left)
    code, output = join(machine, "elsewhere")
    expect("so is a network that is not there", code == 1 and "in reach" in output, output)

    code, output = join(machine, "house")
    expect("it joins with WPA3", code == 0 and "whenever" in output, output)
    expect("and has an address over the air", (found := address(machine)).startswith("10.0.2."), found)
    station = machine.check("iw dev wlan0 station dump")
    expect("nobody can throw it out with a false message", re.search(r"MFP:\s+yes", station), station)
    drops = machine.check("cat /proc/sys/net/ipv[46]/conf/wlan0/drop_unicast_in_l2_multicast")
    expect("no other client reaches it with a frame for all", drops == "1\n1", drops)
    listed = machine.check("baluarte wifi")
    expect("the list says where it is", listed.startswith("*"), listed)
    mine = machine.check("cat /sys/class/net/wlan0/address")
    code, output = machine.run("setpriv --reuid=1000 --clear-groups cat /var/lib/baluarte/wifi/networks")
    expect("nobody else reads the password", code != 0, output)
    hidden = PASSWORD.encode().hex()
    said = machine.check(f"journalctl | grep -c -e {shlex.quote(PASSWORD)} -e {hidden}; true")
    expect("nor does the journal have it", said == "0", said)

    machine.check("baluarte wifi country BR")
    machine.run("systemctl --no-block reboot")
    expect("it starts again", (state := machine.ready()) == "running", state)
    machine.check(TOWER)
    network(machine, WPA3)
    expect("and is in the network by itself", (found := address(machine)).startswith("10.0.2."), found)
    now = machine.check("cat /sys/class/net/wlan0/address")
    expect("as the one it was there before", now == mine, f"{mine} {now}")
    country = machine.check("baluarte wifi country")
    expect("it knows its country", country == "BR", country)

    network(machine, WPA2)
    expect("the same name with a weaker lock gets nothing", is_out(machine), machine.run("iw dev wlan0 link")[1])
    code, output = join(machine, "house")
    expect("not even when somebody asks for it", code == 1 and "better lock" in output, output)
    network(machine, OPEN)
    expect("nor does one without a lock", is_out(machine), machine.run("iw dev wlan0 link")[1])
    machine.check("baluarte wifi forget house")
    listed = machine.check("baluarte wifi; cat /var/lib/baluarte/wifi/networks")
    expect("forgotten, it is one like the others", "+" not in listed.split("\n* is")[0] and "sae" not in listed, listed)

    code, output = machine.run("baluarte wifi join house")
    expect("an open one needs a word more", code == 1 and "--open" in output, output)
    code, output = machine.run("baluarte wifi join house --open", 200)
    expect("with it this works", code == 0 and address(machine).startswith("10.0.2."), output)
    other = machine.check("cat /sys/class/net/wlan0/address")
    machine.check("baluarte wifi forget house")

    network(machine, WPA2, "a house, 2")
    code, output = join(machine, "'a house, 2'")
    expect("it joins with WPA2", code == 0 and address(machine).startswith("10.0.2."), output)
    third = machine.check("cat /sys/class/net/wlan0/address")
    expect("each network sees another machine", len({mine, other, third}) == 3, f"{mine} {other} {third}")
    machine.check("baluarte wifi forget 'a house, 2'")

    network(machine, WPA3, "nameless", "ignore_broadcast_ssid=1")
    listed = machine.check("baluarte wifi")
    expect("a hidden one is not in the list", "nameless" not in listed, listed)
    code, output = join(machine, "nameless")
    expect("and joins by its name", code == 0 and address(machine).startswith("10.0.2."), output)

    network(machine, WPA3, "\x1b[2Jhouse")
    listed = machine.check("baluarte wifi")
    expect("a name cannot write on the screen", "\x1b" not in listed and "0x1b5b324a" in listed, listed)
    failed = machine.check("systemctl --failed --no-legend --plain")
    expect("nothing failed", not failed, failed)


def main():
    with tempfile.TemporaryDirectory() as folder:
        disk = Path(folder, "disk.raw")
        subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
        with disk.open("r+b") as file:
            file.truncate(8 << 30)
        with Machine([(disk, "virtio")]) as machine:
            try:
                tries(machine)
            finally:
                if WRONG:
                    print(machine.run("journalctl --no-pager -b -u 'baluarte-wifi@*' -u ap | tail -n 150")[1])
    print(f"{len(WRONG)} wrong")
    sys.exit(bool(WRONG))


if __name__ == "__main__":
    main()
