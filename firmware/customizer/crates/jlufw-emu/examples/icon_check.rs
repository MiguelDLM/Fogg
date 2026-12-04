//! Diagnostic, not a committed test: does the launcher's icon grid actually draw a real image for
//! an app that provides one (FAPP_FLAG_ICON), and the generic fallback tile for one that does not
//! — by GPU job kind, not pixels. Writes two apps directly into the store as already-VALID (skips
//! the BLE install protocol, which is not what this checks) in a fresh boot, isolated from the
//! shared `tests/app_host.rs` state machine on purpose.
//!
//!     cargo run --release --example icon_check <toolchain_bin_dir>
use jlufw::fapp::{self, Package};
use jlufw::Firmware;
use jlufw_emu::watch::*;
use std::cell::RefCell;

const MENU_WIN: u32 = 0x15_1F4C;
const CYCLE_ROW: u32 = 20;
const STORE_START: u32 = 0xF8_1000;
const FW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw");
const TARGET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/targets/thunder_v006.txt");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const APPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps");

thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}

/// Writes `pkg` directly into the store at `addr` as already-installed (skips BLE/alloc; this is
/// a diagnostic, not a test of the transfer protocol).
fn place(w: &mut Watch, pkg: &Package, addr: u32) {
    let mut blob = pkg.install_blob(addr);
    blob[0..4].copy_from_slice(&fapp::STATE_VALID.to_le_bytes());
    let a = addr as usize;
    w.cpu.host.ext[a..a + blob.len()].copy_from_slice(&blob);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let tc_root = std::path::Path::new(&a[1]);
    let tc = jlufw_mods::find_toolchain(tc_root).expect("toolchain");

    for app in ["notas", "diag"] {
        let built = std::process::Command::new("python3").arg(format!("{APPS}/sdk/build.py")).arg(format!("{APPS}/{app}")).output();
        assert!(built.as_ref().is_ok_and(|o| o.status.success()), "{app} did not build: {built:?}");
    }
    let notas = Package::parse(&std::fs::read(format!("{APPS}/notas/build/notas.fapp")).unwrap()).unwrap();
    let diag = Package::parse(&std::fs::read(format!("{APPS}/diag/build/diag.fapp")).unwrap()).unwrap();

    let fw = Firmware::open(FW).unwrap();
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(std::path::Path::new(TARGET)).unwrap();
    let ms: Vec<_> = ["static-image", "mem-read", "app-host"].iter().map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("iconcheck-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();

    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();

    place(&mut w, &notas, STORE_START);
    place(&mut w, &diag, STORE_START + notas.footprint());

    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, CYCLE_ROW).unwrap();
    w.tick(200).unwrap();

    w.cpu.hooks.insert(0x0600_AE68, record);
    JOBS.with(|j| j.borrow_mut().clear());
    w.load_window(MENU_WIN).unwrap(); // reopen cold: a fresh draw to capture, like ui_map.rs does
    w.tick(150).unwrap();
    w.open_item(Menu::Main, CYCLE_ROW).unwrap();
    w.tick(200).unwrap();
    let jobs = JOBS.with(|j| j.borrow().clone());
    println!("{} jobs: {:?}", jobs.len(), jobs.iter().map(|t| (t.w(160), t.s(4), t.s(6))).collect::<Vec<_>>());

    let kind_in_cell = |col: i32, row: i32| -> Vec<u32> {
        let (x0, y0) = (40 + col * 128, 112 + row * 112);
        jobs.iter()
            .filter(|t| t.s(4) >= x0 - 4 && t.s(4) < x0 + 128 + 4 && t.s(6) >= y0 - 4 && t.s(6) < y0 + 112 + 4)
            .map(|t| t.w(160))
            .collect()
    };
    println!("cell(0,0) notas (has icon):   {:?}", kind_in_cell(0, 0));
    println!("cell(1,0) diag  (no icon):    {:?}", kind_in_cell(1, 0));
}
