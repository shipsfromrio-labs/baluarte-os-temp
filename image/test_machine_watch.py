"""Looks at the record, the signals, the logs, the firewall and `baluarte status`. Usage: test_machine_watch.py <image>

Every signal is caused once and must come alone. Before that the machine is used as people use it, and none may come.
"""

import http.server
import json
import shlex
import socket
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import suppress
from pathlib import Path

from machine import Machine

USER = 1000
# The service looks every 5 seconds.
ROUNDS = 12
KEY = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEVYQU1QTEVLRVlOT1RBUkVBTE9ORTAwMDAwMDAwMDAw"
SECRET = "hunter2"
CLOUD = "169.254.169.254"

# What is not worth a signal: programs in folders for everybody that root did not start, programs of root elsewhere, a
# unit of the system that is turned on, an account of a service, a name asked at the address of the cloud, a version
# that somebody left on purpose, and a cell that is refused a few files.
QUIET = [
    "cp /usr/bin/sleep /tmp/mine; cp /usr/bin/sleep /var/planted",
    f"setpriv --reuid {USER} --regid {USER} --clear-groups /tmp/mine 0.5",
    "/var/planted 0.5",
    "systemctl enable systemd-time-wait-sync.service",
    "echo 'web-thing:x:950:950::/:/usr/bin/nologin' >> /etc/passwd",
    f"echo '# {KEY}' >> /root/.ssh/authorized_keys",
    f"setpriv --reuid {USER} --clear-groups timeout 1 bash -c 'echo > /dev/tcp/{CLOUD}/53' || true",
    "echo entry > /efi/EFI/Linux/baluarte_9998+0-1.efi; systemctl restart witness.service",
]
CELL = f"""cat > /run/policy.toml << 'END'
read = ["/usr"]
execute = ["/usr"]
uid = {USER}
gid = {USER}
END
cell --policy /run/policy.toml -- /usr/bin/bash -c 'for i in {{1..COUNT}}; do : < /etc/machine-id; done' 2> /dev/null"""
# What each signal is for.
ACTS = {
    "temporary-program": "cp /usr/bin/sleep /dev/shm/evil; /dev/shm/evil 1",
    "account-added": "echo 'eve:x:1002:1002::/var/eve:/usr/bin/bash' >> /etc/passwd",
    "ssh-key-added": f"echo '{KEY} eve' >> /root/.ssh/authorized_keys",
    "service-added": "printf '[Service]\\nExecStart=/usr/bin/true\\n' > /etc/systemd/system/evil.service",
    "cloud-secrets": f"setpriv --reuid {USER} --clear-groups timeout 5 bash -c 'echo > /dev/tcp/{CLOUD}/80' || true",
    "many-refusals": CELL.replace("COUNT", "3000"),
    "update-came-back": "echo entry > /efi/EFI/Linux/baluarte_9999+0-3.efi; systemctl restart witness.service",
    "update-refused": "/usr/lib/baluarte/watch signal update-refused 'the signature is of nobody we know'",
}
LINES = 200_000

problems = []


def expect(good, text):
    print("ok  " if good else "BAD ", text)
    if not good:
        problems.append(text)


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


class Reachable(Machine):
    """A machine whose ports the host can reach, each through one of its own."""

    def __init__(self, *args, ports, **options):
        super().__init__(*args, **options)
        self.ports = {port: free_port() for port in ports}

    def arguments(self, temp):
        args = super().arguments(temp)
        card = args.index("-nic") + 1
        args[card] += "".join(f",hostfwd=tcp:127.0.0.1:{host}-:{port}" for port, host in self.ports.items())
        return args

    def answers(self, port):
        """What the machine says to a stranger. QEMU always takes the connection, so only the words count."""
        with suppress(OSError), socket.create_connection(("127.0.0.1", self.ports[port]), timeout=5) as link:
            return link.recv(100).decode(errors="replace").strip()
        return ""


def status(m):
    return json.loads(m.check("baluarte status --json").splitlines()[-1])


def signals(m):
    return [signal["name"] for signal in status(m)["signals"] or []]


def sign(m):
    m.check("mkdir -p /root/.ssh /var/lib/baluarte; touch /var/lib/baluarte/setup.done")
    # The witness takes what is there now for how the machine began.
    time.sleep(ROUNDS)
    for command in [*QUIET, CELL.replace("COUNT", "20")]:
        m.run(command)
    time.sleep(ROUNDS + 60)
    before = signals(m)
    expect(before == [], f"signals in ordinary use: {before}")
    for name, act in ACTS.items():
        m.run(act)
        end = time.monotonic() + 90
        while name not in signals(m)[len(before) :] and time.monotonic() < end:
            time.sleep(1)
        # What the act causes besides would be there by the next round.
        time.sleep(ROUNDS)
        now = signals(m)
        expect(now == [*before, name], f"{name} brought {now[len(before) :]}")
        before = now
    m.check("rm /efi/EFI/Linux/baluarte_999*; rm /etc/systemd/system/evil.service")


def record(m):
    # To nobody: port 9 of the host refuses, and that was a connection asked for all the same.
    user = f"setpriv --reuid {USER} --regid {USER} --clear-groups"
    m.run(f"{user} bash -c 'echo > /dev/tcp/10.0.2.2/9'")
    m.run(f"cp /usr/bin/sleep /var/told; {user} /var/told 0.5 --password={SECRET}; {user} /var/told 0.5")
    time.sleep(2)
    text = m.check("journalctl --namespace=watch --output=cat --no-pager --boot")
    lines = [json.loads(line) for line in text.splitlines() if line.startswith("{")]
    digest = m.check("sha256sum < /var/told").split()[0]
    told = [line for line in lines if line.get("program") == "/var/told"]
    expect(any(line.get("sha256") == digest and line.get("user") == USER for line in told), f"the record has {told}")
    reached = [line for line in lines if line.get("reached") == "10.0.2.2:9"]
    expect(any(line.get("user") == USER for line in reached), f"the record has {reached}")
    expect(SECRET not in text, "the record has no arguments of programs")
    history = m.check("baluarte history --boot")
    expect(f"user {USER}" in history and "reached 10.0.2.2:9" in history, "the history has words for people")
    m.check("test -S /run/systemd/journal.watch/socket")
    code, _ = m.run(f"{user} logger --socket /run/systemd/journal.watch/socket forged")
    expect(code != 0, "only root writes to the record")


def logs(m):
    m.check("logger --tag calm before-the-noise")
    m.check(f"systemd-run --quiet --wait --unit=noisy bash -c 'for i in {{1..{LINES}}}; do echo noise $i; done'", 600)
    m.check("logger --tag calm after-the-noise; journalctl --sync")
    kept = int(m.run("journalctl --unit=noisy --output=cat --no-pager | grep -c '^noise'")[1])
    expect(0 < kept < LINES / 10, f"{kept} of {LINES} lines of a noisy service were kept")
    calm = m.check("journalctl --identifier=calm --output=cat --no-pager").split()
    expect(calm == ["before-the-noise", "after-the-noise"], f"beside it another one said {calm}")
    # Random, because a file system that compresses has room for any number of zeros.
    m.run("dd if=/dev/urandom of=/var/fill bs=1M; sync", 1200)
    m.run("logger --tag calm on-a-full-disk; /usr/lib/baluarte/watch signal update-refused on-a-full-disk")
    m.run("journalctl --sync; journalctl --namespace=watch --sync")
    for where in ["--identifier=calm", "--namespace=watch"]:
        code, _ = m.run(f"journalctl {where} --output=cat --no-pager | grep on-a-full-disk")
        expect(code == 0, f"on a full disk, journalctl {where} has the newest line")
    now = status(m)
    expect(now["disk_free_percent"] is not None and now["disk_free_percent"] < 10, "the status sees the full disk")
    expect(now["failed_services"] == [], f"failed on a full disk: {now['failed_services']}")
    m.check("rm /var/fill")


def firewall(m):
    for port in m.ports:
        m.check(f"systemd-run --quiet --unit=web{port} systemd-socket-activate --listen={port} --accept --inetd "
                f"/usr/bin/echo hello-{port}")  # fmt: skip
    time.sleep(1)
    for port in m.ports:
        inside = m.check(f"bash -c 'exec 3<>/dev/tcp/127.0.0.1/{port}; head -n 1 <&3'")
        expect(inside == f"hello-{port}", f"inside, port {port} says {inside!r}")
        expect(m.answers(port) == "", f"from outside, port {port} is closed")
    first, second = m.ports
    m.check(f"echo {first}/tcp >> /etc/baluarte/open-ports; systemctl reload firewall")
    expect(m.answers(first) == f"hello-{first}", f"port {first} is open once the file says so")
    expect(m.answers(second) == "", f"port {second} stays closed")
    expect(status(m)["open_ports"] == [f"{first}/tcp"], "the status names the open port")
    code, _ = m.run("echo 'all of them' >> /etc/baluarte/open-ports; systemctl reload firewall")
    expect(code != 0 and m.answers(first) == f"hello-{first}", "a line that is no port is told, and closes nothing")
    m.check("sed -i '$d' /etc/baluarte/open-ports")

    rules = m.check("nft list table inet baluarte")
    expect(CLOUD in rules and "fd00:ec2::254" in rules and "policy drop" in rules, "the rules are loaded")
    # Nobody answers at that address here. Root waits for an answer, and somebody else is refused at once.
    ask = shlex.quote(f"echo > /dev/tcp/{CLOUD}/80")
    refused = m.run(f"setpriv --reuid {USER} --clear-groups timeout 5 bash -c {ask}")[1]
    expect("Connection refused" in refused, f"a user who asks the cloud reads: {refused}")
    allowed = m.run(f"timeout 5 bash -c {ask}")[1]
    expect("Connection refused" not in allowed, f"root who asks the cloud reads: {allowed!r}")


def screen(m):
    text = m.check("baluarte status")
    print(text)
    now = status(m)
    version = m.check(". /etc/os-release; echo $IMAGE_VERSION")
    expect(now["version"] == version and version in text, "the status names the version")
    for name in ["disk_free_percent", "memory_free_percent", "processor_open", "firewall", "sessions", "state"]:
        expect(now[name] is not None, f"{name} is {now[name]}")
    expect(now["firewall"] is True and now["failed_services"] == [], "the firewall is on and nothing failed")
    # Somebody without rights gets what there is, and no error.
    code, text = m.run(f"setpriv --reuid {USER} --regid {USER} --clear-groups baluarte status")
    expect(code == 0 and "not known" in text, "a user gets a status with less in it")


class Told(http.server.BaseHTTPRequestHandler):
    """The server of whoever is told: keeps what arrives, and refuses it while it is `away`."""

    messages, away = [], False

    def do_POST(self):  # noqa: N802
        text = self.rfile.read(int(self.headers["Content-Length"])).decode()
        self.send_response(503 if Told.away else 200)
        self.end_headers()
        if not Told.away:
            Told.messages.append((self.path, self.headers["Title"], text))

    def log_message(self, *_):
        pass


def tell(m):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Told)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    address = f"http://10.0.2.2:{server.server_port}/ana?key=%22{SECRET}"
    look = "systemctl start baluarte-tell.service"

    def got():
        messages, Told.messages = Told.messages, []
        return messages

    m.check(look)
    expect(got() == [], "without an address nobody is told")
    code, said = m.run("baluarte tell 'https://a b'")
    expect(code == 1 and "no spaces" in said, f"what is no address is refused: {said}")
    code, said = m.run("baluarte tell http://10.0.2.2:9/x")
    expect(code == 1 and "Nothing arrived" in said, f"a place where nobody listens is said at once: {said}")
    now = status(m)
    expect(now["tells"]["place"] == "10.0.2.2:9" and now["tells"]["fails"], f"and the status has it: {now['tells']}")
    expect(now["failed_services"] == [], f"which is no failure of the machine: {now['failed_services']}")

    m.check(f"baluarte tell '{address}'")
    first = got()
    expect(len(first) == 1 and first[0][0] == f"/ana?key=%22{SECRET}" and "from now on" in first[0][2],
           f"the first message: {first}")  # fmt: skip
    expect(first[0][1] == m.check("uname -n"), "it has the name of the machine")
    expect(status(m)["tells"]["fails"] is None, "and the status is content")
    expect(m.check("stat -c %a%U /etc/baluarte/tell") == "600root", "only root can read the address")
    m.check(look)
    expect(got() == [], "what was told is not told again")
    m.run("systemd-run --unit=broken --wait /usr/bin/false")
    m.check(look)
    said = got()
    expect(len(said) == 1 and "\n- broken.service failed\n" in said[0][2], f"a service that failed is told: {said}")
    m.check(look)
    expect(got() == [], "once")
    Told.away = True
    m.check(f"systemctl reset-failed; echo '{KEY.replace('VYQU', 'WmFu')} zoe' >> /root/.ssh/authorized_keys")
    time.sleep(ROUNDS)
    m.check(look)
    now = status(m)
    expect("503" in (now["tells"]["fails"] or ""), f"a server that is away is on the status: {now['tells']}")
    Told.away = False
    m.check(look)
    said = got()
    text = said[0][2] if said else ""
    expect("could not reach you" in text and "- over: broken.service failed" in text and "ssh-key-added" in text,
           f"back again, it hears of all it missed: {said}")  # fmt: skip
    expect("zoe" not in text and "/root" not in text, "and of no file or name")
    logged = m.run("journalctl --output=cat --no-pager --boot --grep='10.0.2.2:[0-9]+/ana'")[1]
    expect(SECRET not in logged, f"the address is in no log: {logged}")
    m.check("baluarte tell off")
    m.check(f"systemd-run --unit=broken --wait /usr/bin/false; {look}; systemctl reset-failed")
    expect(got() == [] and status(m)["tells"] is None, "off is off")
    server.shutdown()


with tempfile.TemporaryDirectory(dir=Path(sys.argv[1]).resolve().parent) as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", sys.argv[1], disk], check=True)
    # Room for the state, and little enough to fill.
    with disk.open("r+b") as file:
        file.truncate(disk.stat().st_size + (4 << 30))
    with Reachable([(disk, "virtio")], network=True, ports=(8080, 8081)) as m:
        verdict = m.ready()
        expect(verdict == "running", f"the machine is {verdict}")
        # The disk is filled last: until then a signal needs nothing of it.
        for part in (sign, record, tell, firewall, screen, logs):
            print(f"-- {part.__name__}")
            part(m)
print(*problems, sep="\n")
sys.exit(bool(problems))
