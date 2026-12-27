use super::{delay, rd, wr};

// ESP32-S3 GPIO bank 0 and bank 1. Use only the write-one-to-set/clear
// aliases, leaving unrelated outputs and output-enable bits untouched.
const SET: u32 = 0x60004008;
const CLEAR: u32 = 0x6000400c;
const SET1: u32 = 0x60004014;
const CLEAR1: u32 = 0x60004018;
const ENABLE: u32 = 0x60004024;
const ENABLE1: u32 = 0x60004030;
const OUT_SEL: u32 = 0x60004554;
const RESET: u32 = 2; // GPIO1
const CS: u32 = 0x1000; // GPIO12
const DATA: u32 = 0xf0; // GPIO4 through GPIO7
const SCK: u32 = 64; // GPIO38 in bank 1

#[inline]
unsafe fn pulse() {
    // Mode 0, idle low. The display samples on each rising edge.
    wr(SET1, SCK);
    wr(CLEAR1, SCK);
}

#[inline(never)]
unsafe fn serial(byte: u32) {
    for bit in 0..8u32 {
        wr(
            if (byte & (128 >> bit)) != 0 {
                SET
            } else {
                CLEAR
            },
            16,
        );
        pulse();
    }
}

#[inline]
unsafe fn nibble(value: u32) {
    // Wire bit 0 maps to GPIO4, wire bit 3 to GPIO7.
    let high = (value & 15) << 4;
    wr(CLEAR, DATA ^ high);
    wr(SET, high);
    pulse();
}

#[inline]
unsafe fn quad(byte: u32) {
    nibble(byte >> 4);
    nibble(byte);
}

// Header uses the single data lane even when the payload is quad.
// Command followed by a 24-bit big-endian address (register << 8).
#[inline(never)]
unsafe fn begin(command: u32, reg: u32) {
    wr(CLEAR, CS);
    serial(command);
    serial(0);
    serial(reg);
    serial(0);
}

unsafe fn end() {
    wr(SET, CS)
}

unsafe fn command(reg: u32) {
    begin(2, reg);
    end();
}

#[inline(never)]
unsafe fn setting(reg: u32, value: u32) {
    begin(2, reg);
    serial(value);
    end();
}

pub unsafe fn initialize() {
    // The board power rails must already be on. GPIOs must be exclusively
    // owned by this driver. Preload the idle levels before enabling output.
    wr(SET, CS | RESET);
    wr(CLEAR, DATA);
    wr(CLEAR1, SCK);
    for &pin in &[12u8, 1, 4, 5, 6, 7, 38] {
        super::configure(pin as u32, 0, 0x1800);
    }
    wr(ENABLE, CS | RESET | DATA);
    wr(ENABLE1, SCK);
    delay(10000);
    wr(CLEAR, RESET);
    delay(200000);
    wr(SET, RESET);
    delay(200000);
    command(0x11);
    delay(120000);
    for &(reg, value) in &[
        (0xfeu8, 0u8),
        (0xc4, 0x80),
        (0x3a, 0x55),
        (0x53, 0x20),
        (0x63, 0xff),
        (0x51, 0),
        (0x58, 0),
        (0x36, 0),
    ] {
        setting(reg as u32, value as u32);
    }
    command(0x20);
    command(0x28);
    setup_spi();
}

pub unsafe fn show() {
    command(0x29);
    setting(0x51, 128);
}

pub unsafe fn hide() {
    setting(0x51, 0);
    command(0x28);
}

unsafe fn window(reg: u32, start: u32, stop: u32) {
    begin(2, reg);
    serial(start >> 8);
    serial(start);
    serial(stop >> 8);
    serial(stop);
    end();
}

// ESP32-S3 GP-SPI2 only. Keep the original software reset/commands. CS is a
// GPIO throughout. Switch clock + four data lanes only while CS is high.
const PERIP_CLK: u32 = 0x600c0018;
const PERIP_RST: u32 = 0x600c0020;
const SPI2: u32 = 64;
const CMD: u32 = 0x60024000;
const UPDATE: u32 = 0x800000;
const USR: u32 = 0x1000000;
const FIFO: u32 = 0x60024098;

unsafe fn setup_spi() {
    wr(PERIP_CLK, rd(PERIP_CLK) | SPI2);
    wr(PERIP_RST, rd(PERIP_RST) | SPI2);
    wr(PERIP_RST, rd(PERIP_RST) & 0xffffffbf);
    if (rd(PERIP_CLK) & SPI2) == 0 || (rd(PERIP_RST) & SPI2) != 0 {
        return;
    }
    // Program SPI2 in order, preserving the hardware write sequence.
    for &(address, value) in &[
        (CMD + 0xe8, 7),          // CLK_GATE
        (CMD + 0xe0, 0),          // SLAVE
        (CMD + 0x08, 0x208000),   // CTRL
        (CMD + 0x0c, 0x1001),     // CLOCK
        (CMD + 0x20, 0),          // MISC
        (CMD + 0x14, 0xb8000000), // USER1
        (CMD + 0x18, 0x70000032), // USER2
        (CMD + 0x04, 0x003c0000), // ADDR
    ] {
        wr(address, value);
    }
}

#[inline]
unsafe fn route_spi() {
    // GP-SPI2 matrix signals FSPID, FSPIQ, FSPIWP, FSPIHD and FSPICLK.
    // GPIO_ENABLE controls output enable, as during software commands.
    for &(pin, signal) in &[(4u8, 103u8), (5, 102), (6, 105), (7, 104), (38, 101)] {
        wr(OUT_SEL + pin as u32 * 4, 0x400 | signal as u32);
    }
}

#[inline]
unsafe fn route_gpio() {
    wr(OUT_SEL + 38 * 4, 0x500);
    for pin in 4..8u32 {
        wr(OUT_SEL + pin * 4, 0x500)
    }
}

#[inline(always)]
unsafe fn idle() -> bool {
    for _ in 0..4096u32 {
        if (rd(CMD) & (UPDATE | USR)) == 0 {
            return true;
        }
    }
    false
}

#[inline]
unsafe fn transfer(words: u32, first: bool) -> bool {
    // First burst adds single-lane command/address. Every burst sends only
    // the occupied FIFO bytes in quad mode, with GPIO CS low across gaps.
    wr(CMD + 0x10, if first { 0xc80020c0 } else { 0x080020c0 });
    wr(CMD + 0x1c, words * 32 - 1);
    wr(CMD, UPDATE);
    if !idle() {
        return false;
    }
    wr(CMD + 0x38, 0x1000); // TRANS_DONE write-one-to-clear
    wr(CMD, USR);
    idle()
}

#[inline]
unsafe fn send_spi(fb: *const u16, x: u32, y: u32, w: u32, h: u32) -> bool {
    let mut n = 0u32;
    let mut first = true;
    for row in y..y + h {
        let start = (row % 16) * 466 + x;
        for pair in 0..(w / 2) {
            let i = start + pair * 2;
            // TILE is word-aligned. Rows are 466 pixels wide and x is
            // even. Read both adjacent RGB565 pixels as one FIFO word.
            wr(FIFO + 4 * n, *fb.add(i as usize).cast::<u32>());
            n = n + 1;
            if n == 16 {
                if !transfer(n, first) {
                    return false;
                }
                n = 0;
                first = false;
            }
        }
    }
    if n != 0 {
        return transfer(n, first);
    }
    true
}

unsafe fn area(x: u32, y: u32, w: u32, h: u32) {
    window(0x2a, x + 6, x + w + 5);
    window(0x2b, y, y + h - 1);
    command(0x2c);
}

// Match the original six-column offset, inclusive endpoints, and swapped
// RGB565 words. Rows wrap within the current 16-row tile. The caller
// supplies a four-byte-aligned buffer containing 7,456 pixels.
pub unsafe fn band(fb: *const u16, x: u32, y: u32, w: u32, h: u32) -> u32 {
    if x >= 466
        || y >= 466
        || w == 0
        || h == 0
        || w > 466 - x
        || h > 466 - y
        || h > 16
        || ((x | w) & 1) != 0
    {
        return 0;
    }
    area(x, y, w, h);
    if (rd(PERIP_CLK) & SPI2) != 0 && (rd(PERIP_RST) & SPI2) == 0 {
        route_spi();
        wr(CLEAR, CS);
        let ok = send_spi(fb, x, y, w, h);
        end();
        route_gpio();
        if ok {
            return 1;
        }
        // A timeout may leave a partial window. Disconnect the peripheral,
        // hold SPI2 in reset, and replay this entire window through GPIO.
        wr(PERIP_RST, rd(PERIP_RST) | SPI2);
        area(x, y, w, h);
    }
    begin(0x32, 0x3c);
    for row in y..y + h {
        let start = (row % 16) * 466 + x;
        for i in start..start + w {
            let word = *fb.add(i as usize) as u32;
            quad(word);
            quad(word >> 8);
        }
    }
    end();
    1
}
