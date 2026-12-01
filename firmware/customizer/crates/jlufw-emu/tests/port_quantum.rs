//! Porting to another model, tested: the `mem-read` mod built for the Kronos Quantum with the target
//! that `firmware/tools/port/port.py` proposed from the Thunder's (`mods/targets/quantum_v006.txt`), run
//! on the Quantum's own firmware, answers key 07F0 with what is really in its memory.
//!
//! The emulator only knows how to boot the Thunder, so both firmwares run here without start-up
//! (`Watch::bare`): memory as the start-up copy loops leave it, and the received frame handed to the
//! firmware's own frame handler. The same test on the Thunder calibrates the method.
//!
//! Needs the OEM files, which the repository does not carry (Bring Your Own Firmware): the Thunder's
//! next to the sources and the Quantum's in `firmware/siblings/`. Skipped without them.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
const PKT: u32 = 0x4F_4000;
const RESP: u32 = 0x4F_6000;

/// What differs between the two firmwares for this test.
struct Model {
    ufw: &'static str,
    target: &'static str,
    /// The start-up copy loops: (RAM, flash source, length) of .data and of RAM code.
    copies: [(u32, u32, u32); 2],
    /// Handler of a received SMA frame; it reads the frame and calls the 07xx read slot.
    rx_dispatch: u32,
    /// Sends a reply frame (length, key in r1, data in r3).
    send_reply: u32,
    /// Where the frame handler finds the received frame (fw_rx_frame).
    rx_frame: u32,
    /// The reply being built: {buffer, capacity, bit position u64}. The start-up allocates the buffer;
    /// without start-up the test gives it one. The handler clears it before every frame [L].
    resp: u32,
    /// Non-zero once the phone link is up: 07xx requests are only served then [L] (Thunder 0x6049D36).
    link: u32,
    /// A RAM block to read back (the global configuration).
    config: u32,
}

const THUNDER: Model = Model {
    ufw: "1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw",
    target: "thunder_v006",
    copies: [(0x14_8040, 0x0616_E63C, 0xFDF4), (0x17_10E0, 0x0617_E430, 0xB824)],
    rx_dispatch: 0x0604_78D4,
    send_reply: 0x0600_1044,
    rx_frame: 0x15_BE4C,
    resp: 0x15_BBF0 + 5224,
    link: 0x15_BBF0 + 596,
    config: 0x15_8058,
};

/// The Quantum's addresses: copy loops read by port.py; send_reply proposed by port.py (function
/// matched); rx_dispatch found by hand, the same instructions as the Thunder's with another frame size
/// and GUI offsets [L]; rx_frame from the target.
const QUANTUM: Model = Model {
    ufw: "siblings/1720227971454_AM18_KRONOS_2_V006_ota_release_2405241506.ufw",
    target: "quantum_v006",
    copies: [(0x14_8040, 0x0618_DB14, 0xF314), (0x16_EEE0, 0x0619_CE28, 0xB82C)],
    rx_dispatch: 0x0603_C904,
    send_reply: 0x0600_064E,
    rx_frame: 0x15_AE48,
    // GUI is 0x15AC30 in the Quantum; the handler's `r0 = r11 + 4308` is the Thunder's `r11 + 5224`.
    resp: 0x15_AC30 + 4308,
    // Read at the same place of the handler: `r1 = [r11+528]` (the Thunder's `[r11+596]`) [L].
    link: 0x15_AC30 + 528,
    config: 0, // not located: the RAM check uses .data instead
};

fn reply(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

/// The model's firmware with mem-read built in by the target, ready to take frames.
fn modded(m: &Model, edit: impl Fn(&mut jlufw_mods::Target)) -> Option<Watch> {
    let fw = Firmware::open(format!("{ROOT}/{}", m.ufw)).ok()?;
    let tc = jlufw_mods::find_toolchain(&std::path::Path::new(ROOT).join("sdk-build/toolchain"))?;
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
    let mods = std::path::Path::new(ROOT).join("mods");
    let mut target = jlufw_mods::Target::load(&mods.join(format!("targets/{}.txt", m.target))).unwrap();
    edit(&mut target);
    let mut md = jlufw_mods::Mod::load(&mods.join("mem-read")).unwrap();
    md.target = target.name.clone(); // the mod uses only fogg.h; the addresses come from the target
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("port-{}-{}-{n}", m.target, std::process::id()));
    let rep = jlufw_mods::build(&mut app, &target, &[md], &["EN".into(), "ES".into()], &tc, &work).unwrap();
    eprintln!("{}: mem-read placed at {:x?}, hooks {:x?}", m.target, rep.placed, rep.hooks);
    let mut w = Watch::bare(&app, &m.copies, &tc.join("pi32v2/bin")).or_else(|_| Watch::bare(&app, &m.copies, &tc)).unwrap();
    w.cpu.hooks.insert(m.send_reply, reply);
    // Without start-up the flash device is not open: the external flash is served at the very address
    // the mod calls, the target's fw_ext_flash_read (buf, address, len).
    w.cpu.hooks.insert(target.symbols["fw_ext_flash_read"], hooks::flash_read);
    let mut ext = vec![0xFFu8; 1 << 24];
    for (i, b) in ext[0x59_4000..0x59_5000].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(29).wrapping_add(7);
    }
    w.cpu.host.ext = ext;
    w.put(m.resp, RESP);
    w.put(m.resp + 4, 4096);
    w.put(m.link, 1);
    Some(w)
}

/// A read request (op 0x10) of key `07xx` through the firmware's own frame handler: the bytes of the
/// answer sent with that key, if any.
fn request(w: &mut Watch, m: &Model, key: u8, data: &[u8]) -> Option<Vec<u8>> {
    let len = data.len() as u16 + 3;
    let mut p = vec![0xAB, 1];
    p.extend(len.to_be_bytes());
    p.extend([0, 0, 0x07, key, 0x10]);
    p.extend(data);
    w.cpu.write(PKT, &p).unwrap();
    w.put(m.rx_frame, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(m.rx_dispatch, &[PKT, p.len() as u32]).unwrap();
    let tag = format!("TX07{key:02x}:");
    let s = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(tag.as_str()).map(str::to_string))?;
    Some((0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect())
}

/// One 07F0 read: the answer's bytes (empty if the watch answered nothing with data).
fn read(w: &mut Watch, m: &Model, region: u8, addr: u32, n: u16) -> Vec<u8> {
    let mut data = vec![region];
    data.extend(addr.to_be_bytes());
    data.extend(n.to_be_bytes());
    request(w, m, 0xF0, &data).unwrap_or_default()
}

fn check(m: &Model) {
    let Some(mut w) = modded(m, |_| {}) else {
        eprintln!("SKIPPED: {} or the toolchain is not here", m.ufw);
        return;
    };
    // External flash through the firmware's driver.
    let r = read(&mut w, m, 0, 0x59_4000, 600);
    assert_eq!(&r[..8], [0, 0, 0x00, 0x59, 0x40, 0x00, 0x02, 0x58], "{}", m.target);
    assert_eq!(&r[8..], &w.cpu.host.ext[0x59_4000..0x59_4000 + 600], "{}", m.target);
    // RAM: .data as the start-up left it.
    let ram = if m.config != 0 { m.config } else { m.copies[0].0 + 0x100 };
    let r = read(&mut w, m, 2, ram, 64);
    assert_eq!(r[0], 0, "{}", m.target);
    assert_eq!(&r[8..], &w.cpu.bytes(ram, 64).unwrap()[..], "{}", m.target);
    // Refusals.
    assert_eq!(read(&mut w, m, 0, 0xFF_FFF0, 32)[0], 2);
    assert_eq!(read(&mut w, m, 7, 0, 4), [1, 7, 0, 0, 0, 0, 0, 4]);
    // Other keys still reach the firmware's own handler (orig_on_io_read): 0706, its crash dump,
    // answers with its own key.
    assert!(request(&mut w, m, 0x06, &[]).is_some(), "{}: 0706 must still be answered", m.target);
    eprintln!("{}: mem-read answers 07F0 through the firmware's own frame handler", m.target);
}

#[test]
fn thunder_without_startup() {
    check(&THUNDER);
}

#[test]
fn quantum_with_the_ported_target() {
    check(&QUANTUM);
}

/// The test catches a wrong target: mem-read hooked on the neighbouring slot (the 07xx write handler)
/// never sees the read request, and the firmware's own handler answers 07F0 without data.
#[test]
fn a_wrong_slot_is_caught() {
    for m in [&THUNDER, &QUANTUM] {
        let Some(mut w) = modded(m, |t| {
            let (off, _) = t.slots["io_write"];
            t.slots.insert("io_read".into(), (off, t.slots["io_write"].1));
        }) else {
            eprintln!("SKIPPED: {}", m.ufw);
            continue;
        };
        let r = read(&mut w, m, 0, 0x59_4000, 600);
        assert!(r.len() < 8 || r[8..] != w.cpu.host.ext[0x59_4000..0x59_4000 + 600], "{}", m.target);
    }
}
