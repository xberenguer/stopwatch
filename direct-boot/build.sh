#!/usr/bin/env bash
# Offline ESP32-S3 direct-boot build. Never opens a USB or serial device.
set -euo pipefail
cd "$(dirname "$0")"
export RUSTC="${ESP_RUSTC:-rustc}"
ld="${XTENSA_PREFIX:-xtensa-esp32s3-elf-}ld"
out="${1:-../target/direct-boot}"
mkdir -p "$out"
out=$(realpath "$out")
scratch=$(mktemp -d "${TMPDIR:-/tmp}/stopwatch-esp.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
lib="$scratch/lib"
bash sysroot.sh "$lib"
"$RUSTC" --edition=2021 --crate-name stopwatch --target xtensa-esp32s3-none-elf \
    -Cpanic=abort -Copt-level=z -Ccodegen-units=1 -Clto=fat -Zthreads=1 \
    --extern core="$lib/libcore.rlib" --extern compiler_builtins="$lib/libcompiler_builtins.rlib" \
    -L dependency="$lib" --remap-path-prefix "$PWD=." --emit=obj -o "$scratch/rust.o" main.rs
"$ld" --emit-relocs --gc-sections -T layout.ld -Map="$scratch/rust.map" \
    -o "$scratch/rust.elf" "$scratch/rust.o"
python3 -B image.py "$scratch/rust.elf" "$scratch/stopwatch-direct.bin"
cmp stopwatch-direct.bin "$scratch/stopwatch-direct.bin"
for file in rust.map rust.elf stopwatch-direct.bin; do
    if [[ -e "$out/$file" && "$out/$file" -ef stopwatch-direct.bin ]]; then
        echo 'Choose a separate output folder.' >&2
        exit 1
    fi
done
cp "$scratch"/{rust.elf,rust.map,stopwatch-direct.bin} "$out/"
echo "Matched the published direct-boot image in $out"
