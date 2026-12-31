"""Why a stranger does not reach a published port over IPv6. For the bench only."""
import subprocess, sys, tempfile
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

STEPS = """baluarte box create web --from docker.io/nginx:1.29-alpine && baluarte box publish web 8080:80 && baluarte box service web
ip netns add other; ip link add near type veth peer name far netns other; ip address add fd00:9::1/64 dev near nodad; ip address add 10.9.0.1/24 dev near; ip link set near up; ip -n other address add fd00:9::2/64 dev far nodad; ip -n other address add 10.9.0.2/24 dev far; ip -n other link set lo up; ip -n other link set far up; sleep 3; echo made
ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code}\\n' 'http://[fd00:9::1]:8080/'; ip -6 neigh; ip -6 address show dev ve-web
baluarte box run web -- sh -c 'cat /proc/net/if_inet6; nc -w 3 fe80::1%host0 22 < /dev/null; echo $?'
baluarte box stop web; systemctl start baluarte-box@web; sleep 2; for i in 1 2 3 4 5; do ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code} %{time_total}\\n' 'http://[fd00:9::1]:8080/'; done"""

with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(8 << 30)
    with Machine([(disk, "virtio")], network=True, memory=4096) as machine:
        print(machine.ready())
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done; sleep 2")
        for step in STEPS.splitlines():
            code, output = machine.run(step, 300)
            print("\n$", step[:300], "\n", code, output, flush=True)
