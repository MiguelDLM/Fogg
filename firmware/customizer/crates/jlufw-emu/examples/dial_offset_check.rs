//! Diagnostic, not a committed test: does the custom-dial renderer bound the per-element
//! flash offset against the ~983 KB written to the slot? Builds a synthetic dial with one
//! element (masked type byte = 1) and an arbitrary offset field, boots the real Thunder
//! app.bin, forces a frame and prints every GPU job's source address.
//!
//!     cargo run --release --example dial_offset_check <toolchain_bin_dir>
use jlufw_emu::watch::*;
use std::cell::RefCell;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}

/// A dial of one element: type byte `ty`, flash offset `off` (the field this probes),
/// width/height `wh`, at a fixed position. `off` is not range-checked by this helper on
/// purpose — the point is to see what the firmware does with an out-of-range value.
fn one_element(ty: u8, off: u32, wh: u16) -> Vec<u8> {
    let mut d = vec![0, 0, 1, 2]; // pltable_size=0, num_blocks=1, format_ver=2 (<=2, accepted)
    d.extend(off.to_le_bytes());
    for v in [0u16, wh, wh, 100, 100] {
        d.extend(v.to_le_bytes());
    }
    d.extend([1u8, ty, 0, 0, 0, 0]); // frames=1, type byte, four spare bytes
    d
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let default_fw = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
    );
    let fw_path = a.get(2).map(|s| s.as_str()).unwrap_or(default_fw);
    let fw = jlufw::Firmware::open(fw_path).expect("ufw");
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).expect("app.bin");
    let cfg = fw.config_items(fw.chipkey());
    let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).expect("toolchain");
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_AE68, record);

    println!("EXT_WINDOW={EXT_WINDOW:#x} EXT_DIAL={EXT_DIAL:#x} (expected base = {:#x})", EXT_WINDOW + EXT_DIAL as u32);
    println!();
    println!("| masked type | requested offset | jobs | any job's source address |");
    println!("|---|---|---|---|");

    // in-range sanity check (inside the 0xF0000 slot), then progressively out-of-range,
    // including well past the whole 16 MiB external flash.
    let probes: Vec<(u8, u32)> = vec![
        (2, 0x40),           // in-bounds: right after this element's own 20-byte descriptor
        (2, 0x9_0000),       // in-bounds, well inside the 0xF0000 slot (confirmed working above)
        (2, 0xE_FFFF),       // last byte actually written by a maximal 0701 upload
        (2, 0xF_0000),       // exactly at the documented slot size — first byte NOT written
        (2, 0x1F_0000),      // past the dial slot, into where the font partition would be
        (2, 0xE4_C000),      // past the dial slot by the UI pack's own distance from EXT_DIAL
        (2, 0xFF_FFFF),      // last byte of the whole 16 MiB external flash window
        (2, 0xFFF_FFFF),     // past the external flash window entirely (should wrap/fault)
    ];
    for &(ty, off) in &probes {
        let d = one_element(ty, off, 8);
        w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
        w.use_custom_dial().unwrap();
        JOBS.with(|j| j.borrow_mut().clear());
        w.redraw().unwrap();
        let jobs = JOBS.with(|j| j.borrow().clone());
        let want = EXT_WINDOW.wrapping_add(EXT_DIAL as u32).wrapping_add(off);
        let hit = jobs.iter().any(|t| t.w(88) == want);
        let addrs: Vec<String> = jobs.iter().map(|t| format!("{:#x}", t.w(88))).collect();
        println!("| {ty:#x} | {off:#x} (want {want:#x}) | {} | hit={hit} {addrs:?} |", jobs.len());
        for t in jobs.iter().filter(|t| t.w(88) == want) {
            let fmt = match (t.w(152), t.0[12] & 4 != 0) {
                (8, true) => "RGBA RLE", (8, false) => "RGBA",
                (_, true) => "RGB565 RLE", _ => "RGB565",
            };
            println!("    kind={} fmt={fmt} w(152)={:#x} byte12={:#x} job_w/h={}x{}",
                t.w(160), t.w(152), t.0[12], t.h(0), t.h(2));
        }
    }
}
