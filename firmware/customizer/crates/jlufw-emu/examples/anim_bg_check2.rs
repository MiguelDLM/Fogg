//! Does opening the dial window properly (LOAD, like a real screen-on) rather than just
//! use_custom_dial()+redraw(), make a type-23 (BG_DYNAMIC) element animate? Found a dedicated
//! scan routine for masked type==23 (0x6062bea) that reads entry+18 and writes GUI+2428/2424 —
//! looks like a per-dial animation-interval setup, probably wired through the window's own
//! "event" handler (0x6062cf2), not through a plain redraw.
use jlufw_emu::watch::*;
use std::cell::RefCell;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
const LOAD: u32 = 0x0601_5D26;
const DIAL_WIN: u32 = 0x15_20EC;
const GUI: u32 = 0x15_BBF0;
fn one_element(ty: u8, frames: u8, b16: u8, b17: u8, b18: u8, b19: u8) -> Vec<u8> {
    let mut d = vec![0, 0, 1, 2];
    let head = 4 + 20 + 4 * frames as u32;
    d.extend(head.to_le_bytes());
    for v in [0u16, 466, 466, 0, 0] { d.extend(v.to_le_bytes()); } // full-screen background size
    d.extend([frames, ty, b16, b17, b18, b19]);
    d.extend((0..frames).flat_map(|_| (466u32 * 466 * 2).to_le_bytes()));
    for i in 0..frames {
        d.extend(vec![0x11u8.wrapping_add(i * 0x10); (466 * 466 * 2) as usize]);
    }
    d
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw");
    let fw = jlufw::Firmware::open(fw_path).expect("ufw");
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).expect("app.bin");
    let cfg = fw.config_items(fw.chipkey());
    let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).expect("toolchain");
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_AE68, record);

    for &b18 in &[0u8, 5, 1] {
        let d = one_element(0x17, 4, 0, 0, b18, 0);
        w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
        w.use_custom_dial().unwrap();
        let open_ok = w.cpu.call(LOAD, &[DIAL_WIN, 3, 0]).is_ok();
        println!("b18={b18} open_ok={open_ok} GUI+2424={} GUI+2428={}", w.get(GUI + 2424), w.get(GUI + 2428));
        println!("| tick(ms) | job source addrs |");
        for _ in 0..8 {
            JOBS.with(|j| j.borrow_mut().clear());
            w.tick(100).unwrap();
            w.redraw().unwrap();
            let addrs: Vec<String> = JOBS.with(|j| j.borrow().iter().map(|t| format!("{:#x}", t.w(88))).collect());
            println!("| 100 | {addrs:?} |");
        }
        println!();
    }
}
