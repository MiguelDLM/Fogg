//! Disassembly through the toolchain's `objdump`, cached by address and parsed lazily.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ir::{parse, Block, Op};

/// A code range as the CPU sees it.
pub struct Region {
    pub base: u32,
    pub bytes: Vec<u8>,
}

struct Raw {
    size: u8,
    parallel: bool,
    text: Box<str>,
    block: Block,
}

#[derive(Clone)]
pub struct Insn {
    pub size: u32,
    /// Executes together with the next instruction (both read the old registers).
    pub parallel: bool,
    pub op: Op,
}

pub struct Dis {
    objdump: PathBuf,
    regions: Vec<Region>,
    raw: HashMap<u32, Raw>,
    cache: HashMap<u32, std::rc::Rc<Insn>>,
}

/// Wrap raw code in the smallest ELF objdump accepts.
fn elf(code: &[u8], base: u32) -> Vec<u8> {
    let names = b"\0.text\0.shstrtab\0";
    let pad = code.len().next_multiple_of(4);
    let (text_off, name_off) = (0x40u32, 0x40 + pad as u32);
    let sh = name_off + 32;
    let mut e = b"\x7fELF\x01\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    for v in [2u16, 0xF1] {
        e.extend(v.to_le_bytes());
    }
    for v in [1u32, base, 0, sh, 0] {
        e.extend(v.to_le_bytes());
    }
    for v in [52u16, 32, 0, 40, 3, 2] {
        e.extend(v.to_le_bytes());
    }
    e.resize(text_off as usize, 0);
    e.extend(code);
    e.resize(name_off as usize, 0);
    e.extend(names);
    e.resize(sh as usize + 40, 0);
    for s in [
        [1u32, 1, 6, base, text_off, code.len() as u32, 0, 0, 4, 0],
        [7, 3, 0, 0, name_off, names.len() as u32, 0, 0, 1, 0],
    ] {
        for v in s {
            e.extend(v.to_le_bytes());
        }
    }
    e
}

impl Dis {
    /// `toolchain_bin` is `pi32v2/bin`.
    pub fn new(toolchain_bin: &Path, regions: Vec<Region>) -> Result<Dis, String> {
        let objdump = ["objdump", "objdump.exe"]
            .iter()
            .map(|n| toolchain_bin.join(n))
            .find(|p| p.is_file())
            .ok_or("falta objdump en el toolchain pi32v2")?;
        let mut d = Dis { objdump, regions, raw: HashMap::new(), cache: HashMap::new() };
        let spans: Vec<(u32, usize)> = d.regions.iter().map(|r| (r.base, r.bytes.len())).collect();
        for (base, len) in spans {
            d.sweep(base, len)?;
        }
        Ok(d)
    }

    /// More code the CPU can run (e.g. a blob in the external flash window), disassembled now.
    pub fn add_region(&mut self, r: Region) -> Result<(), String> {
        let (base, len) = (r.base, r.bytes.len());
        self.regions.retain(|o| o.base != base);
        self.raw.retain(|&a, _| a < base || a >= base + len as u32);
        self.cache.retain(|&a, _| a < base || a >= base + len as u32);
        self.regions.push(r);
        self.sweep(base, len)
    }

    fn sweep(&mut self, base: u32, len: usize) -> Result<(), String> {
        let r = self
            .regions
            .iter()
            .find(|r| base >= r.base && ((base - r.base) as usize) < r.bytes.len())
            .ok_or_else(|| format!("{base:#x} no es código conocido"))?;
        let o = (base - r.base) as usize;
        let code = &r.bytes[o..(o + len).min(r.bytes.len())];
        static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("jlufw-emu-{}-{n}.elf", std::process::id()));
        std::fs::write(&path, elf(code, base)).map_err(|e| e.to_string())?;
        let out = Command::new(&self.objdump).args(["-d", "-mcpu=r3"]).arg(&path).output();
        let _ = std::fs::remove_file(&path);
        let out = out.map_err(|e| format!("objdump: {e}"))?;
        // The last instruction of a partial window may be cut short.
        let limit = if o + len < r.bytes.len() { base + code.len() as u32 - 8 } else { u32::MAX };
        self.ingest(&String::from_utf8_lossy(&out.stdout), limit);
        Ok(())
    }

    fn ingest(&mut self, listing: &str, limit: u32) {
        let mut open: Vec<(u32, u32)> = Vec::new(); // (owner, else start)
        let mut next = 0u32;
        for l in listing.lines() {
            let t = l.trim();
            let insn = t.split_once(':').and_then(|(a, rest)| {
                (a.len() >= 5 && a.bytes().all(|c| c.is_ascii_hexdigit()))
                    .then(|| u32::from_str_radix(a, 16).ok())
                    .flatten()
                    .map(|a| (a, rest))
            });
            if let Some((addr, rest)) = insn {
                if addr >= limit {
                    break;
                }
                let rest = rest.trim_start();
                let mut size = 0;
                let mut body = rest;
                loop {
                    let b = body.as_bytes();
                    if b.len() >= 2
                        && b[0].is_ascii_hexdigit()
                        && b[1].is_ascii_hexdigit()
                        && (b.len() == 2 || b[2] == b' ')
                        && size < 6
                    {
                        size += 1;
                        body = &body[2..];
                        body = body.strip_prefix(' ').unwrap_or(body);
                        if body.starts_with([' ', '\t']) {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                let body = body.trim();
                let (text, parallel) = match body.strip_suffix('#') {
                    Some(t) => (t.trim_end(), true),
                    None => (body, false),
                };
                next = addr + size as u32;
                let opens = text.ends_with('{');
                // Never overwrite: the first sweep has the widest context.
                self.raw.entry(addr).or_insert(Raw {
                    size,
                    parallel,
                    text: text.into(),
                    block: Block::default(),
                });
                if opens {
                    open.push((addr, 0));
                }
            } else if t == "}" || t == "} {" {
                if let Some((owner, els)) = open.pop() {
                    if let Some(r) = self.raw.get_mut(&owner) {
                        if r.block.end == 0 {
                            r.block = Block { els: if els != 0 { els } else { next }, end: next };
                        }
                    }
                }
            } else if t == "} else {" {
                if let Some(o) = open.last_mut() {
                    o.1 = next;
                }
            }
        }
    }

    pub fn insn(&mut self, pc: u32) -> Result<std::rc::Rc<Insn>, String> {
        if let Some(i) = self.cache.get(&pc) {
            return Ok(i.clone());
        }
        if !self.raw.contains_key(&pc) {
            // The linear sweep lost sync (jump table or data nearby): decode from here.
            self.sweep(pc, 2048)?;
        }
        let r = self.raw.get(&pc).ok_or_else(|| format!("no se pudo desensamblar {pc:#x}"))?;
        let op = parse(&r.text, pc + r.size as u32, r.block);
        let i = std::rc::Rc::new(Insn { size: r.size as u32, parallel: r.parallel, op });
        self.cache.insert(pc, i.clone());
        Ok(i)
    }

    pub fn text(&self, pc: u32) -> &str {
        self.raw.get(&pc).map_or("?", |r| &r.text)
    }
}
