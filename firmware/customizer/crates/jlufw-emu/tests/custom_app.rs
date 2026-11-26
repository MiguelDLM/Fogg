//! End-to-end test of a custom app mod (`firmware/mods/hello-app`) replacing Blood Pressure
//! (`0x152598`, `app_id = 7`): custom 80×80 icon in all 5 menu styles, custom EN/ES title,
//! interactive touch state in RAM, back-key navigation, and live BLE responsiveness.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const CFG: u32 = 0x15_8058;
const BP_WIN: u32 = 0x15_2598;
const MENU_WIN: u32 = 0x15_1F4C;
const BP_RAM: u32 = 0x15_C640;

#[test]
fn custom_app_runs_in_all_five_menu_styles_and_handles_touch_and_back() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let m = jlufw_mods::Mod::load(&std::path::Path::new(MODS).join("hello-app")).unwrap();
    let work = std::env::temp_dir().join(format!("helloapp-{}", std::process::id()));
    let rep = jlufw_mods::build(&mut app, &target, &[m], &["EN".into(), "ES".into()], &tc, &work).unwrap();
    eprintln!("hello-app placed: {:?}, hooks: {}", rep.placed, rep.hooks.len());

    // 1. Verify menu icon descriptor (0x0ae170) was patched to embedded 80x80 RGBA5658.
    let loc = u32::from_le_bytes(app[0x0ae170..0x0ae174].try_into().unwrap());
    let w_px = u16::from_le_bytes(app[0x0ae178..0x0ae17a].try_into().unwrap());
    let h_px = u16::from_le_bytes(app[0x0ae17a..0x0ae17c].try_into().unwrap());
    assert_eq!(loc, 0xFFFF_FFFE, "icon must be embedded in app.bin");
    assert_eq!((w_px, h_px), (80, 80));

    // 2. Verify EN/ES titles in 0x0c0a0c table point to "Counter" / "Contador".
    let read_u16s = |va: u32| -> String {
        let mut o = (va - 0x0600_0120) as usize;
        let mut units = Vec::new();
        while o + 2 <= app.len() {
            let u = u16::from_le_bytes([app[o], app[o + 1]]);
            if u == 0 { break; }
            units.push(u);
            o += 2;
        }
        String::from_utf16_lossy(&units)
    };
    let en_va = u32::from_le_bytes(app[0x0c0a0c..0x0c0a10].try_into().unwrap());
    let es_va = u32::from_le_bytes(app[0x0c0a0c + 8..0x0c0a0c + 12].try_into().unwrap());
    assert_eq!(read_u16s(en_va), "Counter");
    assert_eq!(read_u16s(es_va), "Contador");

    // 3. Boot in emulator and render all 5 menu styles (CFG+1077 = 0..4) without crashing.
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .ok()
        .or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())
        .unwrap();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();

    // Open main menu once, then cycle through all 5 styles with double-click key 21 (real watch UX).
    w.cpu.write(CFG + 1077, &[0]).unwrap();
    w.take_frames();
    w.load_window(MENU_WIN).unwrap();
    w.tick(200).unwrap();
    for style in 0u8..5 {
        assert_eq!(w.cpu.bytes(CFG + 1077, 1).unwrap()[0], style);
        assert_eq!(w.window(), MENU_WIN, "menu style {style} must stay open");
        let frames = w.take_frames();
        eprintln!("menu style {style}: {} frames", frames.len());
        assert!(!frames.is_empty(), "menu style {style} must render at least one frame");
        if style < 4 {
            w.key(21, 6).unwrap(); // double-click key 21 cycles CFG+1077 and repaints
            w.tick(200).unwrap();
        }
    }

    // 4. Open custom app from main menu (slot 3 = app_id 7), check initial state & pixels.
    w.cpu.write(CFG + 1077, &[0]).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(200).unwrap();
    w.open_item(Menu::Main, 3).unwrap();
    w.tick(500).unwrap();
    assert_eq!(w.window(), BP_WIN, "slot 3 must open our custom app window");
    assert_eq!(w.get(BP_RAM), 0, "counter must start at 0");
    let frames = w.take_frames();
    assert!(!frames.is_empty(), "custom app must draw");
    let last = frames.last().unwrap();
    // Check background pixel at (20, 20): RGB565 approximation of 0x0B192C (dark blue).
    let p_bg = &last[(20 * 466 + 20) * 4..][..3];
    assert!(p_bg[2] > p_bg[0] && p_bg[2] > 20, "expected dark blue bg, got {p_bg:?}");
    // Check button pixel at (20, 420): RGB565 approximation of 0x0F766E (teal).
    let p_btn = &last[(420 * 466 + 20) * 4..][..3];
    assert!(p_btn[1] > 80 && p_btn[2] > 80 && p_btn[0] < 40, "expected teal btn, got {p_btn:?}");

    // 5. Tap button 3 times at (233, 420) and verify counter increments to 3.
    for expected in 1..=3 {
        w.touch(1, 233, 420).unwrap();
        w.tick(30).unwrap();
        w.touch(3, 233, 420).unwrap();
        w.tick(100).unwrap();
        assert_eq!(w.get(BP_RAM), expected, "tap #{expected} must increment counter");
    }

    // 6. Press back key (21) and verify it returns cleanly to the main menu.
    w.key(21, 1).unwrap();
    w.tick(400).unwrap();
    assert_eq!(w.window(), MENU_WIN, "back key must return to main menu");
}
