"""Updates a machine over the network, and goes back. Usage: test_machine_release.py <image> [<update>]

A server on this computer takes the place of GitHub, with a release that image/release.sh made and signed with a key of
this test. First come releases that a machine must refuse without touching its free slot, then a connection that breaks,
then the good one, which has to start, and then the way back.

`update` is the folder update/ of a build of another, newer version. Without it, the files of the image itself get
the next version and partitions with other names, and so the machine starts from its other slot.
"""

import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import uuid
from datetime import datetime, timedelta, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from machine import Machine  # noqa: E402

# The key of the project is not here to sign with, so the machine is told to trust that of the test. Only root can do
# that, and only until the next start.
SETUP = """mkdir -p /run/test && cd /run/test
echo '{signer}' > signers
printf 'ADDRESS=http://10.0.2.2:{port}\\nCHANNEL=alpha\\n' > settings
mount --bind signers /usr/lib/baluarte/release.pub
mount --bind settings /usr/lib/baluarte/update.conf
for i in $(seq 100); do grep -qs '10[.]0[.]2[.]15' /proc/net/fib_trie && break; sleep 0.1; done
"""
# How many partitions are free, when the service that writes them last ran, and what there is to start.
SLOTS = """echo $(lsblk --noheadings --output PARTLABEL | grep -cx _empty) \
$(systemctl show --value --property=InactiveExitTimestampMonotonic update.service) \
$(find /efi/EFI/Linux -name '*.efi' -printf '%f\\n' | sort)"""
RUNNING = "basename $(bootctl --print-stub-path)"


class Server(http.server.ThreadingHTTPServer):
    """Serves `folder`, from the middle of a file when asked to. No answer gets past the middle of the file `cut`."""

    def __init__(self, folder):
        super().__init__(("127.0.0.1", 0), Handler)
        self.folder, self.cut, self.asked = folder, None, []
        threading.Thread(target=self.serve_forever, daemon=True).start()


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = self.server.folder / self.path.lstrip("/")
        if not path.is_file():
            return self.send_error(404)
        size, wanted = path.stat().st_size, re.fullmatch(r"bytes=(\d+)-", self.headers.get("Range", ""))
        start = int(wanted[1]) if wanted else 0
        self.server.asked.append((path.name, start))
        if wanted and start >= size:
            return self.send_error(416)
        self.send_response(206 if wanted else 200)
        self.send_header("Content-Length", str(size - start))
        if wanted:
            self.send_header("Content-Range", f"bytes {start}-{size - 1}/{size}")
        self.end_headers()
        end = size // 2 if path.name == self.server.cut else size
        with path.open("rb") as file:
            file.seek(start)
            while (left := end - file.tell()) > 0:
                self.wfile.write(file.read(min(left, 1 << 20)))

    def log_message(self, *_):
        pass


def one(folder, ending):
    (path,) = Path(folder).glob(f"*{ending}")
    return path


def version_of(update):
    return one(update, ".efi").stem.removeprefix("baluarte_")


def next_version(update, target):
    """Copies the files of a version as those of the next one, for partitions with names of their own."""
    old = version_of(update)
    *first, last = old.split(".")
    new = ".".join([*first, str(int(last) + 1).zfill(len(last))])
    kernel = one(update, ".efi").read_bytes()
    target.mkdir()
    for ending in (".root.raw", ".verity.raw"):
        path = one(update, ending)
        name, other = path.name.removesuffix(ending).rpartition("_")[2], str(uuid.uuid4())
        assert name.encode() in kernel, f"the kernel does not name the partition {name}"
        kernel = kernel.replace(name.encode(), other.encode())
        shutil.copy(path, target / f"baluarte_{new}_{other}{ending}")
    if len(new) == len(old):  # The boot loader reads the version here before it looks at the name.
        kernel = kernel.replace(f"VERSION_ID={old}".encode(), f"VERSION_ID={new}".encode())
    (target / f"baluarte_{new}.efi").write_bytes(kernel)


def new_key(path):
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", path], check=True)
    return " ".join(Path(f"{path}.pub").read_text().split()[:2])


def sign(channel, key):
    (channel / "SHA256SUMS.sig").unlink(missing_ok=True)
    command = ["ssh-keygen", "-q", "-Y", "sign", "-f", key, "-n", "baluarte-release", channel / "SHA256SUMS"]
    subprocess.run(command, check=True, stderr=subprocess.DEVNULL)


def release(image, update, folder, key, signers):
    """What image/release.sh makes of these files. The whole disk is for people, so a small one does here."""
    build = folder / "build"
    build.mkdir()
    shutil.copytree(update, build / "update")
    (build / "baluarte.raw").write_bytes(bytes(1 << 20))
    beside = image.parent if (image.parent / "cmdline").exists() else image.parent.parent
    for name in ("cmdline", "system.manifest"):
        shutil.copy(beside / name, build)
    command = [HERE / "release.sh", build, key]
    subprocess.run(command, check=True, env={**os.environ, "SIGNERS": str(signers)}, stdout=subprocess.DEVNULL)
    return build / "release"


class Site:
    """The two folders of the server: the list of the newest version, and the files of that version."""

    def __init__(self, folder, made, key):
        self.folder, self.made, self.key = folder, made, key
        self.version = version_of(made)
        self.channel, self.files = folder / "alpha", folder / f"v{self.version}"

    def restore(self):
        shutil.rmtree(self.folder, ignore_errors=True)
        self.channel.mkdir(parents=True)
        for name in ("SHA256SUMS", "SHA256SUMS.sig"):
            shutil.copy(self.made / name, self.channel)
        shutil.copytree(self.made, self.files, copy_function=os.link)

    def head(self, sign_again=True, **fields):
        path = self.channel / "SHA256SUMS"
        text = path.read_text()
        for field, value in fields.items():
            text, times = re.subn(rf"^# {field}: .*$", f"# {field}: {value}", text, flags=re.MULTILINE)
            assert times == 1, field
        path.write_text(text)
        if sign_again:
            sign(self.channel, self.key)

    def spoil(self, ending, change):
        path = one(self.files, ending)
        data = bytearray(path.read_bytes())
        path.unlink()  # It is the same file as the good one, under another name.
        path.write_bytes(change(data))


def flip(data):
    data[len(data) // 2] ^= 1
    return data


def halve(data):
    return data[: len(data) // 2]


def main(image, update=None):
    image = Path(image).resolve()
    wrong = 0

    def check(name, good, said=""):
        nonlocal wrong
        wrong += not good
        print(f"{'ok' if good else 'WRONG':<6}{name}: {said}", flush=True)

    # Beside the image, because that is where there is room.
    # The key is elsewhere: image/release.sh takes none from the folder of the project.
    with tempfile.TemporaryDirectory(dir=image.parent) as temp, tempfile.TemporaryDirectory() as safe:
        folder = Path(temp)
        if update is None:
            update = folder / "next"
            next_version(image.parent / "update", update)
        old, key, stranger, signers = (
            version_of(image.parent / "update"),
            *(Path(safe, n) for n in ("key", "bad", "who")),
        )
        signer = f'baluarte namespaces="baluarte-release" {new_key(key)}'
        signers.write_text(signer + "\n")
        new_key(stranger)
        made = release(image, Path(update), folder, key, signers)
        site = Site(folder / "site", made, key)
        new, root = site.version, one(made, ".root.raw")
        bill = json.loads(one(made, ".cdx.json").read_text())
        names = {part["name"] for part in bill["components"]}
        check("the list of packages", "systemd" in names, f"{len(names)} names")

        now = datetime.now(timezone.utc)
        yesterday, past = f"{now - timedelta(days=1):%F}", ".".join(["1", *old.split(".")[1:]])
        cases = [
            # Name, what is done to the release, the exit code and what the person has to be told.
            ("signed by a stranger", lambda: sign(site.channel, stranger), 1, "not signed by a key"),
            ("changed after signing", lambda: site.head(sign_again=False, version=f"{new}.1"), 1, "not signed by"),
            ("the other edition", lambda: site.head(product="baluarte-guest"), 1, "is for baluarte-guest"),
            ("a list that ended", lambda: site.head(expires=yesterday), 1, f"ended on {yesterday}"),
            ("an older version", lambda: site.head(version=past), 0, "nothing newer"),
            ("an older list", lambda: site.head(signed=yesterday), 1, "has seen the one of"),
            ("a changed byte", lambda: site.spoil(".root.raw", flip), 1, "is not the file that was signed"),
            ("half a file", lambda: site.spoil(".verity.raw", halve), 1, "is not the file that was signed"),
            ("no list", lambda: (site.channel / "SHA256SUMS").unlink(), 1, "did not come from"),
        ]  # fmt: skip

        disk = folder / "disk.raw"
        # Mostly holes: written out they would take eight times the space. The rest is room for what the machine keeps.
        subprocess.run(["cp", "--sparse=always", "--reflink=auto", image, disk], check=True)
        os.truncate(disk, disk.stat().st_size + (4 << 30))
        server = Server(site.folder)
        setup = SETUP.format(signer=signer, port=server.server_address[1])
        with Machine([(disk, "virtio")], network=True, memory=4096) as machine:

            def restart(version):
                """Starts again, and waits until that version is one that has proved itself."""
                machine.check("systemctl reboot --no-block")
                state = machine.ready()
                running = machine.check(RUNNING)
                kept = f"for i in $(seq 90); do [ -e /efi/EFI/Linux/baluarte_{version}.efi ] && break; sleep 1; done; "
                entries = machine.check(kept + "ls /efi/EFI/Linux")
                right = re.fullmatch(rf"baluarte_{re.escape(version)}(\+.*)?\.efi", running)
                check(f"starts {version}", right and f"baluarte_{version}.efi" in entries.split(),
                      f"{state}, {running}, of {entries.split()}")  # fmt: skip

            print(machine.ready())
            check("the timer", machine.run("systemctl is-active baluarte-update.timer")[0] == 0)
            # The one question to the real address. The answer may be that nothing is there, but it has to come over
            # TLS, or the machine does not know the certificates of the world.
            said = machine.run("baluarte update --check")[1]
            check("the real address", "curl:" not in said or "error: 404" in said, said)
            machine.check(setup)
            before = machine.check(SLOTS)
            check("one free slot", before == f"2 0 baluarte_{old}.efi", before)

            for name, spoil, wanted, words in cases:
                site.restore()
                spoil()
                code, said = machine.run("baluarte update", 300)
                slots = machine.check(SLOTS)
                check(name, code == wanted and words in said and slots == before, f"{code}, {said!r}, {slots}")

            # A list or a file that somebody changed is worth a warning. One that is old, or not there, is not.
            count = "journalctl --namespace=watch --sync; journalctl --namespace=watch --quiet --output=cat "
            warned = machine.check(count + "BALUARTE_SIGNAL=update-refused | wc -l")
            changed = sum(words.startswith(("not signed", "is not the file")) for *_, words in cases)
            check("warns of the changed ones alone", warned == str(changed), f"{warned} warnings, {changed} changed")

            site.restore()
            code, said = machine.run("baluarte update --check")
            good = code == 0 and new in said and machine.check(SLOTS) == before
            check("a look", good and root.name not in {name for name, _ in server.asked[-2:]}, said)

            # The case of half a file has left this one there, and it was good.
            machine.check("rm /var/lib/baluarte/update/baluarte_*")
            half, server.cut = root.stat().st_size // 2, root.name
            code, said = machine.run("baluarte update", 300)
            slots = machine.check(SLOTS)
            check("a connection that breaks", code == 1 and slots == before, f"{code}, {said!r}")
            server.cut = None
            server.asked.clear()
            code, said = machine.run("systemctl start baluarte-update.service; cat /run/motd.d/*", 300)
            slots = machine.check(SLOTS)
            starts = [start for name, start in server.asked if name == root.name]
            right = starts == [half] and slots == before and "ready" in said
            check("goes on from there, and waits for a person", right,
                  f"asked from {starts}, half is {half}; {said!r}")  # fmt: skip
            owner = machine.check("stat --format=%u /var/lib/baluarte/update/SHA256SUMS")
            check("root did not download it", owner != "0", owner)

            server.asked.clear()
            code, said = machine.run("baluarte update", 300)
            again = [name for name, _ in server.asked if not name.startswith("SHA256SUMS")]
            entries = machine.check("ls /efi/EFI/Linux").split()
            check("the good one", code == 0 and not again and f"baluarte_{new}+3-0.efi" in entries, f"{code}, {said!r}")
            restart(new)

            print(machine.check("baluarte rollback"))
            restart(old)
            machine.check(setup)
            code, said = machine.run("baluarte update")
            check("does not come back by itself", code == 0 and "went back" in said, said)
            print(machine.check("baluarte rollback"))
            restart(new)
    return wrong > 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
