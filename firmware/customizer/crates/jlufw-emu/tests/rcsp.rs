//! RCSP, JieLi's own protocol (GATT AE00: AE01 phone → watch, AE02 watch → phone), the way
//! firmware updates arrive. Executed against the firmware, with the phone written here.
//!
//! What the emulator stands in for, and why it is the real thing: the Bluetooth stack (bytes go
//! straight to `0x6080AB0`, as the AE01 write handler does), the tasks (the smartbox task loop
//! `0x604E5D0` is run until it waits; `sys_event_notify` is delivered to `system_event_handler`
//! like the app task; the update task `active_update_task` is called), and the chip: the
//! internal flash (the `.ufw`'s own `flash.bin`, raw for raw reads and decrypted at 0x6000000
//! below the VM, as the boot set-up `0x40045601` asks), its CRC unit and cipher engine.
//! Everything else is the firmware's code.

use jlufw::Firmware;
use jlufw_emu::watch::*;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const GUI: u32 = 0x15_BBF0;
const BUF: u32 = 0x4F_4000;
/// The internal flash: 2 MB (the image's header puts its last sector at 0x1FF000).
const NOR_LEN: usize = 0x20_0000;

/// The emulator's chip is global state: one test at a time.
static ONE: Mutex<()> = Mutex::new(());
static NOR: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// (physical address of the mapped area, chip key)
static MAP: OnceLock<(u32, u16)> = OnceLock::new();
static UFW: OnceLock<Vec<u8>> = OnceLock::new();
/// 1: the smartbox task is draining its queue; 2: it has, stop it at its next wait.
static DRAIN: AtomicU32 = AtomicU32::new(0);
static SN: AtomicU8 = AtomicU8::new(0);
/// Every packet, in order: "P …" from the phone, "W …" from the watch.
static TRANSCRIPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn hx(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

// ------------------------------------------------------------------ what the chip does

/// _norflash_read(device, buf, address, len): the flash as stored.
fn nor_read(c: &mut Core) -> Result<(), String> {
    let (buf, addr, len) = (c.r[1], c.r[2], c.r[3]);
    let d = NOR.lock().unwrap();
    let v: Vec<u8> = (0..len as usize).map(|i| *d.get(addr as usize + i).unwrap_or(&0xFF)).collect();
    drop(d);
    c.write(buf, &v)
}

/// What the chip shows at 0x6000000 after a change: decrypted below the VM, as stored above
/// (the window `0x40045601` opens from the VM address, `GUI+11120`, to the end).
fn remap(c: &mut Core, from: u32, len: u32) {
    let (base, key) = *MAP.get().unwrap();
    let plain = match c.w(GUI + 11120).unwrap_or(0) {
        0 => u32::MAX,
        v => v,
    };
    let d = NOR.lock().unwrap();
    let (a, b) = (from.max(base) & !31, (from + len).min(d.len() as u32));
    if a >= b {
        return;
    }
    let mut v = jlufw::cipher::enc_blocks(&d[a as usize..b as usize], key, (a - base) as usize);
    if plain < b {
        let p = plain.max(a);
        v[(p - a) as usize..].copy_from_slice(&d[p as usize..b as usize]);
    }
    let o = (a - base) as usize;
    c.flash[o..o + v.len()].copy_from_slice(&v);
}

/// _norflash_write(device, buf, address, len): programming only clears bits.
fn nor_write(c: &mut Core) -> Result<(), String> {
    let (buf, addr, len) = (c.r[1], c.r[2], c.r[3]);
    let b = c.bytes(buf, len as usize)?;
    {
        let mut d = NOR.lock().unwrap();
        for (i, x) in b.iter().enumerate() {
            d[addr as usize + i] &= x;
        }
    }
    c.host.log.push(format!("WR:{addr:x}:{len:x}"));
    remap(c, addr, len);
    Ok(())
}

/// Erase (device, command, address): 200 sector 4 KB, 201 block 64 KB, 204 page 256 B.
fn nor_erase(c: &mut Core) -> Result<(), String> {
    let (cmd, addr) = (c.r[1], c.r[2]);
    let n = match cmd {
        200 => 0x1000,
        201 => 0x1_0000,
        204 => 0x100,
        _ => return Err(format!("borrado {cmd} no previsto")),
    };
    let a = addr & !(n - 1);
    NOR.lock().unwrap()[a as usize..(a + n) as usize].fill(0xFF);
    c.host.log.push(format!("ER:{a:x}:{n:x}"));
    remap(c, a, n);
    c.r[0] = 0;
    Ok(())
}

// ------------------------------------------------------------------ the radio and the tasks

fn sent(c: &mut Core, buf: u32, n: u32) -> Result<(), String> {
    let b = c.bytes(buf, n as usize)?;
    TRANSCRIPT.lock().unwrap().push(format!("W {}", hx(&b)));
    c.host.log.push(format!("TX:{}", hx(&b)));
    c.r[0] = 0;
    Ok(())
}
/// The challenge answers: (0, data, len).
fn auth_sent(c: &mut Core) -> Result<(), String> {
    let (b, n) = (c.r[1], c.r[2]);
    sent(c, b, n)
}
/// The transport's send(priv, packet, len): an AE02 notification.
fn packet_sent(c: &mut Core) -> Result<(), String> {
    let (b, n) = (c.r[1], c.r[2]);
    sent(c, b, n)
}
/// sys_event_notify(event): kept, delivered after the packet like the app task would.
fn event(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[0], 16)?;
    c.host.log.push(format!("EV:{}", hx(&b)));
    Ok(())
}
fn zero(c: &mut Core) -> Result<(), String> {
    c.r[0] = 0;
    Ok(())
}

/// The smartbox task waits here between batches. Any other wait is the update task waiting
/// for the phone: be the phone, then let it go on.
fn pend(c: &mut Core) -> Result<(), String> {
    match DRAIN.load(Ordering::SeqCst) {
        1 => {
            DRAIN.store(2, Ordering::SeqCst);
            Ok(())
        }
        2 => {
            DRAIN.store(0, Ordering::SeqCst);
            Err("pend".into())
        }
        _ => phone(c),
    }
}

/// Run the smartbox task until it waits again: what it has queued goes out.
fn flush(c: &mut Core) {
    DRAIN.store(1, Ordering::SeqCst);
    let _ = c.call(0x0604_E5D0, &[]);
    DRAIN.store(0, Ordering::SeqCst);
}

/// Bytes written to AE01, through the firmware's receive path and its events.
fn deliver(c: &mut Core, d: &[u8], note: Option<String>) {
    TRANSCRIPT.lock().unwrap().push(note.unwrap_or_else(|| format!("P {}", hx(d))));
    let mut seen = c.host.log.len();
    c.write(BUF, d).unwrap();
    c.call(0x0608_0AB0, &[0, BUF, d.len() as u32]).unwrap();
    let _ = c.call(0x0604_E21A, &[]);
    loop {
        let ev: Vec<String> = c.host.log[seen..].iter().filter_map(|l| l.strip_prefix("EV:").map(str::to_string)).collect();
        seen = c.host.log.len();
        if ev.is_empty() {
            break;
        }
        for e in ev {
            c.write(BUF + 0x800, &unhex(&e)).unwrap();
            if let Err(f) = c.call(0x0604_2CA8, &[BUF + 0x800]) {
                c.host.log.push(format!("FAULT:{f:?}"));
            }
        }
    }
}

/// A command from the phone, wanting an answer.
fn command(op: u8, data: &[u8]) -> Vec<u8> {
    let sn = SN.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let mut p = vec![0xFE, 0xDC, 0xBA, 0xC0, op];
    p.extend(((data.len() + 1) as u16).to_be_bytes());
    p.push(sn);
    p.extend(data);
    p.push(0xEF);
    p
}
fn response(op: u8, sn: u8, data: &[u8]) -> Vec<u8> {
    let mut r = vec![0xFE, 0xDC, 0xBA, 0x00, op];
    r.extend(((data.len() + 2) as u16).to_be_bytes());
    r.extend([0, sn]);
    r.extend(data);
    r.push(0xEF);
    r
}

/// The phone, while the watch drives (E8, E5): what the original app's library answers.
fn phone(c: &mut Core) -> Result<(), String> {
    let from = c.host.log.len();
    flush(c);
    let asked: Vec<Vec<u8>> = c.host.log[from..].iter().filter_map(|l| l.strip_prefix("TX:")).map(unhex).collect();
    for p in asked {
        if p.len() < 9 || p[3] & 0x80 == 0 {
            continue; // not a command
        }
        let (op, sn, data) = (p[4], p[7], &p[8..p.len() - 1]);
        match op {
            0xE5 => {
                let off = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
                let len = u16::from_be_bytes([data[4], data[5]]) as usize;
                c.host.log.push(format!("E5:{off:x}:{len:x}"));
                let r = response(op, sn, &UFW.get().unwrap()[off..off + len]);
                deliver(c, &r, (len > 0).then(|| format!("P E5 {sn} {off} {len}")));
                if len == 0 {
                    // Everything asked for: the result.
                    deliver(c, &command(0xE6, &[]), None);
                }
            }
            0xE8 => {
                c.host.log.push(format!("E8:{}", hx(data)));
                deliver(c, &response(op, sn, &[]), None);
            }
            _ if p[3] & 0x40 != 0 => deliver(c, &response(op, sn, &[]), None),
            _ => {}
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the watch

struct Link {
    w: Watch,
    base: u32,
}

impl Link {
    fn new() -> Option<(Link, std::sync::MutexGuard<'static, ()>)> {
        let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let fw = Firmware::open(FW).ok()?;
        let tc = std::fs::read_dir(TC).ok()?.flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir())?;
        let app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
        let cfg = fw.config_items(fw.chipkey());
        let mut w = Watch::new(&app, cfg.clone(), &tc).unwrap();
        let (ext, _) = external_flash(&app, &cfg, &[], None);
        w.boot(ext, true).unwrap();
        w.tick(1500).unwrap();
        let _ = UFW.set(std::fs::read(FW).ok()?);
        TRANSCRIPT.lock().unwrap().clear();
        SN.store(0, Ordering::SeqCst);
        DRAIN.store(0, Ordering::SeqCst);

        let h = &mut w.cpu.hooks;
        h.insert(0x0613_083C, zero); // task_create: the tasks are driven from here
        h.insert(0x0612_648C, hooks::zalloc);
        h.insert(0x0600_423E, hooks::nop); // flash write protection: a chip register
        h.insert(0x0017_2586, nor_read);
        h.insert(0x0017_2514, nor_write);
        h.insert(0x0017_20EA, nor_erase);

        // The internal flash, and what the boot loader hands over (boot_info_init): the mapping
        // and the image header (bytes 8..12 its end, 13 its erase unit).
        let (base, key) = fw.detect_app_and_key()?;
        let mut nor = fw.flash_bytes()?;
        let hdr = jlufw::cipher::xor_key(&nor[..32], 0xFFFF);
        nor.resize(NOR_LEN, 0xFF); // past the image (VM, per-unit data): in no file; erased here
        *NOR.lock().unwrap() = nor;
        let _ = MAP.set((base as u32, key));
        let area = fw.app_area(key)?;
        assert_eq!(&area[0x120..w.cpu.flash.len()], &w.cpu.flash[0x120..]);
        w.cpu.flash = area;
        w.cpu.flash.resize(NOR_LEN - base, 0xFF);
        w.put(0x14_5010, base as u32);
        w.put(0x14_5014, 0x0600_0000);
        w.put(0x14_5018, u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]));
        let b0 = w.get(0x14_5000) & !0xFF | hdr[13] as u32;
        w.put(0x14_5000, b0);
        w.put(GUI + 11100, NOR_LEN as u32); // capacity, instead of asking the chip
        w.put(GUI + 0x2B64, 0x0016_4085); // a flash id, idem
        let k = w.get(GUI + 3088) & 0xFFFF_0000 | key as u32; // the chip key, from the efuse
        w.put(GUI + 3088, k);
        w.cpu.call(0x0612_7D94, &[]).unwrap(); // sdfile_init: the layout, by the firmware
        remap(&mut w.cpu, base as u32, NOR_LEN as u32);

        w.cpu.call(0x0610_FF50, &[]).unwrap(); // the update module
        w.cpu.call(0x0604_28B6, &[]).unwrap(); // RCSP (bt_direct_init)
        w.cpu.call(0x0608_0B86, &[0]).unwrap(); // over BLE
        let h = &mut w.cpu.hooks;
        h.insert(0x0607_FAAE, packet_sent);
        h.insert(0x0607_FA96, hooks::one); // the link can take a packet
        h.insert(0x0017_94DE, pend);
        h.insert(0x0613_0460, event);
        let auth = w.get(GUI + 3220);
        w.cpu.hooks.insert(auth, auth_sent);
        w.put(GUI + 4768, 3); // BLE connected
        Some((Link { w, base: base as u32 }, guard))
    }

    /// Bytes to AE01; what the watch notified back.
    fn write(&mut self, d: &[u8]) -> Vec<Vec<u8>> {
        self.w.cpu.host.log.clear();
        deliver(&mut self.w.cpu, d, None);
        flush(&mut self.w.cpu);
        self.w.cpu.host.log.iter().filter_map(|l| l.strip_prefix("TX:")).map(unhex).collect()
    }
    fn cmd(&mut self, op: u8, data: &[u8]) -> Vec<Vec<u8>> {
        self.write(&command(op, data))
    }
    /// E1 as the watch computes it (`0x6080980`): the reference for the phone's answer.
    fn e1(&mut self, challenge: &[u8]) -> Vec<u8> {
        self.w.cpu.write(BUF + 0x900, challenge).unwrap();
        self.w.cpu.call(0x0608_0980, &[BUF + 0x900, BUF + 0x940]).unwrap();
        self.w.cpu.bytes(BUF + 0x940, 16).unwrap()
    }
    /// Both ways, in the order of the original app (RcspAuth): our challenge first.
    fn auth(&mut self) {
        let mine: Vec<u8> = (1..=16).collect();
        let mut q = vec![0u8];
        q.extend(&mine);
        let r = self.write(&q);
        let mut want = vec![1u8];
        want.extend(self.e1(&mine));
        assert_eq!(r, [want], "the watch answers our challenge with E1");
        let r = self.write(b"\x02pass");
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].len(), r[0][0]), (17, 0), "then challenges us");
        let mut a = vec![1u8];
        a.extend(self.e1(&r[0][1..]));
        assert_eq!(self.write(&a), [b"\x02pass".to_vec()]);
    }
    fn authed(&self) -> bool {
        self.w.get(GUI + 3224) & 0xFF == 1
    }
}

/// Response payload: (status, sn, data).
fn answer(p: &[u8]) -> (u8, u8, Vec<u8>) {
    assert_eq!((&p[..3], p[3] & 0x80, p[p.len() - 1]), (&[0xFE, 0xDC, 0xBA][..], 0, 0xEF), "{}", hx(p));
    (p[7], p[8], p[9..p.len() - 1].to_vec())
}

#[test]
fn commands_wait_for_the_challenge() {
    let Some((mut l, _g)) = Link::new() else { return };
    assert!(l.cmd(0x03, &[0xFF; 4]).is_empty(), "not a word before it");
    assert!(!l.authed());
    l.auth();
    assert!(l.authed());
    assert_eq!(l.cmd(0x03, &[0xFF; 4]).len(), 1);
}

#[test]
fn the_challenge_is_e1_with_fixed_values() {
    let Some((mut l, _g)) = Link::new() else { return };
    // function_E1(address SYS+150, rand, key SYS+436, out): both fixed.
    assert_eq!(hx(&l.w.cpu.bytes(0x15_18B0 + 150, 6).unwrap()), "112233332211");
    assert_eq!(hx(&l.w.cpu.bytes(0x15_18B0 + 436, 16).unwrap()), "06775f87918dd423005df1d8cf0c142b");
    // The vectors JlAuthTest checks the app's E1 against.
    for (r, o) in [
        ("000102030405060708090a0b0c0d0e0f", "e5807e887bde07630b4d0e715b3e8991"),
        ("11111111111111111111111111111111", "2253b8a2d229a5434340aa0e2efa5eff"),
        ("fffdfbf9f7f5f3f1efedebe9e7e5e3e1", "b60dac91342efbc8885c93efeef421ed"),
    ] {
        assert_eq!(hx(&l.e1(&unhex(r))), o);
    }
}

#[test]
fn the_watch_describes_itself() {
    let Some((mut l, _g)) = Link::new() else { return };
    l.auth();
    let (status, _, d) = answer(&l.cmd(0x03, &[0xFF; 4])[0]);
    assert_eq!(status, 0);
    let mut tlv = std::collections::HashMap::new();
    let mut i = 0;
    while i + 1 < d.len() {
        let n = d[i] as usize;
        tlv.insert(d[i + 1], d[i + 2..i + 1 + n].to_vec());
        i += 1 + n;
    }
    assert_eq!(tlv[&5], [0, 6], "firmware version 0.0.0.6");
    assert_eq!(tlv[&6], [9], "SDK type");
    assert_eq!(tlv[&8], [0, 1, 1], "one copy, needs the loader, single-backup way 1");
    assert_eq!(tlv[&9], [0, 0, 0], "no update pending");
    assert_eq!(tlv[&10], [0, 2, 0, 0x81], "vid 2, pid 0x81");
    assert_eq!(tlv[&13], [1, 0x10, 2, 0x1C], "receive 272, send 540");
}

#[test]
fn the_loader_goes_in_before_the_firmware() {
    let Some((mut l, _g)) = Link::new() else { return };
    l.auth();
    l.cmd(0x03, &[0xFF; 4]);

    let (_, _, d) = answer(&l.cmd(0xE1, &[])[0]);
    assert_eq!(d, [0; 6], "no file marker: offset 0, length 0");
    // So the app sends its link (0 = BLE) instead; the firmware takes it as the update type.
    let r = l.cmd(0xE2, &[0]);
    assert_eq!(answer(&r[0]).2, [0], "may update: battery ≥ 20 %");
    assert_eq!(&r[1][3..5], [0x80, 0xD1], "and tells its receive size");

    // The update task: it asks for the .ufw piece by piece and writes the loader.
    let u = l.w.get(GUI + 3468);
    l.w.cpu.budget = 2_000_000_000;
    let idle = |_: &mut Core| -> Result<(), String> { Err("idle".into()) }; // os_time_dly at its end
    let dly = l.w.cpu.hooks.insert(0x0017_94C6, idle).unwrap();
    l.w.cpu.host.log.clear();
    let _ = l.w.cpu.call(0x0610_FE28, &[u]);
    l.w.cpu.hooks.insert(0x0017_94C6, dly);
    let log = l.w.cpu.host.log.clone();
    let asked: Vec<&String> = log.iter().filter(|x| x.starts_with("E5:")).collect();
    assert!(log.iter().any(|x| x == "E8:0000e8c3"), "announces 0xE8C3 bytes");
    assert_eq!(asked.last().map(|s| s.as_str()), Some("E5:0:0"), "and ends with (0, 0)");
    assert!(asked.len() > 100);
    assert!(log.iter().any(|x| x.contains("update_flag:1")), "{log:?}");
    assert!(!log.iter().any(|x| x.contains("update_exit_common_handle")), "no error exit");

    // What is in the flash now: the loader, whose CRC the firmware checked against the file.
    let nor = NOR.lock().unwrap().clone();
    let (want, len) = ((l.w.get(0x16_77A4) >> 16) as u16, l.w.get(0x16_77AC) as usize);
    assert_eq!(len, 0xE8C3);
    assert_eq!(jlufw::crc::crc16(&nor[0x1E_D020..0x1E_D020 + len], 0), want);
    // And the 80-byte record the loader will look for: type 5A06, marker 5441.
    let rec = &nor[0x1F_BF00..0x1F_BF50];
    assert_eq!(&rec[2..4], [0x06, 0x5A]);
    assert_eq!(&rec[6..8], [0x41, 0x54]);
    let _ = l.base;

    // The answer to E6 (asked after the last piece): 0x80, go on in the loader.
    l.w.cpu.host.log.clear();
    flush(&mut l.w.cpu);
    let e6: Vec<Vec<u8>> = log.iter().chain(&l.w.cpu.host.log).filter_map(|x| x.strip_prefix("TX:")).map(unhex).filter(|p| p[4] == 0xE6).collect();
    assert_eq!(e6.len(), 1);
    assert_eq!(answer(&e6[0]).2, [0x80]);

    // 0B: by BLE, found again by its advertisement; then it lets go.
    let r = l.cmd(0x0B, &[0, 1]);
    assert_eq!(answer(&r[0]).2, [1]);
    assert!(l.w.cpu.host.log.iter().any(|x| x == "MSG_JL_DEV_DISCONNECT"));

    if let Ok(path) = std::env::var("RCSP_TRANSCRIPT") {
        let mut t = TRANSCRIPT.lock().unwrap().clone();
        t.insert(0, format!("SIZE {}", UFW.get().unwrap().len()));
        std::fs::write(path, t.join("\n") + "\n").unwrap();
    }
}
