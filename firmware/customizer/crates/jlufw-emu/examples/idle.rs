//! A window left alone: screen state (SYS+72) and current window, second by second.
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
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), None);
    for start in std::env::args().skip(1) {
        let win = u32::from_str_radix(&start, 16).unwrap();
        let mut w = Watch::new(&app, cfg.clone(), &tc).unwrap();
        w.boot(ext.clone(), true).unwrap();
        w.tick(1500).unwrap();
        println!("CFG+94 (segundos de pantalla) = {}", w.get(0x15_8058 + 94) & 0xFF);
        if win != 0 {
            w.open_item(Menu::Main, 1).ok();
            w.cpu.call(0x0601_5D26, &[win, 1, 0]).unwrap();
        }
        w.touch(1, 10, 10).unwrap();
        w.touch(3, 10, 10).unwrap();
        let mut last = (0, 0);
        for s in 0..70 {
            let now = (w.get(0x15_18B0 + 72), w.window());
            if now != last {
                println!("  {win:x}: t={s:>2} s  pantalla {}  ventana {:x}", now.0, now.1);
                last = now;
            }
            w.tick(1000).unwrap();
        }
    }
}
