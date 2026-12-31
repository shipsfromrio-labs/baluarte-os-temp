"""Liga e desliga o Secure Boot muitas vezes no mesmo disco, e mostra o que o TPM guarda antes de cada partida."""

import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine  # noqa: E402
from test_machine_disk import empty, install, stop, written  # noqa: E402
from test_machine_secureboot import ON, settings  # noqa: E402
from vm import BootFailed  # noqa: E402

PART = "$(blkid --match-token PARTLABEL=baluarte-state --output device)"
# O texto do LUKS2 começa em 4096. Só os nomes do que prende a chave, e nada da chave.
TOKENS = (
    f"dd if={PART} bs=4096 skip=1 count=3 status=none | tr -d '\\0' | "
    "grep -o -E '\"(type|keyslots|tpm2-pcrs|tpm2-pcr-bank|tpm2-policy-hash|tpm2-primary-alg)\":[^,]*' | tr '\\n' ' '"
)
IMAGE = Path(sys.argv[1]).resolve()


def again(machine, name):
    print(name, "|", machine.check(TOKENS), flush=True)
    print("  slots:", " ".join(machine.check(f"systemd-cryptenroll {PART}").split()), flush=True)
    begin = time.monotonic()
    machine.run("systemctl --no-block reboot")
    machine.ready()
    said = machine.check("journalctl -b --no-pager -o cat -t systemd-cryptsetup | tail -n 6")
    print(f"  opened after {time.monotonic() - begin:.0f} s, secure boot {machine.check(ON).strip()}", said, flush=True)
    for _ in range(60):
        if machine.run("test -e /var/lib/baluarte/secure-boot/restart")[0]:
            break
        time.sleep(1)
    print("  after:", machine.check(TOKENS), flush=True)


with tempfile.TemporaryDirectory(dir=IMAGE.parent) as temp:
    folder = Path(temp)
    stick, disk, tpm, mine = written(IMAGE, folder), empty(folder), folder / "tpm", settings(folder, "mine.fd")
    with Machine([(stick, "usb"), (disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        machine.ready()
        print(install(machine, encrypt="tpm2")[0], flush=True)
        stop(machine)
    with Machine([(disk, "nvme")], tpm=tpm, firmware=mine) as machine:
        print(machine.ready(), flush=True)
        try:
            for number in range(6):
                for verb in ("on", "off"):
                    code, said = machine.run(f"baluarte secure-boot {verb}")
                    print(number, verb, code, said, flush=True)
                    again(machine, f"{number} {verb}")
        except BootFailed as error:
            print("DID NOT OPEN", str(error)[-2500:], flush=True)
            machine.console.send("\n")
            time.sleep(5)
            print(machine.console.text[-1500:], flush=True)
            sys.exit(1)
