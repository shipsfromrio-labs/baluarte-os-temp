"""Tries every way into the edition for machines, and those that must not be one. Usage: test_machine_login.py <image>

Three machines start. The first has no answers: SSH must not listen, no account may have a password, and the console
asks for the first user, whom this test then types in on the serial line. The second gets its answers from its host. The
third stands in a cloud, which this file plays as well: QEMU starts it with --cloud for each question.

What some parts catch, by the change that makes them fail:
- "nobody from outside": sshd.service.d/10-key.conf without its condition;
- "no password from the factory": a package whose account comes with an empty one;
- "the screen asks too", and no question at all: a getty that stays masked, or without its drop-in;
- "strangers": sshd_config.d/10-baluarte.conf that sshd does not read, or reads after another file;
- "root needs the password": a polkit that does not start or lets everybody through;
- the second password on the console never asked for: no 40-baluarte.rules;
- "after a power cut": a setup that cannot start over;
- "once": a setup.service that runs again at the next start.
"""

import contextlib
import json
import os
import pty
import re
import select
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402

GOOD, BAD = "correct horse battery", "wrong horse battery"
CLOUD_IP = "169.254.169.254"
ROOT = "run0 --background= sh -c 'echo I am $(id -u)'"
failures = []


def serve_cloud(answers):
    """Answers over HTTP, like the metadata service of OpenStack, for as long as whoever asks stays on the line.

    systemd asks from the same port each time. QEMU does not take a third connection from it, so there has to be one.
    """
    while question := sys.stdin.readline().split(" "):
        if len(question) < 2:
            return
        while sys.stdin.readline().strip():
            pass
        body = json.loads(Path(answers).read_text(encoding="utf-8")).get(question[1])
        status = "404 Not Found" if body is None else "200 OK"
        body = body or ""
        sys.stdout.write(f"HTTP/1.1 {status}\r\nContent-Length: {len(body)}\r\n\r\n{body}")
        sys.stdout.flush()


def report(name, good, detail=""):
    print(f"{'ok  ' if good else 'BAD '} {name}{f': {detail}' if detail or not good else ''}", flush=True)
    if not good:
        failures.append(name)


def free_port():
    with socket.socket() as link:
        link.bind(("127.0.0.1", 0))
        return link.getsockname()[1]


def banner(port, timeout):
    """What answers at `port` within `timeout` seconds. QEMU itself takes every connection and then hangs up."""
    end = time.monotonic() + timeout
    while True:
        with contextlib.suppress(OSError), socket.create_connection(("127.0.0.1", port), timeout=5) as link:
            if said := link.recv(100):
                return said.decode(errors="replace").strip()
        if time.monotonic() > end:
            return ""
        time.sleep(0.5)


def ssh(port, user, key, *command, options=()):
    """The command that logs in with `key` alone, and asks nothing."""
    settings = ["StrictHostKeyChecking=no", "UserKnownHostsFile=/dev/null", "IdentitiesOnly=yes", "ConnectTimeout=20"]
    words = [word for setting in [*settings, "LogLevel=ERROR", *options] for word in ("-o", setting)]
    return ["ssh", "-F", "none", "-p", str(port), "-i", str(key), *words,
            f"{user}@127.0.0.1", *command]  # fmt: skip


def run(command):
    done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120, check=False)
    return done.returncode, (done.stdout + done.stderr).strip()


def talk(command, password, timeout=60):
    """Runs `command` on a terminal, types `password` whenever it is asked for, and returns how often and what came."""
    pid, terminal = pty.fork()
    if pid == 0:
        os.execvp(command[0], command)
    said, asked, end = "", 0, time.monotonic() + timeout
    while time.monotonic() < end:
        if not select.select([terminal], [], [], 1)[0]:
            continue
        try:
            part = os.read(terminal, 4096).decode(errors="replace")
        except OSError:
            break
        if not part:
            break
        said += part
        while len(re.findall(r"[Pp]assword: ?", said)) > asked:
            asked += 1
            time.sleep(0.3)
            os.write(terminal, f"{password}\n".encode())
    with contextlib.suppress(ProcessLookupError):
        os.kill(pid, 9)
    os.waitpid(pid, 0)
    os.close(terminal)
    return asked, said.replace("\r", "")


def copy(image, folder, name):
    """A disk of its own for one machine, with room for the state."""
    disk = Path(folder) / name
    subprocess.run(["cp", "--sparse=always", image, disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(disk.stat().st_size + 4 * 2**30)
    return [(disk, "virtio")]


def first_console(image, folder, key, public):
    port = free_port()
    with Machine(copy(image, folder, "stranger"), ssh=port) as machine:
        console = machine.console
        console.wait("^Keyboard.*: the one of the US[.] ")
        report("the console asks", True)
        report("a machine without a user is a whole one", (state := machine.ready()) == "running", state)
        report("nobody from outside", not (said := banner(port, 5)), said)
        open_accounts = machine.run("grep -v '^[^:]*:[!*]' /etc/shadow | cut -d : -f 1")[1]
        report("no password from the factory", not open_accounts, open_accounts)
        report("the screen asks too", machine.check("systemctl is-active getty@tty1.service") == "active")

        console.send("br\n")
        console.wait(r"there are:.* br-abnt2\b")
        console.wait("^Keyboard.*: the one of the US[.] ")
        console.send("br-abnt2\n")
        console.wait("^User name: ")
        said = machine.run("dumpkeys | grep -c -E 'ccedilla|U[+]00e7'; cat /etc/vconsole.conf")[1]
        report("the keyboard counts before the password", not said.startswith("0") and "KEYMAP=br-abnt2" in said, said)
        for wrong in ["Ana", "root", "../ana"]:
            console.send(f"{wrong}\n")
            console.wait("^(a user name starts|root is a name of the system)")
            console.wait("^User name: ")
        console.send("ana\n")
        for first, second in [("short", None), (GOOD, BAD), (GOOD, GOOD)]:
            console.wait("^Password: ")
            console.send(f"{first}\n")
            if second:
                console.wait("^The same password again: ")
                console.send(f"{second}\n")
        console.wait("^SSH key: ")
        console.send(f"{public[:40]}\n")
        console.wait("^SSH key: ")
        console.send(f"{public}\n")
        console.wait("login: ")
        report("no password on the screen", GOOD not in console.text and BAD not in console.text)

        console.send("ana\n")
        console.wait("Password: ")
        time.sleep(1)
        console.send(f"{GOOD}\n")
        time.sleep(2)
        console.send("echo I am $(id -un)\n")
        console.wait(r"I am ana\b")
        report("the first user logs in on the console", True)
        for _ in range(2):
            console.send(f"{ROOT}\n")
            console.wait("Password: ")
            # polkit asks first, and then throws away what was typed until it had turned the echo off. No person is that
            # fast.
            time.sleep(1)
            console.send(f"{GOOD}\n")
            console.wait(r"I am 0\b")
            # Until run0 ends, what is typed goes to the program that it runs.
            console.wait(r"~\]\$ ")
        report("and becomes root with the password, every time", True)
        code, said = run(ssh(port, "ana", key, "id -un")) if banner(port, 30) else (1, "SSH does not answer")
        report("and over SSH, without a restart", (code, said) == (0, "ana"), said)


def from_the_host(image, folder, key, other, public):
    port = free_port()
    hashed = subprocess.run(["openssl", "passwd", "-6", "-stdin"], input=GOOD, stdout=-1, text=True, check=True)
    answers = {
        "baluarte.user": "ana", "baluarte.password-hash": hashed.stdout.strip(), "baluarte.ssh-keys": public,
        "baluarte.hostname": "desk", "baluarte.timezone": "America/Sao_Paulo", "baluarte.keymap": "br-abnt2",
    }  # fmt: skip
    with Machine(copy(image, folder, "answered"), ssh=port, credentials=answers) as machine:
        state = machine.ready()
        report("a machine with answers starts whole", state == "running", state)
        banner(port, 30)
        code, said = run(ssh(port, "ana", key, "id -un; hostname=$(</proc/sys/kernel/hostname); echo $hostname"))
        report("the right key", (code, said) == (0, "ana\ndesk"), said)
        said = machine.check("readlink /etc/localtime; grep -h ^KEYMAP /etc/vconsole.conf; id -nG ana")
        wanted = "../usr/share/zoneinfo/America/Sao_Paulo\nKEYMAP=br-abnt2\nana wheel"
        report("zone, keyboard and groups", said == wanted, said)

        strangers = {
            "another key": ssh(port, "ana", other, "true"),
            "root": ssh(port, "root", key, "true"),
            "a password": ssh(port, "ana", other, "true", options=[
                "PreferredAuthentications=password,keyboard-interactive", "NumberOfPasswordPrompts=1"]),
        }  # fmt: skip
        for name, command in strangers.items():
            asked, said = talk(command, GOOD)
            report(f"strangers: {name}", asked == 0 and "Permission denied (publickey)" in said, said.strip()[-200:])
        # sshd has counted these failures, and turns the address away for some seconds.
        time.sleep(20)

        offered = machine.check("sshd -T | grep -Ei '^(kexalgorithms|macs|hostkey) '")
        weak = re.findall(r"nistp\d+|sha1|diffie\S*|umac-64\S*", offered)
        keys = machine.check("ls /etc/ssh/ | grep '^ssh_host_.*key$'")
        good = not weak and keys == "ssh_host_ed25519_key" and "x25519" in offered
        report("what sshd offers", good, f"{weak} {keys}")
        others = machine.check("systemctl list-units --plain --no-legend --state=listening '*ssh*'")
        report("SSH on no other socket", not others, others)

        shell = ssh(port, "ana", key)
        shell[1:1] = ["-tt"]
        asked, said = talk([*shell, ROOT], GOOD)
        report("the right password makes root over SSH", asked == 1 and "I am 0" in said, said[-300:])
        asked, said = talk([*shell, ROOT], BAD, timeout=20)
        report("root needs the password", asked >= 1 and "I am 0" not in said, said[-300:])
        code, said = run(ssh(port, "ana", key, "run0 --no-ask-password id -u"))
        report("and somebody to type it", code != 0, said)
        # Three wrong ones close the account for a while, for run0 and for the console.
        machine.check("faillock --user ana --reset")
        bits = machine.check("find / -xdev -type f -perm /6000")
        report("no program that makes root by itself", not bits, bits)
        names = "less nano ip ping ps top tmux"
        tools = f"""for name in {names}; do command -v $name > /dev/null || echo $name; done
            ping -c 1 -W 5 127.0.0.1 > /dev/null || echo ping fails; TERM=xterm-256color tput colors"""
        code, said = run(ssh(port, "ana", key, tools))
        report("the tools", (code, said) == (0, "256"), said)

        # The four files of users are written one after the other, and the mark is not there yet.
        machine.check("rm /var/lib/baluarte/setup.done; sed -i '/^ana:/d' /etc/shadow /etc/group")
        machine.check("systemctl restart setup.service && grep -q '^ana:[$]6[$]' /etc/shadow")
        code, said = run(ssh(port, "ana", key, "id -nG"))
        report("after a power cut", (code, said) == (0, "ana wheel"), said)

        # What the installer leaves, on a machine that is done: only the password has to go.
        machine.check("mkdir -p /var/lib/baluarte/setup && echo x > /var/lib/baluarte/setup/baluarte.password-hash")
        machine.check("systemctl restart setup.service")
        left = machine.check("ls /var/lib/baluarte/setup")
        report("the disk forgets the password", not left, left)

        machine.check("echo mine > /etc/hostname; sync")
        before = machine.check("cat /etc/ssh/ssh_host_ed25519_key.pub")
        machine.run("systemctl --no-block reboot")
        state = machine.ready()
        said = machine.check("cat /proc/sys/kernel/hostname; systemctl is-active setup.service || true")
        report("once", (state, said) == ("running", "mine\ninactive"), f"{state}, {said}")
        after = machine.check("cat /etc/ssh/ssh_host_ed25519_key.pub")
        banner(port, 30)
        code, said = run(ssh(port, "ana", key, "id -un"))
        report("the same machine after a restart", before == after and (code, said) == (0, "ana"), said)


def in_a_cloud(image, folder, key, public):
    port = free_port()
    # Whatever else somebody says there must reach no service of the system.
    data = [{"name": "baluarte.user", "text": "bia"}, {"name": "network.dns", "text": "192.0.2.1"}]
    answers = Path(folder) / "cloud.json"
    answers.write_text(json.dumps({
        "/1.0/meta-data/public-keys/0/openssh-key": f"{public}\n",
        "/1.0/meta-data/hostname": "web-1.internal",
        "/openstack/latest/user_data": json.dumps({"systemd.credentials": data}),
    }), encoding="utf-8")  # fmt: skip
    command = f"{sys.executable} {Path(__file__).resolve()} --cloud {answers}"
    # The network of QEMU moves to where clouds have this address, and a program answers there.
    card = f"virtio-net-pci,net=169.254.169.0/24,guestfwd=tcp:{CLOUD_IP}:80-cmd:{command}"
    maker = ["-smbios", "type=1,manufacturer=OpenStack Foundation"]
    with Machine(copy(image, folder, "cloud"), card=card, ssh=port, extra=maker) as machine:
        state = machine.ready()
        report("a machine in a cloud starts whole", state == "running", state)
        banner(port, 30)
        code, said = run(ssh(port, "bia", key, "id -un; echo $(</proc/sys/kernel/hostname)"))
        report("the key, the user and the name from the cloud", (code, said) == (0, "bia\nweb-1"), said)
        places = "/run/credstore /run/baluarte-cloud /run/systemd/imds/userdata"
        left = machine.run(f"find {places} -type f 2> /dev/null")[1]
        report("nothing else from the cloud is kept", not left, left)
        ask = f"timeout 5 bash -c 'echo > /dev/tcp/{CLOUD_IP}/80'"
        system, _ = machine.run(ask)
        person, said = run(ssh(port, "bia", key, ask))
        report("only the system asks the cloud", system == 0 and person != 0, f"{system}, {person}: {said}")


def main():
    image = sys.argv[1]
    with tempfile.TemporaryDirectory(dir=os.environ.get("RUNNER_TEMP")) as folder:
        key, other = Path(folder) / "key", Path(folder) / "other"
        for name in (key, other):
            subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "test", "-f", name], check=True)
        public = key.with_suffix(".pub").read_text(encoding="utf-8").strip()
        first_console(image, folder, key, public)
        from_the_host(image, folder, key, other, public)
        in_a_cloud(image, folder, key, public)
    print(f"{len(failures)} failed: {failures}" if failures else "every way in is one, and no other is")
    sys.exit(bool(failures))


if __name__ == "__main__":
    if sys.argv[1] == "--cloud":
        serve_cloud(sys.argv[2])
    else:
        main()
