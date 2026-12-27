# Stopwatch for the Waveshare ESP32-S3-Touch-AMOLED-1.75C

A two-button Rust stopwatch for the round 466 × 466 AMOLED. Record laps without stopping the timer, hold to check the battery and wake straight into a new run.

[Flash the standard app over USB][usb] · [Standard release][release] · [Get the device][board] · [Waveshare developer guide](docs/waveshare.md)

<p align="center">
  <a href="previews/ready-charcoal.png" title="Ready"><img src="previews/ready-charcoal.png" width="144" alt="Ready stopwatch on a black circular display"></a>
  <a href="previews/running-total.gif" title="Running"><img src="previews/running-total.gif" width="144" alt="Running stopwatch animation showing only the total time"></a>
  <a href="previews/lap-charcoal.png" title="Lap"><img src="previews/lap-charcoal.png" width="144" alt="Stopwatch showing a recorded lap below the total"></a>
  <a href="previews/hours-charcoal.png" title="Hours"><img src="previews/hours-charcoal.png" width="144" alt="Stopwatch showing 12:34:56.78 with hour digits"></a>
  <a href="previews/battery-charcoal.png" title="Battery"><img src="previews/battery-charcoal.png" width="144" alt="Example battery reading of 63 percent, centered in grey on the black display"></a>
</p>

## The 9,952-byte Rust build

| Rust build | Image size | Use |
| --- | ---: | --- |
| [Standard app](bin/stopwatch-app.bin) | 182,256 bytes | [USB installer][usb] with the existing bootloader and factory app partition. |
| [Direct boot](direct-boot/) | **9,952 bytes** | Reproducible bare-metal build. Display tested from RAM only. |

The direct-boot image is **94.54% smaller** than the standard app. The ESP32-S3 factory ROM loads it straight into SRAM. Its rounded typeface takes 824 bytes. The watch redraws changing digits in a [14,912-byte RGB565 buffer](docs/waveshare.md#pixel-memory), 16 rows at a time.

**Use the standard app for USB installation.** Direct boot replaces the bootloader at offset zero and has yet to be tested from flash.

[Rounded face and build instructions](direct-boot/README.md) · [Xtensa CPU tests](direct-boot/cpu.json) · [Compare with Blood][blood] · [Checksums](SHA256SUMS)

## Controls

Hold the device with both buttons on top.

| Tap | Running | Stopped | Screen off |
|---|---|---|---|
| Large, top left | Pause | Start or resume | Wake and start |
| Small, top right | Record lap | Reset | Wake to zero |

The first lap measures from the start. Later laps measure from the previous lap. Pauses don’t count. The latest lap appears beneath the running total.

## Battery and sleep

With the stopwatch stopped at zero, press and hold the small button. If you just reset the timer, release the button first.

- **At 0.6 seconds**, the screen goes dark. Release to leave it off.
- **At 1.2 seconds total**, the battery percentage appears in grey at the center if a reading is available. Release to turn the screen off again.

On battery power alone, the standard app can enter light sleep after release. On USB, the flasher stays available with the screen off.

## Build the standard app

Run the host tests with stable Rust. The [firmware build](tools/build.py) also needs the Espressif Xtensa Rust toolchain, an ESP32-S3 GCC linker and esptool 4.9.0. It writes `bin/stopwatch-app.bin`.

```sh
cargo +stable test --locked
python3 tools/build.py
```

[CO5300 display setup](docs/waveshare.md#co5300-display-setup) · [Pixel buffer walkthrough](https://xn--sg8hhb.ws/projects/waveshare/) · [Offline checks](docs/waveshare.md#offline-checks) · [Credits](THIRD_PARTY.md)

[usb]: https://xn--sg8hhb.ws/flasher/?project=stopwatch
[release]: https://github.com/xberenguer/stopwatch/releases/latest
[board]: https://www.waveshare.com/esp32-s3-touch-amoled-1.75c.htm
[blood]: https://github.com/xberenguer/stopwatch-blood#blood-vs-rust
