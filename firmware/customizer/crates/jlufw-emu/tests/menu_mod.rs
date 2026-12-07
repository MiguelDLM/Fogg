//! The `menu` mod (firmware/mods/menu): one list of apps for the 5 main-menu styles (docs/08 §2).
//!
//! 1. With `MENU_LIST 0` (the manufacturer's own tables) the mod's row functions must draw exactly
//!    what the firmware's draw: every style, scrolled through, pixel for pixel.
//! 2. With `MENU_LIST 1` (the unified list) every style has the list's rows, and each row opens the app the
//!    firmware's dispatcher opens for that app_id.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const DUMPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps");
const CFG: u32 = 0x15_8058;
const MENU_WIN: u32 = 0x15_1F4C;
const DISPATCH: u32 = 0x0605_F78C;
const HC_FIND: u32 = 0x0602_034A;
/// The unified list (firmware/mods/menu/main.c, LIST).
const LIST: [u32; 34] = [
    25, 4, 8, 6, 0, 37, 1, 33, 11, 13, 16, 17, 12, 14, 9, 15, 36, 35, 19, 3, 40, 41, 42,
    22, 10, 32, 31, 21, 24, 34, 23, 26, 18, 2,
];
/// Each style's adapter: (click, count) pointers as the firmware reads them [L] (docs/08 §2). Honeycomb
/// keeps its count in its object (count None here).
const ADAPTERS: [(u32, Option<u32>); 5] = [
    (0x15_384C + 12, Some(0x15_384C + 16)), // 0 List (SYS+8092)
    (0x15_1990 + 4, None),                  // 1 Honeycomb (SYS+224)
    (0x15_1AF0 + 8, Some(0x15_1AF0 + 20)),  // 2 Bubbles (SYS+576)
    (0x060E_D914 + 4, Some(0x060E_D914 + 8)), // 3 Grid
    (0x060E_D920 + 4, Some(0x060E_D920 + 8)), // 4 Roller
];

struct Setup {
    app0: Vec<u8>,
    cfg: Vec<(String, Vec<u8>)>,
    tc: std::path::PathBuf,
    ext: Vec<u8>,
}

fn build(fw: &Firmware, tc: &std::path::Path, menu: Option<&str>) -> Vec<u8> {
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    // The mods of the published Fogg firmware and its language trim on both sides, so only the menu
    // differs (static-image also hooks menu_open: the chain is exercised).
    let mut mods: Vec<_> = ["mem-read", "static-image", "app-host"].iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    if let Some(list) = menu {
        let mut m = jlufw_mods::Mod::load(&std::path::Path::new(MODS).join("menu")).unwrap();
        m.set("MENU_LIST", list).unwrap();
        mods.push(m);
    }
    let work = std::env::temp_dir().join(format!("menu-mod-{}-{}", std::process::id(), menu.unwrap_or("x")));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    app
}

fn watch(s: &Setup, app: &[u8]) -> Watch {
    let mut w = Watch::new(app, s.cfg.clone(), &s.tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(app, s.cfg.clone(), &s.tc.join("bin")))
        .or_else(|_| Watch::new(app, s.cfg.clone(), &s.tc))
        .unwrap();
    w.boot(s.ext.clone(), true).unwrap();
    w.tick(1500).unwrap();
    w
}

fn open_menu(w: &mut Watch, style: u8) {
    w.cpu.write(CFG + 1077, &[style]).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(600).unwrap();
}

/// The frames of opening a style and scrolling it through (14 drags up, then 2 down).
fn tour(s: &Setup, app: &[u8], style: u8) -> Vec<Vec<u8>> {
    let mut w = watch(s, app);
    w.take_frames();
    open_menu(&mut w, style);
    let mut out = vec![w.take_frames().pop().expect("menu drawn")];
    for (i, (y0, y1)) in std::iter::repeat((380, 120)).take(14).chain(std::iter::repeat((120, 380)).take(2)).enumerate() {
        w.touch(1, 233, y0).unwrap();
        w.tick(20).unwrap();
        for k in 1..=5 {
            w.touch(2, 233, y0 + (y1 - y0) * k / 5).unwrap();
            w.tick(20).unwrap();
        }
        w.touch(3, 233, y1).unwrap();
        w.tick(900).unwrap();
        let f = w.take_frames();
        out.push(f.last().cloned().unwrap_or_else(|| panic!("style {style}: no frame after drag {i}")));
    }
    out
}

#[test]
fn one_menu_list_for_the_five_styles() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let (Ok(pack), Ok(font)) = (jlufw::uipack::UiPack::open(format!("{DUMPS}/ui_pack.bin")), std::fs::read(format!("{DUMPS}/fonts.bin"))) else {
        eprintln!("SKIPPED: needs firmware/dumps/ui_pack.bin and fonts.bin to compare what is drawn");
        return;
    };
    let app0 = build(&fw, &tc, None);
    let cfg = fw.config_items(fw.chipkey());
    let (ext, _) = external_flash(&app0, &cfg, &[&pack], Some(&font));
    let s = Setup { app0, cfg, tc, ext };
    let out = std::env::temp_dir().join("menu-mod");
    std::fs::create_dir_all(&out).unwrap();

    // 1. The manufacturer's tables through the mod's functions: the same pixels.
    let same = build(&fw, &s.tc, Some("0"));
    for style in 0u8..5 {
        let a = tour(&s, &s.app0, style);
        let b = tour(&s, &same, style);
        assert_eq!(a.len(), b.len());
        for (i, (fa, fb)) in a.iter().zip(&b).enumerate() {
            if fa != fb {
                image::save_buffer(out.join(format!("oem_s{style}_{i}.png")), fa, 466, 466, image::ColorType::Rgba8).unwrap();
                image::save_buffer(out.join(format!("mod_s{style}_{i}.png")), fb, 466, 466, image::ColorType::Rgba8).unwrap();
                let diff = fa.chunks(4).zip(fb.chunks(4)).filter(|(x, y)| x != y).count();
                panic!("style {style}, frame {i}: {diff} pixels differ (saved in {})", out.display());
            }
        }
        let mut distinct = a.clone();
        distinct.sort();
        distinct.dedup();
        assert!(distinct.len() >= 4, "style {style}: the drags must scroll ({} distinct frames)", distinct.len());
        eprintln!("style {style}: {} frames ({} distinct) identical to the firmware's", a.len(), distinct.len());
    }

    // 1b. Real taps (through the firmware's touch handling, so each style's own click call): the same
    // app opens as on the firmware, at several points of each style.
    let taps = [(233, 233), (233, 120), (233, 350), (120, 233), (350, 233), (165, 75), (395, 165), (300, 390), (60, 300)];
    for style in 0u8..5 {
        let mut opened = Vec::new();
        for app in [&s.app0, &same] {
            let mut got = Vec::new();
            for &(x, y) in &taps {
                let mut w = watch(&s, app);
                open_menu(&mut w, style);
                w.touch(1, x, y).unwrap();
                w.tick(40).unwrap();
                w.touch(3, x, y).unwrap();
                w.tick(900).unwrap();
                got.push(w.window());
            }
            opened.push(got);
        }
        assert_eq!(opened[0], opened[1], "style {style}: taps open the same apps");
        assert!(opened[0].iter().filter(|&&w| w != MENU_WIN).count() >= 1, "style {style}: taps open apps: {:x?}", opened[0]);
        eprintln!("style {style}: taps open {:x?}", opened[0]);
    }

    // 2. The unified list: 37 rows everywhere, each opening its app.
    let unified = build(&fw, &s.tc, Some("1"));
    for style in 0u8..5 {
        for (i, f) in tour(&s, &unified, style).iter().enumerate() {
            image::save_buffer(out.join(format!("unified_s{style}_{i}.png")), f, 466, 466, image::ColorType::Rgba8).unwrap();
        }
    }
    let mut oem = watch(&s, &s.app0);
    let mut want = Vec::new();
    for &id in &LIST {
        oem.load_window(MENU_WIN).unwrap();
        oem.tick(300).unwrap();
        oem.cpu.call(DISPATCH, &[id]).unwrap();
        oem.tick(600).unwrap();
        want.push(oem.window());
    }
    for style in 0u8..5 {
        let mut w = watch(&s, &unified);
        w.take_frames();
        open_menu(&mut w, style);
        let f = w.take_frames().pop().expect("menu drawn");
        image::save_buffer(out.join(format!("unified_s{style}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
        let (click_at, count_at) = ADAPTERS[style as usize];
        let count = match count_at {
            Some(a) => {
                let f = w.get(a);
                w.cpu.call(f, &[]).unwrap()
            }
            None => {
                let hc = w.cpu.call(HC_FIND, &[GUI + 15012]).unwrap();
                assert_ne!(hc, 0, "honeycomb object");
                w.cpu.bytes(hc + 9, 1).unwrap()[0] as u32
            }
        };
        assert_eq!(count, LIST.len() as u32, "style {style}: rows");
        for (row, &id) in LIST.iter().enumerate() {
            open_menu(&mut w, style);
            // Honeycomb's click takes its object (whose first word is the widget); the others ignore a0.
            let a0 = w.cpu.call(HC_FIND, &[GUI + 15012]).unwrap();
            let click = w.get(click_at);
            w.cpu.call(click, &[a0, row as u32]).unwrap();
            w.tick(600).unwrap();
            assert_eq!(w.window(), want[row], "style {style}, row {row} (app_id {id}): opened {:#x}", w.window());
        }
        eprintln!("style {style}: {} rows, each opens its app", LIST.len());
    }
}
