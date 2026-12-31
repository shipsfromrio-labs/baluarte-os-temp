"""Joins a private network whose other side is the kernel and the tools of this host.

Usage: test_machine_network.py <image>

It makes a network device on the host, for which it uses sudo, and takes it away at the end.
"""

import shlex
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from machine import Machine

HOST = "baluarte-test"
WRONG = []
# What waits for the network of the machine, which asks for its address after the start.
ONLINE = "for i in $(seq 100); do grep -q '10[.]0[.]2[.]15' /proc/net/fib_trie && exit; sleep 0.1; done; exit 1"


class Server(BaseHTTPRequestHandler):
    """Says from which address somebody came: through the private network it is another one."""

    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(self.client_address[0].encode())

    def log_message(self, *_):
        pass


def expect(what, right, detail=""):
    print(f"  {'ok   ' if right else 'WRONG'} {what}" + ("" if right else f": {detail}"), flush=True)
    if not right:
        WRONG.append(what)


def host(*command, text=None):
    return subprocess.run(["sudo", *command], check=True, input=text, capture_output=True, text=True).stdout.strip()


def ask(machine, address):
    code, output = machine.run(f"curl --silent --show-error --max-time 10 http://{address}:8000/")
    return output if code == 0 else f"nothing ({output})"


def joins(machine, key, port):
    """`key` is the one of the host, who listens on this port."""
    said = machine.check("baluarte vpn key")
    private, public = (line.split(" = ")[1] for line in said.splitlines())
    shared = host("wg", "genpsk")
    host("wg", "set", HOST, "peer", public, "preshared-key", "/dev/stdin", "allowed-ips", "10.99.0.2/32", text=shared)

    def add(name, allowed, more=""):
        file = f"""# From the other side
[Interface]
PrivateKey = {private}
Address = 10.99.0.2/24
DNS = 10.99.0.1, inside.test
MTU = 1380
{more}
[Peer]
PublicKey = {key}
PresharedKey = {shared}
AllowedIPs = {allowed}
Endpoint = 10.0.2.2:{port}
PersistentKeepalive = 25
"""
        return machine.run(f"printf %s {shlex.quote(file)} | baluarte vpn add {name} -")

    left = "ls /etc/systemd/network /sys/class/net | grep -c -e office -e whole; true"
    for what, more in {
        "a command": "PostUp = touch /run/hostile",
        "something else": "Colour = red",
        "a value with another line in it": "ListenPort = 1\\nPostUp",
    }.items():
        code, output = add("office", "10.99.0.0/24", more)
        expect(f"a file with {what} is refused", code == 1 and "line 7" in output, output)
    expect("and nothing of it stays", (found := machine.check(left)) == "0", found)

    code, output = add("office", "10.99.0.0/24")
    expect("the machine joins", code == 0, output)
    expect("it reaches the other side", (said := ask(machine, "10.99.0.1")) == "10.99.0.2", said)
    expect("and everything else as before", (said := ask(machine, "192.0.2.1")) != "10.99.0.2", said)
    listed = machine.check("baluarte vpn list")
    expect("the list says when it was heard", "office: 10.99.0.2/24, heard" in listed, listed)
    found = machine.check("resolvectl dns office; resolvectl domain office; cat /sys/class/net/office/mtu")
    right = "10.99.0.1" in found and "inside.test" in found and found.endswith("1380")
    expect("names of there are asked there", right, found)
    code, output = machine.run("setpriv --reuid=1000 --clear-groups cat /etc/systemd/network/60-vpn-office.netdev")
    expect("nobody else reads the key", code != 0 and private not in output, output)

    machine.run("systemctl --no-block reboot")
    expect("the machine starts again", (state := machine.ready()) == "running", state)
    machine.check(ONLINE)
    expect("and is in the network", (said := ask(machine, "10.99.0.1")) == "10.99.0.2", said)
    machine.check("baluarte vpn remove office")
    expect("until it leaves", (found := machine.check(left)) == "0", found)

    code, output = add("whole", "0.0.0.0/0, ::/0")
    expect("it joins one that takes everything", code == 0, output)
    detail = machine.run("ip rule 2>&1; networkctl status whole --no-pager; wg show whole endpoints")[1]
    expect("then everything goes through it", (said := ask(machine, "192.0.2.1")) == "10.99.0.2", f"{said} {detail}")
    code, output = add("second", "0.0.0.0/0")
    expect("a second one cannot take everything too", code == 1 and "only one" in output, output)
    machine.check("baluarte vpn remove whole")
    expect("and after it as before", (said := ask(machine, "192.0.2.1")) != "10.99.0.2", said)
    failed = machine.check("systemctl --failed --no-legend --plain")
    expect("nothing failed", not failed, failed)


def main():
    host("modprobe", "wireguard")
    host("ip", "link", "add", HOST, "type", "wireguard")
    server = ThreadingHTTPServer(("0.0.0.0", 8000), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        private = host("wg", "genkey")
        host("wg", "set", HOST, "private-key", "/dev/stdin", text=private)
        host("ip", "address", "add", "10.99.0.1/24", "dev", HOST)
        # An address that stands for the rest of the world. The machine reaches it through QEMU too.
        host("ip", "address", "add", "192.0.2.1/32", "dev", HOST)
        host("ip", "link", "set", HOST, "up")
        port = host("wg", "show", HOST, "listen-port")
        with tempfile.TemporaryDirectory() as folder:
            disk = Path(folder, "disk.raw")
            subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
            with disk.open("r+b") as file:
                file.truncate(8 << 30)
            with Machine([(disk, "virtio")], network=True) as machine:
                expect("the machine starts", (state := machine.ready()) == "running", state)
                machine.check(ONLINE)
                joins(machine, host("wg", "show", HOST, "public-key"), port)
    finally:
        host("ip", "link", "delete", HOST)
    print(f"{len(WRONG)} wrong")
    sys.exit(bool(WRONG))


if __name__ == "__main__":
    main()
