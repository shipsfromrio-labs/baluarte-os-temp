"""Throwaway: copies of kernel/ that load the text of programs in larger pieces, or map more of it at each fault.

Usage: variants.py NAME:ORDER:AROUND_KIB...
"""

import shutil
import sys
from pathlib import Path

MARK = "# Nothing about the machine"
for argument in sys.argv[1:]:
    name, order, around = argument.split(":")
    folder = Path(f"kernel-{name}")
    shutil.copytree("kernel", folder, ignore=shutil.ignore_patterns("out"))
    build = folder / "build.sh"
    text = build.read_text()
    assert text.count(MARK) == 1
    more = f"""head=$source/include/linux/pgtable.h
sed -i '/ exec_folio_order(void)$/,/^}}/s/return 0;/return {order};/' "$head"
grep -A 3 ' exec_folio_order(void)$' "$head" | grep 'return {order};'
sed -i '/^static unsigned long fault_around_pages/,/;/s/65536/{int(around) * 1024}/' "$source/mm/memory.c"
grep -A 1 '^static unsigned long fault_around_pages' "$source/mm/memory.c" | grep '{int(around) * 1024} >> PAGE_SHIFT;'

"""
    build.write_text(text.replace(MARK, more + MARK))
    config = folder / "base.config"
    asked = config.read_text()
    assert "HUGEPAGE_MADVISE=y" in asked
    config.write_text(asked.replace("HUGEPAGE_MADVISE=y", "HUGEPAGE_ALWAYS=y"))
