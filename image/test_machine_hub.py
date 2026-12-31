"""Why a stranger does not reach a published port over IPv6. For the bench only."""
import subprocess, sys, tempfile
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

STEPS = """baluarte box create web --from docker.io/nginx:1.29-alpine && baluarte box publish web 8080:80 && baluarte box service web
ip netns add other; ip link add near type veth peer name far netns other; ip address add fd00:9::1/64 dev near nodad; ip address add 10.9.0.1/24 dev near; ip link set near up; ip -n other address add fd00:9::2/64 dev far nodad; ip -n other address add 10.9.0.2/24 dev far; ip -n other link set lo up; ip -n other link set far up; sleep 3; echo made
networkctl --no-pager list; networkctl --no-pager status near; journalctl -b --no-pager | grep -E ' near| far' | tail
ip address show dev near; ip -n other address; ip -n other -6 route; ip -n other -6 route show table local
time ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code}\\n' http://10.9.0.1:8080/
time ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code}\\n' 'http://[fd00:9::1]:22/'
time ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code}\\n' 'http://[fd00:9::1]:8080/'
ip -6 neigh; echo; ip -n other -6 neigh; nft list chain inet baluarte refuse
ip -6 route get fd62:616c:7561:1::2 from fd00:9::2 iif near; ip -6 route get fd00:9::2; ip -6 rule; ip -6 route show table local
grep . /proc/sys/net/ipv6/conf/{all,default,near,ve-web}/{forwarding,accept_ra,disable_ipv6,accept_dad,ndisc_notify,addr_gen_mode}
nft insert rule inet baluarte input counter; nft insert rule inet baluarte forward iifname near counter; nft insert rule inet baluarte forward oifname near counter; nft insert rule inet baluarte input icmpv6 type nd-neighbor-solicit counter; ip netns exec other curl -sS --max-time 6 'http://[fd00:9::1]:8080/' | head -c 20; nft list table inet baluarte | grep counter; grep -E 'Icmp6(In|Out)|NoRoute|Discard|AddrErr' /proc/net/snmp6 | grep -v ' 0$'
systemctl stop systemd-networkd.socket systemd-networkd; ip netns exec other curl -sS --max-time 6 -o /dev/null -w '%{http_code}\\n' 'http://[fd00:9::1]:8080/'; ip address show dev near"""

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
