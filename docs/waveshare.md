# Driving the Waveshare ESP32-S3-Touch-AMOLED-1.75C in Rust

For a custom face on the round 466 × 466 AMOLED, start with the standard app’s [`esp-hal` setup](../firmware/src/main.rs#L161-L198) and [CO5300 driver](../firmware/src/panel.rs). To draw without external PSRAM, follow the [direct-boot strip renderer](../direct-boot/main.rs#L191-L228).

[Install and use Stopwatch](../README.md) · [Pixel memory](#pixel-memory) · [Buttons and power](#buttons-and-power) · [Offline checks](#offline-checks) · [Compare with Blood](#compare-with-blood)

## CO5300 display setup

Hold the board with both buttons on top. The standard app uses SPI2 in mode 0 at 40 MHz with DMA channel 0. Keep the four QSPI data lines in order.

| Signal | ESP32-S3 GPIO |
| --- | --- |
| SPI2 clock, chip select, display reset | 38, 12, 1 |
| QSPI data 0 through 3 | 4, 5, 6, 7 |
| Large left button | 3, active high |
| Small right button | 0, active low with pull-up |
| I²C data (SDA), clock (SCL) | 15, 14 |

The [board setup](../firmware/src/main.rs#L129-L144) holds touch reset (GPIO2) and the speaker enable (GPIO46) low. The [direct-boot driver](../direct-boot/panel.rs#L81-L114) assumes the display power rails are already on.

1. **Reset the panel.** Hold GPIO1 high for 10 ms, low for 200 ms and high for 200 ms. Send sleep out (`0x11`), wait 120 ms and apply the [register table](../firmware/src/panel.rs#L14-L44). It sets `0x3A` to `0x55` for RGB565 and `0x36` to zero.
2. **Rotate once in software.** [`native_xy`](../src/render.rs#L45-L66) maps face coordinates `(x, y)` to panel coordinates `(465 − y, x)`. Store RGB565 high byte first. The driver copies those bytes directly.
3. **Draw before lighting the screen.** Start with a black framebuffer and call `rows.full()`. [Draw, flush, clear the row marks and show the panel](../firmware/src/main.rs#L191-L198).

If you write directly to the framebuffer, call [`rows.full()`](../src/render.rs#L21-L42) before flushing. Otherwise the driver can skip your changes. The canvas marks changed pixels automatically.

### Check the last two rows

[`Rows::band`](../src/render.rs#L33-L42) expands each changed span until the starting column and width are both even. [`Panel::flush`](../firmware/src/panel.rs#L66-L113) shifts column addresses by six. For a native window `(x, y, w, h)`, both ends are inclusive.

| Register | Send |
| --- | --- |
| `0x2A` | Columns `x + 6` through `x + w + 5` |
| `0x2B` | Rows `y` through `y + h − 1` |
| `0x2C` | No payload. Follow with the single-lane header `32 00 3C 00` (hex) and quad pixel data. |

For [register writes](../firmware/src/panel.rs#L45-L57), send `0x02` followed by the 24-bit address `reg << 8` on one data line.

Try the top right corner of the square canvas. `(465, 0)` maps to `(465, 465)`. If only that pixel changes, include column 464 for alignment. The last band is just two rows high. Expect columns **470–471**, rows **464–465** and **8 pixel bytes**. The [alignment test](../tests/unit/render.rs#L22-L38) covers every single-column position.

## Pixel memory

Both drivers send bands up to 16 rows high. The difference is what the renderer keeps between transfers.

| Rust build | RGB565 pixel storage | How it updates the face |
| --- | ---: | --- |
| [Standard app](../firmware/src/main.rs#L161-L190) | 466 × 466 × 2 = **434,312 bytes** | Keep the frame in external PSRAM. Copy changed spans into a separate 16,000-byte DMA buffer. |
| [Direct boot](../direct-boot/core.rs#L296-L336) | 466 × 16 × 2 = **14,912 bytes** | Paint a strip in internal SRAM, [send the selected region](../direct-boot/panel.rs#L236-L282) and reuse the strip. |

The strip saves **419,400 bytes** of pixel storage. Budget separately for the typeface, state and stack. The standard app embeds [five masks](../src/font.rs#L30-L34) totaling 47,259 bytes. Direct boot [expands the 824-byte rounded face](../direct-boot/main.rs#L241-L253) into 47,259 bytes of masks at startup.

When changing digit spacing, check the [strip selection table](../direct-boot/core.rs#L218-L242) too. In the [single-digit replay][tick], `01:23.45` becomes `01:23.47`. Strips 21–24 cover the change in four 102 × 16 rectangles. That’s 13,056 pixel bytes before commands. The replay checks that copying just those rectangles produces the complete new frame.

## Buttons and power

Keep polling while drawing and [waiting for DMA](../firmware/src/panel.rs#L105-L112). The [debouncer](../src/lib.rs#L130-L157) requires 12 ms of stability and returns the first observed timestamp. A button held at startup must be released first. [Pending presses](../firmware/src/main.rs#L62-L83) run in timestamp order, large button first on a tie.

If a long press records a lap or resets the timer, check [when the press began](../tests/unit/lib.rs#L164-L197). Only a fresh press on the small button while stopped at zero starts the [0.6 s blackout and 1.2 s battery sequence](../src/lib.rs#L91-L127).

### Why is the battery screen blank?

Check the power management chip (PMIC) at I²C address `0x34`. The [standard app](../firmware/src/main.rs#L37-L53) and [direct boot](../direct-boot/battery.rs#L152-L176) both require bit 3 set in registers `0x00` (battery present) and `0x18` (gauge). A failed read, missing flag or value above 100 in `0xA4` leaves the screen dark. Zero is valid.

### Sleep and wake

Light sleep requires bit 3 set and bit 5 (USB power good) clear in `0x00`. In either build the large button wakes and starts timing. The small button wakes to zero.

- The [standard app](../firmware/src/main.rs#L209-L230) checks power once when entering `Screen::Sleep`. After [12 ms with both buttons released](../firmware/src/main.rs#L84-L120), it [arms GPIO level wake](../firmware/src/idle.rs#L30-L67) on battery alone. On USB or a failed status read, it waits for a button interrupt.
- [Direct boot](../direct-boot/sleep.rs#L158-L190) polls on USB and rechecks power before each sleep attempt. On battery it arms both GPIO wake and a periodic timer.

## Offline checks

With Python 3.10+ and stable Rust 1.88+ installed, run these checks from the root of a clean Stopwatch checkout **before** the [standard build](../tools/build.py#L30-L40) replaces `bin/stopwatch-app.bin`.

```sh
sha256sum -c SHA256SUMS
python3 direct-boot/image.py
cargo +stable test --locked --offline
```

Expect `OK` for both images in [SHA256SUMS](../SHA256SUMS). Stop on a mismatch. With no arguments the [Python checker](../direct-boot/image.py#L47-L60) also verifies the embedded face and ESP digest. The [control](../tests/unit/lib.rs) and [rendering tests](../tests/unit/render.rs) run on the host.

### Check the flash layout

**Only the [standard app](../bin/stopwatch-app.bin) belongs in the factory app slot.** The [ESP32-S3 header check](../tools/flash.py#L69-L74) alone can’t distinguish it from the [direct-boot image](../direct-boot/image.py#L24-L25). Direct boot replaces the bootloader at offset zero. Keep it out of app installers.

The [local installer](../tools/flash.py#L92-L133) checks the expected MAC address, 32 MB flash and [seven-entry factory partition map](../tools/flash.py#L18-L26). It verifies a backup of the affected sectors before writing the app at `0x200000`, then verifies the write. Stop if the layout differs.

## Compare with Blood

The [matched images][images] are 9,952 bytes for direct-boot Rust and 11,424 bytes for Blood. The [Rust](../direct-boot/cpu.json) and [Blood][cpu] CPU reports cover four routines in Xtensa QEMU. Controls match the original Rust library across 4,188 samples. The two direct-boot builds agree on 4,022 strip selections, 47,259 expanded mask bytes and 41 frames of the rounded face. The emulator checks outputs without measuring speed or driving the panel.

To check [this repository’s Rust build](../direct-boot/README.md#reproduce-the-image), follow its image and CPU checks. To rebuild the pair offline, use the [pinned stopwatch-blood checkout][suite] with its [build tools][tools] and [Xtensa Rust settings][matched]. Run this from the Blood repository, pointing to a local Stopwatch checkout with the [pinned inputs][reference].

```sh
./verify --compare --reference /path/to/stopwatch
```

The [verifier][verify] rebuilds both images and checks both CPU reports and `comparison.json` byte for byte. Omitting `--reference` fetches the inputs.

The separate [board trial][board] showed both faces redrawing from RAM on one USB-powered watch. Only Blood ran from flash. Diagnostic builds supplied seven scripted presses each, bypassing the switches. These tests leave physical button response, cold boot, battery-only wake, current draw and clock drift unmeasured.

[Back to Stopwatch](../README.md)

[tick]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/testing/README.md#replay-one-digit-change
[images]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/docs/comparison.json
[cpu]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/docs/blood-cpu.json
[tools]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/BUILD.md#reproduce-the-results
[matched]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/rust/README.md#repeat-the-build-and-cpu-checks
[suite]: https://github.com/xberenguer/stopwatch-blood/tree/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1
[reference]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/testing/reference.sha256
[verify]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/verify
[board]: https://github.com/xberenguer/stopwatch-blood/blob/cf9073a83a4e3c0c4d20d93733b2f0297de8f6a1/testing/board/README.md
