use super::{delay, rd, wr};
const SDA: u32 = 0x8000; // GPIO15
const SCL: u32 = 0x4000; // GPIO14
const LOW: u32 = 0x60004024; // GPIO_ENABLE_W1TS
const RELEASE: u32 = 0x60004028; // GPIO_ENABLE_W1TC
const INPUT: u32 = 0x6000403c;
const PMIC: u32 = 0x34;

// The data latch always stays low. Enable the open-drain driver for a zero,
// disable it for a one. Sample the pin to observe ACK and clock stretching.
#[inline]
unsafe fn wait_half() {
    delay(5)
}

#[inline(never)]
unsafe fn raise_clock() -> bool {
    wr(RELEASE, SCL);
    for _ in 0..250u32 {
        if rd(INPUT) & SCL != 0 {
            return true;
        }
        delay(1);
    }
    false
}

unsafe fn start() -> bool {
    wr(RELEASE, SDA);
    wait_half();
    if !raise_clock() {
        return false;
    }
    wait_half();
    // A slave holding SDA low is not an idle bus.
    if rd(INPUT) & SDA == 0 {
        return false;
    }
    wr(LOW, SDA);
    wait_half();
    wr(LOW, SCL);
    true
}

unsafe fn stop() -> bool {
    wr(LOW, SCL);
    wr(LOW, SDA);
    wait_half();
    let high = raise_clock();
    wait_half();
    wr(RELEASE, SDA);
    wait_half();
    high && (rd(INPUT) & (SDA | SCL)) == (SDA | SCL)
}

// Return the sampled bit, or -1 on timeout. End with SCL low.
#[inline(never)]
unsafe fn bit(high: bool) -> i32 {
    wr(if high { RELEASE } else { LOW }, SDA);
    wait_half();
    if !raise_clock() {
        return -1;
    }
    wait_half();
    let sampled = if rd(INPUT) & SDA == 0 { 0i32 } else { 1i32 };
    wr(LOW, SCL);
    sampled
}

#[inline(never)]
unsafe fn send(byte: u32) -> bool {
    for i in 0..8u32 {
        let high = byte & (128 >> i) != 0;
        let value = bit(high);
        if value < 0 || ((value == 1) != high) {
            return false;
        }
    }
    bit(true) == 0
}

#[inline(always)]
unsafe fn receive() -> i32 {
    let mut value = 0i32;
    for _ in 0..8u32 {
        let next = bit(true);
        if next < 0 {
            return -1;
        }
        value = value * 2 + next;
    }
    // Single-byte read. The controller sends a NACK before STOP.
    if bit(true) != 1 {
        return -1;
    }
    value
}

#[inline(never)]
unsafe fn transaction(address: u32, reg: u32, data: i32) -> i32 {
    if !start() {
        wr(RELEASE, SCL | SDA);
        return -1;
    }
    let mut result = -1i32;
    if send(address * 2) && send(reg) {
        if data >= 0 {
            if send(data as u32) {
                result = 0;
            }
        } else if start() && send(address * 2 + 1) {
            result = receive();
        }
    }
    if !stop() {
        return -1;
    }
    result
}

#[inline(always)]
unsafe fn read(address: u32, reg: u32) -> i32 {
    transaction(address, reg, -1)
}

// Preserve the two optional, non-PMIC power-saving setup sequences in the
// original firmware. An absent sensor responds with NACK. No rails are changed.
pub unsafe fn battery_init() {
    wr(RELEASE, SCL | SDA);
    wr(0x6000400c, SCL | SDA);
    super::configure(15, 4, 0x1b00);
    super::configure(14, 4, 0x1b00);
    if read(0x6b, 0) == 5 {
        let r8 = read(0x6b, 8);
        if r8 >= 0 {
            let _ = transaction(0x6b, 8, r8 & 252);
        }
        let r2 = read(0x6b, 2);
        if r2 >= 0 {
            let _ = transaction(0x6b, 2, r2 | 2);
        }
    }
    if read(0x40, 1) >= 0 {
        for r in 0x47u32..0x4du32 {
            let _ = transaction(0x40, r, 255);
        }
        let _ = transaction(0x40, 1, 127);
        let _ = transaction(0x40, 6, 7);
    }
}

pub unsafe fn battery_only() -> i32 {
    let value = read(PMIC, 0);
    if value >= 0 && (value & 40) == 8 {
        1
    } else {
        0
    }
}

pub unsafe fn battery_percent() -> i32 {
    let status = read(PMIC, 0);
    if status < 0 || (status & 8) == 0 {
        return -1;
    }
    let gauge = read(PMIC, 0x18);
    if gauge < 0 || (gauge & 8) == 0 {
        return -1;
    }
    let percent = read(PMIC, 0xa4);
    if percent > 100 {
        -1
    } else {
        percent
    }
}
