//! Diagnostic: extend flash_use.rs's walk to all 133 windows (not just the 7 dials + clock
//! times), to see how much of the "no static descriptor" 690 KB is actually reached by
//! computed offsets elsewhere in the UI (menus, weather, etc.) once every screen is opened.
use jlufw_emu::watch::*;
use jlufw_emu::cpu::Fault;
use std::cell::RefCell;
use std::collections::BTreeMap;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
const LOAD: u32 = 0x0601_5D26;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let descs = jlufw::fw_ui::scan_external_descriptors(&app);
    let ui = jlufw::fw_ui::extract_firmware_ui(&app);
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    w.tick(2500).unwrap();
    w.cpu.hooks.insert(0x600_AE68, record);
    let mut used: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut mark = |w: &mut Watch, label: &str| {
        JOBS.with(|j| j.borrow_mut().clear());
        let _: Result<(), Fault> = w.redraw();
        for t in JOBS.with(|j| j.take()) {
            if t.w(88) >= EXT_WINDOW {
                let off = t.w(88).wrapping_sub(EXT_WINDOW + EXT_UI as u32);
                let v = used.entry(off).or_default();
                if !v.iter().any(|x| x == label) { v.push(label.into()); }
            }
        }
    };
    // Dials 0..6, 3 times of day, as flash_use.rs already did.
    for d in 0..7u32 {
        w.put(0x15_8058 + 334 * 4, d);
        for (h, m, s) in [(10, 8, 36), (21, 47, 12), (3, 59, 59)] {
            w.cpu.host.clock = Clock { year: 2026, month: 11, day: 25, hour: h, min: m, sec: s };
            mark(&mut w, &format!("dial{d}"));
        }
    }
    w.put(0x15_8058 + 334 * 4, 0);
    // Every window the firmware has, opened cold (same as ui_map.rs), each from a fresh boot
    // so one window's state never leaks into the next.
    for win in &ui.windows {
        let wv = win.ram_va;
        w = Watch::new(&app, cfg.clone(), a[1].as_ref()).unwrap();
        w.boot(ext_fresh(&app, &cfg), true).unwrap();
        w.tick(1500).unwrap();
        w.cpu.hooks.insert(0x600_AE68, record);
        if w.cpu.call(LOAD, &[wv, 3, 0]).is_err() { continue; }
        mark(&mut w, &format!("win{wv:x}"));
    }
    let mut out = String::from("desc_off\tpack_off\tsize\tused_by\n");
    for e in &descs {
        let ds = used.get(&e.ext_offset).map(|v| v.join(",")).unwrap_or_default();
        out += &format!("{:#08x}\t{:#08x}\t{}\t{}\n", e.desc_off, e.ext_offset, e.size, ds);
    }
    let never: Vec<_> = descs.iter().filter(|e| !used.contains_key(&e.ext_offset)).collect();
    let bytes: u32 = never.iter().map(|e| e.size).sum();
    eprintln!("{} descriptors total, {} never drawn across {} windows + 7 dials x 3 times, {} bytes", descs.len(), never.len(), ui.windows.len(), bytes);
    let unmatched: Vec<_> = used.keys().filter(|o| !descs.iter().any(|e| e.ext_offset == **o)).collect();
    eprintln!("{} drawn offsets with NO descriptor at all: {:x?}", unmatched.len(), unmatched);
    std::fs::write(&a[3], out).unwrap();
}
fn ext_fresh(app: &[u8], cfg: &[(String, Vec<u8>)]) -> Vec<u8> {
    external_flash(app, cfg, &[], None).0
}
