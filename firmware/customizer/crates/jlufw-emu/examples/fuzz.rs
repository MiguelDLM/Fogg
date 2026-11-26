//! fuzz <toolchain> <fw.ufw> <packs dir> <seed> <n>: random use of the watch; reports faults.
use jlufw_emu::watch::*;
use std::collections::BTreeMap;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let packs: Vec<_> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"].iter().filter_map(|p| jlufw::uipack::UiPack::open(format!("{}/{p}_UI.bin", a[3])).ok()).collect();
    let font = std::fs::read(format!("{}/GoNotoCurrent_4bpp_H51_Font.bin", a[3])).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let mut s: u64 = a[4].parse().unwrap();
    let n: u32 = a[5].parse().unwrap();
    let mut rnd = move |m: u64| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 8) % m };
    let mut faults: BTreeMap<String, (u32, String)> = BTreeMap::new();
    let mut wins: BTreeMap<u32, u32> = BTreeMap::new();
    let mut missing = std::collections::BTreeSet::new();
    let mut unknown = std::collections::BTreeSet::new();
    let mut frames = 0;
    let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).unwrap();
    w.boot(ext.clone(), true).unwrap();
    let mut hist = Vec::new();
    for _ in 0..n {
        let x = rnd(466) as i32; let y = rnd(466) as i32;
        let (d, r) = match rnd(8) {
            0..=2 => { let mut r = w.touch(1, x, y); if r.is_ok() { r = w.tick(60); } if r.is_ok() { r = w.touch(3, x, y); } if r.is_ok() { r = w.tick(300); } (format!("c{x},{y}"), r) }
            3..=4 => { let (x1, y1) = match rnd(4) { 0 => (40, y), 1 => (430, y), 2 => (x, 40), _ => (x, 430) };
                let mut r = w.touch(1, x, y); for i in 1..=8 { if r.is_ok() { r = w.tick(16); } if r.is_ok() { r = w.touch(2, x + (x1 - x) * i / 8, y + (y1 - y) * i / 8); } } if r.is_ok() { r = w.touch(3, x1, y1); } if r.is_ok() { r = w.tick(300); } (format!("s{x},{y},{x1},{y1}"), r) }
            5 => { let k = 21 + rnd(3) as u32; (format!("k{k}"), w.key(k, 1)) }
            6 => { let k = 27 + rnd(2) as u32; (format!("k{k}"), w.key(k, 1)) }
            _ => { let t = rnd(1500); (format!("t{t}"), w.tick(t)) }
        };
        hist.push(d);
        frames += w.take_frames().len();
        *wins.entry(w.window()).or_default() += 1;
        missing.extend(w.cpu.host.gpu.missing.iter().copied()); unknown.extend(w.cpu.host.gpu.unknown.iter().cloned());
        if let Err(e) = r {
            let k = format!("{e} {:x?}", &e.trace[..e.trace.len().min(6)]);
            let h = hist[hist.len().saturating_sub(4)..].join(" ");
            faults.entry(k).or_insert((0, h)).0 += 1;
            w = Watch::new(&app, cfg.clone(), a[1].as_ref()).unwrap(); w.boot(ext.clone(), true).unwrap(); hist.clear();
        }
    }
    println!("{frames} frames, {} windows visited, {} missing images, unknown {unknown:?}", wins.len(), missing.len());
    for (f, (n, h)) in faults { println!("{n} {f}   <- {h}"); }
}
