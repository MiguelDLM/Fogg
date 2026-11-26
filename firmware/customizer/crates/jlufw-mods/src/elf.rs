//! Minimal ELF32 little-endian reader: just sections and symbols of a linked mod.

pub struct Section {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub off: u32,
    pub alloc: bool,
    pub nobits: bool,
}

pub struct Elf {
    pub sections: Vec<Section>,
    pub symbols: Vec<(String, u32)>,
    data: Vec<u8>,
}

fn u16le(b: &[u8], o: usize) -> Option<u32> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?) as u32)
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn name(b: &[u8], o: usize) -> Option<String> {
    let s = b.get(o..)?;
    let n = s.iter().position(|&c| c == 0)?;
    Some(String::from_utf8_lossy(&s[..n]).into_owned())
}

impl Elf {
    pub fn parse(data: Vec<u8>) -> Option<Elf> {
        if data.get(..6)? != b"\x7fELF\x01\x01" {
            return None;
        }
        let (shoff, n, strndx) =
            (u32le(&data, 0x20)? as usize, u16le(&data, 0x30)? as usize, u16le(&data, 0x32)? as usize);
        let sh = |i: usize, f: usize| u32le(&data, shoff + i * 40 + f * 4);
        let str_off = sh(strndx, 4)? as usize;
        let (mut sections, mut symbols) = (Vec::new(), Vec::new());
        for i in 0..n {
            sections.push(Section {
                name: name(&data, str_off + sh(i, 0)? as usize)?,
                addr: sh(i, 3)?,
                size: sh(i, 5)?,
                off: sh(i, 4)?,
                alloc: sh(i, 2)? & 2 != 0,
                nobits: sh(i, 1)? == 8,
            });
            if sh(i, 1)? == 2 {
                let strs = sh(sh(i, 6)? as usize, 4)? as usize;
                let (off, size) = (sh(i, 4)? as usize, sh(i, 5)? as usize);
                for o in (off..off + size).step_by(16) {
                    symbols.push((name(&data, strs + u32le(&data, o)? as usize)?, u32le(&data, o + 4)?));
                }
            }
        }
        Some(Elf { sections, symbols, data })
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.name == name)
    }
    pub fn bytes(&self, s: &Section) -> Option<&[u8]> {
        self.data.get(s.off as usize..(s.off + s.size) as usize)
    }
    pub fn symbol(&self, name: &str) -> Option<u32> {
        self.symbols.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
}
