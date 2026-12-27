//! Control state, rounded stroke font and display strips for the watch.
//!
//! The four exported routines use the watch's C ABI for independent replay.
//! Storage belongs to the caller. State and sample blocks are 8-byte aligned,
//! the strip is 4-byte aligned, and mutable regions must never overlap inputs.
use core::mem::MaybeUninit;

#[link_section = ".masks"]
#[no_mangle]
pub static MASKS: [u8; 824] = *include_bytes!("masks.bin");

#[repr(C)]
struct Sample {
    total: u64,
    lap: u64,
    laps: u32,
    flags: u32,
}

#[repr(C)]
struct Key {
    changed: u64,
    raw: u32,
    stable: u32,
}

#[repr(C)]
struct State {
    left: Key,
    right: Key,
    bank: u64,
    start: u64,
    lap: u64,
    split: u64,
    held: u64,
    _reserved: u64, // Keep the same field offsets as the watch state.
    running: u32,
    screen: u32,
    holding: u32,
    laps: u32,
}

const _: () = assert!(core::mem::size_of::<State>() == 96);
const _: () = assert!(core::mem::size_of::<Sample>() == 24);

// Check the threshold without overflowing when a key changes close to u64::MAX.
#[inline(never)]
fn reached(now: u64, then: u64, interval: u32) -> bool {
    now >= interval as u64 && now - interval as u64 >= then
}
const LIMIT: u64 = 359_999_990_000;

// Unknown, released and pressed have distinct codes. A key held at boot
// must be released before a press can qualify.
#[inline(never)]
fn edge(k: &mut Key, down: u32, now: u64) -> bool {
    if down != k.raw {
        if k.stable == 0 {
            k.stable = down;
        }
        k.raw = down;
        k.changed = now;
    }
    if down != k.stable && reached(now, k.changed, 12_000) {
        k.stable = down;
        return down == 2;
    }
    false
}

#[inline(never)]
fn elapsed(s: &mut State, now: u64) -> u64 {
    if s.running != 0 && now >= s.start {
        let delta = now - s.start;
        if delta < LIMIT - s.bank {
            return s.bank + delta;
        }
        s.running = 0;
        s.bank = LIMIT;
    }
    s.bank
}

#[inline(never)]
fn press(s: &mut State, large: bool) {
    let time = if large {
        s.left.changed
    } else {
        s.right.changed
    };
    if s.screen != 0 {
        s.screen = 0;
        if !large {
            return;
        }
    }
    let total = elapsed(s, time);
    s.holding = 0;
    if large {
        if s.running != 0 {
            s.bank = total;
            s.running = 0;
        } else if total < LIMIT {
            s.start = time;
            s.running = 1;
        }
    } else if s.running != 0 {
        s.lap = total.saturating_sub(s.split);
        s.split = total;
        s.laps = s.laps.saturating_add(1);
    } else if total != 0 {
        s.bank = 0;
        s.lap = 0;
        s.split = 0;
        s.laps = 0;
    } else {
        s.holding = 1;
        s.held = time;
    }
}

/// Update 96 bytes of initially zeroed state and write a 24-byte sample.
/// Button bits are 1 for start/pause and 2 for lap/reset.
#[no_mangle]
pub unsafe extern "C" fn step(state: *mut u8, now: u64, keys: u64, out: *mut u8) {
    let s = &mut *state.cast::<State>();
    let small = (keys as u32 >> 1) & 1;
    let a = edge(&mut s.left, (keys as u32 & 1) + 1, now);
    let b = edge(&mut s.right, small + 1, now);
    let l = s.left.changed;
    let r = s.right.changed;
    // Both edges can qualify together. Replay both, left first on a tie.
    if b && (!a || r < l) {
        press(s, false);
    }
    if a {
        press(s, true);
        if b && r >= l {
            press(s, false);
        }
    }
    if s.screen == 0 {
        if small == 0 {
            s.holding = 0;
        } else if s.holding != 0 && reached(now, s.held, 600_000) {
            s.holding = 0;
            s.screen = 4;
        }
    } else if small == 0 {
        s.screen = 2;
    } else if s.screen == 4 && (now == u64::MAX || reached(now, s.held, 1_200_000)) {
        // The 1.2 s battery deadline saturates at the last timestamp.
        s.screen = 6;
    }
    let sample = out.cast::<Sample>();
    (*sample).total = elapsed(s, now);
    (*sample).lap = s.lap;
    (*sample).laps = s.laps;
    (*sample).flags = s.running | s.screen;
}

// The longest label is “LAP ” followed by all ten digits of a u32.
// Build text backwards. Every returned slice spans only initialized bytes.
type Label = [MaybeUninit<u8>; 14];

#[inline(never)]
fn clock(buf: &mut Label, us: u64) -> &[u8] {
    // Split at 16 bits to avoid a 64-bit division routine on Xtensa.
    let high = (us >> 16) as u32;
    let low = ((high % 10_000) << 16) | (us as u16 as u32);
    let mut value = ((high / 10_000) << 16) | (low / 10_000);
    let n = if value >= 360_000 { 11 } else { 8 };
    let mut i = n;
    unsafe {
        let dst = buf.as_mut_ptr().cast::<u8>();
        loop {
            let base = if i == n || i == 2 { 100 } else { 60 };
            let pair = value % base;
            value /= base;
            i -= 2;
            *dst.add(i) = (pair / 10) as u8;
            *dst.add(i + 1) = (pair % 10) as u8;
            if i == 0 {
                break;
            }
            i -= 1;
            *dst.add(i) = if i == n - 3 { 11 } else { 10 };
        }
        core::slice::from_raw_parts(dst, n)
    }
}

#[inline(never)]
fn number(buf: &mut Label, mut value: u32, battery: bool) -> &[u8] {
    unsafe {
        let end = buf.as_mut_ptr().cast::<u8>().add(14);
        let mut p = end;
        if battery {
            p = p.sub(1);
            *p = 10; // percent sign in the battery face
        }
        loop {
            p = p.sub(1);
            *p = (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        if !battery {
            p = p.sub(4);
            p.cast::<[u8; 4]>().write([13, 14, 15, 12]); // LAP and a space
        }
        core::slice::from_raw_parts(p, end.offset_from(p) as usize)
    }
}

/// Two complete samples, in chronological order. Return one bit per strip.
#[no_mangle]
pub unsafe extern "C" fn dirty_tiles(previous: *const u8, current: *const u8) -> u32 {
    let mut old_buf = [MaybeUninit::uninit(); 14];
    let mut new_buf = [MaybeUninit::uninit(); 14];
    let old = clock(&mut old_buf, (*previous.cast::<Sample>()).total);
    let new = clock(&mut new_buf, (*current.cast::<Sample>()).total);
    if old.len() != new.len() {
        return 0x1fffff0;
    }
    // The low five bits select the first strip. The high bits store span−1.
    let codes: &[u8] = if new.len() == 11 {
        b"DF I, OQ TV"
    } else {
        b"dg kn ru"
    };
    let mut mask = 0;
    for i in 0..new.len() {
        if old.get_unchecked(i) != new.get_unchecked(i) {
            let v = *codes.get_unchecked(i);
            mask |= ((1u32 << ((v >> 5) + 1)) - 1) << (v & 31);
        }
    }
    mask
}

// A strip is 16 display columns turned sideways for the panel controller.
// The face header stores seven bytes per glyph. An extra byte at the
// beginning holds the glyph count. The mask packs two pixels per byte.
#[inline(never)]
unsafe fn text(tile: *mut u16, fonts: *const u8, geometry: u32, label: &[u8], layout: u32) {
    let origin = (geometry >> 16) as usize;
    let base = geometry as u16 as usize;
    let font = fonts.add(base);
    let masks = font.add(if base == 0 { 78 } else { 155 });
    let mut shade = layout >> 19;
    let baseline = ((layout >> 10) & 511) as usize;
    let center = (layout & 1023) as usize;
    let mut width = 0;
    for i in 0..label.len() {
        let glyph = label[i];
        width += *font.add(glyph as usize * 7 + 4) as usize;
    }
    let mut left = center - width / 2;
    for i in 0..label.len() {
        let glyph = label[i];
        let m = font.add(glyph as usize * 7);
        let start = left;
        left += *m.add(4) as usize;
        if glyph == 11 && shade == 242 {
            shade = 148; // dim the decimal point and following digits
        }
        if start >= origin + 16 || left <= origin || glyph == 12 {
            continue;
        }
        let w = *m.add(2) as usize;
        let h = *m.add(3) as usize;
        let top = *m.add(5) as usize;
        let data = masks.add(u16::from_le_bytes([*m.add(6), *m.add(7)]) as usize);
        for x in start.max(origin)..(start + w).min(origin + 16) {
            let dst = (x - origin) * 466 + 721 - baseline - top;
            let mut idx = x - start;
            for y in 0..h {
                let p = *data.add(idx >> 1);
                let alpha = if idx & 1 == 0 { p >> 4 } else { p & 15 };
                let l = shade * alpha as u32 / 15;
                let rgb = ((l >> 3) << 11) | ((l >> 2) << 5) | (l >> 3);
                *tile.add(dst - y) = (rgb as u16).to_be();
                idx += w;
            }
        }
    }
}

const fn layout(tone: u32, baseline: u32, center: u32) -> u32 {
    (tone << 19) | (baseline << 10) | center
}

/// Draw rows.window (u32 at offset 2048) into 7,456 u16 words.
/// The input font must be a complete expanded face set. Negative battery
/// selects the stopwatch, otherwise supply a percentage in 0..=100.
#[no_mangle]
pub unsafe extern "C" fn paint_window(
    rows: *const u8,
    tile: *mut u16,
    fonts: *const u8,
    sample: *const u8,
    battery: i32,
) {
    for i in 0..3728 {
        tile.cast::<u32>().add(i).write_volatile(0);
    }
    let index = *rows.add(2048).cast::<u32>();
    if index >= 30 {
        return;
    }
    let origin = index << 4;
    let window = origin << 16;
    let mut buf = [MaybeUninit::uninit(); 14];
    if battery >= 0 {
        if (144..=320).contains(&origin) {
            text(
                tile,
                fonts,
                window,
                number(&mut buf, battery as u32, true),
                layout(58, 244, 233),
            );
        }
        return;
    }
    let s = &*sample.cast::<Sample>();
    let time = clock(&mut buf, s.total);
    let (face, baseline) = if time.len() == 11 {
        (2676, 253)
    } else {
        (17747, 262)
    };
    text(tile, fonts, window | face, time, layout(242, baseline, 233));
    let running = s.flags & 1 != 0;
    let zero = s.total == 0;
    // Letter codes begin at 13 in the order LAPRESTUM.
    let small = window | 16458;
    if (80..224).contains(&origin) {
        let action: &[u8] = if running {
            &[15, 14, 20, 18, 17]
        }
        // PAUSE
        else if zero {
            &[18, 19, 14, 16, 19]
        }
        // START
        else {
            &[16, 17, 18, 20, 21, 17]
        }; // RESUME
        text(tile, fonts, small, action, layout(108, 118, 155));
    }
    if (224..384).contains(&origin) {
        let secondary: &[u8] = if running {
            &[13, 14, 15]
        } else {
            &[16, 17, 18, 17, 19]
        }; // LAP or RESET
        text(
            tile,
            fonts,
            small,
            secondary,
            layout(if zero { 58 } else { 108 }, 118, 311),
        );
    }
    if s.laps != 0 && (64..400).contains(&origin) {
        text(
            tile,
            fonts,
            small,
            number(&mut buf, s.laps, false),
            layout(88, 325, 233),
        );
        text(
            tile,
            fonts,
            window | 44791,
            clock(&mut buf, s.lap),
            layout(158, 356, 233),
        );
    }
}

// Project each pixel center onto a segment in sixteenth-pixel units.
// Length, dot products and their 8-bit fixed-point scaling fit i32 for
// these glyphs. A pen lift is encoded by the high bit of the y coordinate.
#[inline(never)]
unsafe fn stroke(out: *mut u8, w: i32, h: i32, r: i32, mut points: *const u8) {
    let rr = (r + 8) * (r + 8);
    let mut a = 0;
    let mut b = 0;
    let end = points.add((*points as usize) * 2);
    while points < end {
        let flag = *points.add(2);
        let x = (*points.add(1) as i32 * w + 8) >> 4;
        let y = ((flag & 127) as i32 * h + 4) >> 3;
        points = points.add(2);
        if flag < 128 {
            let dx = x - a;
            let dy = y - b;
            let length = dx * dx + dy * dy;
            let min_x = (x.min(a) - r).max(0) >> 4;
            let min_y = (y.min(b) - r).max(0) >> 4;
            let max_x = w.min(((x.max(a) + r) >> 4) + 1);
            let max_y = h.min(((y.max(b) + r) >> 4) + 1);
            for v in min_y..max_y {
                for u in min_x..max_x {
                    let px = (u << 4) + 8 - a;
                    let py = (v << 4) + 8 - b;
                    let dot = (dx * px + dy * py).max(0).min(length);
                    let t = (((dot as u32) << 8) / ((length as u32) | 1)) as i32;
                    let tx = px - ((dx * t + 128) >> 8);
                    let ty = py - ((dy * t + 128) >> 8);
                    let d = tx * tx + ty * ty;
                    if d < rr {
                        // Radius is positive throughout this checked table.
                        let denom = core::num::NonZeroU32::new_unchecked((r << 1) as u32);
                        let alpha = ((rr - d) as u32 / denom).min(15) as u8;
                        let i = (v * w + u) as usize;
                        let p = out.add(i >> 1);
                        let shift = ((i ^ 1) & 1) << 2;
                        let old = *p;
                        let prior = (old >> shift) & 15;
                        // Keep the strongest stroke at a join.
                        *p = old + (alpha.saturating_sub(prior) << shift);
                    }
                }
            }
        }
        a = x;
        b = y;
    }
}

/// Expand the supplied 824-byte stroke table into the watch's mask buffer.
/// This expects the fixed, trusted table included in this firmware. The
/// rolling checksum detects accidental damage, not malicious substitutions.
#[no_mangle]
pub unsafe extern "C" fn inflate_masks(
    dest: *mut u8,
    cap: u32,
    src: *const u8,
    size: u32,
    flags: u32,
) -> u32 {
    if dest as usize != 0x3fca0000
        || cap != 47259
        || src as usize != 0x3fc98000
        || size != 824
        || flags != 0
    {
        return 0;
    }
    let mut check = 0u32;
    for i in 0..824 {
        check = check.wrapping_mul(31) ^ *src.add(i) as u32;
    }
    if check != 0xc310a52c {
        return 0;
    }
    for i in 0..47259 {
        dest.add(i).write_volatile(0);
    }
    let mut input = src;
    // The five face records precede the shared digit paths. Character
    // paths after the digits differ between battery and timer faces.
    while input < src.add(199) {
        let header = dest.add(u16::from_le_bytes([*input, *input.add(1)]) as usize);
        let count = *input.add(2);
        let used = *input.add(3);
        let base = input.add(4);
        input = base.add(3);
        *header = count;
        let masks = header.add(1 + count as usize * 7);
        let mut offset = 0usize;
        let mut path = src.add(199);
        for i in 0..used {
            if i == 10 && count != 11 {
                path = src.add(666);
            }
            let at = header.add(1 + i as usize * 7);
            let (w, h, r);
            if i < 10 {
                let m = *input;
                input = input.add(1);
                w = *base;
                h = m & 63;
                r = *base.add(2);
                *at = b'0' + i;
                *at.add(1) = w;
                *at.add(2) = h;
                *at.add(3) = *base.add(1);
                *at.add(4) = (m >> 6).wrapping_sub(h);
            } else {
                for k in 0..5 {
                    *at.add(k) = *input.add(k);
                }
                w = *input.add(1);
                h = *input.add(2);
                r = *input.add(5);
                input = input.add(6);
            }
            *at.add(5) = offset as u8;
            *at.add(6) = (offset >> 8) as u8;
            stroke(masks.add(offset), w as i32, h as i32, r as i32, path);
            path = path.add(1 + (*path as usize) * 2);
            offset += (w as usize * h as usize + 1) >> 1;
        }
    }
    47259
}
