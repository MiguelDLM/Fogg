//! flash_use <toolchain> <fw.ufw> <out.tsv>: which UI-pack images each built-in watch face draws,
//! next to every external image descriptor of app.bin (TSV: desc_off, pack_off, size, w, h, dials).
use jlufw_emu::watch::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let descs = jlufw::fw_ui::scan_external_descriptors(&app);
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    w.tick(2500).unwrap();
    w.cpu.hooks.insert(0x600_AE68, record);
    let mut used: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for d in 0..7u32 {
        w.put(0x15_8058 + 334 * 4, d);
        for (h, m, s) in [(10, 8, 36), (21, 47, 12), (3, 59, 59)] {
            w.cpu.host.clock = Clock { year: 2026, month: 11, day: 25, hour: h, min: m, sec: s };
            JOBS.with(|j| j.borrow_mut().clear());
            w.redraw().unwrap();
            for t in JOBS.with(|j| j.take()) {
                if t.w(88) >= EXT_WINDOW {
                    let off = t.w(88).wrapping_sub(EXT_WINDOW + EXT_UI as u32);
                    let v = used.entry(off).or_default();
                    if !v.contains(&d) { v.push(d); }
                }
            }
        }
    }
    let mut out = String::from("desc_off\tpack_off\tsize\tw\th\tdials\n");
    for e in &descs {
        let ds = used.get(&e.ext_offset).map(|v| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")).unwrap_or_default();
        out += &format!("{:#08x}\t{:#08x}\t{}\t{}\t{}\t{}\n", e.desc_off, e.ext_offset, e.size, e.w, e.h, ds);
    }
    let unmatched: Vec<_> = used.keys().filter(|o| !descs.iter().any(|e| e.ext_offset == **o)).collect();
    eprintln!("{} descriptors, {} drawn offsets, {} without descriptor: {:x?}", descs.len(), used.len(), unmatched.len(), unmatched);
    std::fs::write(&a[3], out).unwrap();
}
