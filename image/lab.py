"""The published first alpha, updated from the public channel to the second one, as a person would do it."""
import subprocess, sys, tempfile
from pathlib import Path
from machine import Machine

BASE = "https://github.com/shipsfromrio-labs/baluarte-os-temp/releases/download"
OLD, NEW = sys.argv[1], sys.argv[2]
OWN = "$(ip -4 -o address show dev enp0s2 | grep -oP 'inet \\K[^/]+')"
with tempfile.TemporaryDirectory(dir=".") as folder:
    folder = Path(folder).resolve()
    subprocess.run(["bash", "-euxo", "pipefail", "-c", f"curl -fsSL -O {BASE}/v{OLD}/baluarte-machine_{OLD}.qcow2; qemu-img convert -O raw *.qcow2 disk.raw; truncate -s 16G disk.raw"], cwd=folder, check=True)
    bad = 0
    with Machine([(folder / "disk.raw", "virtio")], network=True, memory=4096, cpus=4) as machine:
        def show(command, wanted, seconds=600):
            global bad
            code, output = machine.run(command, seconds)
            fine = wanted in output
            bad += not fine
            print(f"$ {command}\n{output}\n[{code}] {'ok' if fine else 'WRONG, wanted ' + wanted}", flush=True)
        def again():
            machine.run("systemctl --no-block reboot")
            print("=====", machine.ready(), flush=True)
        print("=====", machine.ready(), flush=True)
        show("grep IMAGE_VERSION /etc/os-release", OLD)
        show("baluarte box create a --from alpine && baluarte box run a -- sh -c 'apk add ripgrep && rg --version'", "ripgrep")
        show("echo kept > /var/home/mine; baluarte update; echo code $?", NEW)
        again()
        show("grep IMAGE_VERSION /etc/os-release", NEW)
        show("cat /var/home/mine", "kept")
        show("baluarte box run a -- rg --version", "ripgrep")
        show("sleep 5; baluarte status", "Disk")
        show("baluarte box create web --from docker.io/nginx:1.29-alpine && baluarte box publish web 8080:80 && baluarte box service web; "
             f"sleep 4; curl -sI http://{OWN}:8080/ | head -n 1", "200")
        show("mkdir -p /srv/gitea && cd /srv/gitea && curl -fsSL -o compose.yaml https://raw.githubusercontent.com/docker/awesome-compose/"
             "master/gitea-postgres/compose.yaml && baluarte compose up; for i in $(seq 40); do curl -s "
             f"http://{OWN}:3000/ | grep -o -m 1 Gitea && break; sleep 2; done", "\nGitea")
        show("echo failed: $(systemctl --failed --no-legend --plain) none", "failed: none")
        show("baluarte update; echo code $?", "code 0")
        show("baluarte rollback; echo code $?", "code 0")
        again()
        show("grep IMAGE_VERSION /etc/os-release", OLD)
    print(bad, "wrong")
    sys.exit(bool(bad))
