//! Store apps in the main menu (firmware/mods/menu + mods/app-host): the phone writes the menu's list
//! over 07F6 with installed apps in it; every one of the 5 styles then draws each app with its own icon
//! (scaled by the firmware, nothing copied) and opens it straight away, and leaving the app goes back to
//! the menu. Bad lists are refused, an app removed later falls back to the launcher, and erasing the
//! list brings back the built-in one.

use jlufw::fapp::{self, Package};
use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const APPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps");
const DUMPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../dumps");
const GUI: u32 = 0x15_BBF0;
const CFG: u32 = 0x15_8058;
const PKT: u32 = 0x4F_4000;
const MENU_WIN: u32 = 0x15_1F4C;
const CYCLE_WIN: u32 = 0x15_2704;
const BP_RAM: u32 = 0x15_C640;
const HC_FIND: u32 = 0x0602_034A;
const MENU_KEY: u16 = 0x07F6;
const MENU_EXT: usize = 0xFE_6000;
const LIMITS: [u32; 6] = [0xFE16_E63C, 0x0600_0120, 0xF817_C908, 0xF817_10E0, 0xF802_0000, 0xF800_0004];
/// The built-in list (firmware/mods/menu/main.c, LIST).
const LIST: [u32; 34] = [
    25, 4, 8, 6, 0, 37, 1, 33, 11, 13, 16, 17, 12, 14, 9, 15, 36, 35, 19, 3, 40, 41, 42,
    22, 10, 32, 31, 21, 24, 34, 23, 26, 18, 2,
];
/// Each style's adapter (click, count), as in tests/menu_mod.rs.
const ADAPTERS: [(u32, Option<u32>); 5] = [
    (0x15_384C + 12, Some(0x15_384C + 16)),
    (0x15_1990 + 4, None),
    (0x15_1AF0 + 8, Some(0x15_1AF0 + 20)),
    (0x060E_D914 + 4, Some(0x060E_D914 + 8)),
    (0x060E_D920 + 4, Some(0x060E_D920 + 8)),
];

fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn lcd_state(c: &mut Core) -> Result<(), String> {
    c.r[0] = 1;
    Ok(())
}

fn current_task(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0x060E_D449;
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

fn deliver(w: &mut Watch, key: u16, body: Vec<u8>) -> Vec<u8> {
    let crc = sma_crc16(&body);
    let mut p = vec![0xAB, 0x01];
    p.extend_from_slice(&(body.len() as u16).to_be_bytes());
    p.extend_from_slice(&crc.to_be_bytes());
    p.extend_from_slice(&body);
    w.cpu.write(PKT, &p).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    let tag = format!("TX{key:04x}:");
    let hex = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).unwrap_or_default();
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn store_query(w: &mut Watch, data: &[u8]) -> Vec<u8> {
    let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x10];
    body.extend_from_slice(data);
    deliver(w, fapp::KEY, body)
}

fn install(w: &mut Watch, p: &Package) -> u32 {
    let mut q = vec![fapp::CMD_ALLOC];
    q.extend(p.footprint().to_be_bytes());
    q.extend(p.ram_size.to_be_bytes());
    let d = store_query(w, &q);
    assert_eq!(d[0], 0, "alloc: {}", fapp::status(d[0]));
    let addr = u32::from_be_bytes(d[1..5].try_into().unwrap());
    let file = p.install_blob(addr);
    let mut off = 0usize;
    while off < file.len() {
        let end = (off + 1018).min(file.len());
        let mut body = vec![(fapp::KEY >> 8) as u8, fapp::KEY as u8, 0x00, 0x00];
        body.extend_from_slice(&(file.len() as u32).to_be_bytes());
        body.extend_from_slice(&(off as u32).to_be_bytes());
        body.extend_from_slice(&file[off..end]);
        assert_eq!(deliver(w, fapp::KEY, body).first(), Some(&0), "install block at {off}");
        off = end;
    }
    w.map_ext_code(addr, p.total() as usize).unwrap();
    addr
}

/// A 07F6 request; the reply: (status, source, entries).
fn menu_req(w: &mut Watch, data: &[u8]) -> (u8, u8, Vec<(u32, u32)>) {
    let mut body = vec![(MENU_KEY >> 8) as u8, MENU_KEY as u8, 0x10];
    body.extend_from_slice(data);
    let r = deliver(w, MENU_KEY, body);
    assert!(r.len() >= 4, "07F6 reply: {r:?}");
    assert_eq!(r[1], 1, "format");
    let n = r[2] as usize;
    assert_eq!(r.len(), 4 + 8 * n, "reply length");
    let e = (0..n)
        .map(|i| {
            let b = &r[4 + 8 * i..];
            (u32::from_be_bytes(b[..4].try_into().unwrap()), u32::from_be_bytes(b[4..8].try_into().unwrap()))
        })
        .collect();
    (r[0], r[3], e)
}

fn set_list(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut q = vec![1u8, entries.len() as u8];
    for &(r, a) in entries {
        q.extend(r.to_be_bytes());
        q.extend(a.to_be_bytes());
    }
    q
}

fn open_menu(w: &mut Watch, style: u8) {
    w.cpu.write(CFG + 1077, &[style]).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(600).unwrap();
}

fn count(w: &mut Watch, style: u8) -> u32 {
    match ADAPTERS[style as usize].1 {
        Some(a) => {
            let f = w.get(a);
            w.cpu.call(f, &[]).unwrap()
        }
        None => {
            let hc = w.cpu.call(HC_FIND, &[GUI + 15012]).unwrap();
            w.cpu.bytes(hc + 9, 1).unwrap()[0] as u32
        }
    }
}

fn click(w: &mut Watch, style: u8, row: u32) {
    let a0 = w.cpu.call(HC_FIND, &[GUI + 15012]).unwrap();
    let f = w.get(ADAPTERS[style as usize].0);
    w.cpu.call(f, &[a0, row]).unwrap();
    w.tick(600).unwrap();
}

/// The running app's store address (app-host's scratch_t.app), or 0.
fn running(w: &Watch) -> u32 {
    let s = w.get(BP_RAM);
    if s >> 24 == 0xFA && s & 0xFF == 2 { w.get(w.get(BP_RAM + 4)) } else { 0 }
}

/// A watch booted from `ext`, set up as tests/app_host.rs does (colours, PC limits, PSRAM, screen on,
/// the UI task), with the apps at `code` mapped as code.
fn setup(app: &[u8], cfg: &[(String, Vec<u8>)], tc: &std::path::Path, ext: Vec<u8>, code: &[(u32, u32)]) -> Watch {
    let mut w = Watch::new(app, cfg.to_vec(), &tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(app, cfg.to_vec(), &tc.join("bin")))
        .or_else(|_| Watch::new(app, cfg.to_vec(), tc))
        .unwrap();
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
    w.cpu.hooks.insert(0x0601_140C, lcd_state);
    w.cpu.hooks.insert(0x0017_1380, current_task);
    for &(a, n) in code {
        w.map_ext_code(a, n as usize).unwrap();
    }
    w
}

std::thread_local!(static READS: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) });

/// fw_ext_flash_read (0x60045D8): how many reads, how many bytes.
fn count_read(c: &mut Core) -> Result<(), String> {
    // Only the menu's own: its list and the store apps' headers and icons.
    if (0xF8_1000..0xFE_7000).contains(&c.r[1]) {
        READS.with(|r| r.set((r.get().0 + 1, r.get().1 + c.r[2])));
    }
    Ok(())
}

fn build_app(name: &str) -> Option<Package> {
    let built = std::process::Command::new("python3").arg(format!("{APPS}/sdk/build.py")).arg(format!("{APPS}/{name}")).output();
    if !built.as_ref().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIPPED: apps/sdk/build.py could not build {name}: {built:?}");
        return None;
    }
    Some(Package::parse(&std::fs::read(format!("{APPS}/{name}/build/{name}.fapp")).unwrap()).unwrap())
}

#[test]
fn store_apps_in_the_main_menu() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let (Ok(pack), Ok(font)) = (jlufw::uipack::UiPack::open(format!("{DUMPS}/ui_pack.bin")), std::fs::read(format!("{DUMPS}/fonts.bin"))) else {
        eprintln!("SKIPPED: needs firmware/dumps/ui_pack.bin and fonts.bin");
        return;
    };
    let (Some(mascota), Some(notas)) = (build_app("mascota"), build_app("notas")) else { return };

    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    // The published Fogg set, in make.py's order.
    let mods: Vec<_> = ["mem-read", "static-image", "app-host", "menu", "cards"].iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("menu-store-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let (ext, _) = external_flash(&app, &cfg, &[&pack], Some(&font));
    let mut w = setup(&app, &cfg, &tc, ext, &[]);
    let out = std::env::temp_dir().join("menu-store");
    std::fs::create_dir_all(&out).unwrap();

    // 1. No list saved: the built-in one.
    let builtin: Vec<(u32, u32)> = LIST.iter().map(|&i| (i, 0)).collect();
    assert_eq!(menu_req(&mut w, &[]), (0, 0, builtin.clone()));

    let m_at = install(&mut w, &mascota);
    let n_at = install(&mut w, &notas);
    eprintln!("mascota at {m_at:#x} ({}), notas at {n_at:#x} ({})", mascota.app_id, notas.app_id);
    let code = [(m_at, mascota.total()), (n_at, notas.total())];

    // 2. Refused, nothing written: an app_id the firmware has no row for, a repeat, an address
    // with no app, the wrong app_id for an address, an address outside the store, an empty list,
    // 38 rows, a firmware row with an app_id.
    let before = w.cpu.host.ext[MENU_EXT..MENU_EXT + 0x1000].to_vec();
    for bad in [
        vec![(4, 0), (99, 0)],
        vec![(4, 0), (4, 0)],
        vec![(m_at, mascota.app_id), (m_at, mascota.app_id)],
        vec![(0xFD_F000, 1)],
        vec![(m_at, mascota.app_id + 77)],
        vec![(0xF8_0000, 1)],
        vec![(4, 5)],
    ] {
        let (st, src, e) = menu_req(&mut w, &set_list(&bad));
        assert_eq!((st, src), (2, 0), "{bad:x?} must be refused");
        assert_eq!(e, builtin);
    }
    assert_eq!(menu_req(&mut w, &[1, 0]).0, 1, "empty list: malformed");
    let long: Vec<(u32, u32)> = (0..38).map(|i| (i, 0)).collect();
    assert_eq!(menu_req(&mut w, &set_list(&long)).0, 1, "38 rows: malformed");
    assert_eq!(menu_req(&mut w, &[7]).0, 1, "unknown request");
    assert_eq!(w.cpu.host.ext[MENU_EXT..MENU_EXT + 0x1000], before[..], "nothing written");

    // 3. The list: Mascota first, then Heart rate (4), Notas, Settings (22), the launcher (35).
    let list = vec![(m_at, mascota.app_id), (4, 0), (n_at, notas.app_id), (22, 0), (35, 0)];
    assert_eq!(menu_req(&mut w, &set_list(&list)), (0, 1, list.clone()));
    assert_eq!(menu_req(&mut w, &[0]), (0, 1, list.clone()), "read back");

    for style in 0u8..5 {
        // As on the watch: tap a row, use the app, go back to the menu with the back key.
        let mut w = setup(&app, &cfg, &tc, w.cpu.host.ext.clone(), &code);
        w.take_frames();
        open_menu(&mut w, style);
        let f = w.take_frames().pop().expect("menu drawn");
        image::save_buffer(out.join(format!("s{style}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
        assert_eq!(count(&mut w, style), list.len() as u32, "style {style}: rows");
        // What a frame costs in flash reads (the firmware reads its UI pack the same way).
        w.cpu.observers.insert(0x0600_45D8, count_read);
        READS.with(|r| r.set((0, 0)));
        let s0 = w.cpu.steps;
        w.redraw().unwrap();
        let (n, b) = READS.with(|r| r.get());
        eprintln!("style {style}: one frame = {n} menu flash reads, {b} B, {} instructions", w.cpu.steps - s0);
        w.cpu.observers.remove(&0x0600_45D8);
        assert!(n <= 120, "style {style}: {n} reads a frame");
        for (row, &(r, _)) in list.iter().enumerate() {
            assert_eq!(w.window(), MENU_WIN, "style {style} row {row}: in the menu");
            click(&mut w, style, row as u32);
            if r < 0x100 {
                assert_eq!(running(&w), 0, "style {style} row {row}: no store app");
                assert_ne!(w.window(), MENU_WIN, "style {style} row {row}: an app opened");
                w.key(21, 1).unwrap();
                w.tick(600).unwrap();
                continue;
            }
            assert_eq!(w.window(), CYCLE_WIN, "style {style} row {row}: app-host's window");
            assert_eq!(running(&w), r, "style {style} row {row}: that app runs");
            assert_eq!(w.get(BP_RAM) >> 8 & 0xFFFF, 1, "opened from the menu");
            w.take_frames();
            w.redraw().unwrap();
            let f = w.take_frames().pop().unwrap();
            image::save_buffer(out.join(format!("s{style}_row{row}.png")), &f, 466, 466, image::ColorType::Rgba8).unwrap();
            // Back: the app closes and the menu comes back (not the launcher).
            w.key(21, 1).unwrap();
            w.tick(600).unwrap();
            assert_eq!(running(&w), 0, "style {style} row {row}: closed");
            assert_eq!(w.window(), MENU_WIN, "style {style} row {row}: back in the menu");
        }
        eprintln!("style {style}: {} rows, store apps open and go back to the menu", list.len());
    }

    // 4. The launcher still opens its own apps the old way, and back returns to it.
    open_menu(&mut w, 0);
    click(&mut w, 0, 4);
    assert_eq!((w.window(), w.get(BP_RAM) & 0xFF), (CYCLE_WIN, 1), "the launcher");
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();

    // 5. Notas removed: its row falls back to the launcher's look and opens the launcher.
    let mut q = vec![fapp::CMD_REMOVE];
    q.extend(n_at.to_be_bytes());
    q.push(fapp::REMOVE_CONFIRM);
    assert_eq!(store_query(&mut w, &q)[0], 0);
    open_menu(&mut w, 0);
    w.take_frames();
    w.redraw().unwrap();
    let f = w.take_frames().pop().unwrap();
    image::save_buffer(out.join("removed.png"), &f, 466, 466, image::ColorType::Rgba8).unwrap();
    click(&mut w, 0, 2);
    assert_eq!((w.window(), running(&w), w.get(BP_RAM) & 0xFF), (CYCLE_WIN, 0, 1), "a removed app opens the launcher");
    w.key(21, 1).unwrap();
    w.tick(600).unwrap();

    // 6. Erased: the built-in list again.
    assert_eq!(menu_req(&mut w, &[2]), (0, 0, builtin.clone()));
    open_menu(&mut w, 3);
    assert_eq!(count(&mut w, 3), LIST.len() as u32);
    eprintln!("screenshots in {}", out.display());
}
