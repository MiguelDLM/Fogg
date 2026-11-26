//! The `mem-read` mod (firmware/mods/mem-read): built from the OEM firmware with the real
//! toolchain, run in the emulator, answering key 07F0 with what is really in each memory.

use std::sync::Mutex;

use jlufw::Firmware;
use jlufw_emu::watch::*;

static NOR: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn nor_read(c: &mut Core) -> Result<(), String> {
    let (buf, addr, len) = (c.r[1], c.r[2], c.r[3]);
    let d = NOR.lock().unwrap();
    let v: Vec<u8> = (0..len as usize).map(|i| *d.get(addr as usize + i).unwrap_or(&0xFF)).collect();
    drop(d);
    c.write(buf, &v)
}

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
    let m = jlufw_mods::Mod::load(&std::path::Path::new(MODS).join("mem-read")).unwrap();
    let work = std::env::temp_dir().join(format!("memread-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &[m], &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).ok().or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())?;
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext.clone(), true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_1044, reply);
    w.cpu.hooks.insert(0x0017_2586, nor_read);
    Some((w, ext))
}

/// A read of key 07F0: what the watch answered.
fn read(w: &mut Watch, region: u8, addr: u32, n: u16) -> Vec<u8> {
    let mut data = vec![region];
    data.extend(addr.to_be_bytes());
    data.extend(n.to_be_bytes());
    let len = data.len() as u16 + 3;
    let mut p = vec![0xAB, 1];
    p.extend(len.to_be_bytes());
    p.extend([0, 0, 0x07, 0xF0, 0x10]);
    p.extend(&data);
    w.cpu.write(PKT, &p).unwrap();
    w.put(GUI + 604, PKT); // where 0x604A178 leaves the frame
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    let s = w.cpu.host.log.iter().find_map(|l| l.strip_prefix("TX07f0:").map(str::to_string)).expect("an answer");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

#[test]
fn it_reads_every_memory_as_it_is() {
    let Some((mut w, ext)) = modded() else { return };
    eprintln!("mem-read built and running");
    // External flash: the UI pack's header at 0x594000.
    let r = read(&mut w, 0, 0x59_4000, 600);
    assert_eq!(&r[..8], [0, 0, 0x00, 0x59, 0x40, 0x00, 0x02, 0x58]);
    assert_eq!(&r[8..], &ext[0x59_4000..0x59_4000 + 600]);
    // Internal flash (region 1): norflash_origin_read -> _norflash_read(0, dst, addr, len).
    {
        let mut n = vec![0xFFu8; 0x20_0000];
        for (i, b) in n[0x1F_B000..0x1F_B400].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(0x5A);
        }
        *NOR.lock().unwrap() = n;
    }
    let r = read(&mut w, 1, 0x1F_B000, 600);
    assert_eq!(&r[..8], [0, 1, 0x00, 0x1F, 0xB0, 0x00, 0x02, 0x58]);
    assert_eq!(&r[8..], &NOR.lock().unwrap()[0x1F_B000..0x1F_B000 + 600]);
    assert_eq!(read(&mut w, 1, 0x1F_FFF0, 32)[0], 2);
    // RAM: the watch's configuration block, as the emulator holds it.
    let r = read(&mut w, 2, 0x15_8058, 64);
    assert_eq!(r[0], 0);
    assert_eq!(&r[8..], &w.cpu.bytes(0x15_8058, 64).unwrap()[..]);
    // Out of range and unknown region: refused, no bytes.
    assert_eq!(read(&mut w, 0, 0xFF_FFF0, 32)[0], 2);
    assert_eq!(read(&mut w, 2, 0x4000_0000, 4)[0], 2);
    assert_eq!(read(&mut w, 7, 0, 4), [1, 7, 0, 0, 0, 0, 0, 4]);
    assert_eq!(read(&mut w, 0, 0, 1001)[0], 2);
}
