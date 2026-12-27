# Stopwatch

A two-button stopwatch for the round Waveshare ESP32-S3-Touch-AMOLED-1.75C, with lap timing, a hold-to-view battery percentage, and light sleep on battery power.

[Flash the standard app over USB](https://xn--sg8hhb.ws/flasher/?project=stopwatch) · [Standard release](https://github.com/xberenguer/stopwatch/releases/latest) · [Get the device](https://www.waveshare.com/esp32-s3-touch-amoled-1.75c.htm)

<p align="center">
  <a href="previews/ready-charcoal.png" title="Ready"><img src="previews/ready-charcoal.png" width="144" alt="Ready stopwatch on a black circular display"></a>
  <a href="previews/running-total.gif" title="Running"><img src="previews/running-total.gif" width="144" alt="Running stopwatch animation showing only the total time"></a>
  <a href="previews/lap-charcoal.png" title="Lap"><img src="previews/lap-charcoal.png" width="144" alt="Stopwatch showing a recorded lap below the total"></a>
  <a href="previews/hours-charcoal.png" title="Hours"><img src="previews/hours-charcoal.png" width="144" alt="Stopwatch showing 12:34:56.78 with hour digits"></a>
  <a href="previews/battery-charcoal.png" title="Battery"><img src="previews/battery-charcoal.png" width="144" alt="Example battery reading of 63 percent, centered in grey on the black display"></a>
</p>

## The 9,952-byte Rust build

The [direct-boot stopwatch](direct-boot/) starts straight from the ESP32-S3 factory ROM. Its rounded typeface takes 824 bytes. A 16-row pixel buffer lets the watch update the changing digits while keeping just 14,912 bytes of pixels in memory.

| Rust build | Image size | Use |
| --- | ---: | --- |
| [Direct boot](direct-boot/) | **9,952 bytes** | Reproducible bare-metal build. Display tested from RAM. |
| [Standard app](bin/stopwatch-app.bin) | 182,256 bytes | Existing bootloader and [USB installer](https://xn--sg8hhb.ws/flasher/?project=stopwatch). |

The direct-boot image is **94.54% smaller**. It uses a different flash layout and a compact, redrawn face. **Use the standard app for the USB installer.** Direct boot replaces the normal bootloader and has yet to be tested from flash.

[See the rounded face and build instructions](direct-boot/README.md) · [Measured CPU results](direct-boot/cpu.json) · [Compare with Blood](https://github.com/xberenguer/stopwatch-blood#blood-vs-rust)

## Controls

Hold the device with both buttons on top.

| Tap | Running | Stopped | Asleep |
|---|---|---|---|
| Large, top left | Pause | Start or resume | Wake and start |
| Small, top right | Record lap | Reset | Wake to zero |

The first lap measures from the start. Later laps measure from the previous lap. The screen shows the most recent lap beneath the running total.

## Battery and sleep

Start with the stopwatch stopped at zero. Use one continuous hold on the small button.

- **At 0.6 seconds**, the screen goes dark. Release to sleep.
- **At 1.2 seconds total**, the battery percentage appears in grey at the center. Release to turn the display off again and sleep.

On battery power, the standard app enters light sleep after you release. With that app on USB power, the USB flasher remains available while the screen is off.

## Build the standard app

The standard app needs the Espressif Xtensa Rust toolchain, an ESP32-S3 GCC linker, and esptool 4.9.0.

```sh
cargo +stable test --locked
python3 tools/build.py
```
