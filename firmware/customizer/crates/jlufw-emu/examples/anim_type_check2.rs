use jlufw_emu::watch::*;
use std::cell::RefCell;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
fn one_element(fv: u8, ty: u8, frames: u8, b16: u8) -> Vec<u8> {
    let mut d = vec![0, 0, 1, fv];
    let head = 4 + 20 + 4 * frames as u32;
    d.extend(head.to_le_bytes());
    for v in [0u16, 8, 8, 100, 100] { d.extend(v.to_le_bytes()); }
    d.extend([frames, ty, b16, 0, 0, 0]);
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
    for fv in [0u8, 1, 2] {
        for frames in [1u8, 2, 12] {
            let d = one_element(fv, 0x17, frames, 9);
            w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
            let ok = w.use_custom_dial().is_ok();
            JOBS.with(|j| j.borrow_mut().clear());
            let _ = w.redraw();
            println!("format_ver={fv} frames={frames} load_ok={ok} jobs={}", JOBS.with(|j| j.borrow().len()));
        }
    }
}
