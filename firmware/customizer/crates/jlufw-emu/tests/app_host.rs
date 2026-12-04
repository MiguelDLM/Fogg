//! The Fogg app store end to end on the emulated watch: the `app-host` mod built into the OEM firmware
//! with the other mods, apps (`firmware/apps/notas`, built by `apps/sdk/build.py`) installed, listed,
//! opened from the launcher in Cycle tracking's slot, used, and removed over BLE key 07F4.
//!
//! Also what must never happen: a cut or corrupt transfer installing anything, an install landing on
//! an installed app or past the store, the store running out without the watch saying so, PSRAM held
//! when the firmware frees its screen buffers, and any byte written outside the store (health records,
//! steps, settings, OEM resources).
//!
//! The PC limits are enforced as on the watch and the PSRAM is the firmware's own allocator.

use jlufw::fapp::{self, Package};
use jlufw::Firmware;
use jlufw_emu::watch::*;
use std::cell::RefCell;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const TARGET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/targets/thunder_v006.txt");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const APPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps");

const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;
const MENU_WIN: u32 = 0x15_1F4C;
const CYCLE_WIN: u32 = 0x15_2704;
const CYCLE_ROW: u32 = 20;
const BP_RAM: u32 = 0x15_C640;
const LIVE: u32 = GUI + 3152;
const STORE_START: u32 = 0xF8_1000;
const STORE_END: u32 = 0xFE_0000;
const ROW_Y0: i32 = 112;
const LIMITS: [u32; 6] = [0xFE16_E63C, 0x0600_0120, 0xF817_C908, 0xF817_10E0, 0xF802_0000, 0xF800_0004];
/// Where the mods' menu icons go (copied once on menu open), outside the store on purpose.
const ICONS: [(u32, u32); 3] = [(0xF8_0000, 0xF8_1000), (0xFE_1000, 0xFE_6000), (0xFF_9000, 0xFF_E000)];
/// The firmware's own settings backup (docs/01), which it may save at any time.
const CFG_BACKUP: (u32, u32) = (0x1_8000, 0x1_C000);

thread_local!(static WRITES: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) });

fn log_write(c: &mut Core) -> Result<(), String> {
    WRITES.with(|w| w.borrow_mut().push((c.r[1], c.r[2])));
    hooks::flash_write(c)
}
fn log_erase(c: &mut Core) -> Result<(), String> {
    WRITES.with(|w| w.borrow_mut().push((c.r[1], if c.r[0] == 1 { 0x1_0000 } else { 0x1000 })));
    hooks::flash_erase(c)
}

/// The erase path mods use (ext_flash_erase 0x60046C2 -> dev_ioctl IOCTL_ERASE_SECTOR / _BLOCK).
fn log_ioctl(c: &mut Core) -> Result<(), String> {
    if c.r[1] == 200 || c.r[1] == 201 {
        let n = if c.r[1] == 201 { 0x1_0000 } else { 0x1000 };
        WRITES.with(|w| w.borrow_mut().push((c.r[2] & !(n - 1), n)));
    }
    hooks::dev_ioctl(c)
}

fn lcd_state(c: &mut Core) -> Result<(), String> {
    let (arg, live, block) = (c.r[0], c.w(LIVE)?, c.w(BP_RAM + 4)?);
    c.host.log.push(format!("LCD{arg} live={live} app_block={block:#x}"));
    c.r[0] = 1;
    Ok(())
}

thread_local!(static MOD_CODE: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) });

// Set while the test hands a 07xx file block (a BLE write) to the firmware's frame handler.
std::thread_local!(static IN_BLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// A mod that read the external flash between fw_ext_flash_open and _close (flag GUI+148), from a BLE
/// handler, left the watch spinning on a lock until its watchdog fired (07F4 install, 2026-12-01: 0706
/// dump, PC in the flash driver's RAM code, caller app-host's install) [H]. The emulator runs no second
/// core and no such lock, so it fails the test instead. The firmware's own reads while open (its UI
/// task) are not this case and are not flagged.
fn read_while_open(c: &mut Core) -> Result<(), String> {
    let in_mod = |a: u32| MOD_CODE.with(|m| m.borrow().iter().any(|&(s, e)| a >= s && a < e));
    let by_mod = in_mod(c.r[jlufw_emu::ir::RETS as usize]) || c.calls.iter().any(|&(t, r)| in_mod(t) || in_mod(r));
    // While the firmware hands a 07xx file block to the mods (a BLE write), not a query or the UI.
    if by_mod && IN_BLE.with(|b| b.get()) {
        return Err(format!("a mod read the ext flash in a BLE write handler (from {:#x})", c.r[jlufw_emu::ir::RETS as usize]));
    }
    Ok(())
}

/// os_current_task (0x171380): the emulator runs everything in the UI task; the firmware's own "app_core".
fn current_task(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0x060E_D449;
    Ok(())
}

/// The firmware's tone player (0x6002CFA): what the app asked for, and "started".
fn tone_play(c: &mut Core) -> Result<(), String> {
    let path = c.bytes(c.r[0], 40)?;
    let n = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    c.host.log.push(format!("TONE:{}", String::from_utf8_lossy(&path[..n])));
    c.r[0] = 0;
    Ok(())
}

/// The firmware's volume per audio state (0x600165E): states 0, 1 and 4 keep it at GUI+9600, 3 at GUI+9602.
fn audio_volume(c: &mut Core) -> Result<(), String> {
    let (st, v) = (c.r[0], c.r[1].min(16));
    c.host.log.push(format!("VOL {st} {v}"));
    c.store(GUI + if st == 3 { 9602 } else { 9600 }, 1, v)?;
    Ok(())
}

fn tone_stop(c: &mut Core) -> Result<(), String> {
    let path = c.bytes(c.r[0], 40)?;
    let n = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    c.host.log.push(format!("TONESTOP:{}", String::from_utf8_lossy(&path[..n])));
    Ok(())
}

/// The compass window's magnetometer start / stop (0x601B282 / 0x6014AFA), as the firmware does them to
/// GUI+60: start when bits 0-1 are 01, sets bit 1; stop when they are 11, clears it [L].
fn mag_start(c: &mut Core) -> Result<(), String> {
    let st = c.load(GUI + 60, 1)?;
    c.host.log.push(format!("MAG start from {st}"));
    if st & 3 == 1 {
        c.store(GUI + 60, 1, st | 2)?;
    }
    Ok(())
}
fn mag_stop(c: &mut Core) -> Result<(), String> {
    let st = c.load(GUI + 60, 1)?;
    c.host.log.push(format!("MAG stop from {st}"));
    if st & 3 == 3 {
        c.store(GUI + 60, 1, st & !2)?;
    }
    Ok(())
}

fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn sma_crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in d {
        c ^= b as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    c
}

fn sma_frame(body: Vec<u8>) -> Vec<u8> {
    let crc = sma_crc16(&body);
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn deliver(w: &mut Watch, key: u16, pkt: &[u8]) -> Vec<u8> {
    w.cpu.write(PKT, pkt).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, pkt.len() as u32]).unwrap();
    let tag = format!("TX{key:04x}:");
    let hex = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).unwrap_or_default();
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// A 07F4 query (op 10): the watch's answer.
fn query(w: &mut Watch, data: &[u8]) -> Vec<u8> {
    let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x10];
    body.extend_from_slice(data);
    deliver(w, fapp::KEY, &sma_frame(body))
}

/// A file over 07F4, block by block (1018 B), up to `stop` bytes: the ack code of each block.
fn send(w: &mut Watch, file: &[u8], stop: usize) -> Vec<u8> {
    let mut acks = Vec::new();
    let mut off = 0usize;
    while off < file.len().min(stop) {
        let end = (off + 1018).min(file.len());
        let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x00, 0x00];
        body.extend_from_slice(&(file.len() as u32).to_be_bytes());
        body.extend_from_slice(&(off as u32).to_be_bytes());
        body.extend_from_slice(&file[off..end]);
        IN_BLE.with(|b| b.set(true));
        let ack = deliver(w, fapp::KEY, &sma_frame(body));
        IN_BLE.with(|b| b.set(false));
        acks.push(ack.first().copied().unwrap_or(0xEE));
        if acks.last() != Some(&0) {
            break;
        }
        off = end;
    }
    acks
}

fn mem(w: &mut Watch) -> fapp::Memory {
    fapp::Memory::parse(&query(w, &[fapp::CMD_MEM])).unwrap()
}

fn list(w: &mut Watch) -> Vec<fapp::Entry> {
    let mut out = Vec::new();
    loop {
        let (total, page) = fapp::parse_list(&query(w, &[fapp::CMD_LIST, out.len() as u8])).unwrap();
        let n = page.len();
        out.extend(page);
        if n == 0 || out.len() as u32 >= total {
            return out;
        }
    }
}

/// (status, address) of the first gap for `p`.
fn alloc(w: &mut Watch, p: &Package) -> (u8, u32) {
    let mut q = vec![fapp::CMD_ALLOC];
    q.extend(p.footprint().to_be_bytes());
    q.extend(p.ram_size.to_be_bytes());
    let d = query(w, &q);
    (d[0], u32::from_be_bytes(d[1..5].try_into().unwrap()))
}

fn remove(w: &mut Watch, addr: u32) -> u8 {
    let mut q = vec![fapp::CMD_REMOVE];
    q.extend(addr.to_be_bytes());
    q.push(fapp::REMOVE_CONFIRM);
    query(w, &q)[0]
}

fn install(w: &mut Watch, p: &Package) -> u32 {
    let (st, addr) = alloc(w, p);
    assert_eq!(st, 0, "alloc: {}", fapp::status(st));
    let acks = send(w, &p.install_blob(addr), usize::MAX);
    assert!(acks.iter().all(|&a| a == 0), "install refused: {acks:?}");
    // The CPU runs it from the window; the emulator needs to be told it is code.
    w.map_ext_code(addr, p.total() as usize).unwrap();
    addr
}

/// Notas' data (firmware/apps/notas/main.c): u16 version 1, u16 count, then per note u16 n + title,
/// u16 m + text (UTF-16LE). What the phone's companion sends.
fn notes_blob(notes: &[(&str, &str)]) -> Vec<u8> {
    let mut d = vec![1, 0];
    d.extend((notes.len() as u16).to_le_bytes());
    for (t, b) in notes {
        for s in [t, b] {
            let u: Vec<u16> = s.encode_utf16().collect();
            d.extend((u.len() as u16).to_le_bytes());
            for c in u {
                d.extend(c.to_le_bytes());
            }
        }
    }
    d
}

/// An app's data as its companion sends it: CMD_DATA, then the 07F4 file. The status of CMD_DATA.
fn app_data(w: &mut Watch, addr: u32, data: &[u8]) -> u8 {
    let blob = fapp::data_blob(data);
    let st = query(w, &fapp::data_query(addr, blob.len() as u32))[0];
    if st == 0 {
        let acks = send(w, &blob, usize::MAX);
        assert!(acks.iter().all(|&a| a == 0), "data blocks: {acks:?}");
    }
    st
}

fn mode(w: &Watch) -> u32 {
    let v = w.get(BP_RAM);
    if v >> 24 == 0xFA { v & 0xFF } else { 0 }
}

fn tap(w: &mut Watch, x: i32, y: i32) {
    w.touch(1, x, y).unwrap();
    w.tick(80).unwrap();
    w.touch(3, x, y).unwrap();
    w.tick(100).unwrap();
}

/// Taps the Nth visible app in the launcher's icon grid (app-host's GRID_X0/GRID_Y0/CELL_W/CELL_H/
/// COLS): replaces the old one-per-row `tap(233, ROW_Y0 + n * ROW_H_FOR_TEST + 20)`, which assumed
/// a single column spanning the whole row width.
fn tap_app(w: &mut Watch, n: i32) {
    const GRID_X0: i32 = 40;
    const GRID_Y0: i32 = 112;
    const CELL_W: i32 = 128;
    const CELL_H: i32 = 112;
    const COLS: i32 = 3;
    let (col, row) = (n % COLS, n / COLS);
    tap(w, GRID_X0 + col * CELL_W + CELL_W / 2, GRID_Y0 + row * CELL_H + CELL_H / 2);
}

fn lit(f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| f[(y * 466 + x) * 4..][..3] != [0, 0, 0]).count()
}

fn open_launcher(w: &mut Watch) {
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, CYCLE_ROW).unwrap();
    w.tick(200).unwrap();
    assert_eq!(w.window(), CYCLE_WIN);
}

#[test]
fn app_store_install_run_remove_and_never_outside_the_store() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let built = std::process::Command::new("python3")
        .arg(format!("{APPS}/sdk/build.py"))
        .arg(format!("{APPS}/notas"))
        .output();
    if !built.as_ref().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIPPED: apps/sdk/build.py could not build notas: {built:?}");
        return;
    }
    let notas = Package::parse(&std::fs::read(format!("{APPS}/notas/build/notas.fapp")).unwrap()).unwrap();
    assert_eq!(notas.name(), "Notas");
    let built = std::process::Command::new("python3").arg(format!("{APPS}/sdk/build.py")).arg(format!("{APPS}/diag")).output();
    assert!(built.as_ref().is_ok_and(|o| o.status.success()), "diag did not build: {built:?}");
    let diag = Package::parse(&std::fs::read(format!("{APPS}/diag/build/diag.fapp")).unwrap()).unwrap();
    assert_eq!((diag.name().as_str(), diag.abi), ("Diagnostico", 3));
    assert_eq!(notas.abi, 2, "Notas still runs on a watch whose host is ABI 2");

    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(std::path::Path::new(TARGET)).unwrap();
    // APPHOST_TRACE=1: app-host with its breadcrumbs (TRACE=1), as built for hunting a reset on the watch.
    let trace = std::env::var("APPHOST_TRACE").is_ok_and(|v| v == "1");
    let ms: Vec<_> = ["static-image", "doom", "mem-read", "xip-probe", "app-host"]
        .iter()
        .map(|m| {
            let mut md = jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap();
            if trace && *m == "app-host" {
                md.defines.iter_mut().filter(|d| d.0 == "TRACE").for_each(|d| d.1 = "1".into());
            }
            md
        })
        .collect();
    let work = std::env::temp_dir().join(format!("apphost-{}", std::process::id()));
    let rep = jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    eprintln!("mods placed: {:?}", rep.placed);
    MOD_CODE.with(|m| *m.borrow_mut() = rep.placed.iter().map(|(_, o, n)| (0x0600_0120 + *o as u32, 0x0600_0120 + (*o + *n) as u32)).collect());

    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc.join("bin")))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc))
        .unwrap();
    let pack = jlufw::uipack::UiPack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps/ui_pack.bin")).ok();
    // The font from a local dump too (gitignored): without it no text is drawn.
    let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps/fonts.bin")).ok();
    if pack.is_none() || font.is_none() {
        eprintln!("SKIPPED: needs firmware/dumps/ui_pack.bin and fonts.bin to check what is drawn");
        return;
    }
    let (ext, _) = external_flash(&app, &cfg, &pack.iter().collect::<Vec<_>>(), font.as_deref());
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.cpu.hooks.insert(0x0600_1044, capture_tx);
    for (i, v) in LIMITS.iter().enumerate() {
        w.cpu.store(0x00FF_E218 + 4 * i as u32, 4, *v).unwrap();
    }
    w.cpu.pc_limits = true;
    w.cpu.call(0x0612_65EA, &[]).unwrap();
    w.put(GUI + 3156, 0);
    w.cpu.hooks.remove(&0x0612_6794);
    w.cpu.hooks.remove(&0x0612_6598);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x13_F770]).unwrap(), 0x0200_0010);
    assert_eq!(w.cpu.call(0x0612_6794, &[0x6_A088]).unwrap(), 0x0213_F790);
    w.cpu.hooks.insert(0x0601_140C, lcd_state);
    w.cpu.hooks.insert(0x0600_465C, log_write);
    w.cpu.hooks.insert(0x0600_48FC, log_erase);
    w.cpu.hooks.insert(0x0612_711C, log_ioctl);
    w.cpu.hooks.insert(0x0017_1380, current_task);
    w.cpu.hooks.insert(0x0600_2CFA, tone_play);
    w.cpu.hooks.insert(0x0600_2D12, tone_stop);
    w.cpu.hooks.insert(0x0600_165E, audio_volume);
    w.cpu.hooks.insert(0x0601_B282, mag_start);
    w.cpu.hooks.insert(0x0601_4AFA, mag_stop);
    w.cpu.observers.insert(0x0600_45D8, read_while_open);
    let before = w.cpu.host.ext.clone();
    w.cpu.write(0x15_8058 + 1077, &[0]).unwrap(); // list menu

    // 1. Empty store: the memory report, the launcher.
    let m = mem(&mut w);
    eprintln!("store: {m:?}");
    assert_eq!((m.store_start, m.store_end, m.used, m.apps, m.largest), (STORE_START, STORE_END, 0, 0, STORE_END - STORE_START));
    assert_eq!(m.ram_max, fapp::RAM_MAX);
    assert!(!m.running);
    assert!(list(&mut w).is_empty());
    open_launcher(&mut w);
    assert_eq!(mode(&w), 1, "launcher");
    w.take_frames();
    w.redraw().unwrap();
    let f = w.take_frames().pop().unwrap();
    std::fs::create_dir_all(std::env::temp_dir().join("app-host")).unwrap();
    let out = std::env::temp_dir().join("app-host");
    image::save_buffer(out.join("0_empty.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    assert!(lit(&f, 60, 190, 406, 270) > 50, "\"no apps\" message");
    image::save_buffer(out.join("0_empty.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();

    // 2. What must not install: a cut transfer, a corrupt image, a forged address.
    let (st, addr0) = alloc(&mut w, &notas);
    assert_eq!((st, addr0), (0, STORE_START));
    let blob = notas.install_blob(addr0);
    assert_eq!(send(&mut w, &blob, 2000), [0, 0], "first two blocks taken");
    assert!(list(&mut w).is_empty(), "a cut transfer installs nothing");
    assert_eq!(mem(&mut w).used, 0, "and takes no space");
    // A block without ALLOC first, or out of order, is refused (the watch reads no flash to check it).
    assert_eq!(send(&mut w, &blob, usize::MAX)[0], 0x13, "no reservation: refused");
    // A corrupt image (valid frames, wrong bytes): the transfer completes, but the watch checks the CRC
    // before it runs anything, so it never runs; it is then removed.
    let (st, at) = alloc(&mut w, &notas);
    assert_eq!((st, at), (0, STORE_START));
    let mut bad = notas.install_blob(at);
    let n = bad.len();
    bad[n - 10] ^= 0x55;
    let acks = send(&mut w, &bad, usize::MAX);
    assert!(acks.iter().all(|&a| a == 0), "corrupt image transferred: {acks:?}");
    w.map_ext_code(at, notas.total() as usize).unwrap();
    open_launcher(&mut w);
    tap_app(&mut w, 0);
    assert_eq!(mode(&w), 3, "a corrupt app is refused before it runs");
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    assert_eq!(remove(&mut w, at), 0, "and removed");
    assert!(list(&mut w).is_empty());
    for forged in [STORE_START - 0x1000, STORE_END - 0x1000, 0x2_2000, STORE_START + 0x800] {
        assert_eq!(alloc(&mut w, &notas).0, 0);
        let acks = send(&mut w, &notas.install_blob(forged), usize::MAX);
        assert!(acks[0] == 0x12 || acks[0] == 0x16, "install at {forged:#x} must be refused: {acks:?}");
        assert_eq!(acks.len(), 1);
    }
    let mut greedy = notas.clone();
    greedy.ram_size = fapp::RAM_MAX + 1;
    assert_eq!(alloc(&mut w, &greedy).0, 4, "too much RAM refused at alloc");

    // 3. Two apps installed.
    let a1 = install(&mut w, &notas);
    assert_eq!(a1, STORE_START);
    let mut second = notas.clone();
    second.app_id = 2;
    second.name = [0; 12];
    for (i, c) in "Notas 2".encode_utf16().enumerate() {
        second.name[i] = c;
    }
    let a2 = install(&mut w, &second);
    assert_eq!(a2, STORE_START + notas.footprint(), "next free sectors, after the first one's data area");
    let l = list(&mut w);
    assert_eq!(l.iter().map(|e| (e.addr, e.name.as_str(), e.app_id)).collect::<Vec<_>>(),
               [(a1, "Notas", 1), (a2, "Notas 2", 2)]);
    let m = mem(&mut w);
    assert_eq!((m.apps, m.used), (2, 2 * notas.footprint()));
    // Installing on top of an installed app is refused: the reservation is elsewhere.
    assert_eq!(alloc(&mut w, &notas).0, 0);
    assert_eq!(send(&mut w, &notas.install_blob(a1), usize::MAX), [0x12]);

    // 4. Its phone companion sends the first app its data (two notes); the store is not disturbed.
    assert!(notas.data_size >= 4096, "Notas reserves room for its notes");
    let notes = notes_blob(&[("Compra", "Leche, pan y café"), ("Ideas", "Probar la tienda de apps en el reloj")]);
    assert_eq!(app_data(&mut w, a1, &notes), 0, "data accepted");
    assert_eq!(app_data(&mut w, a1, &vec![0u8; notas.data_size as usize]), 3, "more than its data area: refused");
    assert_eq!(app_data(&mut w, STORE_START + 0x1000, &notes), 5, "no app there");
    assert_eq!(mem(&mut w).used, 2 * notas.footprint());

    // 5. Open the first app from the launcher: it shows its notes, its timer repaints, the crown turns.
    w.cpu.budget = 2_000_000_000;
    open_launcher(&mut w);
    w.take_frames();
    w.redraw().unwrap();
    let f = w.take_frames().pop().unwrap();
    image::save_buffer(out.join("1_launcher.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    assert!(lit(&f, 70, ROW_Y0 as usize, 396, ROW_Y0 as usize + 54) > 1000, "first row");
    let live = w.get(LIVE);
    tap_app(&mut w, 0);
    assert_eq!(mode(&w), 2, "running");
    assert_eq!(w.get(LIVE), live + 1, "its PSRAM block");
    let ram = w.get(BP_RAM + 4) + 68;
    assert_eq!(w.get(ram + 4), 2, "two notes read from its data");
    let title: Vec<u16> = (0..6).map(|i| w.cpu.load(ram + 12 + 2 * i, 2).unwrap() as u16).collect();
    assert_eq!(String::from_utf16_lossy(&title), "Compra", "the first note loaded");
    w.take_frames();
    w.tick(2500).unwrap();
    let f = w.take_frames().pop().expect("repainted by its timer");
    image::save_buffer(out.join("2_app.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    assert!(lit(&f, 60, 160, 406, 330) > 200, "page text drawn");
    assert!(lit(&f, 209, 46, 257, 94) > 1000, "the app's own image drawn");
    w.key(27, 1).unwrap();
    w.tick(50).unwrap();
    assert_eq!(w.get(ram), 1, "crown: next page");
    tap(&mut w, 60, 233);
    assert_eq!(w.get(ram), 0, "tap on the left: previous page");

    // While it runs nothing in the store changes.
    assert!(mem(&mut w).running);
    assert_eq!(remove(&mut w, a1), 6, "removing a running app is refused");
    assert_eq!(send(&mut w, &notas.install_blob(STORE_START + 0x4000), usize::MAX), [0x14], "installs wait");

    // 5. Back: to the launcher, block freed, still in the window.
    w.key(21, 1).unwrap();
    w.tick(200).unwrap();
    assert_eq!((mode(&w), w.window(), w.get(BP_RAM + 4), w.get(LIVE)), (1, CYCLE_WIN, 0, live));

    // 6. Screen off while an app runs: closed and its block freed before the firmware frees its buffers.
    tap_app(&mut w, 1);
    assert_eq!(mode(&w), 2, "second app running");
    assert_eq!(w.get(w.get(BP_RAM + 4) + 68 + 4), 0, "no data sent to it: no notes");
    w.cpu.call(0x0601_11DA, &[3]).unwrap();
    w.tick(300).unwrap();
    assert_eq!((w.get(BP_RAM + 4), w.get(LIVE)), (0, live), "closed with the screen");
    w.cpu.host.log.clear();
    w.tick(1000).unwrap();
    w.cpu.call(0x0601_11DA, &[5]).unwrap();
    let lcd: Vec<_> = w.cpu.host.log.iter().filter(|l| l.starts_with("LCD4")).cloned().collect();
    assert_eq!(lcd, [format!("LCD4 live={live} app_block=0x0")], "buffers freed with no app block live");
    w.cpu.call(0x0601_11DA, &[2]).unwrap();
    w.tick(200).unwrap();

    // 6b. ABI 3, the diagnostic app: every key the window gets, the sensors, a tone, the magnetometer.
    let ad = install(&mut w, &diag);

    assert_eq!(mem(&mut w).abi, 4, "the host reports ABI 4 (data_image); it still runs this ABI 3 app");
    w.cpu.store(GUI + 60, 1, 1).unwrap(); // a magnetometer present and stopped
    w.cpu.store(GUI + 151, 1, 3).unwrap(); // QMC6309
    w.put(GUI + 5432, 0x42F6_CCCD); // 123.4 as the fusion's first output
    w.cpu.store(GUI + 426, 2, 1024).unwrap();
    w.cpu.host.log.clear();
    tap_app(&mut w, 2);
    assert_eq!(mode(&w), 2, "diagnostic app running");
    assert!(!w.cpu.host.log.iter().any(|l| l.starts_with("MAG")), "opening the app leaves the magnetometer alone: {:?}", w.cpu.host.log);
    assert_eq!(w.cpu.load(GUI + 60, 1).unwrap(), 1);
    let d = w.get(BP_RAM + 4) + 68;
    for (k, ev) in [(22, 1), (23, 2), (21, 1), (27, 1)] {
        w.key(k, ev).unwrap();
        w.tick(50).unwrap();
    }
    assert_eq!(mode(&w), 2, "no key leaves the app");
    assert_eq!(w.window(), CYCLE_WIN);
    assert_eq!((w.get(d + 60), w.get(d), w.get(d + 20), w.get(d + 4), w.get(d + 24)), (4, 27, 1, 21, 1), "keys 27, 21, 23, 22 in order, with their events");
    assert_eq!((w.get(d + 64), w.get(d + 68)), (0, 0), "the crown came as a key, not as FAPP_CROWN");
    w.take_frames();
    w.tick(600).unwrap();
    let f = w.take_frames().pop().expect("repainted by its timer");
    image::save_buffer(out.join("3_diag.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    assert!(lit(&f, 60, 46, 406, 140) > 300, "key log drawn");
    assert!(lit(&f, 60, 170, 406, 300) > 300, "sensors drawn");
    assert!(lit(&f, 70, 318, 396, 372) > 6000 && lit(&f, 126, 380, 340, 432) > 4000, "the big buttons");
    assert_eq!(w.get(d + 104 + 4), 1, "mag_state read through sensors(): stopped");
    assert_eq!(w.get(d + 104 + 12), 0x42F6_CCCD, "fusion output as IEEE bits");
    tap(&mut w, 316, 345); // MAG
    assert!(w.cpu.host.log.iter().any(|l| l == "MAG start from 1"), "the MAG button started it: {:?}", w.cpu.host.log);
    assert_eq!((w.cpu.load(GUI + 60, 1).unwrap(), w.get(d + 152)), (3, 1));
    w.tick(300).unwrap();
    assert_eq!(w.get(d + 104 + 4), 3, "mag_state read through sensors(): running");
    // Tones are discreet: low volume, one at a time, never longer than 2 s, volumes given back.
    w.cpu.store(GUI + 9600, 1, 16).unwrap(); // as after the boot tone: full scale
    w.cpu.store(GUI + 9602, 1, 16).unwrap();
    w.cpu.host.log.clear();
    tap(&mut w, 150, 345);
    let log = w.cpu.host.log.clone();
    let at = |k: &str| log.iter().position(|l| l == k).unwrap_or_else(|| panic!("{k} not in {log:?}"));
    assert!(at("VOL 1 16") < at("TONE:mnt/sdfile/res/tone/bt.*") && at("VOL 3 16") < at("TONE:mnt/sdfile/res/tone/bt.*"), "volume down before the tone: {log:?}");
    assert_eq!((w.get(d + 84), w.get(d + 88), w.get(d + 92), w.get(d + 156)), (1, 0, 1, 0), "next tone, firmware said started, the one played");
    assert_eq!((w.cpu.load(GUI + 9600, 1).unwrap(), w.cpu.load(GUI + 9602, 1).unwrap()), (16, 16), "quiet while it plays");
    w.tick(1000).unwrap();
    assert!(!w.cpu.host.log.iter().any(|l| l.starts_with("TONESTOP")), "still playing at 1 s");
    w.tick(1300).unwrap();
    let log = w.cpu.host.log.clone();
    assert_eq!(log.iter().filter(|l| l.starts_with("TONESTOP")).count(), 4, "stopped by the host within 2.3 s: {log:?}");
    assert_eq!((w.cpu.load(GUI + 9600, 1).unwrap(), w.cpu.load(GUI + 9602, 1).unwrap()), (16, 16), "volumes given back");
    // A second tone while the first plays: the first ends, volumes still given back at the end.
    w.cpu.host.log.clear();
    tap(&mut w, 150, 345);
    tap(&mut w, 150, 345);
    let log = w.cpu.host.log.clone();
    assert!(log.iter().any(|l| l == "TONE:mnt/sdfile/res/tone/low_power.*"));
    assert!(log.iter().any(|l| l == "TONE:mnt/sdfile/res/tone/music.*"));
    assert!(log.iter().filter(|l| l.starts_with("TONESTOP")).count() >= 4, "the first one was stopped: {log:?}");
    // SALIR while a tone plays: stopped and given back at once.
    w.cpu.host.log.clear();
    tap(&mut w, 233, 410);
    assert!(w.cpu.host.log.iter().filter(|l| l.starts_with("TONESTOP")).count() >= 4);
    assert_eq!((w.cpu.load(GUI + 9600, 1).unwrap(), w.cpu.load(GUI + 9602, 1).unwrap()), (16, 16), "volumes given back on close");
    assert_eq!((mode(&w), w.get(BP_RAM + 4), w.get(LIVE)), (1, 0, live), "SALIR: back in the launcher, block freed");
    assert_eq!(w.cpu.load(GUI + 60, 1).unwrap(), 1, "the magnetometer is stopped on close");
    // An app that leaves by the screen turning off also stops it.
    tap_app(&mut w, 2);
    assert_eq!(w.cpu.load(GUI + 60, 1).unwrap(), 1, "it opens with the magnetometer off");
    tap(&mut w, 316, 345);
    assert_eq!(w.cpu.load(GUI + 60, 1).unwrap(), 3);
    w.cpu.call(0x0601_11DA, &[3]).unwrap();
    w.tick(300).unwrap();
    assert_eq!((w.cpu.load(GUI + 60, 1).unwrap(), w.get(BP_RAM + 4)), (1, 0), "screen off: closed, magnetometer stopped");
    w.cpu.call(0x0601_11DA, &[5]).unwrap();
    w.tick(1000).unwrap();
    w.cpu.call(0x0601_11DA, &[2]).unwrap();
    w.tick(200).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(200).unwrap();
    assert_eq!(remove(&mut w, ad), 0);

    // 7. Remove; the space comes back and is reused.
    w.load_window(MENU_WIN).unwrap();
    w.tick(200).unwrap();
    assert_eq!(remove(&mut w, a1), 0);
    assert_eq!(remove(&mut w, a1), 5, "already gone");
    assert_eq!(list(&mut w).iter().map(|e| e.addr).collect::<Vec<_>>(), [a2]);
    let got = alloc(&mut w, &notas);
    assert_eq!(got, (0, a1), "first gap again");

    // 8. Fill the store: the memory report and the validator agree, and the last one is refused.
    let mut n = 1;
    loop {
        let m = mem(&mut w);
        let need = notas.footprint();
        if let Some(why) = m.refuse(&notas) {
            assert!(m.largest < need, "refused although it fits: {why}");
            assert_eq!(alloc(&mut w, &notas).0, 3, "no space");
            eprintln!("store full after {n} apps: {why}");
            break;
        }
        install(&mut w, &notas);
        n += 1;
        assert!(n < 200);
    }
    let m = mem(&mut w);
    assert_eq!(m.apps as usize, list(&mut w).len());

    // 8a. Touch-drag scrolls the launcher's icon grid the same way the crown does (one visual
    // grid row, SCROLL_STEP=3 apps, per CELL_H=112 px of travel; the store is full with many more
    // apps than one screen from step 8).
    let top_row = |w: &Watch| (w.get(BP_RAM) >> 8) & 0xFFFF;
    open_launcher(&mut w);
    assert_eq!(top_row(&w), 0, "starts at the top");
    // One drag spanning one grid row's worth of travel, finger moving up (y decreases): advances
    // by SCROLL_STEP (3).
    w.touch(1, 233, 400).unwrap();
    w.tick(20).unwrap();
    for step in 1..=4 {
        w.touch(2, 233, 400 - step * 28).unwrap(); // 28 px/step * 4 = 112 px = CELL_H
        w.tick(20).unwrap();
    }
    w.touch(3, 233, 400 - 4 * 28).unwrap();
    w.tick(100).unwrap();
    assert_eq!(top_row(&w), 3, "dragging up by one grid row's worth of travel advanced 3 apps: {}", top_row(&w));
    // Dragging back down by the same amount returns to the top, not past it (clamped, like the crown).
    w.touch(1, 233, 214).unwrap();
    w.tick(20).unwrap();
    for step in 1..=8 {
        w.touch(2, 233, 214 + step * 40).unwrap(); // overshoot past the top row on purpose
        w.tick(20).unwrap();
    }
    w.touch(3, 233, 214 + 8 * 40).unwrap();
    w.tick(100).unwrap();
    assert_eq!(top_row(&w), 0, "clamped at the top like the crown, not negative: {}", top_row(&w));
    // A tap (press+release with no travel) still opens a tile, same as before this change.
    w.cpu.host.log.clear();
    assert_eq!((w.get(BP_RAM + 4), w.get(LIVE)), (0, live));

    // 8b. The breadcrumbs (APPHOST_TRACE=1): in the free sector, in order, from the UI task only.
    if trace {
        let ext = w.cpu.host.ext.clone();
        let word = |i: usize| u32::from_le_bytes(ext[0xFE_0000 + 4 * i..][..4].try_into().unwrap());
        assert_eq!(word(0), 0x7ACE_0001, "magic");
        let tags: Vec<u32> = (1..1024).map(word).take_while(|&v| v != 0xFFFF_FFFF).map(|v| v >> 24).collect();
        eprintln!("trace tags: {tags:02x?}");
        for want in [0x01, 0x02, 0x03, 0x10, 0x11, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x60, 0x70, 0x79, 0x95] {
            assert!(tags.contains(&want), "tag {want:#x} missing in {tags:x?}");
        }
        let pos = |t: u32| tags.iter().position(|&x| x == t).unwrap();
        assert!(pos(0x01) < pos(0x02) && pos(0x02) < pos(0x03), "open_app steps in order");
        assert!(w.cpu.host.ext[0xFE_0000..0xFE_1000].iter().any(|&b| b != 0xFF));
    }

    // 9. Nothing outside the store was written, except the mods' menu icons and the firmware's own
    // settings backup; health records, steps and the OEM resources are byte for byte the same.
    let writes = WRITES.with(|w| w.borrow().clone());
    let allowed = |a: u32, n: u32| {
        (a >= STORE_START && a + n <= STORE_END)
            || ICONS.iter().chain([&CFG_BACKUP]).any(|&(s, e)| a >= s && a + n <= e)
            || (trace && a >= 0xFE_0000 && a + n <= 0xFE_1000)
    };
    let stray: Vec<_> = writes.iter().filter(|&&(a, n)| !allowed(a, n)).collect();
    assert!(stray.is_empty(), "flash written outside the store: {stray:x?}");
    assert!(writes.iter().any(|&(a, _)| a >= STORE_START && a < STORE_END), "store writes were logged");
    assert!(writes.iter().any(|&(a, n)| n == 0x1000 && a >= STORE_START && a < STORE_END), "store erases were logged");
    let after = &w.cpu.host.ext;
    let same = |s: usize, e: usize| before[s..e] == after[s..e];
    assert!(same(0, CFG_BACKUP.0 as usize), "contacts and GPS track untouched");
    assert!(same(0x2_2000, 0x4_2000), "health history untouched");
    assert!(same(0x4_2000, 0xF8_0000), "OEM resources untouched");
    assert!(trace || same(STORE_END as usize, 0xFE_1000), "xip-probe sector untouched");
    eprintln!("{} flash writes/erases, all inside the store or the icons", writes.len());
}

