//! The `xip-probe` mod (docs/05 §4): the exact set of mods to flash, run in the OEM firmware with
//! the CPU's PC limits enforced.

use jlufw::Firmware;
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
    let mods: Vec<_> = ["static-image", "mem-read", "xip-probe"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("xipprobe-{}", std::process::id()));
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

const EXT: u32 = 0x00FE_0000;
const WINDOW: u32 = 0x0400_0000;
/// The limits as the reference watch reads them back after `debug_init` `[H]`: high, low for the
/// flash code, the RAM code and ROM (the top 5 bits read as ones on all but one).
const LIMITS: [u32; 6] = [0xFE16_E63C, 0x0600_0120, 0xF817_C908, 0xF817_10E0, 0xF802_0000, 0xF800_0004];

fn be(r: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(r[2 + 4 * i..6 + 4 * i].try_into().unwrap())
}

fn expected() -> u32 {
    let mut x = 0x1234_5678u32;
    for i in 0..2000u32 {
        for k in 1..=8u32 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223).wrapping_add(k);
            x ^= x >> 13;
            x = x.wrapping_add((x << 3) ^ i);
        }
    }
    x ^ 0x5A5A_5A5A
}

fn limits(w: &Watch) -> [u32; 6] {
    std::array::from_fn(|i| w.cpu.load(0x00FF_E218 + 4 * i as u32, 4).unwrap())
}

#[test]
fn the_probe_runs_from_the_external_flash_and_puts_the_limits_back() {
    let Some((mut w, _)) = modded() else {
        eprintln!("SKIPPED: needs the OEM .ufw and the pi32v2 toolchain");
        return;
    };
    for (i, v) in LIMITS.iter().enumerate() {
        w.cpu.store(0x00FF_E218 + 4 * i as u32, 4, *v).unwrap();
    }
    w.cpu.pc_limits = true;
    w.cpu.write(GUI + 7181, &[1]).unwrap(); // sfc1 is up, as on the watch

    // The other two mods still answer.
    assert_eq!(&ask(&mut w, 0x07FE, &[])[..9], b"FOGG\x02\x00\x00\x00\x02");
    assert_eq!(ask(&mut w, 0x07F0, &[2, 0, 0x15, 0xBB, 0xF0, 0, 4])[0], 0);

    // info: reads only. Blank sector, OEM limits.
    let r = ask(&mut w, 0x07F3, &[0]);
    assert_eq!((r[0], r[1], be(&r, 0)), (0, 0, 0));
    assert_eq!(std::array::from_fn::<u32, 6, _>(|i| be(&r, 1 + i)), LIMITS);
    assert_eq!(r[2 + 32], 0);
    assert!(r[2 + 33..].iter().all(|&b| b == 0xFF));

    // run before install, and without the confirmation byte: refused.
    assert_eq!(ask(&mut w, 0x07F3, &[2, 0xA5])[0], 4);
    assert_eq!(ask(&mut w, 0x07F3, &[2])[0], 7);

    // A sector holding something else is left alone.
    w.cpu.host.ext[EXT as usize + 100] = 0x42;
    assert_eq!(ask(&mut w, 0x07F3, &[1])[0], 2);
    assert_eq!(w.cpu.host.ext[EXT as usize + 100], 0x42);
    w.cpu.host.ext[EXT as usize + 100] = 0xFF;

    // install, twice: only the first one writes.
    let r = ask(&mut w, 0x07F3, &[1]);
    assert_eq!(r[0], 0);
    let len = be(&r, 0);
    assert_eq!(len, 166);
    assert!(w.cpu.host.ext[(EXT + len) as usize..(EXT + 0x1000) as usize].iter().all(|&b| b == 0xFF));
    assert_eq!(ask(&mut w, 0x07F3, &[1])[0], 0);
    assert_eq!(ask(&mut w, 0x07F3, &[0])[2 + 32], 1);

    // Without opening the limit, the chip would refuse the jump.
    w.map_ext_code(EXT, len as usize).unwrap();
    let e = w.cpu.call(WINDOW + EXT, &[0, 0, 0]).unwrap_err();
    assert!(e.msg.contains("límites de PC"), "{e}");

    // run: both results are the function's, and the limits are the OEM ones again.
    let r = ask(&mut w, 0x07F3, &[2, 0xA5]);
    assert_eq!((r[0], be(&r, 0)), (0, 0));
    assert_eq!((be(&r, 1), be(&r, 2)), (expected(), expected()));
    assert_eq!((be(&r, 3), be(&r, 4)), (LIMITS[1], LIMITS[0]));
    assert_eq!(limits(&w), LIMITS);

    // Unexpected limits: nothing is changed and nothing runs outside.
    w.cpu.store(0x00FF_E21C, 4, 0x80_0000).unwrap();
    let r = ask(&mut w, 0x07F3, &[2, 0xA5]);
    assert_eq!((r[0], be(&r, 2)), (5, 0));
    assert_eq!(limits(&w)[1], 0x80_0000);
}
