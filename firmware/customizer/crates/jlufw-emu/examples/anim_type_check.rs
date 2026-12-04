//! Diagnostic: does masked element type 0x17 (TYPE_ANIM in DialCompiler.java / BG_DYNAMIC in
//! docs/protocols/05 §2.1) draw at all in the stock Thunder firmware, and does it need frames>1
//! or a nonzero interval byte to do so? Earlier sweep (dial_offset_check.rs) found 0 jobs for a
//! single-frame probe; this checks whether that was the wrong test, not a dead type.
use jlufw_emu::watch::*;
use std::cell::RefCell;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
/// Same shape as the project's own `one_element` (tests/facts.rs), reproduced here since this
/// is an example, not a test: per-frame size table, then raw 8×8 RGB565 bytes per frame.
fn one_element(ty: u8, frames: u8, b16: u8, b17: u8, b18: u8, b19: u8) -> Vec<u8> {
    let mut d = vec![0, 0, 1, 2];
    let head = 4 + 20 + 4 * frames as u32;
    d.extend(head.to_le_bytes());
    for v in [0u16, 8, 8, 100, 100] {
        d.extend(v.to_le_bytes());
    }
    d.extend([frames, ty, b16, b17, b18, b19]);
    d.extend((0..frames).flat_map(|_| 128u32.to_le_bytes()));
    d.extend(vec![0x5A; 128 * frames as usize]);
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

    println!("| frames | b16 (interval?) | jobs | sources |");
    println!("|---|---|---|---|");
    for &(frames, b16) in &[(1u8, 0u8), (1, 9), (2, 0), (2, 9), (3, 9), (12, 9)] {
        let d = one_element(0x17, frames, b16, 0, 0, 0);
        w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
        w.use_custom_dial().unwrap();
        JOBS.with(|j| j.borrow_mut().clear());
        w.redraw().unwrap();
        let jobs = JOBS.with(|j| j.borrow().clone());
        let addrs: Vec<String> = jobs.iter().map(|t| format!("{:#x}", t.w(88))).collect();
        println!("| {frames} | {b16} | {} | {addrs:?} |", jobs.len());
    }
    // Reference: type 2 (BACKGROUND, confirmed working earlier) with the same frames=1 probe.
    let d = one_element(0x02, 1, 0, 0, 0, 0);
    w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
    w.use_custom_dial().unwrap();
    JOBS.with(|j| j.borrow_mut().clear());
    w.redraw().unwrap();
    println!("reference type 0x02, frames=1: {} jobs", JOBS.with(|j| j.borrow().len()));
}
