//! The Omnitrix app (`firmware/apps/omnitrix`) on the emulated watch: installed over 07F4, opened from
//! the launcher, driven with the crown, the crown press (key 23), a tap and back.
//!
//! What it checks:
//! - its silhouettes are RGBA5658-RLE images (`build.py ... rle`) and the GPU draws them from the app's
//!   own image in the store;
//! - the hourglass transition masks and reveals the silhouette, the crown changes it, steps that come
//!   during a transition are kept, and a fast turn skips several;
//! - the transformation flash and the way back to the logo; back from the logo leaves the app;
//! - how many GPU jobs a frame takes: each one is a `malloc` in `imb_malloc` (0x60091D8), which resets
//!   the watch when it fails [L]. The frames are saved as PNGs in `$TMPDIR/omnitrix/`.

use jlufw::fapp::{self, Package};
use jlufw::Firmware;
use jlufw_emu::watch::*;
use std::cell::Cell;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const TARGET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/targets/thunder_v006.txt");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const APPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps");

const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;
const MENU_WIN: u32 = 0x15_1F4C;
const CYCLE_WIN: u32 = 0x15_2704;
const CYCLE_ROW: u32 = 20;
const BP_RAM: u32 = 0x15_C640;
const ROW_Y0: i32 = 112;
const LIMITS: [u32; 6] = [0xFE16_E63C, 0x0600_0120, 0xF817_C908, 0xF817_10E0, 0xF802_0000, 0xF800_0004];
const GPU_ENQUEUE: u32 = 0x0600_AE68;

// state_t of omnitrix/main.c
const MODE: u32 = 0;
const CUR: u32 = 12;
const PENDING: u32 = 16;
const MAX_JOBS: u32 = 32;
const JOBS: u32 = 36;
const M_LOGO: u32 = 0;
const M_OPEN: u32 = 1;
const M_SHOW: u32 = 2;
const M_CLOSE: u32 = 3;
const M_FLASH: u32 = 4;

thread_local!(static JOBS_SEEN: Cell<u32> = const { Cell::new(0) });

/// The firmware's GPU queue (hooked by the emulator): counts the jobs of a frame.
fn enq(c: &mut Core) -> Result<(), String> {
    JOBS_SEEN.with(|m| m.set(m.get() + 1));
    hooks::gpu(c)
}
/// The sine generator (audio_dec_sine_app_*, 0x615D824 / D8D8 / D718): the emulator has no audio.
/// Logs the first segment's frequency (Hz * 512 [L], docs/05) and hands out a decoder handle.
fn sine_create(c: &mut Core) -> Result<(), String> {
    let hz = c.w(c.r[0])? / 512;
    c.host.log.push(format!("SINE {hz}"));
    c.r[0] = 0x5155;
    Ok(())
}
fn sine_nop(_c: &mut Core) -> Result<(), String> {
    Ok(())
}
fn current_task(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0x060E_D449;
    Ok(())
}
fn tone_play(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0;
    Ok(())
}
fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn sma_frame(body: Vec<u8>) -> Vec<u8> {
    let mut crc: u16 = 0;
    for &b in &body {
        crc ^= b as u16;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn deliver(w: &mut Watch, key: u16, pkt: &[u8]) -> Vec<u8> {
    w.cpu.write(PKT, pkt).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, pkt.len() as u32]).unwrap();
    let tag = format!("TX{key:04x}:");
    let hex = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).unwrap_or_default();
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn query(w: &mut Watch, data: &[u8]) -> Vec<u8> {
    let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x10];
    body.extend_from_slice(data);
    deliver(w, fapp::KEY, &sma_frame(body))
}

fn install(w: &mut Watch, p: &Package) -> u32 {
    let mut q = vec![fapp::CMD_ALLOC];
    q.extend(p.footprint().to_be_bytes());
    q.extend(p.ram_size.to_be_bytes());
    let d = query(w, &q);
    assert_eq!(d[0], 0, "alloc: {}", fapp::status(d[0]));
    let addr = u32::from_be_bytes(d[1..5].try_into().unwrap());
    let file = p.install_blob(addr);
    let mut off = 0usize;
    while off < file.len() {
        let end = (off + 1018).min(file.len());
        let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x00, 0x00];
        body.extend_from_slice(&(file.len() as u32).to_be_bytes());
        body.extend_from_slice(&(off as u32).to_be_bytes());
        body.extend_from_slice(&file[off..end]);
        let ack = deliver(w, fapp::KEY, &sma_frame(body));
        assert_eq!(ack.first(), Some(&0), "block at {off}");
        off = end;
    }
    w.map_ext_code(addr, p.total() as usize).unwrap();
    addr
}

fn mode(w: &Watch) -> u32 {
    let v = w.get(BP_RAM);
    if v >> 24 == 0xFA { v & 0xFF } else { 0 }
}

fn tap(w: &mut Watch, x: i32, y: i32) {
    w.touch(1, x, y).unwrap();
    w.tick(80).unwrap();
    w.touch(3, x, y).unwrap();
    w.tick(100).unwrap();
}

/// Pixels that are not black inside a box.
fn lit(f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| f[(y * 466 + x) * 4..][..3] != [0, 0, 0]).count()
}

/// Pixels close to the silhouettes' green (0x46FF5A as RGB565, whatever the alpha blend left).
fn green(f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = &f[(y * 466 + x) * 4..][..3];
            p[1] > 200 && p[0] < 0x60 && p[2] < 0x70
        })
        .count()
}

struct Run {
    w: Watch,
    ram: u32,
    out: std::path::PathBuf,
}

impl Run {
    fn st(&self, off: u32) -> u32 {
        self.w.get(self.ram + off)
    }
    /// Redraws now: the frame, its GPU jobs (each one a malloc on the watch) and the CPU steps it took.
    fn frame(&mut self, name: &str) -> (Vec<u8>, u32, u64) {
        self.w.take_frames();
        JOBS_SEEN.with(|m| m.set(0));
        let s0 = self.w.cpu.steps;
        self.w.redraw().unwrap();
        let steps = self.w.cpu.steps - s0;
        let f = self.w.take_frames().pop().expect("a frame");
        image::save_buffer(self.out.join(format!("{name}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
        (f, JOBS_SEEN.with(|m| m.get()), steps)
    }
}

#[test]
fn omnitrix_silhouettes_hourglass_and_flash() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let built = std::process::Command::new("python3").arg(format!("{APPS}/sdk/build.py")).arg(format!("{APPS}/omnitrix")).output();
    assert!(built.as_ref().is_ok_and(|o| o.status.success()), "omnitrix did not build: {built:?}");
    let pkg = Package::parse(&std::fs::read(format!("{APPS}/omnitrix/build/omnitrix.fapp")).unwrap()).unwrap();
    assert_eq!((pkg.name().as_str(), pkg.abi), ("Omnitrix", 3));
    let pack = jlufw::uipack::UiPack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps/ui_pack.bin")).ok();
    let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps/fonts.bin")).ok();
    if pack.is_none() || font.is_none() {
        eprintln!("SKIPPED: needs firmware/dumps/ui_pack.bin and fonts.bin");
        return;
    }

    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(std::path::Path::new(TARGET)).unwrap();
    let ms: Vec<_> = ["static-image", "doom", "mem-read", "xip-probe", "app-host"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("omnitrix-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();

    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc.join("bin")))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc))
        .unwrap();
    let (ext, _) = external_flash(&app, &cfg, &pack.iter().collect::<Vec<_>>(), font.as_deref());
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.cpu.hooks.insert(0x0600_1044, capture_tx);
    for (i, v) in LIMITS.iter().enumerate() {
        w.cpu.store(0x00FF_E218 + 4 * i as u32, 4, *v).unwrap();
    }
    w.cpu.pc_limits = true;
    // The PSRAM heap as in app_host.rs: the firmware's allocator with the two screen buffers.
    w.cpu.call(0x0612_65EA, &[]).unwrap();
    w.put(GUI + 3156, 0);
    w.cpu.hooks.remove(&0x0612_6794);
    w.cpu.hooks.remove(&0x0612_6598);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x13_F770]).unwrap(), 0x0200_0010);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x6_A088]).unwrap(), 0x0213_F790);
    w.cpu.hooks.insert(0x0017_1380, current_task);
    w.cpu.hooks.insert(0x0600_2CFA, tone_play);
    w.cpu.hooks.insert(GPU_ENQUEUE, enq);
    w.cpu.hooks.insert(0x0615_D824, sine_create);
    w.cpu.hooks.insert(0x0615_D8D8, sine_nop);
    w.cpu.hooks.insert(0x0615_D718, sine_nop);
    w.cpu.write(0x15_8058 + 1077, &[0]).unwrap(); // list menu
    w.cpu.budget = 4_000_000_000;

    install(&mut w, &pkg);
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, CYCLE_ROW).unwrap();
    w.tick(200).unwrap();
    assert_eq!(w.window(), CYCLE_WIN);
    tap(&mut w, 233, ROW_Y0 + 20);
    assert_eq!(mode(&w), 2, "running");
    let ram = w.get(BP_RAM + 4) + 68;
    let out = std::env::temp_dir().join("omnitrix");
    std::fs::create_dir_all(&out).unwrap();
    let mut r = Run { w, ram, out };

    // 1. The logo: one image, the hourglass in its ring.
    assert_eq!(r.st(MODE), M_LOGO);
    let (f, jobs, steps) = r.frame("0_logo");
    assert!(r.w.cpu.host.gpu.missing.is_empty(), "every image found: {:?}", r.w.cpu.host.gpu.missing);
    eprintln!("logo: {jobs} GPU jobs, {steps} steps");
    assert!(green(&f, 133, 133, 333, 333) > 10_000, "logo drawn: {}", green(&f, 133, 133, 333, 333));
    assert_eq!(lit(&f, 0, 0, 466, 120), 0, "nothing else on screen");

    // 2. The crown press opens the first silhouette through the hourglass.
    r.w.key(23, 1).unwrap();
    assert_eq!(r.st(MODE), M_OPEN);
    r.w.tick(70).unwrap();
    let (f, jobs, steps) = r.frame("1_opening");
    eprintln!("opening: {jobs} GPU jobs ({} app), {steps} steps", r.st(JOBS));
    let opening = green(&f, 113, 93, 353, 373);
    r.w.tick(400).unwrap();
    assert_eq!(r.st(MODE), M_SHOW);
    let (f, jobs, steps) = r.frame("2_coloso");
    eprintln!("shown: {jobs} GPU jobs, {steps} steps");
    let full = green(&f, 113, 93, 353, 373);
    assert!(full > 25_000, "Coloso drawn: {full}");
    assert!(opening < full / 2, "half-open hourglass shows less of it: {opening} of {full}");
    assert_eq!(r.st(CUR), 0);

    // 3. The crown: the hourglass closes, the next silhouette opens.
    r.w.key(27, 1).unwrap();
    assert_eq!((r.st(MODE), r.st(PENDING)), (M_CLOSE, 1));
    r.w.tick(90).unwrap();
    let (f, _, _) = r.frame("3_closing");
    let edge = (93..373).filter(|&y| f[(y * 466 + 233) * 4 + 1] > 200).count();
    eprintln!("closing: {} green px, center column lit on {edge} rows", green(&f, 113, 93, 353, 373));
    r.w.tick(700).unwrap();
    assert_eq!((r.st(MODE), r.st(CUR), r.st(PENDING)), (M_SHOW, 1, 0), "second silhouette");
    let (f, _, _) = r.frame("4_bestia");
    assert!(green(&f, 113, 93, 353, 373) > 15_000);

    // 4. A fast turn: three steps while it closes land together.
    for _ in 0..3 {
        r.w.key(27, 1).unwrap();
        r.w.tick(20).unwrap();
    }
    r.w.tick(800).unwrap();
    assert_eq!((r.st(MODE), r.st(CUR)), (M_SHOW, 4), "skipped to the fifth");
    r.w.key(26, 1).unwrap();
    r.w.tick(800).unwrap();
    assert_eq!(r.st(CUR), 3, "and back one");
    let (_, _, _) = r.frame("5_cristal");
    // Backwards past the first wraps to the last.
    for _ in 0..4 {
        r.w.key(26, 1).unwrap();
        r.w.tick(10).unwrap();
    }
    r.w.tick(800).unwrap();
    assert_eq!(r.st(CUR), 5, "wrapped to the last");
    let (f, _, _) = r.frame("6_veloz");
    assert!(green(&f, 113, 93, 353, 373) > 8_000);

    // 5. The transformation: the hourglass fills green, a flash, it fades, back to the logo.
    tap(&mut r.w, 233, 233);
    assert_eq!(r.st(MODE), M_FLASH);
    r.w.tick(120).unwrap();
    let (_, jobs, steps) = r.frame("7_flash_fill");
    eprintln!("flash fill: {jobs} GPU jobs, {steps} steps");
    r.w.tick(190).unwrap();
    let (f, _, _) = r.frame("8_flash");
    assert!(lit(&f, 0, 0, 466, 466) > 466 * 466 * 9 / 10, "whole screen lit");
    r.w.tick(1000).unwrap();
    assert_eq!(r.st(MODE), M_LOGO, "back to the logo");
    let (f, _, _) = r.frame("9_logo_again");
    assert!(green(&f, 133, 133, 333, 333) > 10_000);
    eprintln!("most GPU jobs the app asked for in one frame: {}", r.st(MAX_JOBS));
    assert!(r.st(MAX_JOBS) <= 160, "a frame's fill_rect + image calls stay bounded: {}", r.st(MAX_JOBS));

    sequence(&mut r);

    // 6. Back: from a silhouette to the logo (the app stays), from the logo out of the app.
    r.w.key(27, 1).unwrap();
    r.w.tick(600).unwrap();
    assert_eq!(r.st(MODE), M_SHOW);
    r.w.key(21, 1).unwrap();
    r.w.tick(400).unwrap();
    assert_eq!((mode(&r.w), r.st(MODE)), (2, M_LOGO), "back: to the logo");
    r.w.key(21, 1).unwrap();
    r.w.tick(200).unwrap();
    assert_eq!(mode(&r.w), 1, "back from the logo: the launcher");
}

/// OMNITRIX_FRAMES=1: the whole sequence every 30 ms in `$TMPDIR/omnitrix/seq/` (for a GIF): open,
/// two crown steps, the transformation.
fn sequence(r: &mut Run) {
    if std::env::var("OMNITRIX_FRAMES").as_deref() != Ok("1") {
        return;
    }
    let dir = r.out.join("seq");
    std::fs::create_dir_all(&dir).unwrap();
    let mut n = 0;
    let mut shoot = |r: &mut Run, ms: u64| {
        for _ in 0..ms / 30 {
            r.w.tick(30).unwrap();
            let (f, _, _) = r.frame("seq_tmp");
            image::save_buffer(dir.join(format!("{n:03}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
            n += 1;
        }
    };
    shoot(r, 300);
    r.w.key(23, 1).unwrap();
    shoot(r, 900);
    for _ in 0..2 {
        r.w.key(27, 1).unwrap();
        shoot(r, 900);
    }
    r.w.key(23, 1).unwrap();
    shoot(r, 1200);
}
