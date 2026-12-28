"""Throwaway: what does Arch's cloud image wait for?"""
import sys
sys.path.insert(0, "bench")
import vm
vm.WAIT = """sleep 90; { echo; echo ASKED; systemctl list-jobs --no-pager; systemctl --failed --no-pager
systemctl list-jobs --no-legend | awk '$4 == "running" {print $2}' | while read -r unit; do systemctl cat --no-pager "$unit"; systemctl status --no-pager "$unit" | head -20; done; } > /dev/ttyS0 2>&1
""" + vm.WAIT
try:
    print(vm.boot("rivals/arch.qcow2", "true", timeout=150, disk_format="qcow2").ready_ms)
except vm.BootFailed as error:
    print(error)
