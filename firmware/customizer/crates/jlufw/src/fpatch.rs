//! Fogg patches (`.fpatch`): the difference between an OEM firmware and the Fogg firmware built from it,
//! without any of the manufacturer's bytes, so that it can be published and applied on the phone to the
//! user's own OEM file (Bring Your Own Firmware).
//!
//! The patch works on the decrypted `app.bin`: the `.ufw` cipher is an XOR keyed by position
//! ([`crate::cipher`]), so the rest of the file is rebuilt with [`crate::repack_app`], the same code that
//! `jlufw mod build` uses. Bytes that come from the OEM image, including text that the language trim
//! moved, are `COPY` operations (source offset and length); only the Fogg code, hooks and patched
//! tables are literals. The patch is tied to the SHA-256 of the OEM `.ufw` it was made from and records the
//! SHA-256 of the exact `.ufw` that results, so a phone can prove it rebuilt the very file tested here.
//!
//! Format (little-endian):
//! ```text
//! 0    "FPT1"
//! 4    u16 version (1), u16 0
//! 8    [32] SHA-256 of the OEM .ufw
//! 40   [32] SHA-256 of the resulting .ufw
//! 72   u32 app.bin length
//! 76   u32 operation count
//! 80   [32] variant name (ASCII, NUL-padded), e.g. "thunder_v006/es-en"
//! 112  operations: 0x01 COPY u32 src u32 len | 0x02 LIT u32 len, bytes
//! ```

use sha2::{Digest, Sha256};

pub const MAGIC: &[u8; 4] = b"FPT1";
pub const VERSION: u16 = 1;
pub const HEADER: usize = 112;
const OP_COPY: u8 = 1;
const OP_LIT: u8 = 2;
/// Shortest run copied from somewhere else in the OEM image (shorter ones are literals).
const MIN_MOVED: usize = 8;
/// Shortest run copied from the same offset.
const MIN_SAME: usize = 4;

pub fn sha256(d: &[u8]) -> [u8; 32] {
    Sha256::digest(d).into()
}

pub fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Copy { src: u32, len: u32 },
    Lit(Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub oem_sha256: [u8; 32],
    pub result_sha256: [u8; 32],
    pub app_len: u32,
    pub name: String,
    pub ops: Vec<Op>,
}

impl Patch {
    /// Bytes stored literally: what the patch itself contributes.
    pub fn literal_bytes(&self) -> usize {
        self.ops.iter().map(|o| if let Op::Lit(b) = o { b.len() } else { 0 }).sum()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(self.oem_sha256);
        out.extend(self.result_sha256);
        out.extend(self.app_len.to_le_bytes());
        out.extend((self.ops.len() as u32).to_le_bytes());
        let mut name = self.name.as_bytes().to_vec();
        name.resize(32, 0);
        out.extend(&name[..32]);
        for o in &self.ops {
            match o {
                Op::Copy { src, len } => {
                    out.push(OP_COPY);
                    out.extend(src.to_le_bytes());
                    out.extend(len.to_le_bytes());
                }
                Op::Lit(b) => {
                    out.push(OP_LIT);
                    out.extend((b.len() as u32).to_le_bytes());
                    out.extend(b);
                }
            }
        }
        out
    }

    pub fn parse(d: &[u8]) -> Result<Patch, String> {
        if d.len() < HEADER || &d[..4] != MAGIC {
            return Err("no es un parche Fogg (.fpatch)".into());
        }
        let u32at = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
        if u16::from_le_bytes([d[4], d[5]]) != VERSION {
            return Err("versión de parche desconocida".into());
        }
        let name_raw = &d[80..112];
        let name = String::from_utf8_lossy(&name_raw[..name_raw.iter().position(|&c| c == 0).unwrap_or(32)]).into_owned();
        let (app_len, n) = (u32at(72), u32at(76) as usize);
        let mut ops = Vec::with_capacity(n);
        let mut o = HEADER;
        for _ in 0..n {
            let t = *d.get(o).ok_or("parche truncado")?;
            if o + 5 > d.len() {
                return Err("parche truncado".into());
            }
            match t {
                OP_COPY => {
                    if o + 9 > d.len() {
                        return Err("parche truncado".into());
                    }
                    ops.push(Op::Copy { src: u32at(o + 1), len: u32at(o + 5) });
                    o += 9;
                }
                OP_LIT => {
                    let len = u32at(o + 1) as usize;
                    let b = d.get(o + 5..o + 5 + len).ok_or("parche truncado")?;
                    ops.push(Op::Lit(b.to_vec()));
                    o += 5 + len;
                }
                _ => return Err(format!("operación desconocida {t:#x}")),
            }
        }
        if o != d.len() {
            return Err("bytes de más al final del parche".into());
        }
        Ok(Patch {
            oem_sha256: d[8..40].try_into().unwrap(),
            result_sha256: d[40..72].try_into().unwrap(),
            app_len,
            name,
            ops,
        })
    }

    /// The patched `app.bin` from the OEM one.
    pub fn apply_app(&self, oem_app: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.app_len as usize);
        for o in &self.ops {
            match o {
                Op::Copy { src, len } => {
                    let s = oem_app
                        .get(*src as usize..(*src + *len) as usize)
                        .ok_or("copia fuera del app.bin original")?;
                    out.extend_from_slice(s);
                }
                Op::Lit(b) => out.extend_from_slice(b),
            }
            if out.len() > self.app_len as usize {
                return Err("el parche produce un app.bin demasiado largo".into());
            }
        }
        if out.len() != self.app_len as usize {
            return Err("el parche produce un app.bin de otro tamaño".into());
        }
        Ok(out)
    }

    /// The Fogg `.ufw` from the OEM one: checked against both hashes.
    pub fn apply(&self, oem_ufw: &[u8]) -> Result<Vec<u8>, String> {
        if sha256(oem_ufw) != self.oem_sha256 {
            return Err("este parche es para otro firmware original (el SHA-256 no coincide)".into());
        }
        let fw = crate::Firmware::parse(oem_ufw.to_vec());
        let key = fw.chipkey();
        let oem_app = fw.file_bytes("app", "app.bin", key).ok_or("el .ufw no contiene app.bin")?;
        let app = self.apply_app(&oem_app)?;
        let out = crate::repack_app(oem_ufw, &app, key).map_err(|e| e.to_string())?;
        if sha256(&out) != self.result_sha256 {
            return Err("el firmware reconstruido no es el esperado (SHA-256 distinto)".into());
        }
        Ok(out)
    }
}

/// The operations that rebuild `new` from `old` (both decrypted `app.bin`).
pub fn diff(old: &[u8], new: &[u8]) -> Vec<Op> {
    use std::collections::HashMap;
    let k = MIN_MOVED;
    let mut index: HashMap<&[u8], Vec<u32>> = HashMap::new();
    if old.len() >= k {
        for i in 0..=old.len() - k {
            let e = index.entry(&old[i..i + k]).or_default();
            if e.len() < 8 {
                e.push(i as u32);
            }
        }
    }
    let mut ops: Vec<Op> = Vec::new();
    let mut lit: Vec<u8> = Vec::new();
    let flush = |ops: &mut Vec<Op>, lit: &mut Vec<u8>| {
        if !lit.is_empty() {
            ops.push(Op::Lit(std::mem::take(lit)));
        }
    };
    let run = |a: usize, b: usize| {
        let mut n = 0;
        while b + n < new.len() && a + n < old.len() && old[a + n] == new[b + n] {
            n += 1;
        }
        n
    };
    let mut i = 0;
    while i < new.len() {
        // Same place first, then the longest match anywhere in the OEM image.
        let same = if i < old.len() { run(i, i) } else { 0 };
        let (mut src, mut len) = (i, same);
        if same < MIN_SAME && i + k <= new.len() {
            if let Some(c) = index.get(&new[i..i + k]) {
                for &p in c {
                    let n = run(p as usize, i);
                    if n > len {
                        (src, len) = (p as usize, n);
                    }
                }
            }
        }
        let min = if src == i { MIN_SAME } else { MIN_MOVED };
        if len >= min {
            flush(&mut ops, &mut lit);
            // Merge with a preceding contiguous copy.
            if let Some(Op::Copy { src: s, len: l }) = ops.last_mut() {
                if *s as usize + *l as usize == src {
                    *l += len as u32;
                    i += len;
                    continue;
                }
            }
            ops.push(Op::Copy { src: src as u32, len: len as u32 });
            i += len;
        } else {
            lit.push(new[i]);
            i += 1;
        }
    }
    flush(&mut ops, &mut lit);
    ops
}

/// A patch from an OEM `.ufw` and the Fogg `.ufw` built from it (only `app.bin` may differ).
pub fn make(oem_ufw: &[u8], fogg_ufw: &[u8], name: &str) -> Result<Patch, String> {
    let a = crate::Firmware::parse(oem_ufw.to_vec());
    let b = crate::Firmware::parse(fogg_ufw.to_vec());
    let key = a.chipkey();
    if b.chipkey() != key {
        return Err("los dos firmwares usan claves distintas".into());
    }
    let old = a.file_bytes("app", "app.bin", key).ok_or("el original no contiene app.bin")?;
    let new = b.file_bytes("app", "app.bin", key).ok_or("el Fogg no contiene app.bin")?;
    if name.len() > 31 || !name.is_ascii() {
        return Err("nombre de variante: ASCII, 31 caracteres como mucho".into());
    }
    let p = Patch {
        oem_sha256: sha256(oem_ufw),
        result_sha256: sha256(fogg_ufw),
        app_len: new.len() as u32,
        name: name.into(),
        ops: diff(&old, &new),
    };
    // Only app.bin may differ: the rebuild must give the very same file.
    let back = p.apply(oem_ufw)?;
    if back != fogg_ufw {
        return Err("el Fogg .ufw cambia algo más que app.bin; no se puede expresar como parche".into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_roundtrip_moves_and_literals() {
        let old: Vec<u8> = (0..4000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut new = old.clone();
        new[100..120].copy_from_slice(b"FOGG CODE 0123456789"); // ours
        let moved = old[3000..3040].to_vec();
        new[2000..2040].copy_from_slice(&moved); // the OEM's, elsewhere
        let ops = diff(&old, &new);
        let p = Patch { oem_sha256: [0; 32], result_sha256: [0; 32], app_len: new.len() as u32, name: "t".into(), ops };
        assert_eq!(p.apply_app(&old).unwrap(), new);
        assert!(p.literal_bytes() <= 24, "only our bytes are literal: {}", p.literal_bytes());
        let q = Patch::parse(&p.to_bytes()).unwrap();
        assert_eq!(q.ops, p.ops);
        assert_eq!(q.name, "t");
    }
}
