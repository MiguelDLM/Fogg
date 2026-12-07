//! The `cards` mod (firmware/mods/cards): the phone reads and sets which cards beside the watch face
//! are shown and in what order (07F5). Checks the replies, that bad lists are refused, that the pages
//! then follow the new order, and that the list is saved with the config (flash 0x018000) and kept
//! across a restart.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");
const PKT: u32 = 0x4F_4000;
const CARDS: u32 = 0x15_96F8; // CFG+5792
const CFG: u32 = 0x15_8058;
const CFG_FLASH: usize = 0x01_8000;
const HOME: u32 = 0x15_20EC;
/// Card id -> window (the firmware's table 0x60F4200 / 0x60F4224, docs/08).
const WINDOWS: [(u8, u32); 9] = [
    (1, 0x15_2600), (4, 0x15_27D4), (0, 0x15_2738), (3, 0x15_2564), (5, 0x15_283C),
    (2, 0x15_25CC), (6, 0x15_276C), (8, 0x15_2460), (9, 0x15_2634),
];
const PLUS: u32 = 0x15_34A0;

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

fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

/// A 07F5 read (op 0x10) with `data`; the reply's bytes.
fn ask(w: &mut Watch, data: &[u8]) -> Vec<u8> {
    let mut body = vec![0x07, 0xF5, 0x10];
    body.extend_from_slice(data);
    let crc = sma_crc16(&body);
    let mut p = vec![0xAB, 0x01];
    p.extend_from_slice(&(body.len() as u16).to_be_bytes());
    p.extend_from_slice(&crc.to_be_bytes());
    p.extend_from_slice(&body);
    w.cpu.write(PKT, &p).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    let tx = w.cpu.host.log.iter().find(|l| l.starts_with("TX07f5:")).expect("07F5 reply").clone();
    (0..(tx.len() - 7) / 2).map(|i| u8::from_str_radix(&tx[7 + 2 * i..9 + 2 * i], 16).unwrap()).collect()
}

/// The windows met swiping left from the watch face until "+"; then back to the face with the back key.
fn pages(w: &mut Watch) -> Vec<u32> {
    assert_eq!(w.window(), HOME, "pages() starts on the watch face");
    let mut out = Vec::new();
    for _ in 0..12 {
        w.touch(1, 400, 233).unwrap();
        w.tick(20).unwrap();
        for k in 1..=6 {
            w.touch(2, 400 - k * 55, 233).unwrap();
            w.tick(20).unwrap();
        }
        w.touch(3, 70, 233).unwrap();
        w.tick(1200).unwrap();
        out.push(w.window());
        if w.window() == PLUS {
            break;
        }
    }
    for _ in 0..12 {
        if w.window() == HOME {
            break;
        }
        w.key(21, 1).unwrap();
        w.tick(600).unwrap();
    }
    assert_eq!(w.window(), HOME, "back to the watch face");
    out
}

fn win(id: u8) -> u32 {
    WINDOWS.iter().find(|(c, _)| *c == id).unwrap().1
}

#[test]
fn phone_reorders_the_cards() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    // With the other Fogg mods, which also hook io_read: the chain must reach each.
    let mods: Vec<_> = ["mem-read", "static-image", "app-host", "cards"].iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap()).collect();
    let work = std::env::temp_dir().join(format!("cards-mod-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_1044, capture_tx);

    // Read: the factory list (5 shown).
    let factory = [1u8, 4, 0, 3, 5, 2, 6, 8, 9];
    let mut want = vec![0u8, 1, 5, 9];
    want.extend_from_slice(&factory);
    assert_eq!(ask(&mut w, &[]), want);
    assert_eq!(ask(&mut w, &[0]), want);
    assert_eq!(pages(&mut w), [1, 4, 0, 3, 5].iter().map(|&c| win(c)).chain([PLUS]).collect::<Vec<_>>());

    // Refused: unknown id (7), a repeat, n > 9, too short, unknown request. Nothing changes.
    for bad in [
        vec![1u8, 3, 7, 4, 0, 3, 5, 2, 6, 8, 9],
        vec![1, 3, 1, 1, 0, 3, 5, 2, 6, 8, 9],
        vec![1, 10, 1, 4, 0, 3, 5, 2, 6, 8, 9],
        vec![1, 3, 1, 4, 0],
    ] {
        let r = ask(&mut w, &bad);
        assert_eq!(r[0], if bad.len() < 11 { 1 } else { 2 }, "{bad:?} -> {r:?}");
        assert_eq!(&r[1..], &want[1..], "{bad:?} must not change the list");
    }
    assert_eq!(ask(&mut w, &[9])[0], 1);

    // Set: Weather, Music, Heart rate shown, in that order.
    w.put(GUI + 876, 0);
    let order = [5u8, 0, 6, 1, 4, 3, 2, 8, 9];
    let mut req = vec![1u8, 3];
    req.extend_from_slice(&order);
    let mut got = vec![0u8, 1, 3, 9];
    got.extend_from_slice(&order);
    assert_eq!(ask(&mut w, &req), got);
    assert_eq!(w.cpu.bytes(CARDS, 12).unwrap(), [&[3u8, 9, 1][..], &order[..]].concat());
    // Saved to flash at once (the firmware alone would wait for the next quarter hour).
    let off = CFG_FLASH + (CARDS - CFG) as usize;
    assert_eq!(&w.cpu.host.ext[off..off + 12], &[&[3u8, 9, 1][..], &order[..]].concat()[..], "saved to flash");
    assert_eq!(&w.cpu.host.ext[CFG_FLASH..CFG_FLASH + 0x221C], &w.cpu.bytes(CFG, 0x221C).unwrap()[..], "the whole config");
    assert_eq!(pages(&mut w), vec![win(5), win(0), win(6), PLUS]);


    // After a restart the firmware loads it from flash.
    let mut w2 = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    w2.boot(w.cpu.host.ext.clone(), true).unwrap();
    w2.tick(1500).unwrap();
    assert_eq!(w2.cpu.bytes(CARDS, 12).unwrap(), [&[3u8, 9, 1][..], &order[..]].concat(), "kept across a restart");
    assert_eq!(pages(&mut w2), vec![win(5), win(0), win(6), PLUS]);

    // None shown: straight to "+".
    let mut req = vec![1u8, 0];
    req.extend_from_slice(&factory);
    assert_eq!(ask(&mut w, &req)[..3], [0, 1, 0]);
    assert_eq!(pages(&mut w), vec![PLUS]);

    // All 9.
    let mut req = vec![1u8, 9];
    req.extend_from_slice(&factory);
    ask(&mut w, &req);
    assert_eq!(pages(&mut w), factory.iter().map(|&c| win(c)).chain([PLUS]).collect::<Vec<_>>());
}
