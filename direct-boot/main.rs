// Rust port of the same ESP32-S3 direct-boot design. This is an offline
// comparison target. No reset vector, HAL, allocator or vendor runtime.
#![no_std]
#![no_main]

mod battery;
#[path = "core.rs"]
mod face;
mod panel;
mod sleep;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}

// All hardware access is confined to this board's fixed, aligned MMIO
// registers and the reserved SRAM described in layout.ld. The ROM supplies
// a stack. Only one core runs, with peripheral interrupts disconnected.
#[inline(always)]
unsafe fn rd(addr: u32) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}
#[inline(always)]
unsafe fn wr(addr: u32, value: u32) {
    core::ptr::write_volatile(addr as *mut u32, value)
}

// ESP32-S3 SYSTIMER unit 0 uses a 16 MHz reference on the 40 MHz board.
// A single sample is valid for less than one 32-bit wrap. All delays here
// are shorter than one second, even the diagnostic USB-settling interval.
#[inline(never)]
unsafe fn latched_low(mask: u32, failure: u32) -> u32 {
    wr(TIMER + 4, 0x40000000);
    for _ in 0..256u32 {
        if rd(TIMER + 4) & 0x20000000 != 0 {
            return rd(TIMER + 0x44) & mask;
        }
    }
    failure
}

pub unsafe fn delay(us: u32) {
    let first = latched_low(u32::MAX, 0);
    let ticks = us << 4;
    for _ in 0..(ticks + 256) {
        if latched_low(u32::MAX, 0).wrapping_sub(first) >= ticks {
            return;
        }
    }
}
#[inline(always)]
pub unsafe fn buttons() -> u32 {
    let gpio = rd(0x6000403c);
    // GPIO3 active high, GPIO0 active low. A single snapshot orders ties.
    ((gpio >> 3) & 1) | (((gpio ^ 1) & 1) << 1)
}

pub unsafe fn now_us() -> u64 {
    // Latch SYSTIMER UNIT0, wait for VALID, retry a split read on change.
    // Waveshare's 40 MHz crystal gives 16 ticks per microsecond.
    wr(0x60023004, 0x40000000);
    while rd(0x60023004) & 0x20000000 == 0 {}
    let mut lo = rd(0x60023044);
    loop {
        let hi = rd(0x60023040);
        let again = rd(0x60023044);
        if lo == again {
            return (((hi as u64) << 32) | (lo as u64)) >> 4;
        }
        lo = again;
    }
}

// ESP32-S3, primary CPU. All settings are volatile. Disconnect peripheral IRQs before initializing hardware.
const TIMER: u32 = 0x60023000;
const CLK0: u32 = 0x600c0018;
const RST0: u32 = 0x600c0020;
const CLK1: u32 = 0x600c001c;
const RST1: u32 = 0x600c0024;

#[inline(never)]
unsafe fn end_watchdog(config: u32, protect: u32, keep: u32) -> bool {
    // Clear both the boot-only and ordinary enable bits. Keep the watchdog
    // actions, timeouts and all unrelated fields intact.
    let v = rd(config);
    wr(protect, 0x50d83aa1);
    wr(config, v & keep);
    wr(protect, 0);
    (rd(config) | keep) == keep
}

#[inline(always)]
unsafe fn cold_start() -> bool {
    if !disconnect_irqs() {
        return false;
    }
    // Use the S3 SWD auto-feed mode. The SWD key differs from RTC/TIMG.
    let swd = rd(0x600080b4);
    wr(0x600080b8, 0x8f1d312a);
    wr(0x600080b4, swd | 0x80000000);
    wr(0x600080b8, 0);
    let rtc = end_watchdog(0x60008098, 0x600080b0, 0x7fffefff);
    // Open the APB gates for TIMG0, TIMG1 and SYSTIMER. No CPU clock change.
    wr(CLK0, rd(CLK0) | 0x2000a000);
    wr(RST0, rd(RST0) & 0xdfff5fff);
    if rd(CLK0) & 0x2000a000 != 0x2000a000 || rd(RST0) & 0x2000a000 != 0 {
        return false;
    }
    let tg0 = end_watchdog(0x6001f048, 0x6001f064, 0x7fffbfff);
    let tg1 = end_watchdog(0x60020048, 0x60020064, 0x7fffbfff);
    if !rtc || !tg0 || !tg1 || rd(0x600080b4) & 0x80000000 == 0 {
        return false;
    }
    // USB serial/JTAG only. Never pulse reset, reroute pads or touch a FIFO.
    if rd(CLK1) & 0x400 == 0 {
        wr(CLK1, rd(CLK1) | 0x400)
    }
    if rd(RST1) & 0x400 != 0 {
        wr(RST1, rd(RST1) & 0xfffffbff)
    }
    if rd(CLK1) & 0x400 == 0 || rd(RST1) & 0x400 != 0 {
        return false;
    }
    // Force the unit 0 clock, ignore core stalls. Confirm a working latch
    // and a progressing counter across a 256 us SYSTIMER wait.
    for attempt in 0..2u32 {
        if attempt == 1 {
            wr(RST0, rd(RST0) | 0x20000000);
            wr(RST0, rd(RST0) & 0xdfffffff);
        }
        wr(TIMER, (rd(TIMER) & 0xe7ffffff) | 0x40000001);
        let a = latched_low(0x7fffffff, u32::MAX);
        if a == 0xffffffff {
            continue;
        }
        delay(256);
        let b = latched_low(0x7fffffff, u32::MAX);
        if b == 0xffffffff {
            continue;
        }
        let ticks = (b + 0x80000000 - a) & 0x7fffffff;
        if ticks >= 3584 && ticks <= 4864 {
            return true;
        }
    }
    false
}

// Application RAM is disjoint from the IRAM alias, bootloader stack and ROM data.
// Only these ranges are accessed. No heap, writable globals, PSRAM or CRT.
const FONTS: u32 = 0x3fca0000;
const TILE: u32 = 0x3fcac000;
const STATE: u32 = 0x3fcb0000;
const LIVE: u32 = 0x3fcb0100;
const FRAME: u32 = 0x3fcb0120;
const ROWS: u32 = 0x3fcb1000;

// Select GPIO matrix output and drive strength. Pin type, input
// and pull configuration are supplied by each peripheral.
#[inline(never)]
unsafe fn configure(pin: u32, mode: u32, mux: u32) {
    wr(0x60004074 + pin * 4, mode);
    wr(0x60004554 + pin * 4, 0x500);
    wr(0x60009004 + pin * 4, mux);
}

unsafe fn setup_io() {
    // GPIO0 has a pull-up. GPIO3 has the board's external bias.
    wr(0x60004028, 9);
    wr(0x60009004, 0x1b00);
    wr(0x60009010, 0x1a00);
    // Keep touch reset and speaker enable low, as on the Rust watch.
    wr(0x6000400c, 4);
    wr(0x60004018, 0x4000);
    for i in 0..2u32 {
        let pin = if i == 0 { 2u32 } else { 46u32 };
        configure(pin, 0, 0x1800);
    }
    wr(0x60004024, 4);
    wr(0x60004030, 0x4000);
}

#[inline(never)]
unsafe fn poll() {
    face::step(STATE as _, now_us(), buttons() as u64, LIVE as _);
}

// Mode 0 updates only digit tiles. Mode 1 also replaces labels and laps.
// Mode 2 resets every pixel during startup and when changing screens.
#[inline(never)]
unsafe fn band(x: u32, y: u32, w: u32, h: u32) {
    panel::band(TILE as *const u16, x, y, w, h);
}

#[inline(never)]
unsafe fn draw(pct: i32, mode: u32) {
    let mask = if mode == 2 {
        0x3fffffffu32
    } else if mode == 1 {
        0x1fffff0u32
    } else {
        face::dirty_tiles(FRAME as _, LIVE as _)
    };
    for i in 0..6u32 {
        wr(FRAME + i * 4, rd(LIVE + i * 4))
    }
    for tile in 0..30u32 {
        if mask & (1u32 << tile) == 0 {
            continue;
        }
        let y = tile * 16;
        wr(ROWS + 2048, tile);
        face::paint_window(ROWS as _, TILE as _, FONTS as _, FRAME as _, pct);
        if mode == 2 {
            band(0, y, 466, if tile < 29 { 16 } else { 2 });
        } else {
            band(182, y, 102, 16);
            if mode == 1 {
                band(88, y, 74, 16);
                band(338, y, 32, 16);
            }
        }
        poll();
    }
}

#[no_mangle]
pub unsafe extern "C" fn rust_entry() -> ! {
    if !cold_start() {
        loop {
            delay(20000)
        }
    }
    setup_io();
    for word in 0..1024u32 {
        wr(STATE + word * 4, 0)
    }
    // Seed both debounce inputs before sensor and panel initialization.
    poll();
    let n = face::inflate_masks(FONTS as _, 47259, 0x3fc98000 as _, 824, 0);
    if n != 47259 {
        loop {
            delay(100000)
        }
    };
    battery::battery_init();
    panel::initialize();
    poll();
    draw(-1, 2);
    panel::show();
    let mut last = now_us();
    let mut shown = 0u32;
    let mut laps = 0u32;
    let mut zero = true;
    loop {
        poll();
        let now = now_us();
        let status = rd(LIVE + 20);
        let screen = status >> 1;
        let lap = rd(LIVE + 16);
        let at_zero = rd(LIVE) == 0 && rd(LIVE + 4) == 0;
        let changed = status != shown || lap != laps || (screen == 0 && at_zero != zero);
        if screen == 0 {
            if changed || (status == 1 && now - last >= 20000) {
                draw(
                    -1,
                    if shown >= 2 {
                        2
                    } else if changed {
                        1
                    } else {
                        0
                    },
                );
                if shown >= 2 {
                    panel::show()
                }
                last = now;
            }
        } else if changed {
            panel::hide();
            if screen == 3 {
                let percent = battery::battery_percent();
                if percent >= 0 {
                    draw(percent, 2);
                    if buttons() & 2 != 0 {
                        panel::show()
                    }
                }
            }
        }
        zero = at_zero;
        shown = status;
        laps = lap;
        if screen == 1 {
            sleep::off_screen();
        } else {
            delay(200);
        }
    }
}
// Disconnect the 94 ESP32-S3 peripheral interrupt sources from PRO CPU.
// esp-hal 1.2.2 uses destination 16 (an internal timer input). Leave the
// reserved entries and inactive APP CPU alone. No write to INTENABLE.
unsafe fn disconnect_irqs() -> bool {
    for source in 0..99u32 {
        if source != 15 && source != 23 && source != 33 && source != 34 && source != 46 {
            let addr = 0x600c2000u32 + source * 4;
            wr(addr, 16);
            if rd(addr) & 31 != 16 {
                return false;
            }
        }
    }
    true
}
