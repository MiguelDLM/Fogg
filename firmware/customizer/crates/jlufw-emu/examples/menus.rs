//! Each item of the main, tools and settings menus: the window it opens (its own click handler).
//! Then the cards beside the clock face, swiping on and on.
use std::path::Path;

use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::watch::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn main() {
    let fw = std::fs::read_dir(ROOT).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("Thunder_V006") && p.extension().is_some_and(|x| x == "ufw")).unwrap();
    let fw = Firmware::open(fw).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let tc = std::fs::read_dir(format!("{ROOT}/sdk-build/toolchain")).unwrap().flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir()).unwrap();
    let pd = format!("{ROOT}/../docs/ui_packages/downloads");
    let packs: Vec<UiPack> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"].iter().filter_map(|p| UiPack::open(Path::new(&pd).join(format!("{p}_UI.bin"))).ok()).collect();
    let font = std::fs::read(Path::new(&pd).join("GoNotoCurrent_4bpp_H51_Font.bin")).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let ui = jlufw::fw_ui::extract_firmware_ui(&app);
    let fresh = || {
        let mut w = Watch::new(&app, cfg.clone(), &tc).unwrap();
        w.boot(ext.clone(), true).unwrap();
        w.tick(1500).unwrap();
        w
    };
    for (menu, list, label) in [(Menu::Main, &ui.main_menu, "menú"), (Menu::Tools, &ui.tools_menu, "herramientas"), (Menu::Settings, &ui.settings_menu, "ajustes")] {
        for (i, e) in list.iter().enumerate() {
            let mut w = fresh();
            let r = w.open_item(menu, i as u32).and_then(|_| w.tick(800));
            match r {
                Ok(()) => println!("{label}\t{i}\t{}\t{:x}", e.title_en, w.window()),
                Err(f) => println!("{label}\t{i}\t{}\tfallo {}", e.title_en, f.msg),
            }
        }
    }
    // The cards: swipe left (and right) from the clock face until it repeats.
    for (dir, a, b) in [("izquierda", (400, 233), (60, 233)), ("derecha", (60, 233), (400, 233))] {
        let mut w = fresh();
        let mut seen = vec![w.window()];
        for _ in 0..14 {
            w.touch(1, a.0, a.1).unwrap();
            for i in 1..=10 {
                w.tick(16).unwrap();
                w.touch(2, a.0 + (b.0 - a.0) * i / 10, a.1).unwrap();
            }
            w.touch(3, b.0, b.1).unwrap();
            w.tick(700).unwrap();
            let now = w.window();
            if seen.contains(&now) {
                seen.push(now);
                break;
            }
            seen.push(now);
        }
        println!("tarjetas {dir}\t{}", seen.iter().map(|x| format!("{x:x}")).collect::<Vec<_>>().join(" → "));
    }
}
