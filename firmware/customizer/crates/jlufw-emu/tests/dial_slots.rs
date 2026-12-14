//! The `dial-slots` mod: several of the user's dials in place of the factory ones (mods/dial-slots).
//! A store of .bin dials in the factory dials' flash, the picker listing them, a pick or the home
//! screen's next / previous copying one into the custom slot, a dial sent the stock way stored as one
//! more, and a watch with no store left as it was.
use jlufw::Firmware;
use jlufw_emu::watch::{external_flash, Watch};

const FW: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw");
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const MODS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods");

const GUI: u32 = 0x15_BBF0;
const CFG: u32 = 0x15_8058;
const SYS: u32 = 0x15_18B0;
const EXT_DIAL: usize = 0x4A_4000;
const TABLE: usize = 0xFE_7000;
const R1: usize = 0x9F_5000;
/// .data slots, app.bin offset - 0x264DC (docs/01).
const PICKER_OPEN: u32 = 0x17_8614 - 0x2_64DC;
const PICKER_CLICK: u32 = 0x17_7FE8 - 0x2_64DC;
const HOME_EVENT: u32 = 0x17_85E8 - 0x2_64DC;
const PICKER_WIN: u32 = 0x15_2120;
/// The home screen (the watch face); its events slot is HOME_EVENT.
const HOME_WIN: u32 = 0x15_20EC;
/// QUIET_MS of dial-ext and dial-slots.
const QUIET: u64 = 90_000;

/// A dial as the store makes them: a 280 x 280 preview (type 1) and a 466 x 466 background (type 2),
/// both raw RGB565 in one colour each.
fn dial(preview: u16, bg: u16) -> Vec<u8> {
    let frames = [(280u16, 280u16, 0x01u8, preview), (466, 466, 0x02, bg)];
    let table = 4 + frames.len() * 20;
    let data = table + frames.len() * 4;
    let mut d = vec![0u8; data];
    d[0..2].copy_from_slice(&(frames.len() as u16).to_le_bytes());
    d[2] = frames.len() as u8;
    let mut off = data;
    for (i, &(w, h, kind, _)) in frames.iter().enumerate() {
        let e = &mut d[4 + i * 20..24 + i * 20];
        e[0..4].copy_from_slice(&(off as u32).to_le_bytes());
        e[4..6].copy_from_slice(&(i as u16).to_le_bytes());
        e[6..8].copy_from_slice(&w.to_le_bytes());
        e[8..10].copy_from_slice(&h.to_le_bytes());
        e[14] = 1;
        e[15] = kind;
        e[16] = 9;
        let size = w as usize * h as usize * 2;
        d[table + i * 4..table + i * 4 + 4].copy_from_slice(&(size as u32).to_le_bytes());
        off += size;
    }
    for &(w, h, _, c) in &frames {
        for _ in 0..w as usize * h as usize {
            d.extend_from_slice(&c.to_be_bytes()); // raw RGB565 pixels are big-endian
        }
    }
    d
}

fn crc32(mut c: u32, p: &[u8]) -> u32 {
    c = !c;
    for &b in p {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}

fn fingerprint(d: &[u8]) -> u32 {
    crc32(0, &d[..d.len().min(4096)]) ^ d.len() as u32
}

/// The store's table: flags, the active entry, and (address, dial) per entry.
fn table(flags: u8, active: u8, dials: &[(usize, &[u8])]) -> Vec<u8> {
    let mut t = vec![0u8; 12 + 16 * 32 + 4]; // + ignore_fp
    t[0..4].copy_from_slice(b"DSL1");
    t[4] = dials.len() as u8;
    t[5] = active;
    t[6] = flags;
    for (i, (a, d)) in dials.iter().enumerate() {
        let e = &mut t[12 + i * 32..12 + i * 32 + 32];
        e[0..4].copy_from_slice(&(*a as u32).to_le_bytes());
        e[4..8].copy_from_slice(&(d.len() as u32).to_le_bytes());
        e[8..12].copy_from_slice(&fingerprint(d).to_le_bytes());
    }
    t
}

struct Store {
    count: u8,
    active: u8,
    entries: Vec<(usize, usize)>,
}

fn read_table(w: &Watch) -> Store {
    let t = &w.cpu.host.ext[TABLE..TABLE + 12 + 16 * 32];
    assert_eq!(&t[0..4], b"DSL1");
    let count = t[4];
    let entries = (0..count as usize)
        .map(|i| {
            let e = &t[12 + i * 32..];
            (u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize, u32::from_le_bytes(e[4..8].try_into().unwrap()) as usize)
        })
        .collect();
    Store { count, active: t[5], entries }
}

/// A watch built with dial-ext and dial-slots, booted with `setup` applied to its external flash, the
/// custom dial current. None when the local files are missing.
fn watch(setup: impl FnOnce(&mut Vec<u8>)) -> Option<Watch> {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return None;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return None;
    };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let mods: Vec<_> = ["dial-ext", "dial-slots"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("dial-slots-{}-{:?}", std::process::id(), std::thread::current().id()));
    jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    let (mut ext, _) = external_flash(&app, &cfg, &[], None);
    setup(&mut ext);
    w.boot(ext, true).unwrap();
    w.tick(QUIET + 1000).unwrap(); // past the mods' quiet time after boot
    if !w.screen_on() {
        w.wake().unwrap();
        w.tick(300).unwrap();
    }
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.use_custom_dial().unwrap();
    Some(w)
}

/// The slot shows `d`: `d` itself (sent the stock way), or the header of the stored copy of `d`, each
/// element's offset moved by (stored address - slot) so the firmware reads the images where `d` is
/// stored (what dial-slots writes when it switches).
fn slot_holds(w: &Watch, d: &[u8]) -> bool {
    let ext = &w.cpu.host.ext;
    if &ext[EXT_DIAL..EXT_DIAL + d.len()] == d {
        return true;
    }
    let n = d[2] as usize;
    let head = 4 + n * 20 + u16::from_le_bytes([d[0], d[1]]) as usize * 4;
    read_table(w).entries.iter().any(|&(at, size)| {
        if size != d.len() || &ext[at..at + size] != d {
            return false;
        }
        let mut h = d[..head].to_vec();
        let delta = (at as u32).wrapping_sub(EXT_DIAL as u32);
        for i in 0..n {
            let o = 4 + 20 * i;
            let off = u32::from_le_bytes(h[o..o + 4].try_into().unwrap());
            h[o..o + 4].copy_from_slice(&off.wrapping_add(delta).to_le_bytes());
        }
        ext[EXT_DIAL..EXT_DIAL + head] == h[..]
    })
}

fn call_slot(w: &mut Watch, slot: u32, args: &[u32]) -> u32 {
    let f = w.get(slot);
    w.cpu.call(f, args).unwrap()
}

/// How many pixels of the frame have RGB close to the RGB565 colour c.
fn count(frame: &[u8], c: u16) -> usize {
    let (r, g, b) = (((c >> 11) & 31) as i32 * 255 / 31, ((c >> 5) & 63) as i32 * 255 / 63, (c & 31) as i32 * 255 / 31);
    frame
        .chunks(4)
        .filter(|p| (p[0] as i32 - r).abs() < 12 && (p[1] as i32 - g).abs() < 12 && (p[2] as i32 - b).abs() < 12)
        .count()
}

const RED: u16 = 0xF800;
const GREEN: u16 = 0x07E0;
const BLUE: u16 = 0x001F;
const YELLOW: u16 = 0xFFE0;

#[test]
fn stored_dials_are_listed_picked_and_cycled() {
    let a = dial(RED, 0x1000);
    let b = dial(GREEN, 0x2000);
    let b_at = R1 + 0x9_1000;
    let Some(mut w) = watch(|ext| {
        ext[R1..R1 + a.len()].copy_from_slice(&a);
        ext[b_at..b_at + b.len()].copy_from_slice(&b);
        ext[EXT_DIAL..EXT_DIAL + a.len()].copy_from_slice(&a);
        let t = table(1, 0, &[(R1, &a), (b_at, &b)]);
        ext[TABLE..TABLE + t.len()].copy_from_slice(&t);
    }) else {
        return;
    };

    // The picker lists the two stored dials, focused on the active one, each with its own preview.
    call_slot(&mut w, PICKER_OPEN, &[]);
    assert_eq!((w.cpu.b(GUI + 162).unwrap(), w.cpu.b(GUI + 163).unwrap()), (2, 0), "picker count and focus");
    w.take_frames();
    w.load_window(PICKER_WIN).unwrap();
    w.tick(600).unwrap();
    let f = w.take_frames().pop().expect("picker drawn");
    assert!(count(&f, RED) > 20_000, "dial A's preview in the picker ({} px)", count(&f, RED));

    // Picking item 1 shows dial B: only its header goes into the slot (one sector written, the rest
    // of the slot untouched), pointing at B's images where B is stored. The firmware's index stays at
    // the custom dial.
    let before = w.cpu.host.ext[EXT_DIAL..EXT_DIAL + 0xF_0000].to_vec();
    call_slot(&mut w, PICKER_CLICK, &[SYS + 8460, 1]);
    assert!(slot_holds(&w, &b), "dial B's header in the slot");
    assert_eq!(&w.cpu.host.ext[EXT_DIAL + 0x1000..EXT_DIAL + 0xF_0000], &before[0x1000..], "only the first sector written");
    to_home(&mut w);
    w.take_frames();
    w.redraw().unwrap();
    let f = w.take_frames().pop().expect("dial drawn");
    assert!(count(&f, 0x2000) > 100_000, "dial B's background, read where B is stored ({} px)", count(&f, 0x2000));
    assert_eq!(read_table(&w).active, 1);
    assert_eq!((w.get(CFG + 1336), w.get(CFG + 1332)), (7, 8));

    // The home screen's "next dial" event goes round to A.
    w.put(SYS + 72, 2);
    call_slot(&mut w, HOME_EVENT, &[26, 0]);
    assert!(slot_holds(&w, &a), "next dial: A again");
    assert_eq!(read_table(&w).active, 0);
    // ...and "previous" to B.
    call_slot(&mut w, HOME_EVENT, &[27, 0]);
    assert!(slot_holds(&w, &b), "previous dial: B");

    // Something sets the firmware's index to 0..6 (the phone's "choose dial"): stored dial 0 is shown
    // at the next draw and the index goes back to 7.
    w.put(CFG + 1336, 0);
    // back on the watch face (the back key, as a user would)
    for _ in 0..3 {
        if w.window() == HOME_WIN {
            break;
        }
        w.key(21, 1).unwrap();
        w.tick(600).unwrap();
    }
    assert_eq!(w.window(), HOME_WIN, "on the watch face");
    w.take_frames();
    w.redraw().unwrap();
    assert!(slot_holds(&w, &a), "index 0 shows stored dial 0");
    assert_eq!(w.get(CFG + 1336), 7);
    let f = w.take_frames().pop().expect("dial drawn");
    assert!(count(&f, 0x1000) > 100_000, "dial A's background on screen");
}

#[test]
fn a_dial_sent_the_stock_way_becomes_one_more() {
    let a = dial(RED, 0x1000);
    let c = dial(BLUE, 0x3000);
    let Some(mut w) = watch(|ext| {
        ext[R1..R1 + a.len()].copy_from_slice(&a);
        let t = table(1, 0, &[(R1, &a)]);
        ext[TABLE..TABLE + t.len()].copy_from_slice(&t);
        // The phone sent C with key 0701: it is in the slot, not in the store.
        ext[EXT_DIAL..EXT_DIAL + c.len()].copy_from_slice(&c);
    }) else {
        return;
    };
    call_slot(&mut w, PICKER_OPEN, &[]);
    let s = read_table(&w);
    assert_eq!((s.count, s.active), (2, 1), "C stored and active");
    let (at, size) = s.entries[1];
    assert_eq!(size, c.len());
    assert_eq!(at, (R1 + a.len() + 0xFFF) & !0xFFF, "placed right after A");
    assert_eq!(&w.cpu.host.ext[at..at + size], &c[..], "C's copy in the store");
    assert_eq!(w.cpu.b(GUI + 162).unwrap(), 2);
    // Opening again does not store it twice.
    call_slot(&mut w, PICKER_OPEN, &[]);
    assert_eq!(read_table(&w).count, 2);
}

#[test]
fn the_store_stays_in_its_regions() {
    // R1 only (no CJK region: the font still has it): a third full dial does not fit after two in
    // R1's 2.9 MB when they leave too little room, and is then not stored.
    let a = dial(RED, 0x1000);
    let big = 0x2C_6000 - 0x9_1000 * 2; // what R1 has left after A at R1 and B at R1 + 2 x 0x91000
    let b_at = R1 + 0x9_1000 * 2;
    let filler: Vec<u8> = {
        // B: a valid dial whose size is all of R1's rest but 2 KB, so C cannot fit
        let mut d = dial(GREEN, 0x2000);
        let extra = big - 0x800 - d.len();
        let n = d[2] as usize;
        let sizes = 4 + n * 20;
        let last = sizes + 4;
        let s = u32::from_le_bytes(d[last..last + 4].try_into().unwrap()) as usize + extra;
        d[last..last + 4].copy_from_slice(&(s as u32).to_le_bytes());
        d.resize(d.len() + extra, 0);
        d
    };
    let c = dial(YELLOW, 0x3000);
    let Some(mut w) = watch(|ext| {
        ext[R1..R1 + a.len()].copy_from_slice(&a);
        ext[b_at..b_at + filler.len()].copy_from_slice(&filler);
        let t = table(1, 0, &[(R1, &a), (b_at, &filler)]);
        ext[TABLE..TABLE + t.len()].copy_from_slice(&t);
        ext[EXT_DIAL..EXT_DIAL + c.len()].copy_from_slice(&c);
    }) else {
        return;
    };
    let before = w.cpu.host.ext.clone();
    call_slot(&mut w, PICKER_OPEN, &[]);
    let s = read_table(&w);
    // C fits in the gap between A and B (0x91000 - A's size is too small) - or nowhere.
    if s.count == 3 {
        let (at, size) = s.entries[2];
        assert!(at >= R1 && at + size <= 0xCB_B000, "inside R1: {at:#x}");
    } else {
        assert_eq!(s.count, 2, "C not stored: no room");
        // Nothing outside the slot and the table was written.
        for (i, (x, y)) in before.iter().zip(&w.cpu.host.ext).enumerate() {
            if x != y && !(TABLE..TABLE + 4096).contains(&i) {
                panic!("flash changed at {i:#x}");
            }
        }
    }
    // The CJK region was not touched in any case.
    assert_eq!(&before[0x1A_D000..0x46_4000], &w.cpu.host.ext[0x1A_D000..0x46_4000]);
}

#[test]
fn without_a_store_the_picker_is_the_firmware_one() {
    let Some(mut w) = watch(|_| {}) else { return };
    let n = w.get(CFG + 1332);
    call_slot(&mut w, PICKER_OPEN, &[]);
    assert_eq!(w.cpu.b(GUI + 162).unwrap() as u32, n & 0xFF, "the firmware's own count");
    // The home screen's next dial is the firmware's: index 7 goes to 8 mod the count.
    w.put(SYS + 72, 2);
    call_slot(&mut w, HOME_EVENT, &[26, 0]);
    assert_eq!(w.get(CFG + 1336), 8 % n, "factory cycling untouched");
}

/// At boot, with the store on and the firmware's index still at a factory dial (as right after the
/// store is turned on): during the first 60 s the mod only puts the index back to 7 and copies
/// nothing; the slot and the store are not written. Built with every mod of the Fogg firmware.
#[test]
fn at_boot_nothing_is_copied() {
    let a = dial(RED, 0x1000);
    let b = dial(GREEN, 0x2000);
    let b_at = R1 + 0x9_1000;
    let Ok(fw) = Firmware::open(FW) else { return };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else { return };
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(&std::path::Path::new(MODS).join("targets/thunder_v006.txt")).unwrap();
    let ms: Vec<_> = ["mem-read", "static-image", "app-host", "menu", "cards", "dial-ext", "dial-slots"]
        .iter()
        .map(|m| jlufw_mods::Mod::load(&std::path::Path::new(MODS).join(m)).unwrap())
        .collect();
    let work = std::env::temp_dir().join(format!("dial-slots-boot-{}", std::process::id()));
    jlufw_mods::build(&mut app, &target, &ms, &["EN".into(), "ES".into()], &tc, &work).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).or_else(|_| Watch::new(&app, cfg.clone(), &tc)).unwrap();
    let (mut ext, _) = external_flash(&app, &cfg, &[], None);
    ext[R1..R1 + a.len()].copy_from_slice(&a);
    ext[b_at..b_at + b.len()].copy_from_slice(&b);
    ext[EXT_DIAL..EXT_DIAL + b.len()].copy_from_slice(&b);
    let t = table(1, 1, &[(R1, &a), (b_at, &b)]);
    ext[TABLE..TABLE + t.len()].copy_from_slice(&t);
    let before = ext.clone();
    w.boot(ext, true).unwrap();
    // The firmware's default is a factory dial; the mod's draw hook already put it back at boot.
    w.tick(60_000).unwrap();
    if !w.screen_on() {
        w.wake().unwrap();
        w.tick(300).unwrap();
    }
    w.redraw().unwrap();
    assert_eq!(w.get(CFG + 1336), 7, "index back at the custom dial");
    assert!(slot_holds(&w, &b), "the slot is untouched");
    assert_eq!(&w.cpu.host.ext[TABLE..TABLE + 4096], &before[TABLE..TABLE + 4096], "the table is untouched");
    assert_eq!(&w.cpu.host.ext[R1..0xCB_B000], &before[R1..0xCB_B000], "the store is untouched");
}

// --- the phone's side: key 07F7 ------------------------------------------------------------------------

const KEY: u16 = 0x07F7;
const PKT: u32 = 0x4F_4000;
const FONT: usize = 0x12_D000;
const CONFIRM: u8 = 0xA5;
const PICK: u32 = 100;

std::thread_local!(static IN_BLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

fn capture_tx(c: &mut jlufw_emu::watch::Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

/// No flash read while a 07xx file block is handled (a BLE write): it hung the watch (AGENTS.md).
fn no_read_in_ble_write(_: &mut jlufw_emu::watch::Core) -> Result<(), String> {
    if IN_BLE.with(|b| b.get()) {
        return Err("the external flash was read in a BLE write handler".into());
    }
    Ok(())
}

fn frame(body: Vec<u8>) -> Vec<u8> {
    let mut c: u16 = 0;
    for &b in &body {
        c ^= b as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&c.to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn deliver(w: &mut Watch, pkt: &[u8]) -> Vec<u8> {
    w.cpu.write(PKT, pkt).unwrap();
    w.put(GUI + 604, PKT);
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, pkt.len() as u32]).unwrap();
    let tag = format!("TX{KEY:04x}:");
    let hex = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&tag).map(str::to_string)).unwrap_or_default();
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// A 07F7 query (op 10): the watch's answer.
fn query(w: &mut Watch, data: &[u8]) -> Vec<u8> {
    let mut body = vec![(KEY >> 8) as u8, KEY as u8, 0x10];
    body.extend_from_slice(data);
    deliver(w, &frame(body))
}

/// A dial over 07F7, block by block (1018 B): the ack of each block.
fn send(w: &mut Watch, file: &[u8]) -> Vec<u8> {
    let mut acks = Vec::new();
    let mut off = 0usize;
    while off < file.len() {
        let end = (off + 1018).min(file.len());
        let mut body = vec![(KEY >> 8) as u8, KEY as u8, 0x00, 0x00];
        body.extend_from_slice(&(file.len() as u32).to_be_bytes());
        body.extend_from_slice(&(off as u32).to_be_bytes());
        body.extend_from_slice(&file[off..end]);
        IN_BLE.with(|b| b.set(true));
        let ack = deliver(w, &frame(body));
        IN_BLE.with(|b| b.set(false));
        acks.push(ack.first().copied().unwrap_or(0xEE));
        if acks.last() != Some(&0) {
            break;
        }
        off = end;
    }
    acks
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes(b[..4].try_into().unwrap())
}

/// ALLOC, the file, COMMIT: (status, index).
fn upload(w: &mut Watch, d: &[u8], name: &str) -> (u8, u8) {
    let mut q = vec![3];
    q.extend_from_slice(&(d.len() as u32).to_be_bytes());
    let a = query(w, &q);
    assert_eq!(a[0], 0, "ALLOC: {a:x?}");
    let addr = be32(&a[1..]);
    assert!(send(w, d).iter().all(|&k| k == 0), "file blocks acked");
    let mut q = vec![4];
    q.extend_from_slice(&addr.to_be_bytes());
    q.extend_from_slice(&(d.len() as u32).to_be_bytes());
    q.extend_from_slice(name.as_bytes());
    let c = query(w, &q);
    (c[0], c[1])
}

fn hooks(w: &mut Watch) {
    w.cpu.hooks.insert(0x0600_1044, capture_tx);
    w.cpu.observers.insert(0x0600_45D8, no_read_in_ble_write);
}

fn to_home(w: &mut Watch) {
    for _ in 0..3 {
        if w.window() == HOME_WIN {
            break;
        }
        w.key(21, 1).unwrap();
        w.tick(600).unwrap();
    }
    w.redraw().unwrap();
}

/// A font header with three sections, as the reference font (docs/01): Latin.., CJK, full-width.
fn font_header() -> Vec<u8> {
    let mut h = vec![0u8; 4096];
    h[0..3].copy_from_slice(b"UFL");
    h[3] = 0x80;
    h[13] = 3;
    for (i, (a, b, off)) in [(0x20u16, 0x27FFu16, 0x1000u32), (0x3000, 0x9FA2, 0x8000), (0xA900, 0xFFE5, 0x30_0000)].iter().enumerate() {
        let e = &mut h[40 + i * 8..48 + i * 8];
        e[0..2].copy_from_slice(&a.to_le_bytes());
        e[2..4].copy_from_slice(&b.to_le_bytes());
        e[4..8].copy_from_slice(&off.to_le_bytes());
    }
    h
}

#[test]
fn the_phone_manages_the_store() {
    let x = dial(YELLOW, 0x4000); // in the slot, sent the stock way before the store was on
    let a = dial(RED, 0x1000);
    let b = dial(GREEN, 0x2000);
    let Some(mut w) = watch(|ext| {
        ext[EXT_DIAL..EXT_DIAL + x.len()].copy_from_slice(&x);
        ext[FONT..FONT + 4096].copy_from_slice(&font_header());
    }) else {
        return;
    };
    hooks(&mut w);

    // Off: INFO says so, and the other commands refuse.
    let i = query(&mut w, &[1]);
    assert_eq!(&i[..8], &[0, 1, 0, 0, 0, 16, 0, 7], "INFO before: {i:x?}");
    assert_eq!(query(&mut w, &[2, 0])[0], 5, "LIST refused while off");

    // On (R1): the firmware's index goes to the custom dial.
    assert_eq!(query(&mut w, &[8, 1, 0x00])[0], 1, "ENABLE needs the confirm byte");
    assert_eq!(query(&mut w, &[8, 1, CONFIRM])[..2], [0, 1]);
    assert_eq!(w.get(CFG + 1336), 7);
    // R2 not yet: the font still has its CJK section.
    assert_eq!(query(&mut w, &[8, 2, CONFIRM])[0], 5, "R2 refused with CJK in the font");

    // Two dials up, listed with their names.
    assert_eq!(upload(&mut w, &a, "Alpha"), (0, 0));
    assert_eq!(upload(&mut w, &b, "Beta"), (0, 1));
    assert_eq!(upload(&mut w, &a, "Alpha again"), (0, 0), "the same dial twice: the first entry");
    let l = query(&mut w, &[2, 0]);
    assert_eq!((l[0], l[1]), (0, 2));
    // per entry: index, then the table entry as stored (addr, size, fp little-endian, name)
    let e1 = &l[3 + 33..3 + 66];
    assert_eq!((e1[0], u32::from_le_bytes(e1[5..9].try_into().unwrap()) as usize), (1, b.len()));
    assert_eq!(&e1[13..17], b"Beta");
    let s = read_table(&w);
    assert_eq!(&w.cpu.host.ext[s.entries[0].0..s.entries[0].0 + a.len()], &a[..]);
    assert_eq!(&w.cpu.host.ext[s.entries[1].0..s.entries[1].0 + b.len()], &b[..]);

    // SELECT 1: B shows at the next draw (the copy runs in the UI task, not in the BLE handler).
    assert_eq!(query(&mut w, &[7, 1])[0], 0);
    assert_eq!(w.get(CFG + 1336), PICK + 1);
    to_home(&mut w);
    assert!(slot_holds(&w, &b), "B in the slot");
    assert_eq!((w.get(CFG + 1336), read_table(&w).active), (7, 1));
    // X, which was in the slot, was stored first, not lost.
    let s = read_table(&w);
    assert_eq!(s.count, 3, "X stored before the slot was overwritten");
    assert_eq!(&w.cpu.host.ext[s.entries[2].0..s.entries[2].0 + x.len()], &x[..]);

    // ORDER: B, X, A.
    assert_eq!(query(&mut w, &[6, 3, 1, 2, 0])[0], 0);
    let s = read_table(&w);
    assert_eq!((s.entries[0].1, s.active), (b.len(), 0));
    assert_eq!(query(&mut w, &[6, 3, 0, 0, 1])[0], 1, "a bad permutation is refused");

    // REMOVE the active one (B): another one shows, and B (still in the slot until then) is not
    // stored again.
    assert_eq!(query(&mut w, &[5, 0, CONFIRM])[..2], [0, 2]);
    to_home(&mut w);
    assert!(slot_holds(&w, &x), "X shows after B was removed");
    let f = w.get(PICKER_OPEN);
    w.cpu.call(f, &[]).unwrap();
    assert_eq!(read_table(&w).count, 2, "B not stored again");

    // The font's header without its CJK section: the phone sends the sector (from its backup) after
    // CMD_FONT. Something that is not a font header is refused. R2 stays off until the watch restarts
    // (the firmware's RAM copy of the section table still has the CJK section).
    let original = w.cpu.host.ext[FONT..FONT + 4096].to_vec();
    let mut patched = original.clone();
    patched[13] = 2;
    patched.copy_within(56..64, 48); // the full-width section (3rd) takes the CJK one's place (2nd)
    patched[56..64].fill(0xFF);
    assert_eq!(query(&mut w, &[9, CONFIRM])[0], 0);
    assert_eq!(send(&mut w, &vec![0u8; 4096])[0], 0x12, "not a font header: refused");
    assert_eq!(&w.cpu.host.ext[FONT..FONT + 4096], &original[..], "font untouched");
    assert_eq!(query(&mut w, &[9, CONFIRM])[0], 0);
    assert!(send(&mut w, &patched).iter().all(|&k| k == 0));
    assert_eq!(&w.cpu.host.ext[FONT..FONT + 4096], &patched[..], "header written");
    assert_eq!(query(&mut w, &[1])[6], 0, "RAM still has CJK");
    assert_eq!(query(&mut w, &[8, 2, CONFIRM])[0], 5, "R2 waits for a restart");
    // A dial may not be sent into the font: the reservation is one sector.
    assert_eq!(query(&mut w, &[9, CONFIRM])[0], 0);
    assert_ne!(send(&mut w, &a)[0], 0, "a dial does not fit the font's sector");

    // After a restart: R2 can be turned on, and has room.
    let ext = w.cpu.host.ext.clone();
    let Some(mut w) = watch(|e| *e = ext) else { return };
    hooks(&mut w);
    assert_eq!(query(&mut w, &[1])[6], 1, "no CJK in the fonts loaded");
    assert_eq!(query(&mut w, &[8, 2, CONFIRM])[..2], [0, 3]);
    // A full-size dial still finds a place, inside one of the regions.
    let mut q = vec![3];
    q.extend_from_slice(&(0xF0000u32).to_be_bytes());
    let r = query(&mut w, &q);
    assert_eq!(r[0], 0);
    let at = be32(&r[1..]);
    assert!((0x9F_5000..0xCB_B000).contains(&at) || (0x1A_D000..0x46_4000).contains(&at), "{at:#x}");
}
