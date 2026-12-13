//! The `dial-slant` mod (firmware/mods/dial-slant): a number element of the custom `.bin` dial with a
//! per-digit step in ctx / cty (descriptor +18 / +19) is drawn along that line. Without the mod, or
//! with ctx = cty = 0, the firmware draws it left to right as always.
//!
//! The dial is built here: a black background and a battery percentage (type 0x26) whose 11 frames
//! are 8 x 6 and uncompressed: a bright 6 x 6 square, then 2 black columns. Battery 88 % gives "88%": three squares.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const G: u16 = 6; // the bright square's side
const FW_: u16 = 8; // frame width: the square, then 2 black columns so neighbours stay apart
const X: u16 = 100;
const Y: u16 = 200;

/// A two-element dial: background, then the battery number at (X, Y) with alnx 17 (left | vertical
/// centre) and the given per-digit step.
fn dial(ctx: i8, cty: i8) -> Vec<u8> {
    let bg = vec![0u8; 466 * 466 * 2];
    // 0xEFEF: bright red and green, the same with the bytes swapped (GUI+976); not 0xFFFF, which
    // the emulator takes for erased flash.
    let mut glyph = vec![0u8; (FW_ * G * 2) as usize];
    for y in 0..G as usize {
        for x in 0..G as usize {
            let o = (y * FW_ as usize + x) * 2;
            glyph[o..o + 2].copy_from_slice(&[0xEF, 0xEF]);
        }
    }
    let n_frames = 1 + 11;
    let table = 4 + 2 * 20;
    let data = table + n_frames * 4;
    let mut d = vec![0u8; data];
    d[0..2].copy_from_slice(&(n_frames as u16).to_le_bytes());
    d[2] = 2;
    d[3] = 0;
    let mut desc = |i: usize, off: u32, idx: u16, w: u16, h: u16, x: u16, y: u16, frames: u8, kind: u8, aln: u8,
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
    desc(0, data as u32, 0, 466, 466, 0, 0, 1, 0x02, 9, 0, 0);
    desc(1, (data + bg.len()) as u32, 1, FW_, G, X, Y, 11, 0x26, 1 | 16, ctx as u8, cty as u8);
    d[table..table + 4].copy_from_slice(&(bg.len() as u32).to_le_bytes());
    for f in 0..11 {
        let o = table + 4 * (1 + f);
        d[o..o + 4].copy_from_slice(&(glyph.len() as u32).to_le_bytes());
    }
    d.extend_from_slice(&bg);
    for _ in 0..11 {
        d.extend_from_slice(&glyph);
    }
    d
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

/// Boot, run `uptime_ms` (from boot), select the dial and draw it: the squares' corners.
fn render(mods: &[&str], ctx: i8, cty: i8, uptime_ms: u64) -> Option<Vec<(i32, i32)>> {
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
        let work = std::env::temp_dir().join(format!("dial-slant-{}-{ctx}-{cty}", std::process::id()));
        jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
        let _ = std::fs::remove_dir_all(&work);
    }
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg, &tc)).unwrap();
    let (ext, _) = external_flash(&app, &fw.config_items(fw.chipkey()), &[], None);
    w.boot(ext, true).unwrap();
    w.tick(uptime_ms).unwrap();
    if !w.screen_on() {
        w.wake().unwrap(); // the screen times out long before the mod's quiet period ends
        w.tick(500).unwrap();
    }
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.cpu.store(GUI + 4, 1, 88).unwrap(); // battery %
    let d = dial(ctx, cty);
    w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
    w.use_custom_dial().unwrap();
    w.take_frames();
    w.redraw().unwrap();
    let frames = w.take_frames();
    let f = frames.last().expect("no frame drawn");
    if let Ok(p) = std::env::var("DIAL_SLANT_PNG") {
        image::save_buffer(format!("{p}-{}-{ctx}-{cty}.png", mods.len()), f, 466, 466, image::ColorType::Rgba8).unwrap();
        eprintln!("missing {:x?} unknown {:?}", w.cpu.host.gpu.missing, w.cpu.host.gpu.unknown);
    }
    Some(squares(f))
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
    let slant = render(&["dial-slant"], 10, 6, QUIET + 1000).unwrap();
    assert_eq!(slant, vec![(100, y0), (110, y0 + 6), (120, y0 + 12)], "slanted layout");
    // A negative step is signed: upwards.
    let up = render(&["dial-slant"], 9, -7, QUIET + 1000).unwrap();
    assert_eq!(up, vec![(100, y0), (109, y0 - 7), (118, y0 - 14)], "negative step");
    // Unmarked (ctx = cty = 0): the firmware's own layout, untouched by the mod.
    let plain = render(&["dial-slant"], 0, 0, QUIET + 1000).unwrap();
    assert_eq!(plain, stock, "unmarked number");
}

#[test]
fn quiet_after_boot() {
    // In the first 90 s after boot the mod only hands over to the firmware: the stock layout.
    let Some(early) = render(&["dial-slant"], 10, 6, 2500) else { return };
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
    boot_check(&["dial-slant"]);
    boot_check(&["mem-read", "static-image", "app-host", "menu", "cards", "dial-slant"]);
}

fn boot_check(mods: &[&str]) {
    let Ok(fw) = Firmware::open(FW) else { return };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else { return };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let ms: Vec<_> = mods.iter().map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("dial-slant-boot-{}-{}", std::process::id(), mods.len()));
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
    let d = dial(10, 6);
    ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
    w.boot(ext, true).unwrap();
    w.use_custom_dial().unwrap();
    w.tick(60_000).unwrap();
    let ran: std::collections::BTreeSet<String> = w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).cloned().collect();
    eprintln!("{mods:?}: {watched} mod addresses watched; {} distinct ran in boot + 60 s: {ran:?}", ran.len());
    assert!(!ran.is_empty(), "the hook is expected to run when the face is drawn");
    assert!(ran.len() <= 24, "more than the quiet check ran at boot");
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
