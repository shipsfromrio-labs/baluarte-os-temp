"""Real registries: Docker Hub, GitHub, Google and Quay. For the bench only."""
import subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(16 << 30)
    with Machine([(disk, "virtio")], network=True, memory=4096) as machine:
        print(machine.ready())
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done; sleep 2")
        for name, image in {
            "web": "docker.io/nginx:1.29-alpine", "py": "docker.io/library/python:3.14-slim",
            "db": "docker.io/postgres:18-alpine", "uv": "ghcr.io/astral-sh/uv:latest", "cache": "docker.io/redis:8",
            "less": "gcr.io/distroless/static-debian12:nonroot", "prom": "quay.io/prometheus/prometheus:latest",
        }.items():
            start = time.monotonic()
            print(f"\n== {name} {image}\n", *machine.run(f"baluarte box create {name} --from {image}", 600), f"{time.monotonic() - start:.0f} s", flush=True)
        for command in (
            "baluarte box run py -- python3 -c 'import sys, ssl; print(sys.version, ssl.OPENSSL_VERSION)'",
            "baluarte box run uv -- /uv --version",
            "baluarte box service web; for i in $(seq 40); do curl -sI http://10.213.1.2/ && break; sleep .5; done",
            "baluarte box service prom; for i in $(seq 40); do curl -s http://10.213.7.2:9090/-/healthy && break; sleep .5; done",
            "baluarte box service cache; sleep 3; baluarte box run cache -- redis-cli ping",
            "baluarte box service less; sleep 2",
            "baluarte box service db -- sh -c 'export POSTGRES_PASSWORD=x; exec docker-entrypoint.sh postgres'; sleep 15; baluarte box run db -- psql -U postgres -h 127.0.0.1 -c 'select version()'",
            "journalctl -b -u 'baluarte-box@*' --no-pager | tail -n 90", "baluarte box list", "df -h /var; free -m", "systemctl --failed --no-legend",
        ):
            print("\n$", command, "\n", *machine.run(command, 180), flush=True)
