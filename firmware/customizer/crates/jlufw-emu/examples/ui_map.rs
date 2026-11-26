//! Every window of the firmware, run: what it shows (the texts it draws), and where each touch,
//! swipe and key takes it, with the transition used. Writes `map.tsv`, `windows.tsv` and one
//! PNG per window into the directory given.
//!
//! cargo run --release -p jlufw-emu --example ui_map -- <dir>

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::cpu::Fault;
use jlufw_emu::watch::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
const GUI: u32 = 0x15_BBF0;
const LOAD: u32 = 0x0601_5D26;
const TEXT: u32 = 0x0600_D77A;

fn utf16(c: &Core, a: u32) -> String {
    let mut v = Vec::new();
    for i in 0..80 {
        let Ok(b) = c.bytes(a + 2 * i, 2) else { break };
        let u = u16::from_le_bytes([b[0], b[1]]);
        if u == 0 {
            break;
        }
        v.push(u);
    }
    String::from_utf16_lossy(&v).replace(['\t', '\n'], " ")
}

/// fw_draw_text(x0, y0, x1, y1, align, rtl, utf16, rgb, font)
fn on_text(c: &mut Core) -> Result<(), String> {
    let s = c.arg(2).map(|p| utf16(c, p)).unwrap_or_default();
    if !s.trim().is_empty() {
        c.host.log.push(format!("TEXT {s}"));
    }
    Ok(())
}

/// (window, mode, 0): mode 0 replace, 1 open on top, 2 back, 3 new stack, 4 back to it.
fn on_load(c: &mut Core) -> Result<(), String> {
    let (win, mode) = (c.r[0], c.r[1]);
    let kind = c.w(GUI + 1080).unwrap_or(0);
    let frames = c.bytes(GUI + 38, 1).map(|b| b[0]).unwrap_or(0);
    c.host.log.push(format!("LOAD {win:x} {mode} {kind} {frames}"));
    Ok(())
}

fn boot(app: &[u8], cfg: &[(String, Vec<u8>)], ext: &[u8], tc: &Path) -> Watch {
    let mut w = Watch::new(app, cfg.to_vec(), tc).unwrap();
    w.boot(ext.to_vec(), true).unwrap();
    w.tick(2000).unwrap();
    w.cpu.observers.insert(TEXT, on_text);
    w.cpu.observers.insert(LOAD, on_load);
    w
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Tap(i32, i32),
    Swipe(&'static str, (i32, i32), (i32, i32)),
    Key(u32, u32),
}

fn act(w: &mut Watch, a: Act) -> Result<(), Fault> {
    match a {
        Act::Tap(x, y) => {
            w.touch(1, x, y)?;
            w.tick(60)?;
            w.touch(3, x, y)?;
        }
        Act::Swipe(_, (x0, y0), (x1, y1)) => {
            w.touch(1, x0, y0)?;
            for i in 1..=10 {
                w.tick(16)?;
                w.touch(2, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10)?;
            }
            w.touch(3, x1, y1)?;
        }
        Act::Key(k, e) => w.key(k, e)?,
    }
    w.tick(900)
}

fn name(a: Act) -> String {
    match a {
        Act::Tap(x, y) => format!("toque {x},{y}"),
        Act::Swipe(n, ..) => format!("deslizar {n}"),
        Act::Key(k, e) => format!("tecla {k} ev {e}"),
    }
}

fn save_png(path: &Path, rgba: &[u8]) {
    let side = ((rgba.len() / 4) as f64).sqrt() as u32;
    let _ = image::save_buffer(path, rgba, side, side, image::ColorType::Rgba8);
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("directorio de salida"));
    std::fs::create_dir_all(out.join("windows")).unwrap();
    let fw = std::fs::read_dir(ROOT).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains("Thunder_V006") && p.extension().is_some_and(|x| x == "ufw")).unwrap();
    let fw = Firmware::open(fw).unwrap();
    let key = fw.chipkey();
    let app = fw.file_bytes("app", "app.bin", key).unwrap();
    let cfg = fw.config_items(key);
    let tc = std::fs::read_dir(format!("{ROOT}/sdk-build/toolchain")).unwrap().flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir()).unwrap();
    let packs_dir = format!("{ROOT}/../docs/ui_packages/downloads");
    let packs: Vec<UiPack> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"]
        .iter()
        .filter_map(|p| UiPack::open(Path::new(&packs_dir).join(format!("{p}_UI.bin"))).ok())
        .collect();
    let font = std::fs::read(Path::new(&packs_dir).join("GoNotoCurrent_4bpp_H51_Font.bin")).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let ui = jlufw::fw_ui::extract_firmware_ui(&app);

    let mut w = boot(&app, &cfg, &ext, &tc);
    let mut windows = String::from("ventana\twidgets\ttextos\tmanejadores\n");
    let mut map = String::from("desde\tacción\tllega\tmodo\ttransición\tfotogramas\ttextos nuevos\n");
    let mut seen_text: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (n, win) in ui.windows.iter().enumerate() {
        let wv = win.ram_va;
        eprint!("\r{}/{} {wv:x}   ", n + 1, ui.windows.len());
        // The window alone, from an empty stack.
        let open = |w: &mut Watch| -> Result<(), Fault> {
            w.cpu.call(LOAD, &[wv, 3, 0])?;
            w.tick(700)
        };
        // Each window from a fresh boot: a tap may have changed the language or a setting.
        w = boot(&app, &cfg, &ext, &tc);
        w.cpu.host.log.clear();
        w.take_frames();
        if open(&mut w).is_err() {
            w = boot(&app, &cfg, &ext, &tc);
            let _ = writeln!(windows, "{wv:x}\t{}\t(falla al abrirse)\t", win.widget_count);
            continue;
        }
        let texts: Vec<String> = w.cpu.host.log.iter().filter_map(|l| l.strip_prefix("TEXT ").map(str::to_string)).collect();
        let mut uniq: Vec<String> = Vec::new();
        for t in &texts {
            if !uniq.contains(t) {
                uniq.push(t.clone());
            }
        }
        if let Some(f) = w.take_frames().last() {
            save_png(&out.join("windows").join(format!("{wv:x}.png")), f);
        }
        let _ = writeln!(windows, "{wv:x}\t{}\t{}\t{}", win.widget_count, uniq.join(" | "), win.handlers.iter().map(|h| format!("{h:x}")).collect::<Vec<_>>().join(" "));
        seen_text.insert(wv, uniq.clone());

        // Where each thing it reacts to leads.
        let mut acts = vec![
            Act::Swipe("izquierda", (400, 233), (60, 233)),
            Act::Swipe("derecha", (60, 233), (400, 233)),
            Act::Swipe("arriba", (233, 400), (233, 60)),
            Act::Swipe("abajo", (233, 60), (233, 420)),
            Act::Key(21, 1),
            Act::Key(21, 3),
            Act::Key(22, 1),
        ];
        for i in 0..win.widget_count.min(16) as u32 {
            let b = win.widgets_va + 32 * i;
            let (x0, y0, x1, y1) = (w.get(b) & 0xFFFF, w.get(b) >> 16, w.get(b + 4) & 0xFFFF, w.get(b + 4) >> 16);
            if x1 > x0 && y1 > y0 && x1 <= 466 && y1 <= 466 {
                acts.push(Act::Tap(((x0 + x1) / 2) as i32, ((y0 + y1) / 2) as i32));
            }
        }
        for a in acts {
            if open(&mut w).is_err() {
                w = boot(&app, &cfg, &ext, &tc);
                continue;
            }
            w.cpu.host.log.clear();
            let r = act(&mut w, a);
            let to = w.window();
            let load = w.cpu.host.log.iter().rev().find_map(|l| l.strip_prefix("LOAD ").map(str::to_string));
            let new: Vec<String> = {
                let mut v: Vec<String> = Vec::new();
                for t in w.cpu.host.log.iter().filter_map(|l| l.strip_prefix("TEXT ")) {
                    if !uniq.iter().any(|u| u == t) && !v.iter().any(|x| x == t) {
                        v.push(t.to_string());
                    }
                }
                v
            };
            let (mode, kind, frames) = match load.as_deref().map(|l| l.split(' ').collect::<Vec<_>>()) {
                Some(f) if f.len() == 4 => (f[1].to_string(), f[2].to_string(), f[3].to_string()),
                _ => ("".into(), "".into(), "".into()),
            };
            match r {
                Err(e) => {
                    let _ = writeln!(map, "{wv:x}\t{}\tfallo: {}\t\t\t\t", name(a), e.msg);
                    w = boot(&app, &cfg, &ext, &tc);
                }
                Ok(()) if to != wv || !new.is_empty() || load.is_some() => {
                    let _ = writeln!(map, "{wv:x}\t{}\t{to:x}\t{mode}\t{kind}\t{frames}\t{}", name(a), new.iter().take(6).cloned().collect::<Vec<_>>().join(" | "));
                }
                Ok(()) => {}
            }
        }
    }
    std::fs::write(out.join("windows.tsv"), windows).unwrap();
    std::fs::write(out.join("map.tsv"), map).unwrap();
    eprintln!("\nlisto: {}", out.display());
}
