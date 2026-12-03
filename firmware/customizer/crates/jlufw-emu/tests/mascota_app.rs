//! The Mascota app (`firmware/apps/mascota`, ABI 4) on the emulated watch, with `app-host`'s
//! `data_image`: the pet's sprites come in the app's data (what the phone sends), not in the app.
//!
//! What it checks:
//! - without data the app says where to get the pet, and draws no sprite;
//! - with the phone's data (header + a Magdymon sprite, RGBA5658-RLE) the sprite is drawn from the
//!   data area, pixel for pixel, and the frame stays within a bounded number of GPU jobs;
//! - `data_image` refuses an image that does not fit inside the data (here a raw image whose rows run
//!   past it): nothing is drawn, the GPU is never pointed past the data;
//! - data that arrives while the launcher is on screen leaves the launcher its state (before, the end of
//!   the transfer wrote 0 over it, and here the app then never drew again).
//!
//! What it cannot check: the emulator decodes GPU jobs in Rust (`render.rs`), and it follows the RLE row
//! table where the watch's GPU reads rows in sequence (AGENTS.md). The sprites are plain RLE, so both
//! read them the same; the drawing on the watch is still to be seen [H].
//! Frames are saved as PNGs in `$TMPDIR/mascota/`.

use jlufw::dial::Image;
use jlufw::fapp::{self, Package};
use jlufw::uipack::{self, Kind};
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

// state_t of mascota/main.c
const OK: u32 = 128;
const PAGE: u32 = 136;
const HDR_LEN: usize = 128;
const GROUND_Y: i32 = 330;

thread_local!(static JOBS_SEEN: Cell<u32> = const { Cell::new(0) });

fn enq(c: &mut Core) -> Result<(), String> {
    JOBS_SEEN.with(|m| m.set(m.get() + 1));
    hooks::gpu(c)
}
fn current_task(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0x060E_D449;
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

fn send_file(w: &mut Watch, file: &[u8]) {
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
}

fn install(w: &mut Watch, p: &Package) -> u32 {
    let mut q = vec![fapp::CMD_ALLOC];
    q.extend(p.footprint().to_be_bytes());
    q.extend(p.ram_size.to_be_bytes());
    let d = query(w, &q);
    assert_eq!(d[0], 0, "alloc: {}", fapp::status(d[0]));
    let addr = u32::from_be_bytes(d[1..5].try_into().unwrap());
    send_file(w, &p.install_blob(addr));
    w.map_ext_code(addr, p.total() as usize).unwrap();
    addr
}

/// What the phone sends: CMD_DATA, then the 07F4 file.
fn app_data(w: &mut Watch, addr: u32, data: &[u8]) {
    let blob = fapp::data_blob(data);
    let st = query(w, &fapp::data_query(addr, blob.len() as u32))[0];
    assert_eq!(st, 0, "CMD_DATA: {}", fapp::status(st));
    send_file(w, &blob);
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

fn utf16(s: &str, n: usize) -> Vec<u8> {
    let mut u: Vec<u16> = s.encode_utf16().take(n - 1).collect();
    u.resize(n, 0);
    u.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// The pet's data as mascota/main.c reads it: pet_hdr_t, then the sprite at 128.
fn pet_data(sprite: &[u8], w: u16, h: u16, kind_size: u32, mood: u8) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend(0x3147_414Du32.to_le_bytes()); // "MAG1"
    d.extend(1u16.to_le_bytes()); // format
    d.extend(1u16.to_le_bytes()); // sprites
    d.extend([4, 3, 1, mood]); // adult, chubby form, FLAG_CHUBBY, mood
    d.extend([90, 26]); // weight, strength
    d.extend(3u16.to_le_bytes()); // streak
    d.extend(4u16.to_le_bytes()); // best streak
    d.extend(102u16.to_le_bytes()); // age
    d.extend(1710u32.to_le_bytes()); // xp
    d.extend(20790u32.to_le_bytes()); // day
    d.extend(utf16("Magdymon", 12));
    d.extend(utf16("Adulto · gordita", 20));
    d.extend((HDR_LEN as u32).to_le_bytes());
    d.extend(w.to_le_bytes());
    d.extend(h.to_le_bytes());
    d.extend(kind_size.to_le_bytes());
    d.extend([0u8; 12]); // sprite[1]
    d.extend([0u8; 12]); // reserved
    assert_eq!(d.len(), HDR_LEN);
    d.extend(sprite);
    d
}

/// The sprite as the phone ships it: art/magdymon/<name>.png scaled ×3, RGBA5658-RLE.
fn sprite(name: &str) -> (Image, Vec<u8>) {
    let png = image::open(format!("{APPS}/mascota/art/magdymon/{name}.png")).unwrap().to_rgba8();
    let big = image::imageops::resize(&png, png.width() * 3, png.height() * 3, image::imageops::FilterType::Nearest);
    let img = Image { w: big.width(), h: big.height(), rgba: big.into_raw() };
    let rle = uipack::encode(&img, Kind::Rgba5658Rle).unwrap();
    (img, rle)
}

fn rgb565(p: &[u8]) -> [u8; 3] {
    let (r, g, b) = (p[0] >> 3, p[1] >> 2, p[2] >> 3);
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
}

/// Where the opaque pixels of `img` match the frame best when it is drawn with its bottom centre at
/// (233 + dx, GROUND_Y + dy), over the vertical offsets the animation can take: (dy, matching share).
fn best_match(f: &[u8], img: &Image) -> (i32, f64) {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut best = (0, 0.0);
    for dy in -30..=6 {
        let (x0, y0) = (233 - w / 2, GROUND_Y + dy - h);
        let (mut ok, mut n) = (0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                let p = &img.rgba[((y * w + x) * 4) as usize..][..4];
                let (sx, sy) = (x0 + x, y0 + y);
                if p[3] != 255 || !(0..466).contains(&sx) || !(0..466).contains(&sy) {
                    continue;
                }
                n += 1;
                if f[((sy * 466 + sx) * 4) as usize..][..3] == rgb565(p) {
                    ok += 1;
                }
            }
        }
        let share = ok as f64 / n.max(1) as f64;
        if share > best.1 {
            best = (dy, share);
        }
    }
    best
}

struct Run {
    w: Watch,
    out: std::path::PathBuf,
}

impl Run {
    fn frame(&mut self, name: &str) -> (Vec<u8>, u32) {
        self.w.take_frames();
        JOBS_SEEN.with(|m| m.set(0));
        self.w.redraw().unwrap();
        let f = self.w.take_frames().pop().expect("a frame");
        image::save_buffer(self.out.join(format!("{name}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
        (f, JOBS_SEEN.with(|m| m.get()))
    }
    /// From the main menu the first time; later from the launcher that back left open, as a user does
    /// (and as app_host.rs does: reloading the menu window under a running launcher is not a real path).
    fn open_app(&mut self) -> u32 {
        if !(self.w.window() == CYCLE_WIN && mode(&self.w) == 1) {
            self.w.load_window(MENU_WIN).unwrap();
            self.w.tick(150).unwrap();
            self.w.open_item(Menu::Main, CYCLE_ROW).unwrap();
            self.w.tick(200).unwrap();
        }
        assert_eq!(self.w.window(), CYCLE_WIN);
        tap(&mut self.w, 233, ROW_Y0 + 20);
        assert_eq!(mode(&self.w), 2, "running");
        self.w.get(BP_RAM + 4) + 68
    }
    fn close_app(&mut self) {
        self.w.key(21, 1).unwrap();
        self.w.tick(300).unwrap();
        assert_eq!((mode(&self.w), self.w.window()), (1, CYCLE_WIN), "back: to the launcher");
    }
}

/// Pixels of the background grey (0x323232) inside a box.
fn grey(f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    let g = rgb565(&[0x32, 0x32, 0x32]);
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| f[(y * 466 + x) * 4..][..3] == g).count()
}

#[test]
fn mascota_draws_its_sprite_from_the_app_data() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let built = std::process::Command::new("python3").arg(format!("{APPS}/sdk/build.py")).arg(format!("{APPS}/mascota")).output();
    assert!(built.as_ref().is_ok_and(|o| o.status.success()), "mascota did not build: {built:?}");
    let pkg = Package::parse(&std::fs::read(format!("{APPS}/mascota/build/mascota.fapp")).unwrap()).unwrap();
    assert_eq!((pkg.name().as_str(), pkg.abi), ("Mascota", 4));
    assert!(pkg.data_size >= 32768, "room for the largest sprite and the header");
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
    let work = std::env::temp_dir().join(format!("mascota-{}", std::process::id()));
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
    w.cpu.hooks.insert(GPU_ENQUEUE, enq);
    w.cpu.write(0x15_8058 + 1077, &[0]).unwrap(); // list menu
    w.cpu.budget = 4_000_000_000;

    let addr = install(&mut w, &pkg);
    let out = std::env::temp_dir().join("mascota");
    std::fs::create_dir_all(&out).unwrap();
    let mut r = Run { w, out };

    // 1. No data yet: the message, and no sprite.
    let ram = r.open_app();
    assert_eq!(r.w.get(ram + OK), 0, "no data: not valid");
    let (f, jobs) = r.frame("0_no_data");
    assert!(grey(&f, 0, 0, 466, 466) > 466 * 466 / 2, "the grey background");
    assert!(grey(&f, 70, 170, 395, 300) < (325 * 130) * 97 / 100, "the message is written");
    // Text is not one job: the font is drawn in many (41 here for one message), as in Notas and Diag.
    eprintln!("no data: {jobs} GPU jobs");
    assert!(jobs <= 160, "GPU jobs per frame stay bounded: {jobs}");
    r.close_app();

    // 2. The phone's data: Magdymon adult, chubby. Drawn from the data area, pixel for pixel.
    let (img, rle) = sprite("adult_chubby");
    let data = pet_data(&rle, img.w as u16, img.h as u16, (rle.len() as u32) << 8 | 0x31, 80);
    assert!(data.len() + 4 <= pkg.data_size as usize, "fits the data area: {} B", data.len());
    // Sent while the launcher is on screen (the phone syncs at any time): the launcher keeps its state.
    app_data(&mut r.w, addr, &data);
    assert_eq!((mode(&r.w), r.w.window()), (1, CYCLE_WIN), "launcher state given back after the transfer");
    let ram = r.open_app();
    assert_eq!(r.w.get(ram + OK), 1, "the header is valid");
    r.w.tick(300).unwrap();
    assert!(!r.w.take_frames().is_empty(), "its timer repaints it");
    let (f, jobs) = r.frame("1_adult_chubby");
    assert!(r.w.cpu.host.gpu.missing.is_empty(), "every image found: {:?}", r.w.cpu.host.gpu.missing);
    let (dy, share) = best_match(&f, &img);
    eprintln!("sprite matched at dy {dy}: {:.2} % of its pixels; {jobs} GPU jobs", share * 100.0);
    assert!(share > 0.999, "the sprite, pixel for pixel: {share}");
    assert!(jobs <= 160, "GPU jobs per frame stay bounded (the limit omnitrix_app.rs keeps): {jobs}");
    // A tap makes it jump; later frames keep drawing it.
    tap(&mut r.w, 233, 200);
    r.w.tick(250).unwrap();
    let (f, _) = r.frame("2_hop");
    let (dy2, share2) = best_match(&f, &img);
    assert!(share2 > 0.999 && dy2 < 0, "mid-jump, higher up: dy {dy2}");
    // The crown turns to the stats page (no sprite there) and back.
    r.w.key(27, 1).unwrap();
    r.w.tick(50).unwrap();
    assert_eq!(r.w.get(ram + PAGE), 1, "crown: stats page");
    let (f, jobs) = r.frame("2b_stats");
    assert!(best_match(&f, &img).1 < 0.05, "no sprite on the stats page");
    assert!(grey(&f, 80, 96, 386, 420) < 306 * 324 * 95 / 100, "stats written");
    eprintln!("stats page: {jobs} GPU jobs");
    assert!(jobs <= 160, "GPU jobs per frame stay bounded: {jobs}");
    r.w.key(26, 1).unwrap();
    r.w.tick(50).unwrap();
    assert_eq!(r.w.get(ram + PAGE), 0, "crown back: the pet");
    r.close_app();

    // 3. An image that does not fit in the data: refused by data_image, nothing drawn where it would be.
    // Raw RGBA5658 (0x21) of the sprite's size takes w*3*h bytes, far more than the RLE that was sent.
    let raw_kind = 0x21u32;
    let data = pet_data(&rle, img.w as u16, img.h as u16, raw_kind, 80);
    app_data(&mut r.w, addr, &data);
    assert_eq!(mode(&r.w), 1);
    let ram = r.open_app();
    assert_eq!(r.w.get(ram + OK), 1, "the app's own check passes (raw kinds carry no size)");
    let (f, _) = r.frame("3_too_big");
    let (x0, x1) = (233 - img.w as usize / 2, 233 + img.w as usize / 2);
    let (y0, y1) = ((GROUND_Y - 30) as usize - img.h as usize, GROUND_Y as usize);
    let area = (x1 - x0) * (y1 - y0);
    // Only the background, its shadow and the text above can be there: no sprite colours.
    let (_, share) = best_match(&f, &img);
    assert!(share < 0.05, "no sprite drawn: {share}");
    assert!(grey(&f, x0, y0.max(120), x1, y1) > area * 7 / 10, "background where the sprite would be");
    r.close_app();
}
