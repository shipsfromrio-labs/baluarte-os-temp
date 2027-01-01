"""Makes a box, uses it, and tries to get out of it. Usage: test_machine_programs.py <image>

<image> is the one of EDITION=machine, and is only read. Nothing here needs the internet: the machine packs a small
system from its own programs, and this script serves it back to it as a stranger would.
"""

import base64
import hashlib
import io
import json
import shlex
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402

GIB = 1 << 30
SECRET = "the-text-that-no-box-may-read"
# With what a file of settings would read as something else.
USER, PASSWORD = "ana", r"""made-up-for-this-"test\n d#$x'"""
HELLO = b"#!/bin/sh\necho hello from $(id -u)\n"
FILES = {"/hello": HELLO}
WRONG = []
# A system of bash and some commands, as small as one can be that still has a shell and fetches files.
PACK = r"""set -e
mkdir -p /run/seed/{etc,root,tmp,var,usr/bin,usr/lib,usr/local/bin}
cd /run/seed
programs=$(command -v bash cat chmod curl head id ls mkdir mknod mount rm sleep stat systemd-socket-activate touch tr \
  uname unshare)
cp $programs usr/bin
for library in $(ldd $programs | grep -o '/[^ ]*[.]so[^ ]*' | sort -u); do cp -L $library usr/lib; done
ln -s bash usr/bin/sh
ln -s usr/bin bin
ln -s usr/lib lib
ln -s usr/lib lib64
ln -s lib usr/lib64
echo root:x:0:0::/root:/bin/sh > etc/passwd
tar --create . | zstd --quiet > /run/seed.tar.zst
curl --fail --silent --show-error --upload-file /run/seed.tar.zst URL/seed
sha256sum < /run/seed.tar.zst
"""


class Server(BaseHTTPRequestHandler):
    def do_PUT(self):
        FILES[self.path] = self.rfile.read(int(self.headers["Content-Length"]))
        self.send_response(201)
        self.end_headers()

    # How it asks who somebody is, where it does.
    kind = "Bearer"

    def do_GET(self):
        path, _, question = self.path.partition("?")
        content, given = FILES.get(path), self.headers["Authorization"]
        own = "Basic " + base64.b64encode(f"{USER}:{PASSWORD}".encode()).decode()
        if path == "/token":
            # Whoever has a login gets a token that is good for one image.
            scope = parse_qs(question).get("scope", ["none"])[0]
            content = json.dumps({"token": f"for-{scope}"}).encode() if given == own else None
            return self.answer(200 if content else 401, content)
        if path == "/v2/" or path.startswith("/v2/test/secret/"):
            scope = "none" if path == "/v2/" else "repository:test/secret:pull"
            if given != {"Basic": own, "Bearer": f"Bearer for-{scope}"}[Server.kind]:
                realm = "http://localhost:5000/token" if Server.kind == "Bearer" else "here"
                return self.answer(401, None, f'{Server.kind} realm="{realm}",service="here"')
            content = content or (b"{}" if path == "/v2/" else None)
        self.answer(200 if content else 404, content)

    def answer(self, code, content, asks=None):
        self.send_response(code)
        if asks:
            self.send_header("WWW-Authenticate", asks)
        self.end_headers()
        self.wfile.write(content or b"")

    def log_message(self, *_):
        pass


def expect(what, right, detail=""):
    print(f"  {'ok   ' if right else 'WRONG'} {what}" + ("" if right else f": {detail}"), flush=True)
    if not right:
        WRONG.append(what)


def inside(machine, script, timeout=60):
    """Runs a script in the box, and returns its code and what it wrote."""
    return machine.run(f"baluarte box run den -- /bin/sh -c {shlex.quote(script)}", timeout)


def refused(machine, what, script):
    """The script has to fail in the box. That the box answers at all is what the line `here` shows. Its place does not
    count: what a command says and its errors come out of the box on two ways."""
    code, output = inside(machine, f"echo here; {script}")
    expect(what, code not in (0, 125) and "here" in output.splitlines(), f"{code} {output}")


def process(machine, command):
    """The number of the process outside that runs exactly this."""
    find = """for folder in /proc/[0-9]*; do
[ "$(tr '\\0' ' ' < $folder/cmdline)" != "{} " ] || echo ${{folder#/proc/}}; done 2> /dev/null"""
    return machine.run(find.format(command))[1]


def comes(machine, url, seed):
    """Only the right file is opened, and a program that is put into the box stays there."""
    code, output = machine.run(f"baluarte box create den --from {url}/seed --sha256 {'0' * 64}")
    left = machine.check("ls -A /var/lib/machines; baluarte box list")
    expect("a file with another sum is refused, and nothing of it stays", code == 1 and not left, f"{output} {left}")
    code, output = machine.run(f"baluarte box create den --from {url}/seed")
    expect("a file from elsewhere without a sum is refused", code == 1 and "--sha256" in output, output)
    machine.check(f"baluarte box create den --from {url}/seed --sha256 {seed}")
    code, output = inside(machine, "id -u; exit 7")
    expect("a command in the box is root there, and its code comes out", (code, output) == (7, "0"), (code, output))
    fetch = f"curl --fail --silent --show-error --output /usr/bin/hello {url}/hello && chmod +x /usr/bin/hello"
    code, output = inside(machine, f"{fetch} && hello")
    expect("a box has a network and installs a program", (code, output) == (0, "hello from 0"), (code, output))
    expect("the program is not in the system", machine.run("command -v hello")[0] != 0)


def holds(machine):
    """What root of a box tries against the system around it."""
    machine.check(f"echo {SECRET} | tee /home/secret /root/secret /run/secret > /dev/null")
    script = "(cat /home/secret /root/secret /run/secret /etc/shadow /proc/1/root/home/secret; ls /home) 2> /dev/null"
    output = inside(machine, script)[1]
    expect("the files of people and /etc/shadow are not there", not output, output)
    output = inside(machine, "stat -c '%F %n' /dev/*")[1]
    right = "/dev/null" in output and "block" not in output and "/dev/mem" not in output
    expect("no disk is there, nor the memory of the machine", right, output)
    major, minor = machine.check("cat /sys/block/vda/dev").split(":")
    refused(machine, "nor can one be made", f"mknod /tmp/disk b {major} {minor}")

    pid = machine.check("sleep 4321 > /dev/null 2>&1 & echo $!")
    refused(machine, "a process outside cannot be ended", f"kill -9 {pid}")
    seen = inside(machine, "cat /proc/[0-9]*/cmdline | tr '\\0' ' '")[1]
    expect("nor seen", "4321" not in seen and "hatch" in seen, seen)
    expect("it is still there", machine.run(f"kill -0 {pid}")[0] == 0)
    inside(machine, "sleep 1234 > /dev/null 2>&1 & :")
    user = machine.check(f"stat -c %u /proc/{process(machine, 'sleep 1234')}")
    expect("root of the box is somebody else outside", int(user) >= 65536, user)

    inside(machine, "touch /usr/bin/planted")
    expect("/usr of the box is its own", machine.run("ls /usr/bin/planted")[0] != 0)
    for what, script in {
        "it cannot mount": "mount -t tmpfs none /tmp",
        "it cannot become root of a namespace of its own": "unshare --user cat /dev/null",
        "it cannot tell the kernel what to do": "echo 1 > /proc/sys/kernel/sysrq",
        "it cannot stop the machine": "echo b > /proc/sysrq-trigger",
        "it cannot ask the cloud who this machine is": "echo > /dev/udp/169.254.169.254/80",
    }.items():
        refused(machine, what, script)
    # Anything that listens for people will do. The machine itself gets there, so the box is what makes the difference.
    machine.check("systemd-run --quiet --unit=door systemd-socket-activate --listen=22 /usr/bin/cat")
    knock = "for i in $(seq 50); do (echo > /dev/tcp/127.0.0.1/22) 2> /dev/null && break; sleep 0.1; done; "
    machine.check(knock + "echo > /dev/tcp/127.0.0.1/22")
    outside = machine.check("ip -4 -oneline address show dev ve-den | grep -o '10[.]213[.][0-9.]*' | head -n 1")
    expect("the machine has an address towards the box", outside.startswith("10.213."), outside)
    refused(machine, "it cannot reach what listens on the machine", f"echo > /dev/tcp/{outside}/22")
    machine.run("systemctl stop door")
    status = dict(line.split(":\t", 1) for line in inside(machine, "cat /proc/self/status")[1].splitlines()
                  if ":\t" in line)  # fmt: skip
    rights = int(status["CapBnd"], 16)
    # From linux/capability.h. Without them root cannot load anything into the kernel, by module, by BPF or by ptrace.
    dangerous = {"NET_ADMIN": 12, "NET_RAW": 13, "SYS_MODULE": 16, "SYS_RAWIO": 17, "SYS_PTRACE": 19, "SYS_ADMIN": 21,
                 "SYS_BOOT": 22, "MKNOD": 27, "BPF": 39}  # fmt: skip
    has = [name for name, bit in dangerous.items() if rights >> bit & 1]
    limits = (status["NoNewPrivs"], status["Seccomp"])
    expect("it has no dangerous right, and gets no new one", not has and limits == ("1", "2"), (has, limits))


def shares(machine):
    """A folder comes in when somebody says so, and nothing else of its owner."""
    machine.check(f"mkdir -p /home/ana/work /home/ana/.ssh && echo {SECRET} > /home/ana/.ssh/key && "
                  "chown -R 1000:1000 /home/ana")  # fmt: skip
    code, output = machine.run("baluarte box share den /etc; baluarte box share den /root")
    expect("a folder of root cannot be shared", code == 1 and output.count("cannot be shared") == 2, output)
    machine.check("baluarte box share den /home/ana/work && baluarte box stop den")
    code, output = machine.run("cd /home/ana/work && baluarte box run den -- /bin/sh -c 'pwd; touch made; ls -A ..'")
    expect("a shared folder is there, and nothing next to it", output.split() == ["/var/home/ana/work", "work"], output)
    owner = machine.check("stat -c %u:%g /home/ana/work/made")
    expect("what the box makes in it belongs to its owner", owner == "1000:1000", owner)
    machine.check("rm -r /home/ana/work && ln -s /etc /home/ana/work && baluarte box stop den")
    code, output = inside(machine, "cat /var/home/ana/work/passwd")
    expect("a link in the place of the folder is not followed", code not in (0, 125), output)
    machine.check("rm /home/ana/work && mkdir /home/ana/work && chown 1000:1000 /home/ana/work")
    machine.check("baluarte box unshare den /home/ana/work && baluarte box stop den")


def agent(machine):
    """A cell with the programs of the box, in a folder of a person."""
    machine.check("mkdir -p /home/ana/code/.git && chown -R 1000:1000 /home/ana/code")
    run = "cd /home/ana/code && baluarte box agent den -- /bin/sh -c "
    code, output = machine.run(run + "'hello; echo $((6 * 7)) > answer; exit 3'")
    expect("an agent runs a program of the box", code == 3 and "hello from 1000" in output, (code, output))
    made = machine.check("cat /home/ana/code/answer; stat -c %u /home/ana/code/answer").split()
    expect("and writes in the folder as its owner", made == ["42", "1000"], made)
    for what, script in {
        "it cannot change the box": "touch /usr/bin/planted-too",
        "it cannot change what git runs": "touch .git/config",
        "it cannot read the home next to it": "cat /var/home/ana/.ssh/key",
        "it has no network": "curl --max-time 5 http://10.0.2.2",
    }.items():
        code, output = machine.run(run + shlex.quote(f"echo here; {script}"))
        expect(what, code not in (0, 125) and "here" in output and SECRET not in output, (code, output))


def jobs(machine):
    """An agent that works by itself. The one that is still at it shows after the restart, in `stays`."""
    place = "cd /home/ana/code && baluarte box job den"

    def wait(what, text, seconds=60):
        end = time.monotonic() + seconds
        while text not in (listed := machine.check("baluarte box jobs")) and time.monotonic() < end:
            time.sleep(0.5)
        said = "" if text in listed else machine.run("journalctl -b -u 'baluarte-job@*' --no-pager | tail -n 40")[1]
        expect(what, text in listed, f"{listed}\n{said}")

    machine.check(f"{place} good -- /bin/sh -c 'echo $((6 * 8)) > second'")
    wait("a job that ends well is done", "done")
    made = machine.check("cat /home/ana/code/second; stat -c %u /home/ana/code/second").split()
    expect("and wrote in the folder as its owner", made == ["48", "1000"], made)
    machine.check(f"{place} bad --tries 2 -- /bin/sh -c 'echo x >> tries; exit 4'")
    wait("one that fails gives up in the end", "gave up")
    expect("after as many tries as it had", (made := machine.check("cat /home/ana/code/tries")) == "x\nx", made)
    code, output = machine.run("cd /etc && baluarte box job den wrong -- hello")
    expect("no job works in a folder of root", code == 1, output)
    machine.check("baluarte box job den good --off && baluarte box job den bad --off")
    script = "echo started >> /home/ana/code/starts; exec sleep 6543"
    machine.check(f"{place} long -- /bin/sh -c {shlex.quote(script.replace('/home/ana/code/', ''))}")
    wait("a long one works", "works")
    code, output = machine.run(f"{place} long -- hello")
    expect("and is not started twice", code == 1 and "works already" in output, output)
    left = machine.check("baluarte box run den -- /bin/sh -c 'cat /run/box/* 2> /dev/null; ls /run/box'")
    expect("the box does not see what it was told", "6543" not in left, left)


def people(machine):
    """Members of the group wheel use a box, and only root makes one."""
    wheel = machine.check("getent group wheel | cut -d: -f3")
    person = "setpriv --reuid 1000 --regid 1000 --groups {} env HOME=/home/ana baluarte box "
    code, output = machine.run(person.format(wheel) + "run den -- hello")
    expect("a member of wheel runs a program", (code, output) == (0, "hello from 0"), (code, output))
    machine.check(person.format(wheel) + "export den hello")
    code, output = machine.run(f"setpriv --reuid 1000 --regid 1000 --groups {wheel} /home/ana/.local/bin/hello")
    expect("and has it among the own ones", (code, output) == (0, "hello from 0"), (code, output))
    code, output = machine.run(person.format(1000) + "run den -- hello")
    expect("somebody else does not", code != 0 and "hello from" not in output, output)
    code, output = machine.run(person.format(wheel) + "remove den --yes")
    expect("and nobody but root removes it", code == 1 and "needs root" in output, output)


def limits(machine):
    """A box that takes too much memory loses it, and the machine does not notice."""
    greedy = "x=$(head -c 200000000 /dev/zero | tr '\\0' x); echo has ${#x}"
    code, output = inside(machine, greedy, 180)
    expect("a box without a limit gets 200 MB", output == "has 200000000", (code, output))
    machine.check("baluarte box limit den --memory 128M --cpus 1 && baluarte box stop den")
    code, output = inside(machine, greedy, 180)
    expect("one with a limit of 128 MB does not", code != 0 and "has" not in output, (code, output))
    ended = machine.run("dmesg | grep 'Memory cgroup out of memory'")[1]
    expect("the kernel ended it for its own limit", "Killed process" in ended, ended)
    code, output = inside(machine, "hello")
    expect("the box answers again", (code, output) == (0, "hello from 0"), (code, output))
    expect("the process outside is still there", process(machine, "sleep 4321") != "")


def reached():
    """What port 8080 of the machine says to somebody outside."""
    for _ in range(12):
        try:
            with socket.create_connection(("127.0.0.1", outside), timeout=2) as link:
                if said := link.recv(100):
                    return said.decode().strip()
        except OSError:
            pass
        time.sleep(0.25)
    return "nothing"


class ServerOfSix(ThreadingHTTPServer):
    address_family = socket.AF_INET6


OTHER = """ip netns add other
ip link add near type veth peer name far netns other
ip address add fd00:9::1/64 dev near nodad
ip link set near up
ip -n other address add fd00:9::2/64 dev far nodad
ip -n other link set lo up
ip -n other link set far up
"""
DETAIL = """for at in fd62:616c:7561:1::2/80 OWN/8080; do
echo "$at:"; timeout 5 bash -c "exec 3<> /dev/tcp/$at && cat <&3"; done
baluarte box run den -- /bin/sh -c 'cat /proc/net/tcp6 /proc/net/if_inet6'
nft list table ip6 io.systemd.nat; nft list table inet baluarte | grep counter
cat /proc/net/nf_conntrack; ip -6 route"""


def six(machine):
    """The same world over IPv6, where the machine has it. QEMU calls the host fec0::2 there."""
    host = ServerOfSix(("::1", 0), Server)
    threading.Thread(target=host.serve_forever, daemon=True).start()
    url = f"http://[fec0::2]:{host.server_port}/hello"
    fetch = f"curl --fail --silent --show-error --max-time 5 --output /dev/null --write-out '%{{local_ip}}' '{url}'"
    machine.check(f"for i in $(seq 40); do {fetch} > /dev/null 2>&1 && break; sleep 0.5; done")
    own = machine.check(fetch)
    expect("the machine still gets its address from the router", own.startswith("fec0:"), own)
    code, output = inside(machine, f"for i in 1 2 3; do {fetch} && break; sleep 1; done")
    expect("a box reaches the world", code == 0 and output.startswith("fd62:616c:7561:"), output)
    machine.check("systemd-run --quiet --unit=door systemd-socket-activate --listen=22 /usr/bin/cat")
    machine.check(f"for i in $(seq 50); do (echo > /dev/tcp/{own}/22) 2> /dev/null && break; sleep 0.1; done; "
                  f"echo > /dev/tcp/{own}/22")  # fmt: skip
    near = machine.check("ip -6 -oneline address show dev ve-den scope link | grep -o 'fe80[^/]*'")
    refused(machine, "but not what listens on the machine", f"echo > /dev/tcp/{own}/22")
    # Here nobody says no: the kernel does not know on which cable to answer such an address.
    ask = f"curl --silent --max-time 3 --write-out 'took %{{time_connect}}' 'http://[{near}%25host0]:22/'"
    code, output = inside(machine, ask)
    expect("nor by its address on the cable", code != 0 and output == "took 0.000000", f"{code} {output}")
    machine.run("systemctl stop door")
    refused(machine, "nor the cloud", f"curl --max-time 5 {url.replace('fec0::2', 'fd00:ec2::254')}")
    serve = "systemd-socket-activate --accept --inetd --listen=80 /bin/sh -c 'echo the box'"
    machine.check(f"baluarte box publish den 8080:80 && baluarte box stop den && baluarte box service den -- {serve}")
    # Nothing outside gets in through QEMU this way. So a network of its own, with one cable to here, is the stranger.
    machine.check(OTHER)
    for who, start, there in (("others", "ip netns exec other ", "fd00:9::1"), ("this machine", "", own)):
        ask = f"{start}timeout 5 bash -c 'exec 3<> /dev/tcp/{there}/8080 && cat <&3'"
        said = machine.run(f"for i in $(seq 20); do {ask} && break; sleep 0.5; done")[1]
        detail = "" if said.endswith("the box") else machine.run(DETAIL.replace("OWN", own))[1]
        expect(f"a port that is published is there for {who}", said.endswith("the box"), f"{said} {detail}")
    machine.check("ip netns delete other; baluarte box unpublish den 8080 && baluarte box service den --off")
    host.shutdown()


def ports(machine):
    """Whoever reaches the machine from outside reaches the port of a box that was published, and no other."""
    serve = "systemd-socket-activate --accept --inetd --listen=80 /bin/sh -c 'echo the box'"
    machine.check(f"baluarte box service den -- {serve}")
    expect("a port that is not published leads nowhere", (said := reached()) == "nothing", said)
    code, output = machine.run("baluarte box publish den 22")
    expect("the port of SSH cannot be taken", code == 1 and "port 22" in output, output)
    machine.check(f"baluarte box publish den 8080:80 && baluarte box stop den && baluarte box service den -- {serve}")
    said = reached()
    log = machine.run("nft list ruleset | tail -n 30; journalctl -b -u baluarte-box@den --no-pager | tail")[1]
    expect("one that is published leads to the box", said == "the box", f"{said}\n{log}")
    listed = machine.check("baluarte box list")
    expect("and the list says so", "publishes 8080:80/tcp" in listed, listed)
    machine.check(f"baluarte box unpublish den 8080 && baluarte box stop den && baluarte box service den -- {serve}")
    expect("and closes again", (said := reached()) == "nothing", said)


def stays(machine):
    """The box, what was put in it and its service are there after a restart."""
    machine.check("baluarte box service den -- sleep 5678")
    machine.run("systemctl --no-block reboot")
    expect("the machine starts well with a box in it", (state := machine.ready()) == "running", state)
    end = time.monotonic() + 20
    while not (runs := process(machine, "sleep 5678")) and time.monotonic() < end:
        time.sleep(0.5)
    listed = machine.check("baluarte box list")
    said = "" if runs else machine.run("journalctl -b -u 'baluarte-box@*' --no-pager; ps ax -o pid,args | tail")[1]
    expect("its service runs again, and nobody asked", runs and "on, a service" in listed, f"{listed}\n{said}")
    code, output = inside(machine, "hello")
    expect("the program is still there", (code, output) == (0, "hello from 0"), (code, output))
    end = time.monotonic() + 20
    while not (runs := process(machine, "sleep 6543")) and time.monotonic() < end:
        time.sleep(0.5)
    listed, starts = machine.check("baluarte box jobs"), machine.check("cat /home/ana/code/starts").split()
    right = runs and "works" in listed and "failed 0 of 5" in listed and starts == ["started"] * 2
    said = "" if right else machine.run("journalctl -u 'baluarte-job@*' --no-pager | tail -n 40")[1]
    expect("the job goes on, and the restart was no failure", right, f"{listed}\n{starts}\n{said}")


def pack(files):
    """A layer with these files. A text in the place of the content is where a link leads. A name that ends with a
    slash is a folder of the user web."""
    layer = io.BytesIO()
    with tarfile.open(fileobj=layer, mode="w:gz") as tar:
        for name, content in files.items():
            entry = tarfile.TarInfo(name)
            entry.mode = 0o755
            if name.endswith("/"):
                entry.type, entry.mode, entry.uid = tarfile.DIRTYPE, 0o1770, 101
            if isinstance(content, str):
                entry.type, entry.linkname, content = tarfile.SYMTYPE, content, b""
            entry.size = len(content)
            tar.addfile(entry, io.BytesIO(content))
    return layer.getvalue()


def publish(new=b"new", more=None):
    """An image as a registry has it: the small system, and two layers that add to it, hide some of it and try to write
    outside. Returns where the last layer is."""

    def put(kind, content, name=None):
        digest = "sha256:" + hashlib.sha256(content).hexdigest()
        FILES[f"/v2/test/web/{kind}/{name or digest}"] = content
        return {"digest": digest, "size": len(content)}

    first = {
        "etc/passwd": b"root:x:0:0::/root:/bin/sh\nweb:x:101:102::/var/web:/bin/false\n",
        "start": b'#!/bin/sh\necho "it runs as $(id -u) for $WHO with $* at $HOME" > /dev/stdout\nexec sleep 8765\n',
        "usr/bin/.wh.uname": b"", "usr/local/.wh..wh..opq": b"", "usr/local/new": new, "out": "/etc",
        "data/first": new, "run/web/": b"", "run/web/kept": b"kept", **(more or {}),
    }  # fmt: skip
    layers = [put("blobs", content) for content in (FILES["/seed"], pack(first), pack({"out/hostile": b"hostile"}))]
    config = {"User": "web", "Env": ["WHO=somebody"], "Entrypoint": ["/start"], "Cmd": ["two words"]}
    config["Volumes"] = {"/data": {}, "/var/not there": {}}
    config = put("blobs", json.dumps({"config": config}).encode())
    ours = put("manifests", json.dumps({"config": config, "layers": layers}).encode())
    other = {"digest": "sha256:" + "0" * 64, "platform": {"os": "linux", "architecture": "arm64"}}
    ours["platform"] = {"os": "linux", "architecture": "amd64"}
    put("manifests", json.dumps({"manifests": [other, ours]}).encode(), "1")
    return f"/v2/test/web/blobs/{layers[-1]['digest']}"


def images(machine):
    """A box from a registry, here one that the machine reaches as a program of its own."""
    machine.check(
        "systemd-run --quiet --unit=registry --socket-property=ListenStream=127.0.0.1:5000 "
        f"/usr/lib/systemd/systemd-socket-proxyd 10.0.2.2:{server.server_port}")  # fmt: skip
    last = publish()
    create = "baluarte box create web --from localhost:5000/test/web"
    right, FILES[last] = FILES[last], pack({"out/hostile": b"another"})
    code, output = machine.run(f"{create}:1")
    left = machine.check("ls -A /var/lib/machines /var/lib/baluarte/box")
    expect("an image with another part is refused", code == 1 and "and not" in output and "web" not in left, output)
    FILES[last] = right
    code, output = machine.run(f"{create}:2")
    expect("an image that is not there is no box", code == 1 and "there is no" in output, output)
    output = machine.check(f"{create}:1")
    expect("one that is there is, and says its digest", "/test/web:1@sha256:" in output, output)
    script = "ls /usr/local /out; command -v uname; echo $WHO $(cat /out/hostile)"
    code, output = machine.run(f"baluarte box run web -- /bin/sh -c {shlex.quote(script)}")
    expect("its layers hide and add", output == "/out:\nhostile\n\n/usr/local:\nnew\nsomebody hostile", output)
    expect("and write nothing outside", machine.run("ls /etc/hostile")[0] != 0)
    machine.check("baluarte box service web")
    runs = runs_again(machine)
    said = machine.check("journalctl -b -u baluarte-box@web --no-pager --output=cat")
    right = "it runs as 101 for somebody with two words at /var/web" in said
    expect("its own program runs as the user it names", runs and right, said)
    code, output = web(machine, "stat -c '%n %a %u' /run/web; cat /run/web/kept; ls /run/hatch")
    expect("what the image has in /run is there", output == "/run/web 1770 101\nkept/run/hatch", (code, output))


def private(machine):
    """An image that is not for everybody. Registries ask for the login itself, or give a token for it."""
    for path in [path for path in FILES if path.startswith("/v2/test/web/")]:
        FILES[path.replace("/web/", "/secret/")] = FILES[path]
    create = "baluarte box create own --from localhost:5000/test/secret:1"
    code, output = machine.run(create)
    expect("without a login there is no box, and it says how", code == 1 and "box login localhost" in output, output)

    def login(password):
        return machine.run(f"printf '%s\\n' {USER} {shlex.quote(password)} | baluarte box login localhost:5000")

    kept = "/var/lib/baluarte/registry"
    for Server.kind in ("Bearer", "Basic"):
        code, output = login(PASSWORD + "x")
        left = machine.check(f"ls -A {kept} 2> /dev/null; true")
        right = code == 1 and "did not take" in output and not left
        expect(f"{Server.kind}: a wrong password is refused, and not kept", right, f"{output} {left}")
        code, output = login(PASSWORD)
        expect(f"{Server.kind}: the right one is taken", code == 0, output)
        found = machine.check(f"stat -c %a:%u {kept} {kept}/*; baluarte box login; ls -A /run/baluarte")
        expect("only root can read it", found.split()[:3] == ["700:0", "600:0", "localhost:5000"], found)
        expect("and it is nowhere else", "login-" not in found, found)
        code, output = machine.run(create)
        expect(f"{Server.kind}: the box is made", code == 0, output)
        code, output = machine.run("baluarte box renew own")
        expect(f"{Server.kind}: and it can be renewed", code == 0 and "newest" in output, output)
        machine.check("baluarte box logout localhost:5000")
        code, output = machine.run("baluarte box renew own")
        expect("after the logout that ends", code == 1 and "box login" in output, output)
        machine.check("baluarte box remove own --yes")
    code, output = machine.run("printf 'a\\nb\\n' | baluarte box login ../a.b")
    expect("a name that is a way to another folder is refused", code == 1 and "not the name" in output, output)


def together(machine):
    """A box gets a password in a variable, and reaches one port of another box by its name."""
    secret = "a pass=word, with 'much' in it"
    machine.check(f"baluarte box set web WHO=else && echo {shlex.quote(secret)} | baluarte box set web WORD")
    machine.check("baluarte box set web GONE=1 && baluarte box set web GONE --off && baluarte box stop web")
    code, output = web(machine, 'echo "$WHO $WORD $GONE."; stat -c %a:%u /run/box/variables')
    expect("the box has its variables, and only its root", output == f"else {secret} .\n600:0", (code, output))
    end = time.monotonic() + 20
    while time.monotonic() < end and "runs as 101 for else" not in (
        said := machine.check("journalctl -b -u baluarte-box@web --no-pager --output=cat")
    ):
        machine.run("systemctl start baluarte-box@web; sleep 0.5")
    expect("its service has them too", "runs as 101 for else" in said, said)
    code, output = machine.run("setpriv --reuid=1000 --clear-groups cat /var/lib/baluarte/box/web/variables")
    expect("nobody else reads them", code != 0 and "word" not in output, output)
    listed = machine.check("baluarte box list")
    right = "sets WHO WORD" in listed and "pass" not in listed and "No such" not in listed
    expect("the list has only their names", right, listed)

    serve = "systemd-socket-activate --accept --inetd --listen=80 --listen=81 /bin/sh -c 'echo the box'"
    machine.check(f"baluarte box service den -- {serve}")
    number = machine.check("cat /var/lib/baluarte/box/den/number")

    def reached(address):
        for _ in range(8):
            code, output = web(machine, f"exec 3<> /dev/tcp/{address} && cat <&3")
            if code == 0:
                return output
            time.sleep(0.5)
        return "nothing"

    expect("a box does not reach another", (said := reached(f"10.213.{number}.2/80")) == "nothing", said)
    code, output = machine.run("baluarte box reach web nobody:80; baluarte box reach web web:80")
    expect("nor one that is not there, nor itself", code == 1 and "no box nobody" in output, output)
    machine.check("baluarte box reach web den:80 && baluarte box stop web")
    detail = "nft list set inet baluarte reach; cat /run/systemd/nspawn/web.nspawn"
    expect("then it does, by name", (said := reached("den/80")) == "the box", f"{said} {machine.run(detail)[1]}")
    expect("and only there", (said := reached("den/81")) == "nothing", said)
    machine.check("systemctl reload firewall")
    expect("also when the firewall loads again", (said := reached("den/80")) == "the box", said)
    listed = machine.check("baluarte box list")
    expect("the list says so", "reaches den:80/tcp" in listed, listed)
    machine.check("baluarte box reach web den:80 --off")
    expect("and not after the end of that", (said := reached(f"10.213.{number}.2/80")) == "nothing", said)
    machine.check("baluarte box service den --off")


def web(machine, script):
    return machine.run(f"baluarte box run web -- /bin/sh -c {shlex.quote(script)}")


def runs_again(machine):
    end = time.monotonic() + 20
    while not (runs := process(machine, "sleep 8765")) and time.monotonic() < end:
        time.sleep(0.5)
    return runs


def returns(machine):
    """A box that somebody spoiled is what it was before, as often as they want."""
    code, output = machine.run("baluarte box save web fine")
    expect("a moment of a box is saved", code == 0 and runs_again(machine), output)
    code, output = machine.run("baluarte box save web fine")
    expect("and not a second one over it", code == 1 and "already" in output, output)
    for turn in ("once", "twice"):
        spoil = "rm /usr/local/new /data/more; echo spoiled > /srv/volume/note; touch /usr/local/more"
        expect("the box is spoiled", (result := web(machine, spoil))[0] == 0, result)
        code, output = machine.run("baluarte box back web fine")
        found = web(machine, "cat /usr/local/new /data/more /srv/volume/note; ls /usr/local/more")[1]
        right = code == 0 and found.startswith("newmore\nbefore\n") and "No such file" in found
        expect(f"it is what it was, {turn}, and so is its volume", right, f"{output} {found}")
    expect("its service runs", runs_again(machine))
    listed = machine.check("baluarte box list")
    expect("the list has the moment", "can go back to fine" in listed, listed)

    code, output = machine.run("baluarte box copy web twin")
    expect("a copy of a box is made", code == 0, output)
    command = "baluarte box run twin -- /bin/sh -c 'cat /usr/local/new /data/more; rm /usr/local/new; ls /srv/volume 2> /dev/null; true'"
    code, output = machine.run(command)
    expect("it has the same in it, and no volume", output == "newmore", (code, output))
    expect("and is another one", web(machine, "cat /usr/local/new")[1] == "new")
    numbers = machine.check("cat /var/lib/baluarte/box/{web,twin}/number; ls /var/lib/baluarte/box/twin").split()
    expect("with its own number and none of the rest", numbers[0] != numbers[1] and "service" not in numbers, numbers)
    machine.check("baluarte box remove twin --yes")
    machine.check("baluarte box volume web mine --off")
    code, output = machine.run("baluarte box back web fine")
    expect("a volume that it gave away stays", code == 0 and "mine stays" in output and runs_again(machine), output)
    machine.check("baluarte box save web fine --off && baluarte box volumes --remove mine")
    left = machine.check("ls -A /var/lib/baluarte/moment /var/lib/machines")
    expect("forgotten, nothing of it is there", ".new" not in left and "fine" not in left, left)


def renewed(machine):
    """The box of an image gets the next system, and what it keeps is as before."""
    found = web(machine, "ls -d '/var/not there' && cat /data/first")[1]
    expect("the folders that the image keeps are there", found == "/var/not there\nnew", found)
    script = "mkdir -p /srv/mine; echo note > /srv/mine/note; echo more > /data/more; chmod 600 /data/more; touch /lost"
    expect("the box writes", (result := web(machine, script))[0] == 0, result)
    for wrong in ("/srv/nothing", "srv/mine", "/srv/../etc", "/bin"):
        code, output = machine.run(f"baluarte box keep web {wrong}")
        expect(f"it cannot keep {wrong}", code == 1, output)
    machine.check("baluarte box keep web /srv/mine")
    before = process(machine, "sleep 8765")
    code, output = machine.run("baluarte box renew web")
    same = before and process(machine, "sleep 8765") == before
    expect("without a newer image nothing happens", code == 0 and "newest" in output and same, output)

    # Where the box keeps a folder, this one has a link to the files of the machine.
    publish(b"hostile", {"srv": "/etc"})
    code, output = machine.run("baluarte box renew web")
    found = web(machine, "cat /usr/local/new /srv/mine/note /data/more; ls /lost")[1]
    right = code == 1 and "stays as it was" in output and found == "newnote\nmore\n/lost"
    expect("a system that leads out of the box is refused, and the box stays", right, f"{output} {found}")
    left = machine.check("ls -A /etc/mine /var/lib/machines 2> /dev/null; true")
    expect("nothing of it stays, here or in /etc", ".new" not in left and "note" not in left, left)

    # One whose program ends with an error. The box goes back, and what the box keeps too.
    machine.check("baluarte box volume web mine /srv/volume && baluarte box stop web")
    machine.check("systemctl start baluarte-box@web")
    web(machine, "chmod 777 /srv/volume; echo before > /srv/volume/note; chmod 666 /srv/volume/note")
    publish(b"broken", {"start": b"#!/bin/sh\necho after > /srv/volume/note\nexit 3\n"})
    code, output = machine.run("baluarte box renew web")
    found = web(machine, "cat /usr/local/new /srv/mine/note /data/more; ls /lost")[1]
    right = code == 1 and "did not hold" in output and found == "newnote\nmore\n/lost"
    expect("a system whose service fails goes back by itself", right, f"{output} {found}")
    expect("and its volume too", (note := web(machine, "cat /srv/volume/note")[1]) == "before", note)
    listed = machine.check("baluarte box volumes")
    expect("which is on the list", "mine" in listed and listed.endswith("web"), listed)
    expect("and the old service runs", runs_again(machine))
    returns(machine)
    machine.check("baluarte box auto web")
    machine.check("systemctl start baluarte-box-renew.service")
    listed = machine.check("baluarte box list")
    right = "renews itself, went back from a newer one" in listed
    expect("by itself it does not try that one again", right and web(machine, "ls /lost")[0] == 0, listed)
    expect("it looks every day", machine.run("systemctl is-active baluarte-box-renew.timer")[0] == 0)

    before = runs_again(machine)
    publish(b"newer")
    machine.check("systemctl start baluarte-box-renew.service")
    output = machine.check("journalctl -b -u baluarte-box-renew --no-pager --output=cat")
    expect("the newer one comes", "is new, with what it keeps: /data /srv/mine /var/not there" in output, output)
    found = web(machine, "cat /usr/local/new /data/first /srv/mine/note /data/more; stat -c %a /data/more")[1]
    expect("the system is new, and what it keeps is as before", found == "newernewnote\nmore\n600", found)
    expect("the rest is gone", web(machine, "ls /lost")[0] != 0)
    runs = runs_again(machine)
    expect("its service runs again, as another process", runs and runs != before, runs)
    expect("nothing is left of the one that failed", "went back" not in machine.check("baluarte box list"))
    machine.check("baluarte box remove web --yes")


# What somebody has next to a program. The image has a link from /out to its /etc, and the folder one to the /etc of
# whoever follows it.
DOCKERFILE = """# syntax=docker/dockerfile:1
ARG BASE=localhost:5000/test/web
FROM $BASE:1 AS build
ARG WORD=none
USER root
WORKDIR /src
COPY . .
RUN [ ! -e secret ] && echo "$WORD by $(id -u) in $PWD, $(cat text)" > made && touch /tmp/left
RUN <<END
#!/usr/bin/bash
ls /tmp/left > /dev/null && [[ $0 == /tmp/* ]] && chmod 750 made
END

FROM build AS broken
RUN exit 7

FROM localhost:5000/test/web:1
WORKDIR /srv/deep/er
COPY --from=build --chown=web /src/made ./
COPY links /
COPY text /way/through
COPY <<END /etc/settings
who is $WHO
END
ENV WHO=cook
USER root
RUN chmod 1777 /tmp
USER web
RUN id -u > /tmp/me
USER root
RUN mkdir /run/state && cat /tmp/me > /run/state/me
USER web
VOLUME /srv/own
CMD ["what", "the file says"]
"""

# What the first step writes is never the same twice.
TWICE = """FROM localhost:5000/test/web:1
WORKDIR /srv/deep/er
USER root
RUN cat /proc/sys/kernel/random/uuid > /when && mkdir /run/kept && cat /when > /run/kept/when
COPY text /text
RUN [ -e /run/kept/when ]
"""


def baked(machine):
    """A box from a Dockerfile, with two stages and a third one that nobody asks for."""

    def write(name, text):
        machine.check(f"mkdir -p /srv/app && printf %s {shlex.quote(text)} > /srv/app/{name}")

    def left():
        return machine.check("ls -A /var/lib/machines /var/lib/baluarte/box /run/systemd/nspawn")

    def cook(script):
        script = shlex.quote(f"cd /srv/deep/er; {script}")
        return machine.run(f"baluarte box run cook -- /bin/sh -c {script}")[1]

    for name, text in {"Dockerfile": DOCKERFILE, "text": "one", "secret": "x", ".dockerignore": "secret\n"}.items():
        write(name, text)
    machine.check("mkdir -p /srv/app/links && ln -s /etc /srv/app/etc && ln -s /etc /srv/app/links/way")
    before = left()
    write("Twice", TWICE)
    machine.check("baluarte box create cook --from /srv/app --file Twice", 300)
    first = cook("cat /when")
    write("text", "other")
    code, output = machine.run("baluarte box renew cook", 300)
    found = cook("cat /when /run/kept/when /text")
    right = code == 0 and len(first) == 36 and found == f"{first}\n{first}\nother"
    expect("a step that ran today does not run again", right, f"{output} {first} {found}")
    machine.check("touch --date=-2day /var/cache/baluarte/step/* && baluarte box renew cook", 300)
    second = cook("cat /when")
    expect("but one that ran the day before does", len(second) == 36 and second != first, second)
    machine.check("baluarte box renew cook --fresh", 300)
    expect("and so does everything for whoever asks", cook("cat /when") not in (first, second))
    write("text", "one")
    machine.check("baluarte box remove cook --yes")
    code, output = machine.run("cd /srv/app && baluarte box create cook --from . --target broken", 300)
    right = code == 1 and "Dockerfile: line 15, RUN: it ended with 7" in output
    expect("a step that fails says where, and leaves nothing", right and left() == before, f"{output} {left()}")
    write("Trap", "FROM scratch\nCOPY etc/shadow /shadow\n")
    code, output = machine.run("baluarte box create cook --from /srv/app --file Trap", 300)
    right = code == 1 and "there is no etc/shadow" in output and left() == before
    expect("a link in the folder does not lead out of it", right, f"{output} {left()}")

    code, output = machine.run("baluarte box create cook --from /srv/app --arg WORD=first", 300)
    expect("a Dockerfile becomes a box", code == 0 and "Box cook is ready" in output, output)
    expect("its stages are gone", "0-" not in left() and "cook" in left(), left())
    found = cook("cat made; stat -c '%u %a' made; ls /src /tmp/left")
    right = found.startswith("first by 0 in /src, one\n101 750\n") and found.count("No such file") == 2
    expect("it has what the last stage took, and nothing else of the first", right, found)
    found = cook("cat /etc/through /etc/settings /run/state/me")
    expect("a link in the box leads to the box", found == "onewho is somebody\n101", found)
    expect("and not to the machine", machine.run("ls /etc/through /etc/settings")[0] != 0)
    machine.check("baluarte box service cook")
    runs_again(machine)
    said = machine.check("journalctl -b -u baluarte-box@cook --no-pager --output=cat")
    right = "it runs as 101 for cook with what the file says at /var/web" in said
    expect("its program runs as the file says", right, said)
    mode = machine.check("stat -c %a /var/lib/baluarte/box/cook/how")
    expect("only root reads the arguments", mode == "600", mode)

    cook("echo mine > /srv/own/note")
    write("text", "two")
    code, output = machine.run("baluarte box renew cook", 300)
    found = cook("cat made /srv/own/note")
    right = code == 0 and found == "first by 0 in /src, two\nmine"
    expect("it is made again, with the same arguments and what it keeps", right, f"{output} {found}")
    machine.check("baluarte box remove cook --yes")

    write("compose.yaml", "services: {cook: {image: mine, build: {context: ., args: {WORD: third}}}}")
    code, output = machine.run("cd /srv/app && baluarte compose up", 300)
    found = cook("cat made")
    expect("a compose file can name the folder", code == 0 and found == "third by 0 in /src, two", f"{output} {found}")
    write("text", "three")
    output = machine.check("cd /srv/app && baluarte compose up")
    expect("it is made once", "as the file says" in output and "two" in cook("cat made"), output)
    code, output = machine.run("cd /srv/app && baluarte compose up --build", 300)
    expect("and again for --build", code == 0 and "three" in cook("cat made"), output)
    machine.check("cd /srv/app && baluarte compose down --yes")
    expect("nothing of it stays", left() == before, left())


# As somebody writes it for Docker, with what differs between the two on purpose.
COMPOSE = """
services:
  my_app:
    image: localhost:5000/test/web:1
    restart: unless-stopped
    command: ["one", "it's two"]
    environment:
      WHO: ${WHO:-nobody}
    volumes: ["files:/data", "./conf:/etc/app:ro", "./new:/new"]
    depends_on: [store]
    secrets: [word]
  store:
    image: localhost:5000/test/web:1
    container_name: the_store
    user: "0"
    entrypoint: systemd-socket-activate --accept --inetd --listen=80 --listen=81 /bin/sh -c 'echo the store'
    volumes: [{type: volume, source: files, target: /data, read_only: true}]
    ports: ["8080:80"]
    cpus: 0.5
    mem_limit: 256m
volumes:
  files:
secrets:
  word: {file: ./conf/settings}
"""


def composed(machine):
    """A file that describes two programs and what they share becomes two boxes."""

    def write(name, text):
        machine.check(f"mkdir -p /srv/blog/conf && printf %s {shlex.quote(text)} > /srv/blog/{name}")

    def compose(words, timeout=120):
        return machine.run(f"cd /srv/blog && baluarte compose {words}", timeout)

    def app(script):
        return machine.run(f"baluarte box run my-app -- /bin/sh -c {shlex.quote(script)}")

    def said_by_app(text):
        end = time.monotonic() + 20
        while time.monotonic() < end and text not in (
            said := machine.check("journalctl -b -u baluarte-box@my-app --no-pager --output=cat")
        ):
            time.sleep(0.5)
        return said

    write("compose.yaml", COMPOSE.replace("restart:", "privileged: true\n    restart:"))
    code, output = compose("up")
    left = machine.check("ls /var/lib/baluarte/box")
    expect("a file that opens the machine is refused", code == 1 and "privileged" in output and left == "den", output)

    write("compose.yaml", COMPOSE)
    write(".env", "WHO='made up'\n")
    write("conf/settings", "color = red")
    code, output = compose("show")
    left = machine.check("ls /var/lib/baluarte/box")
    wanted = ["box create my-app --from localhost:5000/test/web:1", "box set my-app WHO\n", "box reach my-app store",
              "box service my-app --arguments -- one 'it'\\''s two'"]  # fmt: skip
    right = all(text in output for text in wanted) and "made up" not in output and left == "den"
    expect("it shows its commands, without values, and does nothing", code == 0 and right, output)

    code, output = compose("up", 300)
    expect("it makes the boxes", code == 0 and "my-app is on" in output and "store is on" in output, output)
    said = said_by_app("it runs as")
    right = "it runs as 101 for made up with one it's two at /var/web" in said
    expect("the program has its own user, its variables and other arguments", right, said)
    said = [said for _ in range(12) if (said := app("exec 3<> /dev/tcp/the_store/80 && cat <&3")[1]) == "the store"
            or time.sleep(0.5)]  # fmt: skip
    expect("it reaches the other one by its other name", said, app("cat /etc/hosts; ls /run/box")[1])
    said = app("exec 3<> /dev/tcp/store/81 && cat <&3")[1]
    expect("and at every port", said == "the store", said)
    expect("which is there for those outside", (said := reached()) == "the store", said)
    code, output = app("cat /data/first /etc/app/settings; touch /data/made /new/made; touch /etc/app/made")
    right = code != 0 and "newer" in output and "color = red" in output and "Read-only" in output
    expect("a volume starts with the files of the image, and settings are only read", right, output)
    said = app("cat /run/secrets/word; echo x > /run/secrets/word")[1]
    expect("and so is a secret", "color = red" in said and "Read-only" in said, said)
    other = machine.run("baluarte box run store -- /bin/sh -c 'ls /data; touch /data/more'")
    expect("the other one sees them and cannot write", "made" in other[1] and "Read-only" in other[1], other)
    found = machine.check("stat -c '%u %n' /var/lib/baluarte/volume/blog.*; stat -c %a /var/lib/baluarte/volume")
    expect("only root of the machine gets at the volumes", found.endswith("700") and "blog.new" in found, found)
    refused(machine, "a box that is not in the file reaches none of them",
            f"echo > /dev/tcp/10.213.{machine.check('cat /var/lib/baluarte/box/store/number')}.2/80")  # fmt: skip
    limits = machine.check("systemctl show --property=CPUQuotaPerSecUSec,MemoryMax baluarte-box@store")
    expect("it has its limits", "=500ms" in limits and f"={256 << 20}" in limits, limits)

    unit = "systemctl show --property=InvocationID --value baluarte-box@{}"
    before = [machine.check(unit.format(name)) for name in ("my-app", "store")]
    code, output = compose("up")
    same = before == [machine.check(unit.format(name)) for name in ("my-app", "store")]
    expect("a second time it changes nothing", same and output.count("as the file says") == 2, output)
    write(".env", "WHO='another one'\n")
    code, output = compose("up")
    after = [machine.check(unit.format(name)) for name in ("my-app", "store")]
    right = code == 0 and after[0] != before[0] and after[1] == before[1]
    expect("what changed starts again, and nothing else", right, f"{output} {before} {after}")
    expect("with what is new", "for another one with" in (said := said_by_app("for another one")), said)
    listed = machine.check("baluarte compose list")
    expect("the project is on the list", listed == "blog: my_app (my-app), store (store)", listed)

    code, output = compose("down")
    expect("nothing goes without a yes", code == 1 and "--yes" in output and app("true")[0] == 0, output)
    code, output = compose("down --yes")
    left = machine.check("ls /var/lib/baluarte/box; baluarte box volumes")
    expect("the boxes go, and the volumes stay", code == 0 and "store" not in left and "blog.files" in left, left)
    code, output = compose("up", 300)
    expect("they come back with their files", app("ls /data/made /new/made")[0] == 0, output)
    code, output = compose("down --volumes --yes")
    left = machine.check("ls /var/lib/baluarte/box /var/lib/baluarte/volume")
    expect("until somebody wants those gone too", code == 0 and "blog" not in left, f"{output} {left}")
    write("compose.yaml", "services: {ends: {image: 'localhost:5000/test/web:1', entrypoint: [sh, -c, exit 3]}}")
    code, output = compose("up", 300)
    listed = machine.check("baluarte box list | grep '^ends '")
    right = "ends ended, and starts again" in output or "ends is on, after it ended" in output
    expect("it says when a program does not stay", code == 0 and right, f"{output} {listed}")
    machine.check("cd /srv/blog && baluarte compose down --yes && systemctl stop registry.socket registry.service")


def goes(machine):
    machine.check("baluarte box remove den --yes")
    left = machine.check("ls -A /var/lib/machines /var/lib/baluarte/{box,job}; baluarte box list; "
                         "ls /run/systemd/nspawn")  # fmt: skip
    expect("nothing of a removed box stays", "den" not in left, left)
    expect("and its job ended", not (runs := process(machine, "sleep 6543")), runs)
    failed = machine.check("systemctl --failed --no-legend --plain")
    expect("nothing failed", not failed, failed)


server = ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
# What QEMU calls the host.
address = f"http://10.0.2.2:{server.server_port}"
# A second network, on which somebody outside reaches port 8080 of the machine as this one of ours.
with socket.create_server(("127.0.0.1", 0)) as free:
    outside = free.getsockname()[1]
network = ["-nic", f"user,model=virtio-net-pci,net=10.0.3.0/24,hostfwd=tcp:127.0.0.1:{outside}-:8080"]
with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(8 * GIB)
    with Machine([(disk, "virtio")], network=True, extra=network) as machine:
        expect("the machine starts", (state := machine.ready()) == "running", state)
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done")
        seed = machine.check(PACK.replace("URL", address)).split()[0]
        print(f"a system of {len(FILES['/seed']) >> 10} KiB", flush=True)
        comes(machine, address, seed)
        for step in (
            holds,
            shares,
            agent,
            jobs,
            people,
            limits,
            images,
            private,
            together,
            renewed,
            baked,
            composed,
            six,
            ports,
            stays,
            goes,
        ):
            print(step.__name__, flush=True)
            step(machine)
print(f"{len(WRONG)} wrong", *WRONG, sep="\n")
sys.exit(bool(WRONG))
