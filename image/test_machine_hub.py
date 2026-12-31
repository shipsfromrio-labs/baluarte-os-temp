"""Files for Docker Compose as their projects publish them, with real registries. For the bench only."""
import subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

RAW = "https://raw.githubusercontent.com"
AWESOME = f"{RAW}/docker/awesome-compose/master"
NGINX = f"{AWESOME}/prometheus-grafana"


def project(name, url, port, wanted, more=""):
    """Gets the file, starts what it describes, asks the program at its port, and shows what the boxes said if not."""
    return f"""mkdir -p /srv/{name}; cd /srv/{name}; curl -fsSL -o compose.yaml {url}; {more or 'true'}
cd /srv/{name} && baluarte compose show
cd /srv/{name} && baluarte compose up
baluarte box list; baluarte box volumes
ip=10.213.$(cat $(grep -l '^tcp:{port}:' /var/lib/baluarte/box/*/ports | head -n 1 | xargs dirname)/number).2; inside=$(sed -n 's/^tcp:{port}://p' /var/lib/baluarte/box/*/ports | head -n 1); for i in $(seq 60); do curl -sL --connect-timeout 2 --max-time 10 http://$ip:$inside/ | grep -o -m 1 '{wanted}' && break; sleep 2; done || true; echo "{name}: $i tries"; [ $i -lt 60 ] || {{ baluarte box list; journalctl -b --no-pager --output=short | grep -v "audit" | tail -n 120; }}
cd /srv/{name} && baluarte compose up
baluarte box list | cut -c1-40; systemctl show --property=Id,NRestarts 'baluarte-box@*'; journalctl -b --no-pager \
--output=cat -u 'baluarte-box@*' | grep -i -E 'error|denied|fail|hatch' | sort | uniq -c | sort -rn | head -n 15
cd /srv/{name} && baluarte compose down --volumes --yes; baluarte box list; baluarte box volumes; df -h /var | tail -n 1"""


STEPS = "\n".join([
    project("wordpress", f"{AWESOME}/wordpress-mysql/compose.yaml", 80, "WordPress"),
    project("miniflux", f"{RAW}/miniflux/v2/main/contrib/docker-compose/basic.yml", 80, "Miniflux"),
    project("gitea", f"{AWESOME}/gitea-postgres/compose.yaml", 3000, "Gitea"),
    project("nextcloud", f"{AWESOME}/nextcloud-redis-mariadb/compose.yaml", 80, "Nextcloud"),
    project("metrics", f"{NGINX}/compose.yaml", 9090, "Prometheus",
            f"mkdir -p prometheus grafana; curl -fsSL -o prometheus/prometheus.yml {NGINX}/prometheus/prometheus.yml; "
            f"curl -fsSL -o grafana/datasource.yml {NGINX}/grafana/datasource.yml"),
    "systemctl --failed --no-legend; systemctl is-system-running",
])

with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(24 << 30)
    with Machine([(disk, "virtio")], network=True, memory=6144) as machine:
        print(machine.ready())
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done; sleep 2")
        for step in STEPS.replace("\\\n", "").splitlines():
            start = time.monotonic()
            code, output = machine.run(step, 900)
            print("\n$", step[:200], "\n", code, output, f"\n  {time.monotonic() - start:.0f} s", flush=True)
