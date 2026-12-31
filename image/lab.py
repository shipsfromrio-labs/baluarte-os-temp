"""Where a packet to a published port goes. For the bench only."""
import socket, subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from machine import Machine

with socket.create_server(("127.0.0.1", 0)) as free:
    outside = free.getsockname()[1]

def reach(seconds=6):
    try:
        with socket.create_connection(("127.0.0.1", outside), timeout=seconds) as link:
            return link.recv(100)
    except OSError as error:
        return repr(error)

network = ["-nic", f"user,model=virtio-net-pci,net=10.0.3.0/24,hostfwd=tcp:127.0.0.1:{outside}-:8080"]
with tempfile.TemporaryDirectory() as folder:
    disk = Path(folder) / "disk.raw"
    subprocess.run(["cp", "--sparse=always", sys.argv[1], disk], check=True)
    with disk.open("r+b") as file:
        file.truncate(16 << 30)
    with Machine([(disk, "virtio")], network=True, memory=4096, extra=network) as machine:
        def show(*commands):
            for command in commands:
                print("\n$", command, "\n", *machine.run(command, 120), flush=True)
        print(machine.ready())
        machine.check("until grep -q $'\\t00000000\\t' /proc/net/route; do sleep 0.1; done; sleep 2")
        print(*machine.run("baluarte box create web --from docker.io/nginx:1.29-alpine", 600))
        show("ip -br address; ip route", "mkdir -p /run/systemd/system/baluarte-box@web.service.d; printf '[Service]\\nEnvironment=SYSTEMD_LOG_LEVEL=debug\\n' > /run/systemd/system/baluarte-box@web.service.d/90-debug.conf; systemctl daemon-reload",
             "baluarte box publish web 8080:80; baluarte box service web; sleep 5; cat /run/systemd/nspawn/web.nspawn",
             "nft list table ip io.systemd.nat", "journalctl -b -u baluarte-box@web --no-pager -o cat | tail -n 60",
             "curl -sI -m 5 http://10.213.1.2/ | head -n 1", "sysctl net.ipv4.ip_forward net.ipv4.conf.all.rp_filter net.ipv4.conf.all.forwarding",
             "nft add table inet trace; nft 'add chain inet trace pre { type filter hook prerouting priority -350; }'; nft add rule inet trace pre tcp dport 8080 meta nftrace set 1; (timeout 40 nft monitor trace > /run/trace 2>&1 &)")
        print("reached:", reach(), reach(), flush=True)
        show("cat /run/trace | head -n 80", "nft list table ip io.systemd.nat", "networkctl --no-pager; ip -br address", "journalctl -b -u systemd-networkd --no-pager -o cat | tail -n 30")
        show("ip -4 -o address show dev ve-web", "nft list ruleset | grep -A12 'chain forward'")
