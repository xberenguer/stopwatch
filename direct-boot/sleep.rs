use super::{battery, delay, now_us, poll, rd, wr, LIVE};
// ESP32-S3 light sleep only. The caller owns both button interrupt fields and
// the RTC alarm, runs entirely in SRAM, and disconnects peripheral interrupts. Do not call
// while timing an interval or during an active transfer.
const RTC_BASE: u32 = 0x60008000;
const RTC_GPIO: u32 = 0x60004000;

#[inline]
pub unsafe fn rtc_inputs() -> u32 {
    let g = rd(RTC_GPIO + 0x3c);
    ((g >> 3) & 1) | (((g ^ 1) & 1) << 1) | (rd(0x60038004) & 4)
}

// Hold TIME_UPDATE high across a slow-clock period. See esp-hal
// rtc_cntl::time_since_boot_raw for the ESP32-S3 latch sequence.
#[inline(never)]
unsafe fn rtc_ticks() -> u64 {
    let select = rd(RTC_BASE + 0x0c) & 0x38000000;
    for _ in 0..10u32 {
        wr(RTC_BASE + 0x0c, select | 0x80000000);
        delay(1);
    }
    let high = rd(RTC_BASE + 0x14) & 65535;
    ((high as u64) << 32) | (rd(RTC_BASE + 0x10) as u64)
}

// All timers are in slow-clock ticks. The board normally uses RC_SLOW.
// This is the only function that requests sleep. A held key or queued USB
// packet aborts entry. GPIO and timer are both wake and rejection sources.
#[inline(never)]
unsafe fn rtc_request(ticks: u32) -> u32 {
    let check = rtc_ticks();
    delay(128);
    let start = rtc_ticks();
    if start < check + 8 || start > check + 40 {
        return 64;
    }
    let target = start + (ticks as u64);
    if target >= 0x1000000000000u64 {
        return 64;
    }
    wr(RTC_BASE + 0x4c, 0x403); // W1C only wake, reject and main timer
    wr(RTC_BASE + 4, target as u32);
    wr(RTC_BASE + 8, (target >> 32) as u32 | 0x10000);
    let event = rtc_inputs();
    if event != 0 || rd(RTC_BASE + 0x44) & 0x403 != 0 {
        return 64 | event;
    }
    let bridge = rd(RTC_BASE + 0x18) & 0x400000;
    wr(RTC_BASE + 0x18, bridge | 0x80000000);
    // The RTC FSM stalls the CPU while asleep. This bound protects only
    // against a failed request that leaves the CPU executing.
    for _ in 0..32768u32 {
        let raw = rd(RTC_BASE + 0x44);
        if raw & 2 != 0 {
            return 32;
        }
        if raw & 1 != 0 {
            let cause = rd(RTC_BASE + 0x130);
            let result = (cause & 8) | ((cause & 4) << 2);
            if result == 0 {
                return 64;
            }
            if ticks == 256 {
                let end = rtc_ticks();
                if end < start {
                    return 64;
                }
                return result | ((((end - start) & 65535) as u32) << 16);
            }
            return result;
        }
    }
    wr(RTC_BASE + 0x18, bridge);
    128
}

// A battery interval uses 81,920 ticks (nominally 0.60 s). The one-shot
// diagnostic uses 256 ticks. Never arm a plain GPIO-only or deep sleep.
#[inline(never)]
pub unsafe fn rtc_light(ticks: u32) -> u32 {
    let event = rtc_inputs();
    if event != 0 {
        return 64 | event;
    }
    if ticks != 256 && ticks != 81920 {
        return 64;
    }
    let options = rd(RTC_BASE) & 0x7fffffff;
    let clock = rd(RTC_BASE + 0x74);
    let digital = rd(RTC_BASE + 0x90);
    let periph = rd(RTC_BASE + 0x88);
    let reg = rd(RTC_BASE + 0x84);
    let pin0 = rd(RTC_GPIO + 0x74);
    let pin3 = rd(RTC_GPIO + 0x80);
    // Decline conflicting force-down modes, a non-RC slow clock, an active
    // sleep request, or another interrupt user on a button or RTC alarm.
    if options & 0x1540 != 0
        || clock & 0xca000000 != 0
        || digital & 0x282008 != 0
        || periph & 0x40000 != 0
        || reg & 0x40000000 != 0
        || (pin0 | pin3) & 0x3e400 != 0
        || rd(RTC_BASE + 0x18) & 0x80000000 != 0
        || rd(RTC_BASE + 0x40) & 0x403 != 0
    {
        return 64;
    }
    let sdio = rd(RTC_BASE + 0x7c);
    let timing = rd(RTC_BASE + 0x1c);
    let wake = rd(RTC_BASE + 0x3c);
    let reject = rd(RTC_BASE + 0x68);
    let oldlo = rd(RTC_BASE + 4);
    let oldhi = rd(RTC_BASE + 8) & 65535;
    // Keep oscillator, regulator, PLL and analog clock support powered.
    // No CPU clock switch, cache operations, SPI registers or voltage changes.
    wr(RTC_BASE, options | 0x2a80);
    wr(RTC_BASE + 0x74, clock | 0x14008000);
    wr(RTC_BASE + 0x84, reg | 0x80000000);
    wr(RTC_BASE + 0x7c, sdio & 0xffdfffff);
    wr(RTC_BASE + 0x88, periph & 0xffefffff);
    // No digital, CPU, peripheral, BT or Wi-Fi power down. Keep memory up.
    wr(RTC_BASE + 0x90, (digital & 0x07ffffff) | 16);
    wr(RTC_BASE + 0x1c, timing | 1);
    wr(RTC_BASE + 0x3c, (wake & 0x7fff) | 0x60000);
    wr(RTC_BASE + 0x68, (reject & 0x80000fff) | 0x4000c000);
    wr(RTC_GPIO + 0x4c, 9);
    wr(RTC_GPIO + 0x74, (pin0 & 0xfffff87f) | 0x2600); // GPIO0 low
    wr(RTC_GPIO + 0x80, (pin3 & 0xfffff87f) | 0x2680); // GPIO3 high
    let mut result = 64u32;
    if rd(RTC_BASE + 0x90) & 0xf8000010 == 16
        && rd(RTC_BASE + 0x3c) >> 15 == 12
        && rd(RTC_BASE + 0x68) & 0x7ffff000 == 0x4000c000
        && rd(RTC_BASE + 0x1c) & 1 != 0
    {
        result = rtc_request(ticks);
    }
    // Disarm the comparator even after a rejection. Restore the original
    // alarm target as disabled. Its enable field is write-only on the S3.
    wr(RTC_BASE + 8, oldhi);
    wr(RTC_BASE + 4, oldlo);
    wr(RTC_BASE + 0x4c, 0x403);
    wr(RTC_GPIO + 0x74, pin0);
    wr(RTC_GPIO + 0x80, pin3);
    wr(RTC_GPIO + 0x4c, 9);
    wr(RTC_BASE + 0x68, reject);
    wr(RTC_BASE + 0x3c, wake);
    wr(RTC_BASE + 0x1c, timing);
    wr(RTC_BASE + 0x90, digital);
    wr(RTC_BASE + 0x88, periph);
    wr(RTC_BASE + 0x7c, sdio);
    wr(RTC_BASE + 0x84, reg);
    wr(RTC_BASE + 0x74, clock);
    wr(RTC_BASE, options);
    result | rtc_inputs()
}

// Charge-state checks continue while the display is off. A key first
// returns through poll() so its debounced timestamp follows the same path.
#[inline(never)]
pub(super) unsafe fn off_screen() {
    let mut last_active = now_us();
    let mut next_check = last_active;
    while rd(LIVE + 20) == 2 {
        poll();
        if rd(LIVE + 20) != 2 {
            return;
        }
        let t = now_us();
        if rtc_inputs() != 0 {
            last_active = t;
        } else if t >= last_active && t - last_active >= 12000 && t >= next_check {
            // Refresh on every attempt. Never suspend on USB or an I2C error.
            if battery::battery_only() == 1 && rtc_inputs() == 0 {
                let event = rtc_light(81920);
                poll();
                let returned = now_us();
                last_active = returned;
                if event & 224 != 0 {
                    next_check = returned + 250000;
                } else {
                    next_check = returned;
                }
            } else {
                next_check = t + 250000;
            }
        }
        delay(200);
    }
}
