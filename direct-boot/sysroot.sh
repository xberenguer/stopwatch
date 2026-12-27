#!/usr/bin/env bash
# Compile the target standard library from the ESP rust-src distribution.
set -euo pipefail
dir=${1:?pass a scratch directory}
rc=${RUSTC:-rustc}
lib=$("$rc" --print sysroot)/lib/rustlib/src/rust/library
mkdir -p "$dir"
opts=(--target xtensa-esp32s3-none-elf --crate-type rlib -Cpanic=abort -Copt-level=z -Ccodegen-units=1 -Zthreads=1 -Zforce-unstable-if-unmarked -Zalways-encode-mir -A warnings --remap-path-prefix "$lib=rust/library")
"$rc" "${opts[@]}" --edition=2024 --crate-name core "$lib/core/src/lib.rs" -o "$dir/libcore.rlib"
"$rc" "${opts[@]}" --edition=2024 --crate-name compiler_builtins "$lib/compiler-builtins/compiler-builtins/src/lib.rs" --extern core="$dir/libcore.rlib" --cfg 'feature="compiler-builtins"' --cfg 'feature="mem"' -o "$dir/libcompiler_builtins.rlib"
