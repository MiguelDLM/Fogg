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
const APP_VA: u32 = 0x0600_0120;
const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;

fn mark(c: &mut Core) -> Result<(), String> {
    let pc = c.pc;
    c.host.log.push(format!("MOD{pc:08x}"));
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
    let crc = sma_crc16(&body);
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    w.cpu.write(PKT, &f).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, f.len() as u32]).unwrap();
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
        eprintln!("{}: {watched} patch addresses watched, {ran} executed during boot + 60 s", p.name);
        assert_eq!(ran, 0, "patch code ran at boot");

        w.cpu.hooks.insert(0x0600_1044, capture_tx);
        // mem-read: 4 bytes of RAM (region 2) — the backup path.
        let r = query(&mut w, 0x07F0, &[2, 0, 0x15, 0xBB, 0xF0, 0, 4]);
        assert!(r.len() == 12 && r[0] == 0, "mem-read: {r:02x?}");
        // Capabilities: "FOGG".
        let r = query(&mut w, 0x07FE, &[]);
        assert_eq!(&r[..4.min(r.len())], b"FOGG", "07FE: {r:02x?}");
        // App store memory.
        let r = query(&mut w, 0x07F4, &[1]);
        let m = jlufw::fapp::Memory::parse(&r).expect("07F4 MEM");
        assert_eq!((m.apps, m.used), (0, 0));
    }
}
