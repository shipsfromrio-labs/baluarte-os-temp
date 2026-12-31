#!/usr/bin/env bash
# Fetches the fixes that Intel and AMD publish for flaws of their processors, so that the kernel carries them inside.
# With them goes the table of what each country allows on which channel of Wi-Fi, which the kernel wants as early.
# Usage: microcode.sh <folder> <fragment> <licenses>
#
# The files go to <folder>, under the names that the kernel asks for, the options that build them in to <fragment>, and
# what both makers want to be told with them to <licenses>. Other systems load the same files from an initrd. There is
# none here, and security.config forbids one: whoever could hand the kernel an initrd could hand it a system.
#
# To take a newer version, change the tag or the commit, and the sums with it.
set -euo pipefail
cd "$(dirname "$0")"
folder=$1 fragment=$2 licenses=$3
tag=microcode-20261110
commit=d418cdea2c593f58f08dc0bde55bd87a9418fab6
mkdir -p cache "$folder/intel-ucode" "$folder/amd-ucode" "$licenses"

# Takes the file $1 from $2 unless the cache has it, and stops if its SHA-256 is not $3.
get() {
  local file=cache/$1
  [ -f "$file" ] || curl -fsSL --retry 5 --retry-all-errors -o "$file" "$2"
  echo "$3  $file" | sha256sum --check --quiet || { rm -f "$file"; exit 1; }
}

# Every processor of Intel that this kernel runs on (x86-64-v3), by the model number in the middle of its name. The
# servers called Xeon 6 are not here (ad, ae, af, dd): their four files are nearly as large as all the others together,
# the kernel keeps all of them in memory, and such a server gets its fixes with its firmware.
models="3c 3d 3f 45 46 47 4e 55 56 5e 66 6a 6c 7e 8c 8d 8e 8f 97 9a 9e a5 a6 a7 aa b5 b7 ba bd be bf c5 c6 cc cf d5 d7"
get "$tag.tar.gz" \
  "https://github.com/intel/Intel-Linux-Processor-Microcode-Data-Files/archive/refs/tags/$tag.tar.gz" \
  989a5cd345808babee491da69ed80ae5741697bc87743a71d0ba611f3fd6afa5
inside=Intel-Linux-Processor-Microcode-Data-Files-$tag
wanted=()
for model in $models; do wanted+=("$inside/intel-ucode/06-$model-*"); done
tar --extract --gzip --file "cache/$tag.tar.gz" --wildcards --strip-components=2 --directory "$folder/intel-ucode" \
  "${wanted[@]}"
tar --extract --gzip --file "cache/$tag.tar.gz" --to-stdout "$inside/license" > "$licenses/intel"

# AMD puts all processors of a family into one file.
from=https://gitlab.com/api/v4/projects/kernel-firmware%2Flinux-firmware/repository/files
while read -r sum family; do
  name=microcode_amd_fam$family.bin
  get "$commit-$name" "$from/amd-ucode%2F$name/raw?ref=$commit" "$sum"
  cp "cache/$commit-$name" "$folder/amd-ucode/$name"
done << 'END'
966e4b796ec689c618868d08f8a37f347b0e7bfce4ae9df793e08471d363b7d0 17h
125fd67aa83e31e959a818906bc6581e0e3b9bc3fa348e175052cecacb495f2d 19h
a6b22566f5aac770bdeae5610d417ee35ffd4af13eeaa624a2995f57e2d5b274 1ah
END
get "$commit-license" "$from/LICENSES%2FLICENSE.amd-ucode/raw?ref=$commit" \
  2103bd999f77522c5ab5fd35df0579ed00e2a6b885f6f8ebd444e97ffa482991
cp "cache/$commit-license" "$licenses/amd"

regdb=wireless-regdb-2026.09.03
get "$regdb.tar.xz" "https://cdn.kernel.org/pub/software/network/wireless-regdb/$regdb.tar.xz" \
  b22e0901227b820cd1c280abe681a15b773a5103a5e10dc442e94ebb34cbf58d
tar --extract --xz --file "cache/$regdb.tar.xz" --strip-components=1 --directory "$folder" "$regdb/regulatory.db"
tar --extract --xz --file "cache/$regdb.tar.xz" --to-stdout "$regdb/LICENSE" > "$licenses/wireless-regdb"

names=$(cd "$folder" && find . -type f -printf '%P\n' | LC_ALL=C sort | paste -sd ' ')
printf '%s\n' "CONFIG_EXTRA_FIRMWARE=\"$names\"" "CONFIG_EXTRA_FIRMWARE_DIR=\"$folder\"" > "$fragment"
