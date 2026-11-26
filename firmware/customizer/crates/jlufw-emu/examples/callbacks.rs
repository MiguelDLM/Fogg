//! Which of a window's callbacks (+20..+48) runs on each event, by execution.
use std::path::Path;

use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::watch::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn note(c: &mut Core) -> Result<(), String> {
    let pc = c.pc;
    let (a, b, d) = (c.r[0], c.r[1], c.r[2]);
    c.host.log.push(format!("CB {pc:x} ({a:x}, {b:x}, {d:x})"));
    Ok(())
}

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
    let wins: Vec<u32> = std::env::args().skip(1).map(|s| u32::from_str_radix(&s, 16).unwrap()).collect();
    for win in wins {
        let mut w = Watch::new(&app, cfg.clone(), &tc).unwrap();
        w.boot(ext.clone(), true).unwrap();
        w.tick(1500).unwrap();
        let mut names = std::collections::HashMap::new();
        for off in (20..52).step_by(4) {
            let f = w.get(win + off);
            if f != 0 {
                w.cpu.observers.insert(f, note);
                names.insert(f, off);
            }
        }
        // the widgets' draw (+0x14) and touch (+0x18)
        let (wv, n) = (w.get(win), w.get(win + 4) & 0xFF);
        for i in 0..n.min(8) {
            for (o, k) in [(0x14, "dibujo"), (0x18, "toque")] {
                let f = w.get(wv + 32 * i + o);
                if f != 0 && !names.contains_key(&f) {
                    w.cpu.observers.insert(f, note);
                    names.insert(f, 1000 + i * 10 + if k == "toque" { 1 } else { 0 });
                }
            }
        }
        let show = |w: &mut Watch, what: &str| {
            let mut seen = Vec::new();
            for l in w.cpu.host.log.drain(..) {
                if let Some(r) = l.strip_prefix("CB ") {
                    let pc = u32::from_str_radix(r.split(' ').next().unwrap(), 16).unwrap();
                    let o = names[&pc];
                    let tag = if o >= 1000 { format!("widget{}.{}", (o - 1000) / 10, if o % 10 == 1 { "toque" } else { "dibujo" }) } else { format!("+{o}") };
                    let s = format!("{tag}{}", &r[r.find(' ').unwrap()..]);
                    if !seen.contains(&s) {
                        seen.push(s);
                    }
                }
            }
            println!("  {what}: {}", seen.join("  "));
        };
        println!("{win:x}");
        w.cpu.host.log.clear();
        w.cpu.call(0x0601_5D26, &[win, 1, 0]).unwrap();
        show(&mut w, "abrir (modo 1)");
        w.tick(1200).unwrap();
        show(&mut w, "1,2 s abierta");
        w.touch(1, 233, 233).unwrap();
        show(&mut w, "toque abajo");
        w.tick(60).unwrap();
        w.touch(3, 233, 233).unwrap();
        show(&mut w, "toque arriba");
        w.tick(600).unwrap();
        show(&mut w, "después");
        let _ = w.cpu.call(0x0601_5D26, &[win, 3, 0]);
        w.tick(300).unwrap();
        w.cpu.host.log.clear();
        w.touch(1, 400, 233).unwrap();
        for i in 1..=10 {
            w.tick(16).unwrap();
            w.touch(2, 400 - 34 * i, 233).unwrap();
        }
        w.touch(3, 60, 233).unwrap();
        show(&mut w, "deslizar izquierda");
        w.tick(600).unwrap();
        let _ = w.cpu.call(0x0601_5D26, &[win, 3, 0]);
        w.tick(300).unwrap();
        w.cpu.host.log.clear();
        w.key(21, 1).unwrap();
        show(&mut w, "tecla 21 clic");
        w.tick(600).unwrap();
        show(&mut w, "tras tecla");
    }
}
