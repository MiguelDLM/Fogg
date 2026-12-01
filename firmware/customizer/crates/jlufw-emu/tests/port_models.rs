//! Porting to every other JL701N model we have a firmware for, tested: `mem-read` built with the target
//! that `firmware/tools/port/port.py` proposed from the Thunder's, run on that model's own firmware,
//! answers key 07F0 with what is really in its memory (the method of `port_quantum.rs`, for all models).
//!
//! Each model is a folder made by `firmware/tools/port/emu_models.py` in `firmware/siblings/port/`
//! (Bring Your Own Firmware: gitignored, skipped when absent):
//!   firmware.ufw  the OEM firmware
//!   target.txt    port.py's draft, used as proposed
//!   profile.txt   rx_profile.py: how to hand the firmware a frame, found by shape, independently [L]
//!
//! Where port.py and rx_profile.py both answer (the io_read slot; fw_rx_frame on 2022-23 firmwares) they
//! must agree. Where port.py left an entry mem-read needs as TODO, profile.txt fills it and the report says
//! so; fw_ext_flash_read, when not found, is a stub the test serves, so only the mod's wiring is tested.

use jlufw::Firmware;
use jlufw_emu::ir::SP;
use jlufw_emu::watch::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
const PKT: u32 = 0x4F_4000;
const RESP: u32 = 0x4F_6000;
/// Stack for inlined handlers: the 2022-23 .bss reaches past Watch::bare's 0x120000.
const STACK: u32 = 0x4F_0000;
/// Where a fw_ext_flash_read port.py did not find is served: within call range of the mod, before app.bin.
const STUB_FLASH_READ: u32 = 0x0600_0100;

enum Rx {
    /// handler(frame, len)
    Func(u32),
    /// Inlined in the receive loop: entry, register holding the GUI struct, stack slot of the length.
    Inline(u32, usize, u32),
}

struct Profile {
    copies: Vec<(u32, u32, u32)>,
    rx: Rx,
    gui: u32,
    frame: Option<u32>,
    link: u32,
    resp: u32,
    io_read: Option<(usize, u32)>,
    io_write: Option<(usize, u32)>,
}

fn num(s: &str) -> u32 {
    if let Some(h) = s.strip_prefix("0x") { u32::from_str_radix(h, 16).unwrap() } else { s.parse().unwrap() }
}

fn profile(p: &Path) -> Profile {
    let mut f = Profile { copies: vec![], rx: Rx::Func(0), gui: 0, frame: None, link: 0, resp: 0, io_read: None, io_write: None };
    for l in std::fs::read_to_string(p).unwrap().lines().filter(|l| !l.starts_with('#')) {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[..] {
            ["copy", d, s, n] => f.copies.push((num(d), num(s), num(n))),
            ["rx_func", a] => f.rx = Rx::Func(num(a)),
            ["rx_inline", a, g, s] => {
                f.rx = Rx::Inline(num(a), g[1..].parse().unwrap(), s.strip_prefix("sp+").unwrap().parse().unwrap())
            }
            ["gui", v] => f.gui = num(v),
            ["frame", v] => f.frame = Some(num(v)),
            ["link", v] => f.link = num(v),
            ["resp", v] => f.resp = num(v),
            ["io_read", o, v] => f.io_read = Some((num(o) as usize, num(v))),
            ["io_write", o, v] => f.io_write = Some((num(o) as usize, num(v))),
            _ => panic!("{}: {l}", p.display()),
        }
    }
    f
}

fn reply(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

/// An inlined handler has no return to the test: it ends at its reply.
fn reply_and_stop(c: &mut Core) -> Result<(), String> {
    reply(c)?;
    Err("reply sent".into())
}

struct Model {
    name: String,
    p: Profile,
    w: Watch,
    rx_frame: u32,
}

/// The model's firmware with mem-read built in by its draft target; `notes` says what did not come from it.
fn modded(dir: &Path, wrong_slot: bool, notes: &mut Vec<String>) -> Result<Model, String> {
    let name = dir.file_name().unwrap().to_string_lossy().to_string();
    let p = profile(&dir.join("profile.txt"));
    let fw = Firmware::open(dir.join("firmware.ufw")).map_err(|e| e.to_string())?;
    let tc = jlufw_mods::find_toolchain(&Path::new(ROOT).join("sdk-build/toolchain")).ok_or("no toolchain")?;
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).ok_or("no app.bin")?;
    let mods = Path::new(ROOT).join("mods");
    let mut t = jlufw_mods::Target::load(&dir.join("target.txt")).map_err(|e| e.to_string())?;
    t.dir = mods.join("targets"); // fogg.h

    // Where both answer, they must agree.
    match (t.slots.get("io_read"), p.io_read) {
        (Some(&(o, _)), Some((q, _))) if o != q => return Err(format!("io_read: port.py {o:#x}, profile {q:#x}")),
        (None, Some((q, v))) => {
            let (wo, wv) = p.io_write.unwrap();
            t.slots.insert("io_read".into(), (q, v));
            t.slots.insert("io_write".into(), (wo, wv));
            notes.push("io_read/io_write from profile".into());
        }
        (None, None) => return Err("io_read found by neither".into()),
        _ => {}
    }
    if let Some(fr) = p.frame {
        match t.symbols.get("fw_rx_frame") {
            Some(&a) if a != p.gui + fr => return Err(format!("fw_rx_frame: port.py {a:#x}, profile {:#x}", p.gui + fr)),
            None => {
                t.symbols.insert("fw_rx_frame".into(), p.gui + fr);
                notes.push("fw_rx_frame from profile".into());
            }
            _ => {}
        }
    }
    let rx_frame = *t.symbols.get("fw_rx_frame").ok_or("fw_rx_frame not found")?;
    if !t.symbols.contains_key("fw_ext_flash_read") {
        t.symbols.insert("fw_ext_flash_read".into(), STUB_FLASH_READ);
        notes.push("fw_ext_flash_read stubbed".into());
    }
    let send = *t.symbols.get("emu_send_reply").ok_or("emu_send_reply not found")?;
    if wrong_slot {
        let w = t.slots["io_write"];
        t.slots.insert("io_read".into(), w);
    }

    let mut md = jlufw_mods::Mod::load(&mods.join("mem-read")).map_err(|e| e.to_string())?;
    md.target = t.name.clone();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("port-models-{}-{n}", std::process::id()));
    jlufw_mods::build(&mut app, &t, &[md], &["EN".into(), "ES".into()], &tc, &work).map_err(|e| format!("build: {e}"))?;
    let _ = std::fs::remove_dir_all(&work);

    let mut w = Watch::bare(&app, &p.copies, &tc.join("pi32v2/bin")).or_else(|_| Watch::bare(&app, &p.copies, &tc))?;
    w.cpu.hooks.insert(send, if matches!(p.rx, Rx::Inline(..)) { reply_and_stop } else { reply });
    w.cpu.hooks.insert(t.symbols["fw_ext_flash_read"], hooks::flash_read);
    let mut ext = vec![0xFFu8; 1 << 24];
    for (i, b) in ext[0x59_4000..0x59_5000].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(29).wrapping_add(7);
    }
    w.cpu.host.ext = ext;
    w.put(p.gui + p.resp, RESP);
    w.put(p.gui + p.resp + 4, 4096);
    w.put(p.gui + p.link, 1);
    Ok(Model { name, p, w, rx_frame })
}

/// A read request (op 0x10) of key `07xx` through the firmware's own frame handling: the answer's bytes.
fn request(m: &mut Model, key: u8, data: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let len = data.len() as u16 + 3;
    let mut p = vec![0xAB, 1];
    p.extend(len.to_be_bytes());
    p.extend([0, 0, 0x07, key, 0x10]);
    p.extend(data);
    let w = &mut m.w;
    w.cpu.write(PKT, &p)?;
    w.put(m.rx_frame, PKT);
    w.cpu.host.log.clear();
    match m.p.rx {
        Rx::Func(f) => {
            w.cpu.call(f, &[PKT, p.len() as u32]).map_err(|e| format!("{e:?}"))?;
        }
        Rx::Inline(entry, g, slot) => {
            w.cpu.r[SP as usize] = STACK;
            w.put(STACK + slot, p.len() as u32);
            w.cpu.r[g] = m.p.gui;
            match w.cpu.call(entry, &[]) {
                Err(e) if e.msg == "reply sent" => {}
                Err(e) => return Err(format!("{e:?}")),
                Ok(_) => {}
            }
        }
    }
    let tag = format!("TX07{key:02x}:");
    let s = w.cpu.host.log.iter().find_map(|l| l.strip_prefix(tag.as_str()).map(str::to_string));
    Ok(s.map(|s| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()))
}

fn read(m: &mut Model, region: u8, addr: u32, n: u16) -> Result<Vec<u8>, String> {
    let mut data = vec![region];
    data.extend(addr.to_be_bytes());
    data.extend(n.to_be_bytes());
    Ok(request(m, 0xF0, &data)?.unwrap_or_default())
}

fn check(m: &mut Model) -> Result<(), String> {
    let r = read(m, 0, 0x59_4000, 600)?;
    if r.len() < 8 || r[..8] != [0, 0, 0x00, 0x59, 0x40, 0x00, 0x02, 0x58] || r[8..] != m.w.cpu.host.ext[0x59_4000..0x59_4000 + 600] {
        return Err(format!("external flash read: {:02x?}", &r[..r.len().min(12)]));
    }
    let ram = m.p.copies[0].0 + 0x100;
    let r = read(m, 2, ram, 64)?;
    if r.len() != 72 || r[0] != 0 || r[8..] != m.w.cpu.bytes(ram, 64)?[..] {
        return Err("RAM read".into());
    }
    if read(m, 0, 0xFF_FFF0, 32)?.first() != Some(&2) {
        return Err("out-of-range refusal".into());
    }
    if read(m, 7, 0, 4)? != [1, 7, 0, 0, 0, 0, 0, 4] {
        return Err("unknown-region refusal".into());
    }
    if request(m, 0x06, &[])?.is_none() {
        return Err("0706 no longer reaches the firmware's own handler".into());
    }
    Ok(())
}

fn models() -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(Path::new(ROOT).join("siblings/port")) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("profile.txt").exists()).collect();
    v.sort();
    v
}

#[test]
fn mem_read_on_every_model() {
    let dirs = models();
    if dirs.is_empty() {
        eprintln!("SKIPPED: no models in firmware/siblings/port (firmware/tools/port/emu_models.py)");
        return;
    }
    let results: BTreeMap<String, (Result<(), String>, Result<(), String>, Vec<String>)> = std::thread::scope(|s| {
        let hs: Vec<_> = dirs
            .iter()
            .map(|d| {
                s.spawn(move || {
                    let mut notes = vec![];
                    let ok = modded(d, false, &mut notes).and_then(|mut m| check(&mut m));
                    // Negative control: hooked on the 07xx write slot, the read never reaches mem-read.
                    let neg = modded(d, true, &mut vec![]).and_then(|mut m| {
                        let r = read(&mut m, 0, 0x59_4000, 600).unwrap_or_default();
                        if r.len() >= 8 && r[8..] == m.w.cpu.host.ext[0x59_4000..0x59_4000 + 600] {
                            Err("the wrong slot still answered".into())
                        } else {
                            Ok(())
                        }
                    });
                    (d.file_name().unwrap().to_string_lossy().to_string(), (ok, neg, notes))
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut bad = 0;
    for (name, (ok, neg, notes)) in &results {
        let f = |r: &Result<(), String>| match r {
            Ok(()) => "pass".to_string(),
            Err(e) => format!("FAIL ({e})"),
        };
        eprintln!("{name:72} mem-read {:6} control {:6} {}", f(ok), f(neg), notes.join("; "));
        bad += ok.is_err() as usize + neg.is_err() as usize;
    }
    assert_eq!(bad, 0, "{bad} failures");
}
