//! Brick risk: no mod instruction may run while the firmware boots or idles. Mods run only when
//! something asks for them (a BLE key, the menu, their own window), so a fault in a mod can at worst
//! reset a watch that then boots normally.
//!
//! Covers the UI start-up the emulator runs (`Watch::boot`) and a minute of timers, not the
//! system start before it, which no mod changes.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const APP_VA: u32 = 0x0600_0120;
const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;

fn mark(c: &mut Core) -> Result<(), String> {
    let pc = c.pc;
    c.host.log.push(format!("MOD{pc:08x}"));
    Ok(())
}

fn reply(c: &mut Core) -> Result<(), String> {
    c.host.log.push(format!("TX{:04x}", c.r[1] & 0xFFFF));
    c.r[0] = 1;
    Ok(())
}

fn ran(w: &Watch) -> usize {
    w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).count()
}

fn check(mods: &[&str]) -> Option<()> {
    let fw = Firmware::open(FW).ok()?;
    let tc = jlufw_mods::find_toolchain(std::path::Path::new(TC))?;
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let ms: Vec<_> = mods.iter().map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("bootsafety-{}-{}", std::process::id(), mods.join("+")));
    let rep = jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).ok().or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())?;
    // Every instruction the mods can start at (pi32v2 instructions are 2-byte aligned).
    let mut watched = 0;
    for (_, off, len) in &rep.placed {
        for a in (APP_VA + *off as u32..APP_VA + (*off + *len) as u32).step_by(2) {
            w.cpu.observers.insert(a, mark);
            watched += 1;
        }
    }
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(60_000).unwrap();
    eprintln!("{mods:?}: {watched} addresses watched; {} mod instructions during boot + 60 s", ran(&w));
    assert_eq!(ran(&w), 0, "{:?}", w.cpu.host.log.iter().filter(|l| l.starts_with("MOD")).take(5).collect::<Vec<_>>());

    // The instrumentation does see mod code: a BLE read of 07F0 goes through mem-read.
    w.cpu.hooks.insert(0x0600_1044, reply);
    let p = [0xABu8, 1, 0, 10, 0, 0, 0x07, 0xF0, 0x10, 2, 0, 0x15, 0xBB, 0xF0, 0, 4];
    w.cpu.write(PKT, &p).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    assert!(ran(&w) > 0);
    Some(())
}

#[test]
fn no_mod_code_runs_at_boot() {
    for mods in [&["static-image", "mem-read", "xip-probe"][..], &["static-image", "doom", "mem-read", "xip-probe"],
                 &["static-image", "doom", "mem-read", "xip-probe", "app-host"]] {
        if check(mods).is_none() {
            eprintln!("SKIPPED: needs the OEM .ufw and the pi32v2 toolchain");
            return;
        }
    }
}

/// The Doom image sits in the custom-watchface slot, which the firmware reads at boot and on every
/// face redraw. With the custom face selected, and in always-on mode, it must draw nothing and go on.
#[test]
fn doom_in_the_dial_slot_is_an_empty_face() {
    let img = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../doom/build/doom.img");
    let (Ok(fw), Some(tc), Ok(doom)) =
        (Firmware::open(FW), jlufw_mods::find_toolchain(std::path::Path::new(TC)), std::fs::read(img))
    else {
        eprintln!("SKIPPED: needs the OEM .ufw, the toolchain and doom/build/doom.img (build.py)");
        return;
    };
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let (mut ext, _) = external_flash(&app, &cfg, &[], None);
    ext.resize(1 << 24, 0xFF);
    ext[0x4A_4000..0x4A_4000 + doom.len()].copy_from_slice(&doom);
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg, &tc)).unwrap();
    w.boot(ext, true).unwrap();
    w.use_custom_dial().unwrap();
    assert_eq!(w.cpu.b(GUI + 1530).unwrap(), 0, "0 elements loaded from the slot");
    w.take_frames();
    w.tick(10_000).unwrap();
    w.wake().unwrap();
    w.redraw().unwrap();
    assert!(!w.take_frames().is_empty(), "the face still draws");
    // Always-on display reuses the custom face.
    w.cpu.store(0x15_8058 + 5639, 1, 3).unwrap();
    w.tick(60_000).unwrap();
    w.wake().unwrap();
    w.tick(5_000).unwrap();
}
