//! The Doom app end to end on the emulated watch, stage B: the `doom` mod built into the OEM firmware,
//! the image (`firmware/doom/build/doom.img`) sent over BLE key 07F2 block by block, the app opened from
//! the main menu (Stock Market's slot, row 19; Blood Pressure keeps the image viewer), played with touch through the firmware's own touch dispatch,
//! and left with the back key.
//!
//! The CPU's PC limits are enforced as the watch reads them back, and the PSRAM is the firmware's own
//! allocator with the two screen buffers in it, as on the watch: the engine runs only inside the mod's
//! `xip` window and its block comes from that allocator. Leaving the screen off frees the block before
//! the firmware frees its buffers.
//!
//! What this cannot show: the real speed, or how the real chip behaves if the UI task changed core.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const TARGET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/targets/thunder_v006.txt");
const MOD_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/doom");
const DOOM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../doom/build");

const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;
const MENU_WIN: u32 = 0x15_1F4C;
const BP_WIN: u32 = 0x15_2598;
const STOCK_WIN: u32 = 0x15_2808;
const STOCK_ROW: u32 = 19;
const DOOM_EXT: usize = 0x4A_4000;
const KEY_LEFT: u32 = 0xac;
const KEY_UP: u32 = 0xad;
const KEY_RIGHT: u32 = 0xae;
const KEY_DOWN: u32 = 0xaf;
const KEY_FIRE: u32 = 0xa3;
const BP_RAM: u32 = 0x15_C640;
const LIVE: u32 = GUI + 3152;
const DOOM_BLOCK: u32 = 0x021A_9828;
/// Core 0's PC limits as the watch reads them back (docs/05 §4) [H].
const LIMITS: [u32; 6] = [0xFE16_E63C, 0x0600_0120, 0xF817_C908, 0xF817_10E0, 0xF802_0000, 0xF800_0004];

/// The firmware freeing its screen buffers (0x601140C with 4): how many PSRAM blocks are live then.
fn lcd_state(c: &mut Core) -> Result<(), String> {
    let (arg, live, doom) = (c.r[0], c.w(LIVE)?, c.w(BP_RAM + 4)?);
    c.host.log.push(format!("LCD{arg} live={live} doom_block={doom:#x}"));
    c.r[0] = 1;
    Ok(())
}

fn sma_crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in d {
        c ^= b as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    c
}

fn sma_file_block(key: u16, file: &[u8], off: usize) -> Vec<u8> {
    let end = (off + 1018).min(file.len());
    let mut body = vec![(key >> 8) as u8, key as u8, 0x00, 0x00];
    body.extend_from_slice(&(file.len() as u32).to_be_bytes());
    body.extend_from_slice(&(off as u32).to_be_bytes());
    body.extend_from_slice(&file[off..end]);
    let crc = sma_crc16(&body);
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn sym(syms: &str, name: &str) -> u32 {
    syms.lines()
        .find_map(|l| l.split_once(' ').filter(|(_, n)| *n == name).map(|(a, _)| u32::from_str_radix(a, 16).unwrap()))
        .unwrap_or_else(|| panic!("{name} not in doom.syms"))
}

fn send(w: &mut Watch, key: u16, file: &[u8]) -> Vec<String> {
    let mut acks = Vec::new();
    let mut off = 0usize;
    while off < file.len() {
        let pkt = sma_file_block(key, file, off);
        w.cpu.write(PKT, &pkt).unwrap();
        w.put(GUI + 604, PKT);
        w.cpu.host.log.clear();
        w.cpu.call(0x0604_78D4, &[PKT, pkt.len() as u32]).unwrap();
        acks.push(w.cpu.host.log.iter().find(|l| l.starts_with(&format!("TX{key:04x}:"))).cloned().unwrap_or_default());
        off = (off + 1018).min(file.len());
    }
    acks
}

/// Distinct colours on the picture's rectangle of a frame.
fn colours(f: &[u8]) -> usize {
    let mut s = std::collections::HashSet::new();
    for y in (113..353).step_by(5) {
        for x in (41..425).step_by(5) {
            s.insert(f[(y * 466 + x) * 4..][..3].to_vec());
        }
    }
    s.len()
}

#[test]
fn doom_app_from_ble_image_to_play_and_back() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let (Ok(image), Ok(syms), Ok(layout)) = (
        std::fs::read(format!("{DOOM}/doom.img")),
        std::fs::read_to_string(format!("{DOOM}/doom.syms")),
        std::fs::read_to_string(format!("{DOOM}/layout.txt")),
    ) else {
        eprintln!("SKIPPED: firmware/doom/build not present (fetch.sh, build.py)");
        return;
    };
    let engine_len: usize = layout.lines().find(|l| l.starts_with("engine")).unwrap().split_whitespace().nth(3).unwrap().parse().unwrap();

    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(std::path::Path::new(TARGET)).unwrap();
    // The set to flash: the image viewer keeps Blood Pressure, Doom takes Stock.
    let mods_dir = std::path::Path::new(MOD_DIR).parent().unwrap();
    let ms: Vec<_> = ["static-image", "doom", "mem-read", "xip-probe"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&mods_dir.join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("doomapp-{}", std::process::id()));
    let rep = jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = &ms;
    eprintln!("doom mod placed: {:?}, hooks: {}", rep.placed, rep.hooks.len());

    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc.join("bin")))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc))
        .unwrap();
    // The UI pack (the firmware's digits for the HUD) from a local dump when there is one (gitignored).
    let pack = jlufw::uipack::UiPack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps/ui_pack.bin")).ok();
    if pack.is_none() {
        eprintln!("note: no firmware/dumps/ui_pack.bin; pack images show as the emulator's magenta placeholders");
    }
    let (ext, _) = external_flash(&app, &cfg, &pack.iter().collect::<Vec<_>>(), None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    // The firmware's UI set-up stores 1 here (fw_603c000) [L]; the emulated boot skips that routine.
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.cpu.hooks.insert(0x0600_1044, capture_tx);
    // The PC limits, enforced for code in the external flash window.
    for (i, v) in LIMITS.iter().enumerate() {
        w.cpu.store(0x00FF_E218 + 4 * i as u32, 4, *v).unwrap();
    }
    w.cpu.pc_limits = true;
    // The firmware's PSRAM allocator instead of the emulator's stand-ins, holding the two screen
    // buffers as lcdMallocPsramBuff leaves them (the emulated boot does not allocate them).
    w.cpu.call(0x0612_65EA, &[]).unwrap();
    w.put(GUI + 3156, 0);
    w.cpu.hooks.remove(&0x0612_6794);
    w.cpu.hooks.remove(&0x0612_6598);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x13_F770]).unwrap(), 0x0200_0010);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x6_A088]).unwrap(), 0x0213_F790);
    w.cpu.hooks.insert(0x0601_140C, lcd_state);

    // 1. Without an image the app says so, and does not jump anywhere.
    w.cpu.write(0x15_8058 + 1077, &[0]).unwrap(); // list menu
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, 3).unwrap();
    w.tick(200).unwrap();
    assert_eq!(w.window(), BP_WIN, "row 3 is still the image viewer");
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, STOCK_ROW).unwrap();
    w.tick(200).unwrap();
    assert_eq!(w.window(), STOCK_WIN);
    assert_eq!(w.get(0x15_C640), 0, "no image: not running");
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();
    assert_eq!(w.window(), MENU_WIN);

    // 2. The image over BLE 07F2; a wrong size is refused.
    let acks = send(&mut w, 0x07F2, &image[..4096]);
    assert!(acks[0].starts_with("TX07f2:12"), "a partial-size image must be refused: {:?}", acks[0]);
    let acks = send(&mut w, 0x07F2, &image);
    assert!(acks.iter().all(|a| a.starts_with("TX07f2:00")), "07F2 block refused");
    eprintln!("sent {} blocks over 07F2 ({} B)", acks.len(), image.len());
    assert_eq!(&w.cpu.host.ext[DOOM_EXT..DOOM_EXT + image.len()], &image[..]);
    // The CPU runs the engine from the window; the emulator needs to be told it is code.
    w.map_ext_code(DOOM_EXT as u32, engine_len).unwrap();

    // 3. Open Doom from the menu: init runs in on_open, the timer drives it, frames show the picture.
    w.cpu.budget = 2_000_000_000;
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.take_frames();
    let has_clock_192 = |w: &Watch| (0..10).any(|i| w.cpu.b(GUI + 4850 + i).unwrap() == 5);
    assert!(!has_clock_192(&w), "192 MHz clock must not be requested before Doom opens");
    w.open_item(Menu::Main, STOCK_ROW).unwrap();
    assert_eq!(w.window(), STOCK_WIN);
    assert_eq!(w.get(0x15_C640), 1, "engine running after on_open");
    assert!(has_clock_192(&w), "192 MHz clock (request 5) active while Doom runs");
    assert_eq!(w.get(BP_RAM + 4), DOOM_BLOCK, "the engine's block, from the firmware allocator");
    assert_eq!(w.get(LIVE), 3, "screen buffers + Doom");
    let limits: Vec<u32> = (0..6).map(|i| w.cpu.load(0x00FF_E218 + 4 * i, 4).unwrap()).collect();
    assert_eq!(limits, LIMITS, "limits back to the OEM ones between calls");
    // 3 s of play: game time follows real time (35 tics a second), and the work per second stays far
    // below what a 192 MHz core can do (instructions are not cycles: a guard against regressions such as
    // re-inflating lumps every frame, not a speed measurement).
    let gt = sym(&syms, "gametic");
    let g0 = w.cpu.w(gt).unwrap();
    let s0 = w.cpu.steps;
    w.cpu.profile = Some(Default::default());
    w.tick(3000).unwrap();
    let frames = w.take_frames();
    let (tics, work) = (w.cpu.w(gt).unwrap() - g0, w.cpu.steps - s0);
    eprintln!("3 s of play: {tics} tics, {} frames, {:.1} M instructions a second", frames.len(), work as f64 / 3e6);
    assert!((95..=110).contains(&tics), "{tics} tics in 3 s");
    assert!(work < 300_000_000, "{work} instructions in 3 s");
    assert!(frames.len() > 20, "only {} frames in 3 s", frames.len());
    if let Some(p) = w.cpu.profile.take() {
        let mut v: Vec<_> = p.into_iter().collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.1));
        let top: Vec<String> = v.iter().take(5).map(|(page, n)| format!("{:#x} {:.0}%", page << 12, *n as f64 * 100.0 / work as f64)).collect();
        eprintln!("hottest 4 KB pages: {}", top.join(", "));
    }
    let last = frames.last().unwrap();
    assert!(colours(last) > 20, "picture not drawn");
    // The HUD in the strips: health and armour below the picture, ammo above (the firmware's digits).
    let lit = |f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize| {
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| f[(y * 466 + x) * 4..][..3] != [0, 0, 0]).count()
    };
    assert!(lit(last, 130, 380, 336, 412) > 100, "health / armour not drawn");
    assert!(lit(last, 190, 54, 276, 86) > 50, "ammo not drawn");
    assert!(lit(last, 150, 20, 316, 52) > 40, "diagnostic step/cycle ms not drawn");
    let corner = &last[(20 * 466 + 20) * 4..][..3];
    assert_eq!(corner, &[0, 0, 0], "outside the picture stays black");
    let out = std::env::temp_dir().join("doom-app");
    std::fs::create_dir_all(&out).unwrap();
    image::save_buffer(out.join("1_open.png"), last, 466, 466, image::ColorType::Rgba8).unwrap();

    // The screen stays on (window +44) past the backlight timeout.
    w.tick(15_000).unwrap();
    assert_eq!(w.get(0x15_18B0 + 72), 2, "display must stay on while Doom runs");
    w.take_frames();

    // 4. Touch: hold on the right third -> turning right after 150 ms; release -> stop.
    let (held, pulse) = (sym(&syms, "held"), sym(&syms, "pulse"));
    w.touch(1, 400, 233).unwrap();
    w.tick(60).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), 0, "a press is not movement before 150 ms");
    w.tick(400).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), KEY_RIGHT, "held right third turns right");
    let turning = w.take_frames();
    // Drag to the left third: the key follows the finger.
    w.touch(2, 300, 233).unwrap();
    w.touch(2, 100, 233).unwrap();
    w.tick(100).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), KEY_LEFT, "dragged to the left third");
    w.touch(3, 100, 233).unwrap();
    w.tick(60).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), 0, "release stops");
    // Black borders outside the game viewport also control movement so the finger does not cover it.
    w.touch(1, 233, 40).unwrap();
    w.tick(200).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), KEY_UP, "held top black border walks forward");
    w.touch(2, 233, 420).unwrap();
    w.tick(60).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), KEY_DOWN, "dragged to bottom black border walks back");
    w.touch(2, 20, 233).unwrap();
    w.tick(60).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), KEY_LEFT, "dragged to left black border turns left");
    w.touch(3, 20, 233).unwrap();
    w.tick(60).unwrap();
    assert_eq!(w.cpu.b(held).unwrap(), 0, "release from border stops");
    let a = turning.first().unwrap();
    let b = turning.last().unwrap();
    assert_ne!(a, b, "turning must change the picture");
    image::save_buffer(out.join("2_turned.png"), b, 466, 466, image::ColorType::Rgba8).unwrap();

    // A short tap on the picture: the firmware reports a click (no release) -> fire.
    w.touch(1, 233, 233).unwrap();
    w.tick(80).unwrap();
    w.touch(3, 233, 233).unwrap();
    assert_eq!(w.cpu.b(pulse).unwrap(), KEY_FIRE, "a tap on the picture fires");
    assert_eq!(w.cpu.b(held).unwrap(), 0, "a tap does not move");
    w.tick(300).unwrap();
    assert_eq!(w.cpu.b(pulse).unwrap(), 0, "fire is let go");
    w.take_frames();

    // A horizontal swipe does not leave the game (window +40).
    w.touch(1, 60, 233).unwrap();
    for x in (80..420).step_by(40) {
        w.touch(2, x, 233).unwrap();
        w.tick(16).unwrap();
    }
    w.touch(3, 420, 233).unwrap();
    w.tick(300).unwrap();
    assert_eq!(w.window(), STOCK_WIN, "a swipe must not navigate away");

    // 5. The screen goes off (as a key or the wrist would): within a tick the game ends and its block is
    // freed, so when the firmware frees its buffers (state 4 -> 5, 500 ms later) only they are live.
    w.cpu.call(0x0601_11DA, &[3]).unwrap();
    w.tick(100).unwrap();
    assert_eq!(w.get(BP_RAM), 12, "ended: screen off");
    assert_eq!((w.get(BP_RAM + 4), w.get(LIVE)), (0, 2), "Doom's block freed");
    assert!(!has_clock_192(&w), "192 MHz clock released when screen turns off");
    w.cpu.host.log.clear();
    w.tick(1000).unwrap();
    w.cpu.call(0x0601_11DA, &[5]).unwrap();
    let lcd: Vec<_> = w.cpu.host.log.iter().filter(|l| l.starts_with("LCD4")).cloned().collect();
    assert_eq!(lcd, ["LCD4 live=2 doom_block=0x0"], "buffers freed with only themselves live");
    // Back on: a tap starts a new game in the same block.
    w.wake().unwrap();
    w.tick(200).unwrap();
    w.touch(1, 233, 233).unwrap();
    w.tick(80).unwrap();
    w.touch(3, 233, 233).unwrap();
    w.tick(500).unwrap();
    assert_eq!((w.get(BP_RAM), w.get(BP_RAM + 4)), (1, DOOM_BLOCK), "a tap plays again");
    assert!(has_clock_192(&w), "192 MHz clock active again after restart");

    // 6. Back key: the app closes, the timer stops, the block goes back, the menu is back.
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();
    assert_eq!(w.window(), MENU_WIN);
    assert_eq!(w.get(0x15_C640), 0, "closed");
    assert_eq!((w.get(BP_RAM + 4), w.get(LIVE)), (0, 2), "block given back");
    assert!(!has_clock_192(&w), "192 MHz clock released after close");
    let steps = w.cpu.steps;
    w.tick(500).unwrap();
    eprintln!("after close: {} instructions in 500 ms (timer stopped)", w.cpu.steps - steps);
    assert_eq!(w.cpu.h(0x15_3A5E).unwrap(), 384, "Blood Pressure's button widget untouched");
    eprintln!("frames in {}", out.display());
}
