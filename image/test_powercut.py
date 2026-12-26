"""Cuts the power during an update, many times. Usage: test_powercut.py <image> <update> [cuts] [seed]

One update runs from start to end, up to the point where the new version is kept, while QEMU records every
write and every flush. Each cut then rebuilds the disk as a power cut may leave it: everything before some
flush is there, and of the writes after it any part may be missing, the last one even halfway. The system must
boot from that disk, and must then still be able to update.

QEMU's record is what the guest sent, so this also covers what the boot loader and the firmware write.
"""

import random
import struct
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from test_update import GUEST, SETTLE, copy_disk, version
import vm

SECTOR = 512
FLUSH, FUA, DISCARD = 1, 2, 4
MAGIC = 0x6A736677736872


def entries(log):
    """The writes of a log in the format of Linux's dm-log-writes: (sector, sectors, flags, where the data is)."""
    with log.open("rb") as file:
        magic, _, count, size = struct.unpack("<QQQI", file.read(28))
        assert magic == MAGIC, "not a log of writes"
        position, found = size, []
        for _ in range(count):
            file.seek(position)
            sector, sectors, flags, length = struct.unpack("<QQQQ", file.read(32))
            found.append((sector * size, sectors * size, flags, position + size))
            position += size + (0 if flags & DISCARD else sectors * size)
    return found


def survivors(log, cut, chance):
    """Which entries before `cut` reached the disk, with how many of their bytes."""
    flushed = max((i for i in range(cut) if log[i][2] & FLUSH), default=0)
    for index, (_, length, flags, _) in enumerate(log[:cut]):
        if index <= flushed or flags & FUA:
            yield index, length
        elif chance.keep > chance.random():
            whole = index < cut - 1 or not length
            yield index, length if whole else chance.randrange(0, length, SECTOR)


def rebuild(image, log, log_file, cut, chance, disk):
    copy_disk(image, disk)
    with disk.open("r+b") as target, log_file.open("rb") as source:
        for index, length in survivors(log, cut, chance):
            offset, _, flags, data = log[index]
            target.seek(offset)
            if flags & DISCARD:
                target.write(bytes(length))
            else:
                source.seek(data)
                target.write(source.read(length))


def interesting(log):
    """Writes outside the bulk of the new system: partition tables, boot entries and counters."""
    return [index for index, (_, length, _, _) in enumerate(log) if 0 < length <= 8 * SECTOR]


def main(image, update, cuts=300, seed=0):
    new, command = version(update), GUEST.format(new=version(update), settle=SETTLE)
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        disk, log_file = folder / "disk.raw", folder / "writes"
        copy_disk(image, disk)
        log_file.touch()
        whole = vm.boot(disk, command + "\nsync", files=update, keep=True, log=log_file, timeout=400)
        assert whole.output.strip().splitlines()[-1].startswith(new), whole.output
        disk.unlink()
        log = entries(log_file)
        flushes = sum(1 for entry in log if entry[2] & FLUSH)
        print(f"{len(log)} entries, {flushes} of them flushes, {len(interesting(log))} small writes", flush=True)

        def one(number):
            chance = random.Random(f"{seed} {number}")
            # Half of the cuts fall anywhere, and half next to a small write, where the damage would be.
            cut = chance.randrange(1, len(log)) if number % 2 else chance.choice(interesting(log)) + 1
            chance.keep = chance.choice([0, 0.5, 0.9])
            disk = folder / f"{number}.raw"
            try:
                rebuild(image, log, log_file, cut, chance, disk)
                output = vm.boot(disk, command, files=update, keep=True, timeout=300).output.strip().splitlines()
                first, last = output[0].split(":")[0], output[-1]
                right = last.startswith(new) and f"baluarte_{new}.efi" in last
                return f"booted {first}, then updated" if right else f"WRONG after cut {cut}: {output}"
            except vm.BootFailed as error:
                return f"WRONG after cut {cut}: {error}"
            finally:
                disk.unlink(missing_ok=True)

        with ThreadPoolExecutor(2) as pool:
            results = Counter()
            for number, result in enumerate(pool.map(one, range(cuts))):
                results[result.split(" after cut")[0]] += 1
                if result.startswith("WRONG"):
                    print(f"{number}: {result}", flush=True)
        for result, times in results.most_common():
            print(f"{times:>5} {result}")
        return results["WRONG"]


if __name__ == "__main__":
    image, update, *numbers = sys.argv[1:]
    sys.exit(main(Path(image), Path(update), *map(int, numbers)) > 0)
