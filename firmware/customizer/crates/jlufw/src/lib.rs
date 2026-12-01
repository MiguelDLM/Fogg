//! `jlufw` — clean-room core for reading and writing JieLi `.ufw` firmware containers
//! (JL701N / AC701N / br28 family), plus the `flash.bin` internal filesystem.
//!
//! Everything here was derived from observing firmware files and the behaviour of the
//! official packaging tools; no vendor source code is used. See
//! `firmware/README.md` and `firmware/CUSTOMIZER_FEASIBILITY.md`.

pub mod cipher;
pub mod crc;
pub mod dial;
pub mod fapp;
pub mod fpatch;
pub mod fw_ui;
pub mod res;
pub mod uipack;
pub mod view;

use std::io;
use std::path::Path;

use cipher::{enc_blocks, xor_key};
use crc::crc16;

/// Key used for the (unencrypted-chip) container tables and headers.
pub const HDR_KEY: u16 = 0xFFFF;
/// Chip key observed on the Kronos Thunder / Quantum images; used as a fallback.
pub const DEFAULT_CHIPKEY: u16 = 0xB165;
/// Size of one UFW directory entry.
pub const UFW_ENT: usize = 0x50;

/// Members stored verbatim (not address-keyed) inside the container.
pub const RAW_MEMBERS: [&str; 4] = ["flash.bin", "ota.bin", "tail.bin", "info.log"];

fn is_raw(name: &str) -> bool {
    RAW_MEMBERS.contains(&name)
}

fn u16le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

/// One entry of the top-level UFW directory.
#[derive(Clone, Debug)]
pub struct UfwEntry {
    pub typ: u8,
    pub idx: u16,
    pub dcrc: u16,
    pub off: u32,
    pub len: u32,
    pub padlen: u32,
    pub name: String,
}

/// One entry of a `flash.bin` directory (root or app area).
#[derive(Clone, Debug)]
pub struct DirEntry {
    pub slot: usize,
    pub hcrc: u16,
    pub dcrc: u16,
    pub off: u32,
    pub len: u32,
    pub attr: u8,
    pub idx: u16,
    pub name: String,
}

/// A parsed `.ufw` container.
pub struct Firmware {
    pub raw: Vec<u8>,
    pub hdr: Vec<u8>, // decrypted 64-byte header
    pub chip: String,
    pub total: u32,
    pub count: u16,
    pub hcrc: u16,
    pub lcrc: u16,
    pub entries: Vec<UfwEntry>,
}

impl Firmware {
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Firmware> {
        Ok(Firmware::parse(std::fs::read(path)?))
    }

    pub fn parse(raw: Vec<u8>) -> Firmware {
        let hdr = xor_key(&raw[..64], HDR_KEY);
        let hcrc = u16le(&hdr[0..2]);
        let lcrc = u16le(&hdr[2..4]);
        let total = u32le(&hdr[4..8]);
        let count = (u32le(&hdr[8..12]) & 0xFFFF) as u16;
        let chip = cstr(&hdr[16..24]);
        let mut entries = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            let o = 0x40 + i * UFW_ENT;
            let e = xor_key(&raw[o..o + UFW_ENT], HDR_KEY);
            entries.push(UfwEntry {
                typ: e[0],
                idx: u16le(&e[2..4]),
                dcrc: u16le(&e[4..6]),
                off: u32le(&e[8..12]),
                len: u32le(&e[12..16]),
                padlen: u32le(&e[16..20]),
                name: cstr(&e[0x40..0x50]),
            });
        }
        Firmware { raw, hdr, chip, total, count, hcrc, lcrc, entries }
    }

    pub fn header_crc_ok(&self) -> bool {
        crc16(&self.hdr[2..64], 0) == self.hcrc
    }

    pub fn list_crc_ok(&self) -> bool {
        let n = self.count as usize * UFW_ENT;
        crc16(&self.raw[0x40..0x40 + n], 0) == self.lcrc
    }

    pub fn entry(&self, name: &str) -> Option<&UfwEntry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// Decrypted bytes of a top-level member.
    pub fn member_data(&self, e: &UfwEntry, chipkey: u16) -> Vec<u8> {
        let raw = &self.raw[e.off as usize..(e.off + e.len) as usize];
        if is_raw(&e.name) {
            raw.to_vec()
        } else {
            enc_blocks(raw, chipkey, e.off as usize)
        }
    }

    /// Raw bytes of the `flash.bin` member (it is stored verbatim).
    pub fn flash_bytes(&self) -> Option<Vec<u8>> {
        let e = self.entry("flash.bin")?;
        Some(self.raw[e.off as usize..(e.off + e.len) as usize].to_vec())
    }

    /// Locate the app area (`attr 0x81` root entry) and brute-force the chip key.
    /// Returns `(app_base, chipkey)`.
    pub fn detect_app_and_key(&self) -> Option<(usize, u16)> {
        let flash = self.flash_bytes()?;
        let roots: Vec<u32> = parse_dir(&flash, 0x20, None)
            .into_iter()
            .filter(|d| d.attr == 0x81)
            .map(|d| d.off)
            .collect();
        for base in roots {
            let base = base as usize;
            if base + 32 > flash.len() {
                continue;
            }
            for k in 0u32..=0xFFFF {
                let dec = enc_blocks(&flash[base..base + 32], k as u16, 0);
                if dec[16..].starts_with(b"app_area_head")
                    && crc16(&dec[2..32], 0) == u16le(&dec[0..2])
                {
                    return Some((base, k as u16));
                }
            }
        }
        None
    }

    /// Decrypted application area (code, then internal resources).
    pub fn app_area(&self, chipkey: u16) -> Option<Vec<u8>> {
        let (base, _) = self.detect_app_and_key()?;
        let flash = self.flash_bytes()?;
        Some(enc_blocks(&flash[base..], chipkey, 0))
    }

    /// Items of the internal `res/config.dat` (device configuration: UI pack version, ids…).
    pub fn config_items(&self, chipkey: u16) -> Vec<(String, Vec<u8>)> {
        let Some(area) = self.app_area(chipkey) else { return Vec::new() };
        config_items(&area)
    }

    /// The chip key, detected if possible, otherwise [`DEFAULT_CHIPKEY`].
    pub fn chipkey(&self) -> u16 {
        self.detect_app_and_key().map(|(_, k)| k).unwrap_or(DEFAULT_CHIPKEY)
    }
}

/// One top-level member in an [`UnpackReport`].
#[derive(Clone, Debug)]
pub struct MemberReport {
    pub name: String,
    pub typ: u8,
    pub off: u32,
    pub len: u32,
    pub crc_ok: bool,
}

/// One `flash.bin` file in an [`UnpackReport`].
#[derive(Clone, Debug)]
pub struct FileReport {
    pub area: &'static str, // "flash" or "app"
    pub name: String,
    pub attr: u8,
    pub off: u32,
    pub len: u32,
    pub crc_ok: Option<bool>, // None = not a data file (directory/reserved) or not checked
}

/// Structured result of analysing (and optionally extracting) a firmware.
pub struct UnpackReport {
    pub chip: String,
    pub total: u32,
    pub file_len: usize,
    pub count: u16,
    pub header_crc_ok: bool,
    pub list_crc_ok: bool,
    pub chipkey: u16,
    pub app_base: usize,
    pub members: Vec<MemberReport>,
    pub flash_files: Vec<FileReport>,
    pub app_files: Vec<FileReport>,
}

impl Firmware {
    /// Analyse the firmware (verify every CRC, list the filesystem) without writing anything.
    pub fn analyze(&self, chipkey: u16) -> io::Result<UnpackReport> {
        self.build(chipkey, None)
    }

    /// Analyse and extract into `out/{ufw,flash,app}/`.
    pub fn unpack_to(&self, out: &Path, chipkey: u16) -> io::Result<UnpackReport> {
        self.build(chipkey, Some(out))
    }

    fn build(&self, chipkey: u16, out: Option<&Path>) -> io::Result<UnpackReport> {
        if let Some(d) = out {
            for sub in ["ufw", "flash", "app"] {
                std::fs::create_dir_all(d.join(sub))?;
            }
        }
        let mut members = Vec::new();
        for e in &self.entries {
            let data = self.member_data(e, chipkey);
            members.push(MemberReport {
                name: e.name.clone(),
                typ: e.typ,
                off: e.off,
                len: e.len,
                crc_ok: crc16(&data, 0) == e.dcrc,
            });
            if let Some(d) = out {
                std::fs::write(d.join("ufw").join(&e.name), &data)?;
            }
        }

        let flash = self.flash_bytes().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "no flash.bin member")
        })?;
        let mut app_base = 0usize;
        let mut flash_files = Vec::new();
        for d in parse_dir(&flash, 0x20, None) {
            if d.attr == 0x81 {
                app_base = d.off as usize;
                flash_files.push(FileReport {
                    area: "flash",
                    name: d.name,
                    attr: d.attr,
                    off: d.off,
                    len: d.len,
                    crc_ok: None,
                });
                continue;
            }
            let (end, fits) = (d.off as usize + d.len as usize, d.off as usize + d.len as usize <= flash.len());
            let crc_ok = if fits {
                let data = &flash[d.off as usize..end];
                if let Some(dir) = out {
                    std::fs::write(dir.join("flash").join(&d.name), data)?;
                }
                Some(crc16(data, 0) == d.dcrc)
            } else {
                None
            };
            flash_files.push(FileReport { area: "flash", name: d.name, attr: d.attr, off: d.off, len: d.len, crc_ok });
        }

        let mut app_files = Vec::new();
        for d in parse_dir(&flash, app_base, Some(chipkey)) {
            let abs = app_base + d.off as usize;
            let crc_ok = if d.attr == 0x82 && abs + d.len as usize <= flash.len() {
                let data = enc_blocks(&flash[abs..abs + d.len as usize], chipkey, d.off as usize);
                if let Some(dir) = out {
                    std::fs::write(dir.join("app").join(&d.name), &data)?;
                }
                Some(crc16(&data, 0) == d.dcrc)
            } else {
                None
            };
            app_files.push(FileReport { area: "app", name: d.name, attr: d.attr, off: d.off, len: d.len, crc_ok });
        }

        Ok(UnpackReport {
            chip: self.chip.clone(),
            total: self.total,
            file_len: self.raw.len(),
            count: self.count,
            header_crc_ok: self.header_crc_ok(),
            list_crc_ok: self.list_crc_ok(),
            chipkey,
            app_base,
            members,
            flash_files,
            app_files,
        })
    }
}

/// Code-size budget of the app area (where new/rebuilt `app.bin` must fit).
pub struct Budget {
    pub app_slot: u32,     // size of the app.bin member (the hard cap for a new app.bin)
    pub app_used: u32,     // bytes before the trailing 0xFF padding in the current app.bin
    pub app_free: u32,     // app_slot - app_used (0xFF padding available inside the slot)
    pub area_len: u32,     // app_area_head declared length (code + internal resources)
    pub vm_off: Option<u32>, // app-area offset where the VM (user data) partition starts
}

impl Firmware {
    /// Compute the app-area code budget. `new_app_len`, if given, is checked against the slot.
    pub fn budget(&self, chipkey: u16) -> Option<Budget> {
        let flash = self.flash_bytes()?;
        let app_base = parse_dir(&flash, 0x20, None)
            .into_iter()
            .find(|d| d.attr == 0x81)?
            .off as usize;
        let files = parse_dir(&flash, app_base, Some(chipkey));
        let app = files.iter().find(|d| d.name == "app.bin" && d.attr == 0x82)?;
        let head = files.iter().find(|d| d.attr == 0x83);
        let vm = files.iter().find(|d| d.attr == 0x12 || d.name == "VM");
        let data = self.file_bytes("app", "app.bin", chipkey)?;
        let used = {
            let mut k = data.len();
            while k > 0 && data[k - 1] == 0xFF {
                k -= 1;
            }
            k as u32
        };
        Some(Budget {
            app_slot: app.len,
            app_used: used,
            app_free: app.len.saturating_sub(used),
            area_len: head.map(|h| h.len).unwrap_or(0),
            vm_off: vm.map(|v| v.off),
        })
    }

    /// Decrypted bytes of a node identified by `area` ("ufw" | "flash" | "app") and `name`.
    pub fn file_bytes(&self, area: &str, name: &str, chipkey: u16) -> Option<Vec<u8>> {
        match area {
            "ufw" => {
                let e = self.entry(name)?;
                Some(self.member_data(e, chipkey))
            }
            "flash" | "app" => {
                let flash = self.flash_bytes()?;
                let app_base = parse_dir(&flash, 0x20, None)
                    .into_iter()
                    .find(|d| d.attr == 0x81)
                    .map(|d| d.off as usize)
                    .unwrap_or(0);
                if area == "flash" {
                    let d = parse_dir(&flash, 0x20, None).into_iter().find(|d| d.name == name)?;
                    let s = d.off as usize;
                    let e = s.checked_add(d.len as usize)?;
                    flash.get(s..e).map(|sl| sl.to_vec())
                } else {
                    let d = parse_dir(&flash, app_base, Some(chipkey)).into_iter().find(|d| d.name == name)?;
                    let abs = app_base.checked_add(d.off as usize)?;
                    let end = abs.checked_add(d.len as usize)?;
                    flash.get(abs..end).map(|sl| enc_blocks(sl, chipkey, d.off as usize))
                }
            }
            _ => None,
        }
    }
}

/// Parse a 32-byte-entry directory from `img` starting at `base`.
/// `chipkey = None` means the root directory (fixed key 0xFFFF); `Some(k)` means an
/// address-keyed directory (addresses relative to `base`).
pub fn parse_dir(img: &[u8], base: usize, chipkey: Option<u16>) -> Vec<DirEntry> {
    let mut out = Vec::new();
    for i in 0..64usize {
        let o = base + i * 32;
        if o + 32 > img.len() {
            break;
        }
        let e = match chipkey {
            None => xor_key(&img[o..o + 32], HDR_KEY),
            Some(k) => enc_blocks(&img[o..o + 32], k, o - base),
        };
        let name_bytes = &e[16..32];
        let nlen = name_bytes.iter().position(|&c| c == 0).unwrap_or(16);
        if nlen == 0 || !name_bytes[..nlen].iter().all(|&c| (32..127).contains(&c)) {
            break;
        }
        out.push(DirEntry {
            slot: i,
            hcrc: u16le(&e[0..2]),
            dcrc: u16le(&e[2..4]),
            off: u32le(&e[4..8]),
            len: u32le(&e[8..12]),
            attr: e[12],
            idx: u16le(&e[14..16]),
            name: String::from_utf8_lossy(&name_bytes[..nlen]).into_owned(),
        });
    }
    out
}

/// Write an address-keyed 32-byte directory entry back into `img`, fixing its hcrc.
fn put_entry_addr(img: &mut [u8], base: usize, slot: usize, mut entry: Vec<u8>, chipkey: u16) {
    let hc = crc16(&entry[2..32], 0);
    entry[0..2].copy_from_slice(&hc.to_le_bytes());
    let o = base + slot * 32;
    let enc = enc_blocks(&entry, chipkey, o - base);
    img[o..o + 32].copy_from_slice(&enc);
}

fn read_optional(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Result of a pack operation.
pub struct PackResult {
    pub out_len: usize,
    pub changed: Vec<String>,
}

/// Rebuild a `.ufw` from the original image plus the (possibly edited) files of an
/// unpack directory. In-place only: every replaced file must keep its exact size.
///
/// Mirrors the reference Python tool and is validated by a byte-identical round trip.
pub fn pack(orig: &Path, src: &Path, out: &Path, chipkey: u16) -> io::Result<PackResult> {
    let (u, changed) = pack_bytes(std::fs::read(orig)?, &|rel: &str| read_optional(&src.join(rel)), chipkey)?;
    std::fs::write(out, &u)?;
    Ok(PackResult { out_len: u.len(), changed })
}

/// [`pack`] in memory with only `app.bin` replaced: what `jlufw mod build` writes, and what a Fogg
/// patch rebuilds on the phone ([`crate::fpatch`]).
pub fn repack_app(orig: &[u8], new_app: &[u8], chipkey: u16) -> io::Result<Vec<u8>> {
    let app = new_app.to_vec();
    pack_bytes(orig.to_vec(), &|rel: &str| (rel == "app/app.bin").then(|| app.clone()), chipkey).map(|r| r.0)
}

/// The packing itself: `get("flash/…" | "app/…" | "ufw/…")` gives a replacement file, if any.
fn pack_bytes(mut u: Vec<u8>, get: &dyn Fn(&str) -> Option<Vec<u8>>, chipkey: u16) -> io::Result<(Vec<u8>, Vec<String>)> {
    let mut hdr = xor_key(&u[..64], HDR_KEY);
    let count = (u32le(&hdr[8..12]) & 0xFFFF) as usize;

    // Decrypt all UFW entries into editable buffers.
    let mut ents: Vec<Vec<u8>> = (0..count)
        .map(|i| xor_key(&u[0x40 + i * UFW_ENT..0x40 + (i + 1) * UFW_ENT], HDR_KEY))
        .collect();
    let name_of = |e: &[u8]| cstr(&e[0x40..0x50]);

    // --- flash.bin ------------------------------------------------------------
    let fe = ents
        .iter()
        .find(|e| name_of(e) == "flash.bin")
        .cloned()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no flash.bin member"))?;
    let f_off = u32le(&fe[8..12]) as usize;
    let f_len = u32le(&fe[12..16]) as usize;
    let mut flash = u[f_off..f_off + f_len].to_vec();

    let mut changed: Vec<String> = Vec::new();

    // Root directory (fixed key): refuse edits — the root list CRC is not modelled yet.
    let mut app_base = 0usize;
    for d in parse_dir(&flash, 0x20, None) {
        if d.attr == 0x81 {
            app_base = d.off as usize;
            continue;
        }
        if let Some(new) = get(&format!("flash/{}", d.name)) {
            let old = &flash[d.off as usize..(d.off + d.len) as usize];
            if new != old {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("flash/{}: editing root-directory files is not supported yet", d.name),
                ));
            }
        }
    }

    // --- app area (address-keyed) --------------------------------------------
    let app_files = parse_dir(&flash, app_base, Some(chipkey));
    for d in &app_files {
        if d.attr != 0x82 {
            continue;
        }
        let new = match get(&format!("app/{}", d.name)) {
            Some(n) => n,
            None => continue,
        };
        if new.len() != d.len as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("app/{}: size {:#x} != original {:#x} (in-place only)", d.name, new.len(), d.len),
            ));
        }
        let abs = app_base + d.off as usize;
        let old = enc_blocks(&flash[abs..abs + d.len as usize], chipkey, d.off as usize);
        if new == old {
            continue;
        }
        let enc = enc_blocks(&new, chipkey, d.off as usize);
        flash[abs..abs + d.len as usize].copy_from_slice(&enc);
        // update that directory entry's data CRC
        let eo = app_base + d.slot * 32;
        let mut entry = enc_blocks(&flash[eo..eo + 32], chipkey, d.slot * 32);
        entry[2..4].copy_from_slice(&crc16(&new, 0).to_le_bytes());
        put_entry_addr(&mut flash, app_base, d.slot, entry, chipkey);
        changed.push(format!("app/{}", d.name));
    }

    if !changed.is_empty() {
        // app_area_head.dcrc = CRC16 of the decrypted area [0x20, area_len)
        let head = enc_blocks(&flash[app_base..app_base + 32], chipkey, 0);
        let area_len = u32le(&head[8..12]) as usize;
        let area = enc_blocks(&flash[app_base..app_base + area_len], chipkey, 0);
        let mut head = head;
        head[2..4].copy_from_slice(&crc16(&area[0x20..area_len], 0).to_le_bytes());
        put_entry_addr(&mut flash, app_base, 0, head, chipkey);
    }

    // --- UFW members ----------------------------------------------------------
    for e in ents.iter_mut() {
        let name = name_of(e);
        let off = u32le(&e[8..12]) as usize;
        let ln = u32le(&e[12..16]) as usize;
        let data: Vec<u8> = if name == "flash.bin" {
            flash.clone()
        } else {
            let raw_old = u[off..off + ln].to_vec();
            let old = if is_raw(&name) { raw_old } else { enc_blocks(&raw_old, chipkey, off) };
            match get(&format!("ufw/{}", name)) {
                Some(new) => {
                    if new.len() != ln {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!("ufw/{}: size {:#x} != original {:#x} (in-place only)", name, new.len(), ln),
                        ));
                    }
                    if new != old {
                        changed.push(format!("ufw/{}", name));
                    }
                    new
                }
                None => old,
            }
        };
        let stored = if is_raw(&name) { data.clone() } else { enc_blocks(&data, chipkey, off) };
        u[off..off + ln].copy_from_slice(&stored);
        e[4..6].copy_from_slice(&crc16(&data, 0).to_le_bytes());
    }

    // --- tables and header ----------------------------------------------------
    for (i, e) in ents.iter().enumerate() {
        let enc = xor_key(e, HDR_KEY);
        u[0x40 + i * UFW_ENT..0x40 + (i + 1) * UFW_ENT].copy_from_slice(&enc);
    }
    let lcrc = crc16(&u[0x40..0x40 + count * UFW_ENT], 0);
    hdr[2..4].copy_from_slice(&lcrc.to_le_bytes());
    let hc = crc16(&hdr[2..64], 0);
    hdr[0..2].copy_from_slice(&hc.to_le_bytes());
    let enc_hdr = xor_key(&hdr, HDR_KEY);
    u[..64].copy_from_slice(&enc_hdr);
    Ok((u, changed))
}

/// Pad a compiled `app.bin` with `0xFF` up to `slot_len` so it fits an in-place `.ufw` slot.
pub fn pad_app_bin(data: &[u8], slot_len: usize) -> io::Result<Vec<u8>> {
    if data.len() > slot_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("app.bin ({} B) exceeds slot ({} B)", data.len(), slot_len),
        ));
    }
    let mut out = Vec::with_capacity(slot_len);
    out.extend_from_slice(data);
    out.resize(slot_len, 0xFF);
    Ok(out)
}

/// Status of a file in a firmware diff.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffStatus {
    Same,
    Diff,
    AOnly,
    BOnly,
}

/// One row in a firmware diff table.
#[derive(Clone, Debug)]
pub struct DiffRow {
    pub name: String,
    pub status: DiffStatus,
    pub a: Option<(u32, u16)>,
    pub b: Option<(u32, u16)>,
}

/// Complete comparison between two `.ufw` images.
#[derive(Clone, Debug)]
pub struct DiffReport {
    pub a_chip: String,
    pub a_key: u16,
    pub a_total: u32,
    pub b_chip: String,
    pub b_key: u16,
    pub b_total: u32,
    pub ufw_members: Vec<DiffRow>,
    pub app_files: Vec<DiffRow>,
}

fn diff_area(a: &[(String, u32, u16)], b: &[(String, u32, u16)]) -> Vec<DiffRow> {
    let names: std::collections::BTreeSet<&String> =
        a.iter().map(|x| &x.0).chain(b.iter().map(|x| &x.0)).collect();
    names
        .into_iter()
        .map(|n| {
            let ea = a.iter().find(|x| &x.0 == n).map(|x| (x.1, x.2));
            let eb = b.iter().find(|x| &x.0 == n).map(|x| (x.1, x.2));
            let status = match (ea, eb) {
                (Some(x), Some(y)) if x == y => DiffStatus::Same,
                (Some(_), Some(_)) => DiffStatus::Diff,
                (Some(_), None) => DiffStatus::AOnly,
                (None, Some(_)) => DiffStatus::BOnly,
                (None, None) => unreachable!(),
            };
            DiffRow { name: n.clone(), status, a: ea, b: eb }
        })
        .collect()
}

/// Compare two `.ufw` containers across UFW members and `app` area files.
pub fn diff_firmwares(a: &Firmware, b: &Firmware) -> io::Result<DiffReport> {
    let ka = a.chipkey();
    let kb = b.chipkey();
    let ra = a.analyze(ka)?;
    let rb = b.analyze(kb)?;

    let memx = |f: &Firmware, r: &UnpackReport| -> Vec<(String, u32, u16)> {
        r.members
            .iter()
            .map(|m| {
                let bytes = f.file_bytes("ufw", &m.name, r.chipkey).unwrap_or_default();
                (m.name.clone(), m.len, crc16(&bytes, 0))
            })
            .collect()
    };
    let appx = |f: &Firmware, r: &UnpackReport| -> Vec<(String, u32, u16)> {
        r.app_files
            .iter()
            .map(|x| {
                let bytes = f.file_bytes("app", &x.name, r.chipkey).unwrap_or_default();
                (x.name.clone(), x.len, crc16(&bytes, 0))
            })
            .collect()
    };

    Ok(DiffReport {
        a_chip: ra.chip.clone(),
        a_key: ka,
        a_total: ra.total,
        b_chip: rb.chip.clone(),
        b_key: kb,
        b_total: rb.total,
        ufw_members: diff_area(&memx(a, &ra), &memx(b, &rb)),
        app_files: diff_area(&appx(a, &ra), &appx(b, &rb)),
    })
}

/// One watch capability/app detected in `app.bin`.
#[derive(Clone, Debug)]
pub struct FeatureHit {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub sdk_hint: &'static str,
    pub present: bool,
    pub matched_token: Option<&'static str>,
}

/// Summary of watch features and metadata scanned from `app.bin`.
#[derive(Clone, Debug, Default)]
pub struct AppFeatureSummary {
    pub has_ble_rcsp: bool,
    pub features: Vec<FeatureHit>,
    pub version_hints: Vec<String>,
}

fn contains_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == b.to_ascii_lowercase()))
}

/// Scan a decrypted `app.bin` for known watch features, apps, and connectivity stacks.
pub fn scan_app_features(app_bytes: &[u8]) -> AppFeatureSummary {
    struct Spec {
        id: &'static str,
        label: &'static str,
        category: &'static str,
        sdk_hint: &'static str,
        tokens: &'static [&'static str],
    }

    const SPECS: &[Spec] = &[
        Spec { id: "rcsp", label: "BLE / RCSP OTA", category: "Conectividad", sdk_hint: "smartbox / RCSP_MODE_EN", tokens: &["rcsp", "smartbox", "JL_RCSP"] },
        Spec { id: "bt_audio", label: "Llamadas / Audio BT", category: "Conectividad", sdk_hint: "bt_emitter / a2dp / hfp", tokens: &["a2dp", "hfp", "avrcp", "esco"] },
        Spec { id: "ancs", label: "Notificaciones", category: "Conectividad", sdk_hint: "ui/notice + ANCS", tokens: &["ancs", "whatsapp", "notice", "msg_"] },
        Spec { id: "dial", label: "Esferas (Watchface)", category: "UI / Reloj", sdk_hint: "ui/watch + dial", tokens: &["dial", "watch", "standby_dial"] },
        Spec { id: "hr", label: "Ritmo Cardíaco", category: "Salud", sdk_hint: "hr_sensor / VC30F / hrs3603", tokens: &["hrvc30f", "hrs3603", "hrs3300", "heart_rate", "hr_sensor"] },
        Spec { id: "spo2", label: "Oxígeno (SpO2)", category: "Salud", sdk_hint: "ui/oxygen", tokens: &["spo2", "oxygen"] },
        Spec { id: "sleep", label: "Sueño", category: "Salud", sdk_hint: "sport_data/sleep", tokens: &["sleep", "detectfallasleep"] },
        Spec { id: "sport", label: "Deporte / Pasos", category: "Deporte", sdk_hint: "ui/sport_info + gSensor", tokens: &["workout", "sport", "gsensor", "sc7a20"] },
        Spec { id: "gps", label: "GPS / AGPS", category: "Deporte", sdk_hint: "UC6228 / AGPS", tokens: &["uc6228", "agps", "workoutwaitgps", "gps"] },
        Spec { id: "music", label: "Control de Música", category: "Apps", sdk_hint: "ui/music", tokens: &["musiccontrol", "music_menu", "music"] },
        Spec { id: "weather", label: "Clima / Tiempo", category: "Apps", sdk_hint: "ui/weather", tokens: &["weather"] },
        Spec { id: "alarm", label: "Alarma", category: "Apps", sdk_hint: "ui/alarm", tokens: &["alarm"] },
        Spec { id: "stopwatch", label: "Cronómetro / Timer", category: "Apps", sdk_hint: "ui/stopwatch", tokens: &["stopwatch", "timer"] },
        Spec { id: "flashlight", label: "Linterna", category: "Apps", sdk_hint: "ui/flashlight", tokens: &["flashlight"] },
        Spec { id: "findphone", label: "Buscar Teléfono", category: "Apps", sdk_hint: "ui/findphone", tokens: &["findphone", "find_phone"] },
        Spec { id: "qr", label: "Código QR", category: "Apps", sdk_hint: "ui/qr_code", tokens: &["qrcode", "qr_code"] },
        Spec { id: "breath", label: "Respiración", category: "Salud", sdk_hint: "ui/breath_train", tokens: &["breath"] },
        Spec { id: "compass", label: "Brújula / Altímetro", category: "Sensores", sdk_hint: "ui/altimeter + pressure", tokens: &["altimeter", "compass", "pressure", "bmp280"] },
        Spec { id: "voice", label: "Notas de Voz", category: "Apps", sdk_hint: "ui/voice", tokens: &["voice", "record"] },
        Spec { id: "sos", label: "SOS", category: "Seguridad", sdk_hint: "sos", tokens: &["sos"] },
    ];

    let features: Vec<FeatureHit> = SPECS
        .iter()
        .map(|s| {
            let matched = s.tokens.iter().copied().find(|t| contains_ci(app_bytes, t.as_bytes()));
            FeatureHit {
                id: s.id,
                label: s.label,
                category: s.category,
                sdk_hint: s.sdk_hint,
                present: matched.is_some(),
                matched_token: matched,
            }
        })
        .collect();

    let has_ble_rcsp = features.iter().any(|f| f.id == "rcsp" && f.present);

    // Collect short printable version/product hints.
    let mut version_hints = Vec::new();
    let mut cur = Vec::new();
    for &b in app_bytes {
        if (32..127).contains(&b) {
            cur.push(b);
        } else {
            if cur.len() >= 6 && cur.len() <= 64 {
                if let Ok(s) = std::str::from_utf8(&cur) {
                    if s.contains("Kronos")
                        || s.contains("JL701")
                        || s.contains("AC701")
                        || s.contains("FOGG-")
                        || s.contains("V00")
                        || s.contains("SDK")
                    {
                        if !version_hints.iter().any(|x| x == s) && version_hints.len() < 12 {
                            version_hints.push(s.to_string());
                        }
                    }
                }
            }
            cur.clear();
        }
    }

    AppFeatureSummary { has_ble_rcsp, features, version_hints }
}

/// See [`Firmware::config_items`].
pub fn config_items(area: &[u8]) -> Vec<(String, Vec<u8>)> {
    let u32at = |b: &[u8], o: usize| b.get(o..o + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize);
    for at in area.windows(4).enumerate().filter(|(_, w)| *w == b"JCRT").map(|(i, _)| i) {
        let f = &area[at..];
        let n = f.get(12..14).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let mut out = Vec::new();
        for i in 0..n {
            let Some(h) = f.get(32 + i * 32..64 + i * 32) else { break };
            let name: Vec<u8> = h[16..].iter().copied().take_while(|c| (32..127).contains(c)).collect();
            let (Some(off), Some(len)) = (u32at(h, 4), u32at(h, 8)) else { break };
            let Some(v) = f.get(off..off + len) else { break };
            out.push((String::from_utf8_lossy(&name).into_owned(), v.to_vec()));
        }
        if n > 0 && out.len() == n {
            return out;
        }
    }
    Vec::new()
}

/// Replace all occurrences of an ASCII string `find` in `data` with `replace` in-place
/// (zero-padded if `replace` is shorter than `find`, keeping exact binary length).
/// Returns the number of replacements made.
pub fn patch_string_inplace(data: &mut [u8], find: &str, replace: &str) -> io::Result<usize> {
    if find.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "la cadena a buscar no puede estar vacía"));
    }
    let fb = find.as_bytes();
    let rb = replace.as_bytes();
    if rb.len() > fb.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("el reemplazo ({} B) no puede ser más largo que el original ({} B)", rb.len(), fb.len()),
        ));
    }
    let mut padded = vec![0u8; fb.len()];
    padded[..rb.len()].copy_from_slice(rb);

    let mut count = 0usize;
    let mut i = 0usize;
    while i + fb.len() <= data.len() {
        if &data[i..i + fb.len()] == fb {
            data[i..i + fb.len()].copy_from_slice(&padded);
            count += 1;
            i += fb.len();
        } else {
            i += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_xmodem_known_vector() {
        // CRC-16/XMODEM of "123456789" is 0x31C3.
        assert_eq!(crc16(b"123456789", 0), 0x31C3);
    }

    #[test]
    fn xor_key_is_involutive() {
        let data = b"the quick brown fox jumps over the lazy dog";
        let enc = xor_key(data, 0xB165);
        let dec = xor_key(&enc, 0xB165);
        assert_eq!(&dec, data);
        assert_ne!(&enc, data);
    }

    #[test]
    fn enc_blocks_roundtrips_across_block_boundaries() {
        let data: Vec<u8> = (0..200u32).map(|i| (i * 7 + 3) as u8).collect();
        for addr in [0usize, 5, 32, 37, 64, 100] {
            let enc = enc_blocks(&data, 0xB165, addr);
            let dec = enc_blocks(&enc, 0xB165, addr);
            assert_eq!(dec, data, "addr={addr}");
        }
    }

    #[test]
    fn pad_app_bin_pads_or_rejects_oversize() {
        let padded = pad_app_bin(&[1, 2, 3], 6).unwrap();
        assert_eq!(padded, vec![1, 2, 3, 0xFF, 0xFF, 0xFF]);
        assert!(pad_app_bin(&[1, 2, 3, 4], 3).is_err());
    }

    #[test]
    fn scan_app_features_detects_tokens() {
        let blob = b"JL701N_Kronos_V006\0smartbox_rcsp\0hrVc30fIntHandle\0windowWeather";
        let summary = scan_app_features(blob);
        assert!(summary.has_ble_rcsp);
        assert!(summary.features.iter().any(|f| f.id == "hr" && f.present));
        assert!(summary.features.iter().any(|f| f.id == "weather" && f.present));
        assert!(!summary.version_hints.is_empty());
    }

    #[test]
    fn patch_string_inplace_keeps_length_and_pads_nulls() {
        let mut buf = b"hdr_Kronos_Thunder_V006_tail".to_vec();
        let n = patch_string_inplace(&mut buf, "Kronos_Thunder_V006", "Fogg_Custom").unwrap();
        assert_eq!(n, 1);
        assert_eq!(buf.len(), 28);
        assert_eq!(&buf[4..15], b"Fogg_Custom");
        assert_eq!(&buf[15..23], &[0u8; 8]);
        assert!(patch_string_inplace(&mut buf, "hdr", "too_long_str").is_err());
    }

    #[test]
    fn file_bytes_does_not_panic_on_app_dir_head_or_reserved() {
        let p = Path::new("../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw");
        if !p.exists() {
            return;
        }
        let fw = Firmware::open(p).unwrap();
        let k = fw.chipkey();
        assert!(fw.file_bytes("flash", "app_dir_head", k).is_none());
        assert!(fw.file_bytes("app", "app_area_head", k).is_none());
        assert!(fw.file_bytes("app", "VM", k).is_none());
        let app = fw.file_bytes("app", "app.bin", k).expect("app.bin");

        // The UI pack this firmware insists on.
        let cfg = fw.config_items(k);
        let v = cfg.iter().find(|(n, _)| n == "ui_pack_version").expect("ui_pack_version");
        assert!(v.1.starts_with(b"0.0.1_20240330_172129"));

        // Verify real UI extraction from app.bin
        let ui = fw_ui::extract_firmware_ui(&app);
        assert!(ui.valid);
        assert_eq!(ui.main_menu.len(), 26);
        assert_eq!(ui.tools_menu.len(), 4);
        assert_eq!(ui.settings_menu.len(), 10);
        assert_eq!(ui.swipe_cards.len(), 9);
        assert_eq!(ui.menu_styles.len(), 5);
        assert_eq!(ui.notifications.len(), 24);
        assert_eq!(ui.workouts.len(), 106); // 108 slots, two of them empty
        assert_eq!(ui.windows.len(), 133);
        let qr = ui.settings_menu.iter().find(|e| e.title_en == "App QR code").unwrap();
        assert_eq!(qr.window_ram_va, Some(0x151FB4));
        // Every icon slot holds a real external descriptor of the right size.
        for (list, w) in [(&ui.settings_menu, 80..=96), (&ui.tools_menu, 88..=88), (&ui.notifications, 46..=46),
                          (&ui.workouts, 100..=100), (&ui.swipe_cards, 80..=80), (&ui.main_menu, 80..=80)] {
            for o in list.iter().filter_map(|e| e.icon_desc_off) {
                let d = ui.external_descriptors.iter().find(|d| d.desc_off == o).expect("icon");
                assert!(w.contains(&d.w), "{o:#x} {}x{}", d.w, d.h);
            }
        }
        // Reordering moves the action together with the title; label-only lists are refused.
        let mut m = app.clone();
        fw_ui::swap_menu_entries_inplace(&mut m, &ui.settings_menu[0], &ui.settings_menu[8]).unwrap();
        let sw = fw_ui::extract_firmware_ui(&m);
        assert_eq!(sw.settings_menu[0].title_en, "App QR code");
        assert_eq!(sw.settings_menu[0].window_ram_va, Some(0x151FB4));
        assert!(fw_ui::swap_menu_entries_inplace(&mut m, &ui.main_menu[0], &ui.main_menu[1]).is_err());
        assert_eq!(ui.embedded_images.len(), 21);
        assert_eq!(ui.external_descriptors.len(), 2039);
        // The first descriptor is the first image of the pack.
        let d = ui.external_descriptors.iter().min_by_key(|d| d.ext_offset).unwrap();
        assert_eq!((d.ext_offset, d.w, d.h, d.size), (0x50, 22, 30, 0x494));
        assert_eq!(ui.calc_keypad, "789/456*123-.0=+");
        assert!(ui.main_menu.iter().any(|e| e.title_en == "Stock Market" && e.title_es == "Bolsa de Valores"));
        assert!(ui.tools_menu.iter().any(|e| e.title_en == "Calculator" && e.title_es == "Calculadora"));
        assert!(ui.tools_menu.iter().any(|e| e.title_en == "Calendar" && e.title_es == "Calendario"));
        assert!(ui.tools_menu.iter().any(|e| e.title_en == "World Clock" && e.title_es == "Reloj mundial"));
    }

    #[test]
    fn dial_7242_layers() {
        let p = Path::new("../../../AM05_Kronos Thunder_7242.bin");
        if !p.exists() {
            return;
        }
        let bytes = std::fs::read(p).unwrap();
        let d = dial::Dial::parse(&bytes).expect("parse 7242.bin");
        assert_eq!(d.layers.len(), 14);
        assert!(d.layers.iter().all(|l| l.imgs.len() == l.frames as usize));
        let at = |k: u8| d.layers.iter().find(|l| l.kind == k).unwrap();
        // Hours / minutes are left-aligned two-digit strips around the colon.
        assert_eq!((at(0x09).x, at(0x09).w, at(0x0A).x), (9, 104, 249));
        let colon = at(0x16);
        assert_eq!(dial::aligned_x(colon.x, colon.w as i32, 10), 217);

        let img = d.render(23, 56, 30);
        assert_eq!(img.w, 466);
        assert_eq!(img.h, 466);
    }
}
