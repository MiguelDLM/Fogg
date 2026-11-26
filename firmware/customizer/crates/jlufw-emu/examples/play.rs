//! play <toolchain> <fw.ufw> <packs dir> <out_dir> cmd...
use jlufw_emu::watch::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let packs: Vec<_> = ["G6_v0.2.2", "FOXBOX_v0.0.7", "AM35_v0.0.5", "KW17_v0.0.3"].iter().filter_map(|p| jlufw::uipack::UiPack::open(format!("{}/{p}_UI.bin", a[3])).ok()).collect();
    let font = std::fs::read(format!("{}/GoNotoCurrent_4bpp_H51_Font.bin", a[3])).ok();
    let (ext, rep) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    println!("{rep:?}");
    std::fs::create_dir_all(&a[4]).unwrap();
    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    let mut n = 0;
    macro_rules! go { ($e:expr, $l:expr) => {{ let t = std::time::Instant::now(); if let Err(e) = $e { println!("FAULT {} {e} {:x?}", $l, e.trace); }
        let f = w.take_frames(); println!("[{:?} subs {} on {} now {}] {}: win {:x} frames {} {:?} timers {:?}", w.cpu.host.measuring, w.cpu.b(GUI+55).unwrap(), w.get(SYS+72), w.cpu.host.now, $l, w.window(), f.len(), t.elapsed(), w.cpu.host.timers.iter().map(|t| (t.period, t.repeat)).collect::<Vec<_>>());
        if let Some(p) = f.last() { image::save_buffer(format!("{}/{n:03}.png", a[4]), p, 466, 466, image::ColorType::Rgba8).unwrap(); n += 1; } }} }
    go!(w.boot(ext, true), "boot");
    for c in &a[5..] {
        let v: Vec<u32> = c[1..].split(',').filter(|s| !s.is_empty()).map(|s| if c.starts_with('w') || c.starts_with('b') { u32::from_str_radix(s, 16).unwrap() } else { s.parse().unwrap() }).collect();
        match &c[..1] {
            "t" => go!(w.tick(v[0] as u64), c),
            "w" => go!(w.load_window(v[0]), c),
            "k" => go!(w.key(v[0], v[1]), c),
            "p" => go!(w.touch(v[0], v[1] as i32, v[2] as i32), c),
            // swipe x0,y0,x1,y1
            "s" => { let n = 10; let (x0, y0, x1, y1) = (v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32);
                let mut r = w.touch(1, x0, y0);
                for i in 1..=n { if r.is_ok() { r = w.tick(16); } if r.is_ok() { r = w.touch(2, x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n); } }
                if r.is_ok() { r = w.touch(3, x1, y1); } if r.is_ok() { r = w.tick(400); } go!(r, c) }
            // click
            "c" => { let (x, y) = (v[0] as i32, v[1] as i32); let mut r = w.touch(1, x, y); if r.is_ok() { r = w.tick(60); } if r.is_ok() { r = w.touch(3, x, y); } if r.is_ok() { r = w.tick(400); } go!(r, c) }
            // walk: cadence in tenths of a step per second
            "g" => w.cpu.host.motion.cadence = v[0] as f32 / 10.0,
            "a" => w.set_steps(v[0]),
            "r" => go!(w.redraw(), c),
            "D" => { let f = std::fs::read(&std::env::var("DIAL").unwrap()).unwrap(); w.cpu.host.ext[EXT_DIAL..EXT_DIAL + f.len()].copy_from_slice(&f); go!(w.cpu.call(0x60551ec, &[]), "loaddial"); w.put(0x158058 + 334 * 4, v[0]); go!(w.redraw(), c); }
            "m" => { let l = [Menu::Main, Menu::Settings, Menu::Tools][v[0] as usize]; go!(w.load_window(0x1520ec), "dial"); go!(w.open_item(l, v[1]), c); go!(w.tick(100), c) }
            "b" => { w.cpu.store(v[0], 1, v[1]).unwrap(); }
            _ => {}
        }
    }
    println!("log {:?}", w.cpu.host.log.iter().rev().take(10).collect::<Vec<_>>());
    println!("missing {:x?} {:?}", w.cpu.host.gpu.missing, w.cpu.host.gpu.unknown);
}
