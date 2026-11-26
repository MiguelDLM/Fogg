//! Behaviour of the real firmware under emulation. Skipped without the firmware, the toolchain or
//! the UI packs (none of them distributed).

use std::path::{Path, PathBuf};

use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::watch::{external_flash, Core, Menu, Watch};

const FW: &str = "../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw";
const PACKS: &str = "../../../../docs/ui_packages/downloads";
const TOOLCHAIN: &str = "../../../sdk-build/toolchain";

const DIAL: u32 = 0x15_20EC;
const HEART: u32 = 0x15_2738;
const SPO2: u32 = 0x15_2564;

fn toolchain() -> Option<PathBuf> {
    std::fs::read_dir(TOOLCHAIN).ok()?.flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir())
}

fn watch(bound: bool) -> Option<Watch> {
    let (tc, fw) = (toolchain()?, Firmware::open(FW).ok()?);
    let key = fw.chipkey();
    let app = fw.file_bytes("app", "app.bin", key)?;
    let config = fw.config_items(key);
    let packs: Vec<UiPack> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"]
        .iter()
        .filter_map(|p| UiPack::open(Path::new(PACKS).join(format!("{p}_UI.bin"))).ok())
        .collect();
    if packs.len() < 4 {
        return None;
    }
    let font = std::fs::read(Path::new(PACKS).join("GoNotoCurrent_4bpp_H51_Font.bin")).ok();
    let (ext, _) = external_flash(&app, &config, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let mut w = Watch::new(&app, config, &tc).unwrap();
    w.boot(ext, bound).unwrap();
    Some(w)
}

macro_rules! watch {
    ($bound:expr) => {
        match watch($bound) {
            Some(w) => w,
            None => {
                eprintln!("SKIPPED: firmware, toolchain or packs missing");
                return;
            }
        }
    };
}

fn lit(f: &[u8], x: usize, y: usize, w: usize, h: usize) -> usize {
    (y..y + h).flat_map(|y| (x..x + w).map(move |x| (y * 466 + x) * 4)).filter(|&i| f[i] > 60 || f[i + 1] > 60 || f[i + 2] > 60).count()
}

fn last(w: &mut Watch) -> Vec<u8> {
    w.take_frames().pop().expect("a frame")
}

#[test]
fn boots_to_the_dial_or_to_pairing() {
    let w = watch!(true);
    assert_eq!(w.window(), DIAL);
    assert_eq!(watch!(false).window(), 0x15_2AAC);
}

#[test]
fn spo2_animates_then_shows_the_value_under_the_animation() {
    let mut w = watch!(true);
    w.load_window(SPO2).unwrap();
    let mut balls = std::collections::HashSet::new();
    for _ in 0..8 {
        w.tick(500).unwrap();
        let f = last(&mut w);
        // The 160×160 frame at (153, 107).
        balls.insert((107..267).flat_map(|y| f[(y * 466 + 153) * 4..(y * 466 + 313) * 4].to_vec()).collect::<Vec<u8>>());
        assert_eq!(lit(&f, 193, 404, 66, 14), 0, "no SpO2 caption while measuring");
    }
    assert_eq!(balls.len(), 3, "three animation frames");
    w.tick(4000).unwrap();
    let f = last(&mut w);
    assert!(lit(&f, 155, 298, 150, 66) > 500, "value");
    assert!(lit(&f, 193, 404, 66, 14) > 40, "SpO2 caption");
    assert!(lit(&f, 153, 107, 160, 160) > 5000, "animation stays");
}

#[test]
fn off_the_wrist_nothing_is_measured() {
    let mut w = watch!(true);
    w.cpu.host.sensors.worn = false;
    w.tick(1500).unwrap();
    w.load_window(SPO2).unwrap();
    w.tick(9000).unwrap();
    w.take_frames();
    w.redraw().unwrap();
    assert_eq!(lit(&last(&mut w), 193, 404, 66, 14), 0);
}

#[test]
fn heart_rate_chart_records_min_and_max() {
    let mut w = watch!(true);
    w.cpu.host.sensors.hr = 72;
    w.load_window(HEART).unwrap();
    w.tick(1000).unwrap();
    let empty = last(&mut w);
    for hr in [72, 90] {
        w.cpu.host.sensors.hr = hr;
        w.tick(9000).unwrap();
    }
    // The firmware's own hourly record: max, then min (hour 10).
    let h = 0x15_83A6 + 10 * 8;
    let (max, min) = (w.cpu.b(h).unwrap(), w.cpu.b(h + 1).unwrap());
    assert!(max > min && (72..=90).contains(&max) && (60..=72).contains(&min), "{max} {min}");
    let full = w.take_frames().pop().unwrap_or(empty.clone());
    assert!(lit(&full, 60, 150, 350, 170) >= lit(&empty, 60, 150, 350, 170));
}

#[test]
fn steps_drive_the_activity_rings() {
    let mut w = watch!(true);
    w.load_window(0x15_2600).unwrap();
    w.tick(3000).unwrap();
    let before = lit(&last(&mut w), 0, 0, 466, 466);
    w.set_steps(6420);
    w.tick(2000).unwrap();
    let after = lit(&last(&mut w), 0, 0, 466, 466);
    assert!(after > before + 10_000, "{before} {after}");
}

#[test]
fn sport_icons_are_animated_and_a_workout_counts_down() {
    let mut w = watch!(true);
    w.open_item(Menu::Main, 5).unwrap();
    w.take_frames();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..12 {
        w.tick(300).unwrap();
        if let Some(f) = w.take_frames().pop() {
            // «Correr», second row.
            seen.insert((150..235).flat_map(|y| f[(y * 466 + 90) * 4..(y * 466 + 210) * 4].to_vec()).collect::<Vec<u8>>());
        }
    }
    assert!(seen.len() >= 6, "{} poses", seen.len());
    w.touch(1, 150, 290).unwrap();
    w.tick(60).unwrap();
    w.touch(3, 150, 290).unwrap();
    w.tick(400).unwrap();
    assert_eq!(w.window(), 0x15_36DC, "3-2-1");
    w.tick(4000).unwrap();
    assert_eq!(w.window(), 0x15_2154, "workout running");
}

#[test]
fn gestures_and_keys() {
    let mut w = watch!(true);
    w.tick(1500).unwrap();
    let swipe = |w: &mut Watch, (x0, y0): (i32, i32), (x1, y1): (i32, i32)| {
        w.touch(1, x0, y0).unwrap();
        for i in 1..=10 {
            w.tick(16).unwrap();
            w.touch(2, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10).unwrap();
        }
        w.touch(3, x1, y1).unwrap();
        w.tick(400).unwrap();
        w.window()
    };
    assert_eq!(swipe(&mut w, (233, 60), (233, 420)), 0x15_28A4, "control centre");
    assert_eq!(swipe(&mut w, (233, 420), (233, 60)), DIAL);
    assert_eq!(swipe(&mut w, (233, 400), (233, 60)), 0x15_2974, "notifications");
    swipe(&mut w, (233, 60), (233, 400));
    w.key(21, 1).unwrap();
    w.tick(400).unwrap();
    assert_eq!(w.window(), 0x15_1F4C, "menu");
}

/// Awake until minute `on` after 20:00, then 90-minute cycles of still, restless and stirring.
fn night(on: usize, off: usize) -> Vec<u8> {
    let mut x = 88_172_645_463_325_252u64;
    let mut r = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 9) % n
    };
    (0..900)
        .map(|m| match m {
            m if m < on || m >= off => 20 + r(40) as u8,
            m if (m - on) % 90 < 40 => 0,
            m if (m - on) % 90 < 86 && r(6) != 0 => 0,
            m if (m - on) % 90 < 86 => 1 + r(8) as u8,
            _ => 15 + r(25) as u8,
        })
        .collect()
}

#[test]
fn simulated_sleep_and_stress_render() {
    let mut w = watch!(true);
    w.tick(3000).unwrap();
    let s = w.sleep_night(&night(180, 660)).unwrap();
    assert!(s.total > 200 && s.deep > 30 && s.light > 30, "{s:?}");
    assert_eq!((s.stages[0].1, s.stages.last().unwrap().1), (17, 34), "start and end records");
    w.load_window(0x15_27D4).unwrap();
    w.tick(400).unwrap();
    assert!(lit(&last(&mut w), 0, 0, 466, 466) > 5_000, "sleep screen populated");

    let mut hourly = [0u8; 24];
    for h in 0..=10 {
        hourly[h] = 20 + (h as u8) * 6;
    }
    w.set_stress_history(&hourly);
    w.load_window(0x15_25CC).unwrap();
    w.tick(400).unwrap();
    assert!(lit(&last(&mut w), 40, 120, 380, 220) > 1_000, "stress chart populated");
}

#[test]
fn every_window_draws() {
    let fw = match Firmware::open(FW) {
        Ok(f) => f,
        Err(_) => return,
    };
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    for group in jlufw::fw_ui::extract_firmware_ui(&app).windows.chunks(12) {
        let mut w = watch!(true);
        for win in group {
            w.load_window(win.ram_va).unwrap_or_else(|e| panic!("{:#x}: {e} {:x?}", win.ram_va, e.trace));
            w.tick(400).unwrap_or_else(|e| panic!("{:#x}: {e} {:x?}", win.ram_va, e.trace));
        }
    }
}

fn on_load(c: &mut Core) -> Result<(), String> {
    let kind = c.w(0x15_BBF0 + 1080).unwrap_or(0);
    let frames = c.bytes(0x15_BBF0 + 38, 1).map(|b| b[0]).unwrap_or(0);
    c.host.log.push(format!("LOAD {:x} {} {kind} {frames}", c.r[0], c.r[1]));
    Ok(())
}

/// firmware/docs/09: the window manager, its transitions and the screen timeout, run.
#[test]
fn navigation_transitions_and_timeout() {
    let mut w = watch!(true);
    w.tick(1500).unwrap();
    w.cpu.observers.insert(0x0601_5D26, on_load);
    let swipe = |w: &mut Watch, (x0, y0): (i32, i32), (x1, y1): (i32, i32)| {
        w.touch(1, x0, y0).unwrap();
        for i in 1..=10 {
            w.tick(16).unwrap();
            w.touch(2, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10).unwrap();
        }
        w.touch(3, x1, y1).unwrap();
        w.tick(700).unwrap();
        w.window()
    };
    // The cards beside the clock face, by dragging.
    assert_eq!(swipe(&mut w, (400, 233), (60, 233)), 0x15_2600, "activity");
    assert_eq!(swipe(&mut w, (400, 233), (60, 233)), 0x15_27D4, "sleep");
    assert_eq!(swipe(&mut w, (60, 233), (400, 233)), 0x15_2600);
    assert_eq!(swipe(&mut w, (60, 233), (400, 233)), DIAL);
    assert_eq!(swipe(&mut w, (60, 233), (400, 233)), 0x15_1F80, "shortcuts");
    assert_eq!(swipe(&mut w, (400, 233), (60, 233)), DIAL);
    // The key: menu, replacing the clock face, zoom of type 2 in 5 frames.
    w.cpu.host.log.clear();
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();
    assert_eq!(w.window(), 0x15_1F4C);
    assert!(w.cpu.host.log.iter().any(|l| l == "LOAD 151f4c 0 2 5"), "{:?}", w.cpu.host.log);
    // An item of the list: opened on top, zoom from its icon (type 1, 4 frames).
    w.cpu.host.log.clear();
    w.touch(1, 233, 233).unwrap();
    w.tick(60).unwrap();
    w.touch(3, 233, 233).unwrap();
    w.tick(600).unwrap();
    assert!(w.cpu.host.log.iter().any(|l| l.starts_with("LOAD") && l.ends_with(" 1 1 4")), "{:?}", w.cpu.host.log);
    assert_ne!(w.window(), 0x15_1F4C);
    // The key from that app: one level back (mode 2), to the menu.
    w.cpu.host.log.clear();
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();
    assert_eq!(w.window(), 0x15_1F4C);
    assert!(w.cpu.host.log.iter().any(|l| l.starts_with("LOAD 0 2 ")), "{:?}", w.cpu.host.log);
    // From the menu: the clock face as a new stack (mode 3), type 2 in 5 frames.
    w.cpu.host.log.clear();
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();
    assert_eq!(w.window(), DIAL);
    assert!(w.cpu.host.log.iter().any(|l| l == "LOAD 1520ec 3 2 5"), "{:?}", w.cpu.host.log);
    // The screen goes off after CFG+94 seconds (10) on the clock face.
    assert_eq!(w.get(0x15_8058 + 94) & 0xFF, 10);
    w.touch(1, 10, 10).unwrap();
    w.touch(3, 10, 10).unwrap();
    w.tick(9_000).unwrap();
    assert_eq!(w.get(0x15_18B0 + 72), 2, "on");
    w.tick(3_000).unwrap();
    assert_ne!(w.get(0x15_18B0 + 72), 2, "off");
}
