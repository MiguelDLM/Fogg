//! The frames a transition draws, as a strip per case: `<dir>/<case>.png`.
use std::path::{Path, PathBuf};

use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::watch::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn strip(path: &Path, frames: &[Vec<u8>]) {
    let n = frames.len().min(12);
    if n == 0 {
        return;
    }
    let side = ((frames[0].len() / 4) as f64).sqrt() as u32;
    let t = 160u32;
    let mut out = image::RgbaImage::new(t * n as u32, t);
    for (i, f) in frames.iter().take(n).enumerate() {
        let im = image::RgbaImage::from_raw(side, side, f.clone()).unwrap();
        let im = image::imageops::resize(&im, t, t, image::imageops::FilterType::Triangle);
        image::imageops::overlay(&mut out, &im, (i as u32 * t) as i64, 0);
    }
    out.save(path).unwrap();
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let fw = std::fs::read_dir(ROOT).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("Thunder_V006") && p.extension().is_some_and(|x| x == "ufw")).unwrap();
    let fw = Firmware::open(fw).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let tc = std::fs::read_dir(format!("{ROOT}/sdk-build/toolchain")).unwrap().flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir()).unwrap();
    let pd = format!("{ROOT}/../docs/ui_packages/downloads");
    let packs: Vec<UiPack> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"].iter().filter_map(|p| UiPack::open(Path::new(&pd).join(format!("{p}_UI.bin"))).ok()).collect();
    let font = std::fs::read(Path::new(&pd).join("GoNotoCurrent_4bpp_H51_Font.bin")).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let fresh = || {
        let mut w = Watch::new(&app, cfg.clone(), &tc).unwrap();
        w.boot(ext.clone(), true).unwrap();
        w.tick(2000).unwrap();
        w.take_frames();
        w
    };
    let swipe = |w: &mut Watch, (x0, y0): (i32, i32), (x1, y1): (i32, i32)| {
        w.touch(1, x0, y0).unwrap();
        for i in 1..=10 {
            w.tick(16).unwrap();
            w.touch(2, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10).unwrap();
        }
        w.touch(3, x1, y1).unwrap();
        w.tick(600).unwrap();
    };
    // Dial -> menu with the key.
    let mut w = fresh();
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();
    let f = w.take_frames();
    println!("tecla: {} fotogramas", f.len());
    strip(&dir.join("tecla_menu.png"), &f);
    // Menu -> an app by touch.
    w.touch(1, 233, 233).unwrap();
    w.tick(60).unwrap();
    w.touch(3, 233, 233).unwrap();
    w.tick(600).unwrap();
    let f = w.take_frames();
    println!("toque: {} fotogramas", f.len());
    strip(&dir.join("toque_app.png"), &f);
    // Dial -> next card by swipe.
    let mut w = fresh();
    swipe(&mut w, (400, 233), (60, 233));
    let f = w.take_frames();
    println!("deslizar: {} fotogramas", f.len());
    strip(&dir.join("deslizar_izq.png"), &f);
    let mut w = fresh();
    swipe(&mut w, (233, 60), (233, 420));
    let f = w.take_frames();
    println!("bajar: {} fotogramas", f.len());
    strip(&dir.join("deslizar_abajo.png"), &f);
}
