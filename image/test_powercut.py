"""Cuts the power during an update, many times.

Usage: test_powercut.py <image> <update> [--cuts 300] [--seed 0] [--jobs 2] [--log FILE] [--only NUMBER]

One update runs from start to end, up to the point where the new version is kept, while QEMU records every
write and every flush. Each cut then rebuilds the disk as a power cut may leave it: everything before some
flush is there, and of the writes after it any part may be missing, the last one even halfway. The system must
boot from that disk, and must then still be able to update.

QEMU's record is what the guest sent, so this also covers what the boot loader and the firmware write.
With --log the record is kept, and used again if it is there: then --only repeats one cut exactly.
"""

import argparse
import random
import struct
import sys
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from test_update import GUEST, copy_disk, version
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


def record(image, update, command, log_file, disk):
    """Runs one whole update and writes down everything that reaches the disk."""
    copy_disk(image, disk)
    log_file.touch()
    output = vm.boot(disk, command + "sync", files=update, keep=True, log=log_file, timeout=600).output
    disk.unlink()
    assert output.strip().splitlines()[-1].startswith(version(update)), output


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("image", type=Path)
    parser.add_argument("update", type=Path)
    parser.add_argument("--cuts", type=int, default=300)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--log", type=Path)
    parser.add_argument("--only", type=int)
    options = parser.parse_args()
    image, update = options.image, options.update
    new, command = version(update), GUEST.format(new=version(update))

    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        log_file = options.log or folder / "writes"
        if not log_file.exists():
            record(image, update, command, log_file, folder / "disk.raw")
        log = entries(log_file)
        flushes = sum(1 for entry in log if entry[2] & FLUSH)
        print(f"{len(log)} entries, {flushes} of them flushes, {len(interesting(log))} small writes", flush=True)

        def one(number):
            chance = random.Random(f"{options.seed} {number}")
            # Half of the cuts fall anywhere, and half next to a small write, where the damage would be. Every other one
            # of those falls near the end, where the new version gets the name that it keeps.
            small = interesting(log)[-10 if number % 4 else 0 :]
            cut = chance.randrange(1, len(log)) if number % 2 else chance.choice(small) + 1
            chance.keep = chance.choice([0, 0.5, 0.9])
            disk = folder / f"{number}.raw"
            try:
                rebuild(image, log, log_file, cut, chance, disk)
                output = vm.boot(disk, command, files=update, keep=True, timeout=600).output.strip().splitlines()
                first, last = output[0].split(":")[0], output[-1]
                right = last.startswith(new) and f"baluarte_{new}.efi" in last
                return f"booted {first}, then updated" if right else "WRONG", cut, "\n".join(output)
            except vm.BootFailed as error:
                return "WRONG", cut, str(error)
            finally:
                disk.unlink(missing_ok=True)

        numbers = range(options.cuts) if options.only is None else [options.only]
        results = Counter()
        with ThreadPoolExecutor(options.jobs) as pool:
            for number, (result, cut, detail) in zip(numbers, pool.map(one, numbers), strict=True):
                results[result] += 1
                print(f"cut {number}, after entry {cut}: {result}", flush=True)
                if result == "WRONG" or options.only is not None:
                    print(detail + "\n", flush=True)
        for result, times in results.most_common():
            print(f"{times:>5} {result}")
        return results["WRONG"]


if __name__ == "__main__":
    sys.exit(main() > 0)
