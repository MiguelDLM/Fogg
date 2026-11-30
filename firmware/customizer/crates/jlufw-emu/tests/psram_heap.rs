//! The firmware to flash before measuring (mods `static-image` + `mem-read`) and the PSRAM report of
//! `jlufw ble psram`: the OEM's own PSRAM allocator runs in the emulator, and what it counts is read
//! back through key 07F0.

use jlufw::Firmware;
use jlufw_ble::ops::{PsramHeap, PSRAM_A, PSRAM_B};
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;

fn reply(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn modded() -> Option<(Watch, Vec<u8>)> {
    let fw = Firmware::open(FW).ok()?;
    let tc = jlufw_mods::find_toolchain(std::path::Path::new(TC))?;
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let mods: Vec<_> = ["static-image", "mem-read"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("psramheap-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).ok().or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())?;
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext.clone(), true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_1044, reply);
    Some((w, ext))
}

/// A request with op 10: what the watch answered.
fn ask(w: &mut Watch, key: u16, data: &[u8]) -> Vec<u8> {
    let len = data.len() as u16 + 3;
    let mut p = vec![0xAB, 1];
    p.extend(len.to_be_bytes());
    p.extend([0, 0]);
    p.extend(key.to_be_bytes());
    p.push(0x10);
    p.extend(data);
    w.cpu.write(PKT, &p).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    let tag = format!("TX{key:04x}:");
    let s = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).expect("an answer");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn report(w: &mut Watch) -> PsramHeap {
    let mut span = |(addr, n): (u32, u32)| {
        let mut q = vec![2u8];
        q.extend(addr.to_be_bytes());
        q.extend((n as u16).to_be_bytes());
        let r = ask(w, 0x07F0, &q);
        assert_eq!(r[0], 0);
        r[8..].to_vec()
    };
    let (a, b) = (span(PSRAM_A), span(PSRAM_B));
    PsramHeap::parse(&a, &b).unwrap()
}

#[test]
fn both_mods_answer_and_the_psram_report_matches_the_allocator() {
    let Some((mut w, _)) = modded() else {
        eprintln!("SKIPPED: needs the OEM .ufw and the pi32v2 toolchain");
        return;
    };
    // static-image still announces itself: "FOGG", version 1, ext-image.
    assert_eq!(&ask(&mut w, 0x07FE, &[])[..9], b"FOGG\x01\x00\x00\x00\x02");

    // The OEM allocator from a heap that is down, with lcdMallocPsramBuff's two requests.
    w.cpu.call(0x0612_65EA, &[]).unwrap();
    w.put(GUI + 3156, 0);
    assert_eq!(report(&mut w).end, 0);
    let slide = w.cpu.call(0x0612_6640, &[0x13_F770]).unwrap();
    let screen = w.cpu.call(0x0612_6640, &[0x6_A088]).unwrap();
    w.put(GUI + 2308, slide);
    w.put(GUI + 2316, screen);
    let h = report(&mut w);
    eprintln!("{h:#x?}");
    assert_eq!((h.slide, h.screen, h.end), (slide, screen, 0x21F_FFF0));
    assert_eq!((h.live, h.allocs, h.frees), (2, 2, 0));
    assert_eq!(h.free, h.min_free);
    assert_eq!(h.free, 354_264);
    // Doom's block (320 KB at the top) is above both buffers.
    assert!(slide.max(screen) < 0x21B_0000 && screen + 0x6_A088 <= 0x21B_0000);

    // Freeing returns the memory; the minimum stays.
    w.cpu.hooks.remove(&0x0612_6598); // the emulator's stand-in for the PSRAM free
    w.cpu.call(0x0612_6598, &[screen]).unwrap();
    let f = report(&mut w);
    assert_eq!((f.live, f.frees), (1, 1));
    assert!(f.free > h.free && f.min_free == h.min_free);
}
