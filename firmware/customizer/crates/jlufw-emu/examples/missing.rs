//! missing <toolchain> <fw.ufw> <packs dir>: which windows need images no file contains.
use jlufw_emu::watch::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let packs: Vec<_> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"]
        .iter()
        .filter_map(|p| jlufw::uipack::UiPack::open(format!("{}/{p}_UI.bin", a[3])).ok())
        .collect();
    let (ext, rep) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), None);
    println!("{rep:?}");
    for win in jlufw::fw_ui::extract_firmware_ui(&app).windows {
        let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).unwrap();
        if w.boot(ext.clone(), true).is_err() {
            continue;
        }
        w.cpu.host.gpu.missing.clear();
        let _ = w.load_window(win.ram_va);
        let _ = w.tick(1500);
        let m = &w.cpu.host.gpu.missing;
        if !m.is_empty() {
            println!("{:#x}: {} {:x?}", win.ram_va, m.len(), m.iter().take(3).map(|m| (m.ext, m.w, m.h)).collect::<Vec<_>>());
        }
    }
}
