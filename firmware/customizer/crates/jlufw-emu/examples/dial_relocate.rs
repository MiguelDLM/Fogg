//! Diagnostic for dial-slots: can a stored dial be shown with only its header in the custom slot?
//! The header (element table and frame sizes) is copied to 0x4A4000 with every element offset moved
//! by (stored address − 0x4A4000), modulo 2^32; the images stay where the dial is stored. Each dial
//! is drawn, with dial-ext built in, (a) whole in the slot, (b) stored in R1 (factory dials, above the
//! slot), (c) stored in R2 (font CJK glyphs, below the slot: the offsets wrap), over a few animation
//! steps and two times, and the frames are compared pixel by pixel. A fourth, whole-slot layout
//! again is the control. At each instant the layouts are drawn back to back (no time passes), the
//! header reloaded each time, as after a switch.
//!
//!     dial_relocate <toolchain bin> <Thunder V006 .ufw> docs/ui_packages/downloads dial-store/dials/*/build/dial.bin
//!
//! 2026-12-14: all 11 store dials (animations, hands of both zones, inclined numbers) SAME in R1 and R2.
use jlufw_emu::watch::*;

const R1: usize = 0x9F_5000;
const R2: usize = 0x1A_D000;

/// The bytes before the first image: header, element table, frame size table.
fn head_len(d: &[u8]) -> usize {
    let n = d[2] as usize;
    (0..n).map(|i| u32::from_le_bytes(d[4 + 20 * i..8 + 20 * i].try_into().unwrap()) as usize).min().unwrap()
}

fn relocated_head(d: &[u8], at: usize) -> Vec<u8> {
    let mut h = d[..head_len(d)].to_vec();
    let delta = (at as u32).wrapping_sub(EXT_DIAL as u32);
    for i in 0..d[2] as usize {
        let o = 4 + 20 * i;
        let off = u32::from_le_bytes(h[o..o + 4].try_into().unwrap());
        h[o..o + 4].copy_from_slice(&off.wrapping_add(delta).to_le_bytes());
    }
    h
}

fn set_time(w: &mut Watch, k: Clock) {
    w.cpu.host.clock = k;
    let mut tm = k.year.to_le_bytes().to_vec();
    tm.extend([k.month, k.day, k.hour, k.min, k.sec, 0]);
    w.cpu.write(0x15_7E48, &tm).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mods");
    let tc = std::path::Path::new(&a[1]).parent().and_then(|p| p.parent()).unwrap();
    let tc = jlufw_mods::find_toolchain(tc).expect("pi32v2 toolchain");
    let target = jlufw_mods::Target::load(&root.join("targets/thunder_v006.txt")).unwrap();
    let mods = vec![jlufw_mods::Mod::load(&root.join("dial-ext")).unwrap()];
    let work = std::env::temp_dir().join(format!("dial-relocate-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let packs: Vec<_> = ["G6_v0.2.2"]
        .iter()
        .filter_map(|p| jlufw::uipack::UiPack::open(format!("{}/{p}_UI.bin", a[3])).ok())
        .collect();
    let font = std::fs::read(format!("{}/GoNotoCurrent_4bpp_H51_Font.bin", a[3])).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());

    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    w.tick(92_000).unwrap();
    if !w.screen_on() {
        w.wake().unwrap();
        w.tick(500).unwrap();
    }
    w.set_steps(6420);
    w.tick(1000).unwrap();
    const CFG: u32 = 0x15_8058;
    w.cpu.store(CFG + 1429, 1, 72).unwrap();
    w.cpu.store(GUI + 4, 1, 76).unwrap();
    w.cpu.store(CFG + 1062, 1, 1).unwrap();
    w.cpu.store(GUI + 2300, 1, 1).unwrap();
    w.cpu.store(CFG + 83, 1, 4).unwrap();
    w.cpu.store(GUI + 684, 4, 4 * 900_000).unwrap();
    for (i, (id, q, name)) in [(0x80u8, 4i8, "Local"), (1, 36, "Tokyo")].iter().enumerate() {
        let mut item = vec![0u8; 68];
        item[0] = *id;
        item[1] = *q as u8;
        for (k, u) in name.encode_utf16().enumerate() {
            item[4 + 2 * k..6 + 2 * k].copy_from_slice(&u.to_le_bytes());
        }
        w.cpu.write(CFG + 4338 + 68 * i as u32, &item).unwrap();
    }
    w.cpu.store(CFG + 4882, 1, 2).unwrap();
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    let pristine = w.cpu.host.ext.clone();

    let times = [
        Clock { year: 2026, month: 12, day: 12, hour: 10, min: 8, sec: 36 },
        Clock { year: 2026, month: 3, day: 1, hour: 21, min: 47, sec: 5 },
    ];
    let mut all_ok = true;
    for path in &a[4..] {
        let d = std::fs::read(path).unwrap();
        let name = path.split('/').rev().nth(2).unwrap_or(path);
        // frames[placement][state]
        // Each layout of the external flash: whole in the slot, stored in R1, stored in R2, slot again.
        let layouts: Vec<Vec<u8>> = [None, Some(R1), Some(R2), None]
            .iter()
            .map(|place| {
                let mut e = pristine.clone();
                match *place {
                    None => e[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d),
                    Some(at) => {
                        e[at..at + d.len()].copy_from_slice(&d);
                        let h = relocated_head(&d, at);
                        e[EXT_DIAL..EXT_DIAL + h.len()].copy_from_slice(&h);
                    }
                }
                e
            })
            .collect();
        // frames[layout][state]: at each state the four layouts are drawn back to back, with no
        // time passing between them (the firmware reloads the header each time, as after a switch).
        let mut frames: Vec<Vec<Vec<u8>>> = vec![Vec::new(); layouts.len()];
        w.cpu.host.ext.copy_from_slice(&layouts[0]);
        w.use_custom_dial().unwrap();
        for k in times {
            for _ in 0..6 {
                set_time(&mut w, k);
                if !w.screen_on() {
                    w.wake().unwrap();
                }
                for (l, e) in layouts.iter().enumerate() {
                    w.cpu.host.ext.copy_from_slice(e);
                    w.cpu.call(0x0605_51EC, &[]).unwrap();
                    w.cpu.host.gpu.missing.clear();
                    w.take_frames();
                    w.redraw().unwrap();
                    frames[l].push(w.take_frames().pop().expect("frame"));
                    if !w.cpu.host.gpu.missing.is_empty() {
                        println!("{name} layout {l}: missing {:x?}", w.cpu.host.gpu.missing);
                    }
                }
                w.tick(170).unwrap();
            }
        }
        for (p, label) in [(3, "slot again"), (1, "R1"), (2, "R2 (wrap)")] {
            let diff: Vec<usize> = (0..frames[0].len())
                .map(|s| frames[0][s].chunks(4).zip(frames[p][s].chunks(4)).filter(|(x, y)| x != y).count())
                .collect();
            let ok = diff.iter().all(|&n| n == 0);
            all_ok &= ok;
            let fr = &frames;
            let bb = (0..fr[0].len()).flat_map(|s| (0..466 * 466).filter(move |&i| fr[0][s][4 * i..4 * i + 4] != fr[p][s][4 * i..4 * i + 4]).map(|i| (i % 466, i / 466)).collect::<Vec<_>>());
            let (mut x0, mut y0, mut x1, mut y1) = (466, 466, 0, 0);
            for (x, y) in bb { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); }
            if !ok { println!("    bbox ({x0},{y0})-({x1},{y1})"); }
            println!("{name:18} head {:4} B  {label:10} {}  differing px per frame {:?}", head_len(&d),
                     if ok { "SAME" } else { "DIFF" }, diff);
        }
        let blank = frames[0].iter().all(|f| f.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        if blank {
            println!("{name}: whole-slot render is black (check the setup)");
            all_ok = false;
        }
    }
    println!("{}", if all_ok { "ALL SAME" } else { "SOME DIFFER" });
}
