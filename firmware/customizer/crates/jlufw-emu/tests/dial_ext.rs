//! The `dial-ext` mod (firmware/mods/dial-ext), on dials built here.
//!
//! Inclined numbers: a number element of the custom `.bin` dial with a per-digit step in ctx / cty
//! (descriptor +18 / +19) is drawn along that line. Without the mod, or with ctx = cty = 0, the
//! firmware draws it left to right as always. The test dial is a battery percentage (type 0x26):
//! battery 88 % gives "88%", three squares.
//!
//! Second time zone: ZONE_* elements (0x30..0x34) show the first world-clock city's time. Their test
//! frames are bars: frame k is a bright column k + 1 px tall, so the drawn value can be read back.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const FONT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../docs/ui_packages/downloads/GoNotoCurrent_4bpp_H51_Font.bin");
const G: u16 = 6; // the bright square's side
const FW_: u16 = 8; // frame width: the square, then 2 black columns so neighbours stay apart
const X: u16 = 100;
const Y: u16 = 200;

/// One element of a test dial: type byte, frames (uncompressed RGB565, w x h each), position, alnx,
/// ctx, cty.
struct El {
    kind: u8,
    frames: Vec<Vec<u8>>,
    w: u16,
    h: u16,
    x: u16,
    y: u16,
    aln: u8,
    cx: u8,
    cy: u8,
}

/// A .bin dial: a black 466 x 466 background (type 0x02), then the given elements.
fn build(els: &[El]) -> Vec<u8> {
    let bg = vec![0u8; 466 * 466 * 2];
    let n_el = 1 + els.len();
    let n_frames = 1 + els.iter().map(|e| e.frames.len()).sum::<usize>();
    let table = 4 + n_el * 20;
    let data = table + n_frames * 4;
    let mut d = vec![0u8; data];
    d[0..2].copy_from_slice(&(n_frames as u16).to_le_bytes());
    d[2] = n_el as u8;
    d[3] = 0;
    let mut put = |i: usize, off: u32, idx: u16, w: u16, h: u16, x: u16, y: u16, frames: u8, kind: u8, aln: u8,
                   cx: u8, cy: u8| {
        let e = &mut d[4 + i * 20..4 + i * 20 + 20];
        e[0..4].copy_from_slice(&off.to_le_bytes());
        e[4..6].copy_from_slice(&idx.to_le_bytes());
        e[6..8].copy_from_slice(&w.to_le_bytes());
        e[8..10].copy_from_slice(&h.to_le_bytes());
        e[10..12].copy_from_slice(&x.to_le_bytes());
        e[12..14].copy_from_slice(&y.to_le_bytes());
        e[14] = frames;
        e[15] = kind;
        e[16] = aln;
        e[17] = 0; // uncompressed
        e[18] = cx;
        e[19] = cy;
    };
    put(0, data as u32, 0, 466, 466, 0, 0, 1, 0x02, 9, 0, 0);
    let (mut off, mut idx) = (data + bg.len(), 1usize);
    for (i, e) in els.iter().enumerate() {
        put(1 + i, off as u32, idx as u16, e.w, e.h, e.x, e.y, e.frames.len() as u8, e.kind, e.aln, e.cx, e.cy);
        off += e.frames.iter().map(|f| f.len()).sum::<usize>();
        idx += e.frames.len();
    }
    let mut sizes = vec![bg.len() as u32];
    sizes.extend(els.iter().flat_map(|e| e.frames.iter().map(|f| f.len() as u32)));
    for (k, sz) in sizes.iter().enumerate() {
        d[table + 4 * k..table + 4 * k + 4].copy_from_slice(&sz.to_le_bytes());
    }
    d.extend_from_slice(&bg);
    for e in els {
        for f in &e.frames {
            d.extend_from_slice(f);
        }
    }
    d
}

/// A w x h frame, black, with a bright block of `bw` x `bh` at its top-left. 0xEFEF: bright red and
/// green, the same with the bytes swapped (GUI+976); not 0xFFFF, which the emulator takes for erased
/// flash.
fn block(w: u16, h: u16, bw: u16, bh: u16) -> Vec<u8> {
    let mut f = vec![0u8; (w * h * 2) as usize];
    for y in 0..bh as usize {
        for x in 0..bw as usize {
            let o = (y * w as usize + x) * 2;
            f[o..o + 2].copy_from_slice(&[0xEF, 0xEF]);
        }
    }
    f
}

/// A two-element dial: background, then the battery number at (X, Y) with alnx 17 (left | vertical
/// centre) and the given per-digit step. Its 11 frames are 8 x 6: a bright 6 x 6 square, then 2 black
/// columns.
fn dial(ctx: i8, cty: i8) -> Vec<u8> {
    build(&[El {
        kind: 0x26,
        frames: (0..11).map(|_| block(FW_, G, G, G)).collect(),
        w: FW_,
        h: G,
        x: X,
        y: Y,
        aln: 1 | 16,
        cx: ctx as u8,
        cy: cty as u8,
    }])
}

/// The top-left corners of the bright squares in the frame, in drawing order along x.
fn squares(frame: &[u8]) -> Vec<(i32, i32)> {
    let white = |x: i32, y: i32| {
        let o = ((y * 466 + x) * 4) as usize;
        frame[o] > 200 && frame[o + 1] > 200
    };
    let mut out = vec![];
    for y in 150..300 {
        for x in 60..200 {
            if white(x, y) && !white(x - 1, y) && !white(x, y - 1) {
                out.push((x, y));
            }
        }
    }
    out.sort();
    out
}

/// Boot (with `mods` built in), run `uptime_ms` from boot, apply `setup`, select `dial` and draw it:
/// the last frame (RGBA).
fn draw(mods: &[&str], dial: &[u8], uptime_ms: u64, setup: impl FnOnce(&mut Watch)) -> Option<Vec<u8>> {
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return None;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return None;
    };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    if !mods.is_empty() {
        let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
        let mods: Vec<_> = mods.iter().map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let work = std::env::temp_dir().join(format!("dial-ext-{}-{run}", std::process::id()));
        jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
        let _ = std::fs::remove_dir_all(&work);
    }
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg, &tc)).unwrap();
    // The system font, for ZONE_NAME (local, not in the repository; without it text draws nothing).
    let font = std::fs::read(FONT).ok();
    let (ext, _) = external_flash(&app, &fw.config_items(fw.chipkey()), &[], font.as_deref());
    w.boot(ext, true).unwrap();
    w.tick(uptime_ms).unwrap();
    if !w.screen_on() {
        w.wake().unwrap(); // the screen times out long before the mod's quiet period ends
        w.tick(500).unwrap();
    }
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    setup(&mut w);
    w.cpu.host.ext[EXT_DIAL..EXT_DIAL + dial.len()].copy_from_slice(dial);
    w.use_custom_dial().unwrap();
    w.take_frames();
    w.redraw().unwrap();
    let frames = w.take_frames();
    let f = frames.last().expect("no frame drawn").clone();
    if let Ok(p) = std::env::var("DIAL_EXT_PNG") {
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        image::save_buffer(format!("{p}-{run}.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
        eprintln!("missing {:x?} unknown {:?}", w.cpu.host.gpu.missing, w.cpu.host.gpu.unknown);
    }
    Some(f)
}

/// The battery dial with step (ctx, cty), drawn: the squares' corners.
fn render(mods: &[&str], ctx: i8, cty: i8, uptime_ms: u64) -> Option<Vec<(i32, i32)>> {
    let f = draw(mods, &dial(ctx, cty), uptime_ms, |w| {
        w.cpu.store(GUI + 4, 1, 88).unwrap(); // battery %
    })?;
    Some(squares(&f))
}

/// The mod waits this long after boot (QUIET_MS in main.c) before it changes anything.
const QUIET: u64 = 90_000;

#[test]
fn numbers_follow_the_step_with_the_mod() {
    let y0 = (Y - G / 2) as i32; // vertical centre anchor
    // Stock firmware: one row, glyph width apart; ctx / cty mean nothing to it.
    let Some(stock) = render(&[], 10, 6, 2500) else { return };
    assert_eq!(stock, vec![(100, y0), (108, y0), (116, y0)], "stock layout");
    // With the mod: along (10, 6) from the anchor glyph.
    let slant = render(&["dial-ext"], 10, 6, QUIET + 1000).unwrap();
    assert_eq!(slant, vec![(100, y0), (110, y0 + 6), (120, y0 + 12)], "slanted layout");
    // A negative step is signed: upwards.
    let up = render(&["dial-ext"], 9, -7, QUIET + 1000).unwrap();
    assert_eq!(up, vec![(100, y0), (109, y0 - 7), (118, y0 - 14)], "negative step");
    // Unmarked (ctx = cty = 0): the firmware's own layout, untouched by the mod.
    let plain = render(&["dial-ext"], 0, 0, QUIET + 1000).unwrap();
    assert_eq!(plain, stock, "unmarked number");
}

/// The battery number with step (10, 6), and a black 10 x 20 image over its first glyph, drawn
/// before (`cover_first`) or after it in dial order.
fn covered(cover_first: bool) -> Option<Vec<(i32, i32)>> {
    let num = El {
        kind: 0x26,
        frames: (0..11).map(|_| block(FW_, G, G, G)).collect(),
        w: FW_,
        h: G,
        x: X,
        y: Y,
        aln: 1 | 16,
        cx: 10,
        cy: 6,
    };
    let cover = El { kind: COVER, frames: vec![block(10, 20, 0, 0)], w: 10, h: 20, x: X - 2, y: Y - 10, aln: 9, cx: 0, cy: 0 };
    let els = if cover_first { [cover, num] } else { [num, cover] };
    let f = draw(&["dial-ext"], &build(&els), QUIET + 1000, |w| {
        w.cpu.store(GUI + 4, 1, 88).unwrap();
    })?;
    Some(squares(&f))
}

/// The centre cap (BLK_BIGYO): one image at its position, drawn by the firmware.
const COVER: u8 = 0x16;

#[test]
fn inclined_numbers_keep_their_place_in_dial_order() {
    let y0 = (Y - G / 2) as i32;
    // An element after the number (a hand, the centre cap) is drawn over it...
    let Some(after) = covered(false) else { return };
    assert_eq!(after, vec![(110, y0 + 6), (120, y0 + 12)], "element after the number");
    // ...and one before it, under it.
    let before = covered(true).unwrap();
    assert_eq!(before, vec![(100, y0), (110, y0 + 6), (120, y0 + 12)], "element before the number");
}

#[test]
fn quiet_after_boot() {
    // In the first 90 s after boot the mod only hands over to the firmware: the stock layout.
    let Some(early) = render(&["dial-ext"], 10, 6, 2500) else { return };
    let y0 = (Y - G / 2) as i32;
    assert_eq!(early, vec![(100, y0), (108, y0), (116, y0)], "layout during the quiet period");
}

const APP_VA: u32 = 0x0600_0120;

fn mark(c: &mut Core) -> Result<(), String> {
    let pc = c.pc;
    c.host.log.push(format!("MOD{pc:08x}"));
    Ok(())
}

/// What runs at boot. The face is drawn at boot, so the hook does run then. With the marked custom
/// dial selected as soon as the UI is up, during the first 60 s only the hook's quiet-period check
/// and its hand-over to the firmware may run, never the drawing (draw_marked).
#[test]
fn at_boot_only_the_quiet_check_runs() {
    // Alone, and with every mod of the Fogg firmware (firmware/patches/make.py MODS).
    boot_check(&["dial-ext"]);
    boot_check(&["mem-read", "static-image", "app-host", "menu", "cards", "dial-ext", "dial-slots"]);
}

fn boot_check(mods: &[&str]) {
    let Ok(fw) = Firmware::open(FW) else { return };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else { return };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let ms: Vec<_> = mods.iter().map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("dial-ext-boot-{}-{}", std::process::id(), mods.len()));
    let rep = jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    let mut watched = 0;
    for (_, off, len) in &rep.placed {
        for a in (APP_VA + *off as u32..APP_VA + (*off + *len) as u32).step_by(2) {
            w.cpu.observers.insert(a, mark);
            watched += 1;
        }
    }
    let (mut ext, _) = external_flash(&app, &cfg, &[], None);
    // Inclined numbers and second-zone elements, with a city in the world clock.
    let mut els = vec![El { kind: 0x26, frames: (0..11).map(|_| block(FW_, G, G, G)).collect(), w: FW_, h: G, x: X, y: Y,
                            aln: 1 | 16, cx: 10, cy: 6 }];
    els.extend(zone_elements());
    let d = build(&els);
    ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
    w.boot(ext, true).unwrap();
    set_world_clock(&mut w, 4, &[(0x80, 4, "Here"), (1, 36, "Tokyo")]);
    w.use_custom_dial().unwrap();
    w.tick(60_000).unwrap();
    let ran: std::collections::BTreeSet<String> = w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).cloned().collect();
    eprintln!("{mods:?}: {watched} mod addresses watched; {} distinct ran in boot + 60 s: {ran:?}", ran.len());
    assert!(!ran.is_empty(), "the hook is expected to run when the face is drawn");
    // dial-ext's quiet check is 12; dial-slots adds its index check and the table header read (no
    // copy at boot: tests/dial_slots.rs at_boot_nothing_is_copied).
    let limit = if mods.contains(&"dial-slots") { 48 } else { 24 };
    assert!(ran.len() <= limit, "more than the quiet checks ran at boot ({} > {limit})", ran.len());
    // After the quiet period the same instrumentation sees the drawing code run.
    w.tick(31_000).unwrap();
    if !w.screen_on() {
        w.wake().unwrap();
    }
    w.tick(500).unwrap();
    w.redraw().unwrap();
    let after = w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).collect::<std::collections::BTreeSet<_>>().len();
    assert!(after > ran.len() + 40, "the drawing did not run after the quiet period ({after})");
}

// --- second time zone ---------------------------------------------------------------------------

const CFG: u32 = 0x15_8058;
const ZY: u16 = 300; // the zone elements' row
const ZH: u16 = 12; // bar frames: 8 x 12

/// Bars: frame k is a 6 px wide column k + 1 px tall, at the top of an 8 x 12 frame.
fn bars(n: u16) -> Vec<Vec<u8>> {
    (0..n).map(|k| block(FW_, ZH, G, k + 1)).collect()
}

/// ZONE_HOUR at x 100, ZONE_MIN at 130, ZONE_AMPM at 160, ZONE_DAY at 180 (left | top), and ZONE_NAME
/// in a 150 x 60 box at (240, 280), yellow (RGB565 0xFFE0 in ctx / cty).
fn zone_elements() -> Vec<El> {
    let el = |kind: u8, n: u16, x: u16| El { kind, frames: bars(n), w: FW_, h: ZH, x, y: ZY, aln: 9, cx: 0, cy: 0 };
    vec![
        el(0x30, 10, 100),
        el(0x31, 10, 130),
        el(0x32, 2, 160),
        el(0x33, 3, 180),
        El { kind: 0x34, frames: vec![vec![0u8; 150 * 60 * 2]], w: 150, h: 60, x: 240, y: 280, aln: 9, cx: 0xE0, cy: 0xFF },
    ]
}

/// The watch's UTC offset (quarter-hours, as 0202 sets it) and its world clock list (0407):
/// (byte 0 = id | 0x80 for the watch's own clock, offset in quarter-hours, name).
fn set_world_clock(w: &mut Watch, local_q: i8, cities: &[(u8, i8, &str)]) {
    w.cpu.store(CFG + 83, 1, local_q as u8 as u32).unwrap();
    w.cpu.store(GUI + 684, 4, (local_q as i32 * 900_000) as u32).unwrap();
    for (i, (id, q, name)) in cities.iter().enumerate() {
        let mut item = vec![0u8; 68];
        item[0] = *id;
        item[1] = *q as u8;
        for (k, u) in name.encode_utf16().enumerate() {
            item[4 + 2 * k..6 + 2 * k].copy_from_slice(&u.to_le_bytes());
        }
        w.cpu.write(CFG + 4338 + 68 * i as u32, &item).unwrap();
    }
    w.cpu.store(CFG + 4882, 1, cities.len() as u32).unwrap();
}

/// What the zone elements show: hour and minute digits, AM/PM frame, day frame (None: not drawn) and
/// how many yellow pixels the name left in its box.
#[derive(Debug, PartialEq)]
struct Zone {
    hour: [Option<u8>; 2],
    min: [Option<u8>; 2],
    ampm: Option<u8>,
    day: Option<u8>,
    name_px: usize,
}

fn read_zone(f: &[u8]) -> Zone {
    let px = |x: i32, y: i32| {
        let o = ((y * 466 + x) * 4) as usize;
        (f[o], f[o + 1], f[o + 2])
    };
    let bar = |x: i32| {
        let n = (ZY as i32..ZY as i32 + ZH as i32).filter(|&y| {
            let (r, g, _) = px(x + 2, y);
            r > 200 && g > 200
        });
        match n.count() {
            0 => None,
            c => Some(c as u8 - 1),
        }
    };
    let name_px = (280..340)
        .flat_map(|y| (240..390).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let (r, g, b) = px(x, y);
            r > 120 && g > 120 && b < 80
        })
        .count();
    Zone { hour: [bar(100), bar(108)], min: [bar(130), bar(138)], ampm: bar(160), day: bar(180), name_px }
}

/// The zone dial at local time hh:mm with the given 12/24 h setting, UTC offset and cities.
fn zone(mods: &[&str], h12: u32, hh: u8, mm: u8, local_q: i8, cities: &[(u8, i8, &str)]) -> Option<Zone> {
    let f = draw(mods, &build(&zone_elements()), QUIET + 1000, |w| {
        w.cpu.store(CFG + 1062, 1, h12).unwrap();
        set_world_clock(w, local_q, cities);
        let k = Clock { year: 2026, month: 12, day: 13, hour: hh, min: mm, sec: 0 };
        w.cpu.host.clock = k;
        let mut tm = k.year.to_le_bytes().to_vec();
        tm.extend([k.month, k.day, k.hour, k.min, k.sec, 0]);
        w.cpu.write(0x15_7E48, &tm).unwrap();
    })?;
    Some(read_zone(&f))
}

const HERE: (u8, i8, &str) = (0x80, 4, "Madrid"); // the watch's own clock, UTC+1

#[test]
fn second_zone_shows_the_first_city() {
    // 20:38 at UTC+1; Tokyo (+9) is 04:38 the next day. 24 h: no AM/PM.
    let Some(z) = zone(&["dial-ext"], 0, 20, 38, 4, &[HERE, (1, 36, "Tokyo"), (2, -20, "New York")]) else { return };
    assert_eq!((z.hour, z.min, z.ampm, z.day), ([Some(0), Some(4)], [Some(3), Some(8)], None, Some(2)), "Tokyo, 24 h");
    if std::path::Path::new(FONT).exists() {
        assert!(z.name_px > 20, "the city's name is drawn ({} px)", z.name_px);
    } else {
        eprintln!("SKIPPED: the name check (system font not present: {FONT})");
    }
    // The list order decides: New York (-5) first is 14:38 the same day; in 12 h, 02 PM.
    let z = zone(&["dial-ext"], 1, 20, 38, 4, &[(2, -20, "New York"), HERE, (1, 36, "Tokyo")]).unwrap();
    assert_eq!((z.hour, z.min, z.ampm, z.day), ([Some(0), Some(2)], [Some(3), Some(8)], Some(1), Some(1)), "New York, 12 h");
    // Quarter-hour offsets and the day before: 00:10 at UTC+1 is 23:10 UTC the day before; Kathmandu
    // (+5:45) is then 04:55 today, Honolulu (-10) 13:10 the day before. 12 h: 01 PM; 00 h shows 12.
    let z = zone(&["dial-ext"], 0, 0, 10, 4, &[(3, 23, "Kathmandu")]).unwrap();
    assert_eq!((z.hour, z.min, z.day), ([Some(0), Some(4)], [Some(5), Some(5)], Some(1)), "Kathmandu");
    let z = zone(&["dial-ext"], 1, 0, 10, 4, &[(4, -40, "Honolulu")]).unwrap();
    assert_eq!((z.hour, z.min, z.ampm, z.day), ([Some(0), Some(1)], [Some(1), Some(0)], Some(1), Some(0)), "Honolulu");
    let z = zone(&["dial-ext"], 1, 1, 5, 4, &[(5, 0, "London")]).unwrap();
    assert_eq!((z.hour, z.ampm), ([Some(1), Some(2)], Some(0)), "London at 00:05, 12 h");
}

#[test]
fn second_zone_needs_a_city_and_the_mod() {
    let blank = Zone { hour: [None; 2], min: [None; 2], ampm: None, day: None, name_px: 0 };
    // Only the watch's own clock, or no list: nothing.
    let Some(z) = zone(&["dial-ext"], 1, 20, 38, 4, &[HERE]) else { return };
    assert_eq!(z, blank, "no city");
    assert_eq!(zone(&["dial-ext"], 1, 20, 38, 4, &[]).unwrap(), blank, "empty list");
    // A stock firmware skips the ZONE_* types: the dial loads and draws, without the second time.
    assert_eq!(zone(&[], 1, 20, 38, 4, &[HERE, (1, 36, "Tokyo")]).unwrap(), blank, "stock firmware");
}

// --- second time zone: hands ------------------------------------------------------------------------

/// One hand of type `kind` (6 x 60, bright, pivot 10 px above its bottom) at the screen centre.
fn hand_dial(kind: u8) -> Vec<u8> {
    build(&[El { kind, frames: vec![block(6, 60, 6, 60)], w: 6, h: 60, x: 233, y: 233, aln: 0, cx: 10, cy: 3 }])
}

/// `dial` drawn at local time hh:mm:20 (UTC+1) with these world-clock cities.
fn draw_at(dial: &[u8], hh: u8, mm: u8, cities: &[(u8, i8, &str)]) -> Option<Vec<u8>> {
    draw(&["dial-ext"], dial, QUIET + 1000, |w| {
        set_world_clock(w, 4, cities);
        let k = Clock { year: 2026, month: 12, day: 13, hour: hh, min: mm, sec: 20 };
        w.cpu.host.clock = k;
        let mut tm = k.year.to_le_bytes().to_vec();
        tm.extend([k.month, k.day, k.hour, k.min, k.sec, 0]);
        w.cpu.write(0x15_7E48, &tm).unwrap();
    })
}

fn lit(f: &[u8]) -> usize {
    f.chunks(4).filter(|p| p[0] > 200 && p[1] > 200).count()
}

#[test]
fn second_zone_hands_turn_like_the_firmware_hands() {
    const ARMH: u8 = 0x03;
    const ARMM: u8 = 0x04;
    const ZONE_ARMH: u8 = 0x35;
    const ZONE_ARMM: u8 = 0x36;
    // A city in the watch's own zone: the zone's hands are the firmware's hands, pixel for pixel.
    let same = [HERE, (1, 4, "Paris")];
    let Some(h) = draw_at(&hand_dial(ARMH), 20, 38, &same) else { return };
    assert!(lit(&h) > 200, "the firmware's hour hand is drawn");
    assert_eq!(draw_at(&hand_dial(ZONE_ARMH), 20, 38, &same).unwrap(), h, "zone hour hand, same zone");
    let m = draw_at(&hand_dial(ARMM), 20, 38, &same).unwrap();
    assert_eq!(draw_at(&hand_dial(ZONE_ARMM), 20, 38, &same).unwrap(), m, "zone minute hand, same zone");
    // Tokyo (+9) at 20:38 UTC+1 is 04:38: the zone's hour hand is the firmware's at 04:38.
    let tokyo = [HERE, (1, 36, "Tokyo")];
    let at_tokyo = draw_at(&hand_dial(ARMH), 4, 38, &same).unwrap();
    assert_ne!(at_tokyo, h);
    assert_eq!(draw_at(&hand_dial(ZONE_ARMH), 20, 38, &tokyo).unwrap(), at_tokyo, "zone hour hand, Tokyo");
    // Kathmandu (+5:45, 23 quarter-hours): the minutes differ too (20:38 UTC+1 is 01:23 there).
    let ktm = [HERE, (1, 23, "Kathmandu")];
    assert_eq!(draw_at(&hand_dial(ZONE_ARMM), 20, 38, &ktm).unwrap(), draw_at(&hand_dial(ARMM), 1, 23, &same).unwrap(),
               "zone minute hand, Kathmandu");
    // No city: the watch's own time, so a dial whose only hands are these still shows the time.
    assert_eq!(draw_at(&hand_dial(ZONE_ARMH), 20, 38, &[HERE]).unwrap(), h, "no city: local time");
}
