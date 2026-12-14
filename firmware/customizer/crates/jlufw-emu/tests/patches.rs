//! The published Fogg patches (firmware/patches/), as a phone applies them: each one rebuilds, from the
//! OEM firmware it names, exactly the firmware it promises (SHA-256), and that firmware boots without
//! running any of the patch's code, then answers the mods a migrated watch needs: mem-read (07F0, for the
//! backup), the capabilities (07FE) and the app store (07F4).

use jlufw::fpatch::{self, Op, Patch};
use jlufw::Firmware;
use jlufw_emu::watch::*;

const OEM: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const PATCHES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../patches/thunder_v006");
const VERSION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../patches/VERSION");
const APP_VA: u32 = 0x0600_0120;
const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;
const NOTAS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../apps/notas/build/notas.fapp");

fn mark(c: &mut Core) -> Result<(), String> {
    let pc = c.pc;
    c.host.log.push(format!("MOD{pc:08x}"));
    Ok(())
}

std::thread_local!(static MOD_CODE: std::cell::RefCell<Vec<(u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) });

// Set while the test hands a 07xx file block (a BLE write) to the firmware's frame handler.
std::thread_local!(static IN_BLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// A mod that read the external flash between fw_ext_flash_open and _close (flag GUI+148), from a BLE
/// handler, left the watch spinning on a lock until its watchdog fired (07F4 install, 2026-12-01: 0706
/// dump) [H]. The emulator runs no second core and no such lock, so it fails the test instead. Only
/// reads made from the patch's own bytes count; the firmware's UI reads while open in its own task.
fn read_while_open(c: &mut Core) -> Result<(), String> {
    let in_mod = |a: u32| MOD_CODE.with(|m| m.borrow().iter().any(|&(s, e)| a >= s && a < e));
    let by_mod = in_mod(c.r[jlufw_emu::ir::RETS as usize]) || c.calls.iter().any(|&(t, r)| in_mod(t) || in_mod(r));
    // While the firmware hands a 07xx file block to the mods (a BLE write), not a query or the UI.
    if by_mod && IN_BLE.with(|b| b.get()) {
        return Err(format!("a mod read the ext flash in a BLE write handler (from {:#x})", c.r[jlufw_emu::ir::RETS as usize]));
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

/// A read (op 10) of `key` with `data`: the watch's answer.
fn query(w: &mut Watch, key: u16, data: &[u8]) -> Vec<u8> {
    let mut body = vec![(key >> 8) as u8, key as u8, 0x10];
    body.extend_from_slice(data);
    deliver(w, key, body)
}

/// Block `off` of a 07xx file (1018 B blocks, as the phone sends them): the ack code.
fn block(w: &mut Watch, key: u16, file: &[u8], off: usize) -> u8 {
    let end = (off + 1018).min(file.len());
    let mut body = vec![(key >> 8) as u8, key as u8, 0x00, 0x00];
    body.extend_from_slice(&(file.len() as u32).to_be_bytes());
    body.extend_from_slice(&(off as u32).to_be_bytes());
    body.extend_from_slice(&file[off..end]);
    IN_BLE.with(|b| b.set(true));
    let ack = deliver(w, key, body).first().copied().unwrap_or(0xEE);
    IN_BLE.with(|b| b.set(false));
    ack
}

/// How deep the stack went (bytes) in the last delivered frame.
static DEPTH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn deliver(w: &mut Watch, key: u16, body: Vec<u8>) -> Vec<u8> {
    let crc = sma_crc16(&body);
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    w.cpu.write(PKT, &f).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    let sp = w.cpu.r[jlufw_emu::ir::SP as usize];
    w.cpu.sp_min = u32::MAX;
    w.cpu.call(0x0604_78D4, &[PKT, f.len() as u32]).unwrap();
    DEPTH.store(sp - w.cpu.sp_min, std::sync::atomic::Ordering::Relaxed);
    let tag = format!("TX{key:04x}:");
    let hex = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).unwrap_or_default();
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

#[test]
fn published_patches_rebuild_boot_and_answer() {
    let Ok(oem) = std::fs::read(OEM) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(PATCHES).unwrap().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "fpatch")).collect();
    files.sort();
    assert!(!files.is_empty(), "no published patch for thunder_v006");
    for path in files {
        let p = Patch::parse(&std::fs::read(&path).unwrap()).unwrap();
        MOD_CODE.with(|m| m.borrow_mut().clear());
        // The rebuild checks both hashes: the OEM file it is for and the firmware it must give.
        let ufw = p.apply(&oem).unwrap();
        assert_eq!(fpatch::sha256(&ufw), p.result_sha256);
        let fw = Firmware::parse(ufw);
        assert!(fw.header_crc_ok() && fw.list_crc_ok());
        let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
        let cfg = fw.config_items(fw.chipkey());

        let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
            .or_else(|_| Watch::new(&app, cfg.clone(), &tc.join("bin")))
            .or_else(|_| Watch::new(&app, cfg.clone(), &tc))
            .unwrap();
        // Every byte the patch writes itself could be code: none of it may run at boot.
        let (mut pos, mut watched) = (0u32, 0);
        for o in &p.ops {
            match o {
                Op::Copy { len, .. } => pos += len,
                Op::Lit(b) => {
                    MOD_CODE.with(|m| m.borrow_mut().push((APP_VA + pos, APP_VA + pos + b.len() as u32)));
                    for a in (pos & !1..pos + b.len() as u32).step_by(2) {
                        w.cpu.observers.insert(APP_VA + a, mark);
                        watched += 1;
                    }
                    pos += b.len() as u32;
                }
            }
        }
        let (ext, _) = external_flash(&app, &cfg, &[], None);
        w.boot(ext, true).unwrap();
        w.tick(60_000).unwrap();
        let ran = w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).count();
        let pcs: std::collections::BTreeSet<u32> = w.cpu.host.log.iter()
            .filter_map(|l| l.strip_prefix("MOD").and_then(|h| u32::from_str_radix(h, 16).ok())).collect();
        eprintln!("{}: {watched} patch addresses watched, {ran} executed ({} distinct) during boot + 60 s",
                  p.name, pcs.len());
        // The face is drawn at boot, and two mods hook its drawing: dial-ext only checks the uptime and
        // hands over (12 instructions, tests/dial_ext.rs); dial-slots checks the dial index and, as it is
        // not the custom dial's on a fresh watch, reads its table's header and hands over (no store:
        // nothing else; tests/dial_slots.rs at_boot_nothing_is_copied). Nothing else may run.
        assert!(pcs.len() <= 48, "patch code ran at boot: {} instructions {:x?}", pcs.len(), pcs);

        w.cpu.hooks.insert(0x0600_1044, capture_tx);
        w.cpu.observers.insert(0x0600_45D8, read_while_open);
        // mem-read: 4 bytes of RAM (region 2) — the backup path.
        let r = query(&mut w, 0x07F0, &[2, 0, 0x15, 0xBB, 0xF0, 0, 4]);
        assert!(r.len() == 12 && r[0] == 0, "mem-read: {r:02x?}");
        // Capabilities: "FOGG", format 2, and the Fogg version of patches/VERSION with this variant's
        // code (patches/make.py VARIANTS): a patch left from an older version fails here.
        let r = query(&mut w, 0x07FE, &[]);
        assert_eq!(&r[..4.min(r.len())], b"FOGG", "07FE: {r:02x?}");
        let version: Vec<u8> = std::fs::read_to_string(VERSION).unwrap().trim().split('.')
            .map(|n| n.parse().unwrap()).collect();
        let code = match p.name.rsplit('/').next().unwrap() {
            "intl" => 1,
            "es-en" => 2,
            v => panic!("variant {v} has no code here"),
        };
        assert_eq!((r.len(), r[4]), (21, 2), "07FE format 2: {r:02x?}");
        assert_eq!(&r[17..], [version[0], version[1], version[2], code], "{}: Fogg version in 07FE", p.name);
        // App store memory.
        let r = query(&mut w, 0x07F4, &[1]);
        let m = jlufw::fapp::Memory::parse(&r).expect("07F4 MEM");
        assert_eq!((m.apps, m.used), (0, 0));
        let depth = || DEPTH.load(std::sync::atomic::Ordering::Relaxed);
        eprintln!("{}: stack 07F4 MEM {} B", p.name, depth());

        // An app installed on this very firmware, as the phone does it (ALLOC, then the blocks).
        let notas = std::fs::read(NOTAS).map(|d| jlufw::fapp::Package::parse(&d).unwrap());
        if let Ok(notas) = notas {
            let mut q = vec![3u8];
            q.extend(notas.footprint().to_be_bytes());
            q.extend(notas.ram_size.to_be_bytes());
            let r = query(&mut w, 0x07F4, &q);
            assert_eq!(r[0], 0, "ALLOC: {r:02x?}");
            let addr = u32::from_be_bytes(r[1..5].try_into().unwrap());
            let blob = notas.install_blob(addr);
            let mut off = 0;
            while off < blob.len() {
                let ack = block(&mut w, 0x07F4, &blob, off);
                eprintln!("{}: 07F4 block at {off}: ack {ack}, stack {} B", p.name, depth());
                assert_eq!(ack, 0);
                off += 1018;
            }
            let r = query(&mut w, 0x07F4, &[1]);
            assert_eq!(jlufw::fapp::Memory::parse(&r).unwrap().apps, 1, "installed");
        } else {
            eprintln!("SKIPPED install: {NOTAS} not built (apps/sdk/build.py)");
        }
        // For comparison, a 07F1 image block (static-image), which the watch takes [H].
        let mut img = b"IMG1".to_vec();
        img.extend(vec![0u8; 2044]);
        block(&mut w, 0x07F1, &img, 0);
        eprintln!("{}: stack 07F1 block {} B", p.name, depth());
    }
}
