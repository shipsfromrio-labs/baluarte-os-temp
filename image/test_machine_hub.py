"""Real registries: Docker Hub and GitHub. For the bench only. The steps are those of docs/machine/programs.md."""
import subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

BOX = "baluarte box"
STEPS = f"""{BOX} create db --from docker.io/postgres:18
echo made-up | {BOX} set db POSTGRES_PASSWORD
{BOX} service db
{BOX} create app --from docker.io/postgres:18-alpine
{BOX} set app PGPASSWORD=made-up
{BOX} reach app db:5432
for i in $(seq 40); do {BOX} run app -- psql -h db -U postgres -c 'create table t (a int); insert into t values (42)' && break; sleep 1; done
{BOX} create web --from docker.io/nginx:1.28
{BOX} publish web 8080:80
{BOX} service web
for i in $(seq 40); do curl -sI http://10.213.3.2/ | head -2 && break; sleep .5; done
{BOX} auto web
{BOX} auto db
systemctl start baluarte-box-renew.service; journalctl -b -u baluarte-box-renew --no-pager --output=cat
{BOX} renew web --from docker.io/nginx:1.29
curl -sI http://10.213.3.2/ | head -2
{BOX} renew db --from docker.io/postgres:18-alpine
for i in $(seq 40); do {BOX} run app -- psql -h db -U postgres -c 'select * from t' && break; sleep 1; done
{BOX} renew db --from docker.io/postgres:17
for i in $(seq 40); do {BOX} run app -- psql -h db -U postgres -c 'select a, version() from t' && break; sleep 1; done
printf 'nobody\\nmade-up\\n' | {BOX} login docker.io
printf 'nobody\\nmade-up\\n' | {BOX} login ghcr.io
printf 'nobody\\nmade-up\\n' | {BOX} login quay.io
{BOX} list
systemctl --failed --no-legend; systemctl is-system-running
df -h /var; free -m"""

with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(16 << 30)
    with Machine([(disk, "virtio")], network=True, memory=4096) as machine:
        print(machine.ready())
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done; sleep 2")
        for step in STEPS.splitlines():
            start = time.monotonic()
            print("\n$", step, "\n", *machine.run(step, 900), f"  {time.monotonic() - start:.0f} s", flush=True)
