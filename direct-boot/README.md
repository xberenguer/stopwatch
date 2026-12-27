# Direct-boot Rust stopwatch

The ESP32-S3 loads two segments into SRAM and starts Rust at `0x40381AC0`. All **9,952 bytes** fit in three 4 KiB flash sectors. The firmware uses no operating system, heap or vendor runtime. Rust reads the pins, drives the AMOLED, expands the typeface and tracks elapsed time between button presses.

![Rust-rendered views with a paused lap, an elapsed time over twelve hours and a simulated charge of 63 percent](preview.png)

*Three 466 × 466 frames from the linked Rust renderer in an Xtensa emulator. The gray surround shows the panel boundary.*

**For installation via the [USB flasher](https://xn--sg8hhb.ws/flasher/?project=stopwatch), use the [standard app](../bin/stopwatch-app.bin).** This direct-boot image replaces the usual bootloader at offset zero. Writing it to an application slot is incompatible with that layout. The build and tests below never access USB.

## Where the bytes go

| Part of the file | Bytes |
| --- | ---: |
| Instruction segment, including 860 bytes of literals | 8,908 |
| Rounded typeface | 824 |
| Other initialized data | 144 |
| Headers, alignment, checksum and digest | 76 |
| **Total** | **9,952** |

The [renderer](core.rs) expands the 824-byte typeface into 47,259 bytes in SRAM. It paints sixteen rows at a time into 14,912 bytes of reusable pixel storage. The [display driver](panel.rs) sends the changed areas over SPI2. Keeping the whole 466 × 466 RGB565 frame would take 434,312 bytes. The strip buffer is only one part of total RAM use.

[Entry and timer](main.rs) · [Button logic and rendering](core.rs) · [Panel](panel.rs) · [Battery gauge](battery.rs) · [Sleep](sleep.rs) · [Memory map](layout.ld) · [ESP image writer](image.py)

## Reproduce the image

Check the published artifact from the repository root with Python 3.10 or newer.

```sh
python3 direct-boot/image.py
sha256sum -c SHA256SUMS
```

For a clean rebuild, use Bash, Python, the Espressif Xtensa Rust compiler including matching rust-src, and Xtensa GNU ld. The tested versions were Espressif Rust 1.97.0.0, rustc 1.97.0-nightly (8ea53bcd7, LLVM 21.1.3), and GNU ld 2.35.1.20201223 from esp-2021r2-patch5 on ARM64 Linux. Set both tool paths for your installation.

```sh
export ESP_RUSTC=/path/to/esp/bin/rustc
export XTENSA_PREFIX=/path/to/bin/xtensa-esp32s3-elf-
./direct-boot/build.sh
```

The script compiles core and compiler intrinsics from the local toolchain, enables size optimization and full link-time optimization, and checks every image byte before copying the ELF, map and binary to `target/direct-boot/`. The Python image writer runs only on the computer. The output matches the [independently packaged Rust image](https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/docs/comparison.json). The release check intentionally rejects changed images.

## What ran on the watch?

The exact linked segments drove the display from RAM on one USB-powered Waveshare. A separate diagnostic build exercised seven timed button inputs. The diagnostics bypassed the mechanical switches. This version has yet to be tested from flash, on battery alone or against an independent clock. [Hardware trial details](https://github.com/xberenguer/stopwatch-blood/tree/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/testing/board)

The [CPU report](cpu.json) covers 4,188 control samples against the original Rust library, 4,022 display strip choices, 47,259 expanded bytes and 41 complete frames against the rounded face. To repeat these tests, use host Rust 1.88 or later, Xtensa GCC and Linux user-mode QEMU for Xtensa. Keep the same tool prefix as above.

```sh
suite=$(mktemp -d)
git clone --quiet https://github.com/xberenguer/stopwatch-blood.git "$suite/checks"
git -C "$suite/checks" checkout --quiet cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1
python3 -B "$suite/checks/testing/check.py" --rust target/direct-boot/rust.elf \
    --reference . --out "$suite/cpu.json"
cmp direct-boot/cpu.json "$suite/cpu.json"
```

[Back to the stopwatch](../README.md)
