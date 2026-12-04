//! Diagnostic, not a committed test: which of the magnetometer fusion's 3 output floats
//! (`GUI+5432`) is the azimuth, and does it reach the screen as the compass dial's rotation?
//! Feeds a synthetic, level, rotating horizontal field through the real `raw_field` ->
//! `mag_fusion` -> compass-window chain and reads back both the RAM output and the GPU job.
//!
//!     cargo run --release --example compass_check <toolchain_bin_dir>
use jlufw_emu::watch::*;
use std::cell::{Cell, RefCell};

const GUI: u32 = 0x15_BBF0;
const RAW_FIELD: u32 = 0x0601_6852;
const MAG_TASK: u32 = 0x0605_8BF6; // the QMC6309 fusion step itself, not the task's outer loop
const MAG_START: u32 = 0x0601_B282;
const COMPASS_OPEN: u32 = 0x0605_F1F6;

thread_local!(static HEADING_DEG: Cell<f32> = const { Cell::new(0.0) });
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });

/// Replaces the real I²C read: writes a synthetic horizontal field at the thread-local
/// heading (north = +X, east = +Y, matching a typical tilt-compensated-compass convention —
/// which axis is which is exactly one of the things this probes, so both signs are tried).
fn raw_field(c: &mut Core) -> Result<(), String> {
    let deg = HEADING_DEG.with(|h| h.get());
    let rad = deg.to_radians();
    let scale = 600.0; // plausible raw LSB magnitude; only ratios/zero-crossings matter here
    let x = (rad.cos() * scale) as i32;
    let y = (rad.sin() * scale) as i32;
    let z = 200i32; // small, fixed vertical component
    let mut out = Vec::new();
    out.extend(x.to_le_bytes());
    out.extend(y.to_le_bytes());
    out.extend(z.to_le_bytes());
    c.write(c.r[0], &out)?;
    c.r[0] = 1;
    Ok(())
}
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}

fn f32_at(w: &Watch, a: u32) -> f32 {
    f32::from_bits(w.get(a))
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
    );
    let fw = jlufw::Firmware::open(fw_path).expect("ufw");
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).expect("app.bin");
    let cfg = fw.config_items(fw.chipkey());
    let mut w = Watch::new(&app, cfg.clone(), a[1].as_ref()).expect("toolchain");
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();

    w.cpu.hooks.insert(RAW_FIELD, raw_field);
    w.cpu.store(GUI + 151, 1, 3).unwrap(); // QMC6309 present
    w.cpu.store(GUI + 426, 2, 0).unwrap(); // level: accel x=0
    w.cpu.store(GUI + 428, 2, 0).unwrap(); // accel y=0
    w.cpu.store(GUI + 430, 2, 1024).unwrap(); // accel z=1 g
    // Skip the real start function (0x601B282): calling it outside the window-open sequence
    // faulted (a null write), presumably on some precondition the window normally sets up.
    // Set the "present and running" state directly instead (doc: bits 0-1 = 11).
    w.cpu.store(GUI + 60, 1, 3).unwrap();

    // mag_fusion(accel_xyz_ptr, field_xyz_ptr): both 3×i32, found by reading what the task
    // (0x6058CFE) builds right before this call, not guessed.
    const ACCEL_SCRATCH: u32 = 0x4F_4000;
    const FIELD_SCRATCH: u32 = 0x4F_4010;
    w.cpu.write(ACCEL_SCRATCH, &[0i32.to_le_bytes(), 0i32.to_le_bytes(), 1024i32.to_le_bytes()].concat()).unwrap();
    w.cpu.write(GUI + 5336, &[0u8; 16]).unwrap(); // zero the calibration state before the first sample

    let feed = |w: &mut Watch, deg: f32| {
        let rad = deg.to_radians();
        let (fx, fy, fz) = ((rad.cos() * 600.0) as i32, (rad.sin() * 600.0) as i32, 200i32);
        w.cpu.write(FIELD_SCRATCH, &[fx.to_le_bytes(), fy.to_le_bytes(), fz.to_le_bytes()].concat()).unwrap();
        HEADING_DEG.with(|h| h.set(deg));
        w.cpu.call(MAG_TASK, &[ACCEL_SCRATCH, FIELD_SCRATCH]).unwrap();
    };
    // Calibration likely needs a spread of readings (min/max per axis), not 30 repeats of the
    // same one: sweep once through a full turn first, the way a real calibration figure-8 would.
    for step in 0..72 {
        feed(&mut w, step as f32 * 5.0);
    }

    println!("| heading (synthetic) | GUI+5432 | GUI+5436 | GUI+5440 | GUI+5444 |");
    println!("|---|---|---|---|---|");
    for &deg in &[0.0f32, 90.0, 180.0, 270.0, 45.0] {
        for _ in 0..3 {
            feed(&mut w, deg);
        }
        let (f0, f1, f2, settled) = (f32_at(&w, GUI + 5432), f32_at(&w, GUI + 5436), f32_at(&w, GUI + 5440), w.get(GUI + 5444));
        println!("| {deg} | {f0:.2} | {f1:.2} | {f2:.2} | {settled} |");
    }

    println!();
    println!("Now opening the compass window and reading the GPU job's own rotation field:");
    w.cpu.hooks.insert(0x0600_AE68, record);
    w.cpu.call(COMPASS_OPEN, &[]).unwrap();
    println!("| heading (synthetic) | job rotation (deg, t.h(24)) | pivot | jobs |");
    println!("|---|---|---|---|");
    for &deg in &[0.0f32, 90.0, 180.0, 270.0] {
        let rad = deg.to_radians();
        let (fx, fy, fz) = ((rad.cos() * 600.0) as i32, (rad.sin() * 600.0) as i32, 200i32);
        w.cpu.write(FIELD_SCRATCH, &[fx.to_le_bytes(), fy.to_le_bytes(), fz.to_le_bytes()].concat()).unwrap();
        w.cpu.call(MAG_TASK, &[ACCEL_SCRATCH, FIELD_SCRATCH]).unwrap();
        JOBS.with(|j| j.borrow_mut().clear());
        w.redraw().unwrap();
        let jobs = JOBS.with(|j| j.borrow().clone());
        let rotated: Vec<_> = jobs.iter().filter(|t| t.0[12] & 0x20 != 0).collect();
        if let Some(t) = rotated.first() {
            println!("| {deg} | {} | ({},{}) | {} |", t.h(24), t.s(20), t.s(22), jobs.len());
        } else {
            println!("| {deg} | (no rotated job) |  | {} |", jobs.len());
        }
    }
}
