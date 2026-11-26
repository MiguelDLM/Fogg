//! UI resource packs (`UI\0`) — the external-flash image bank of the watch.
//!
//! The pack is a flat, 4-byte-aligned sequence of images with **no index of its own**: the
//! index lives in `app.bin`, as 16-byte descriptors that carry the absolute offset of each
//! image inside the pack (see [`crate::fw_ui`]):
//!
//! ```text
//! { loc:u32, off:u32, w:u16, h:u16, kind:u8, size:u24 }   loc = 0xFFFFFFFF → external flash
//! ```
//!
//! Compressed images are self-describing: they start with `h` row entries
//! `{ off_lo:u16, off_hi:5 | len:11 }` (the first one is always `h*4`), followed by one RLE
//! stream per row. That lets us recover every image even without the matching firmware.
//!
//! Header (0x50 bytes): `"UI\0"`, name[16] @0x03, version[5] @0x13, build date @0x18,
//! `0xFF` padding to 0x36, total length u32 @0x38, CRC-16/XMODEM of `[0x40..]` u32 @0x3C.

use std::collections::HashMap;
use std::io;

use crate::crc::crc16;
use crate::dial::Image;

pub const HEADER_LEN: usize = 0x50;
const CRC_FROM: usize = 0x40;

/// Pixel storage of an image. The low nibble `1` = RGB565 family flag; bit 4 = RLE; bit 5 = alpha.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Kind {
    /// 0x01: raw big-endian RGB565.
    Rgb565,
    /// 0x11: row-indexed RLE, RGB565.
    Rgb565Rle,
    /// 0x21: raw `[alpha, hi, lo]` RGBA5658.
    Rgba5658,
    /// 0x31: row-indexed RLE, RGBA5658.
    Rgba5658Rle,
}

impl Kind {
    pub fn from_code(c: u8) -> Option<Kind> {
        Some(match c {
            0x01 => Kind::Rgb565,
            0x11 => Kind::Rgb565Rle,
            0x21 => Kind::Rgba5658,
            0x31 => Kind::Rgba5658Rle,
            _ => return None,
        })
    }
    pub fn code(self) -> u8 {
        match self {
            Kind::Rgb565 => 0x01,
            Kind::Rgb565Rle => 0x11,
            Kind::Rgba5658 => 0x21,
            Kind::Rgba5658Rle => 0x31,
        }
    }
    pub fn bpp(self) -> usize {
        match self {
            Kind::Rgb565 | Kind::Rgb565Rle => 2,
            Kind::Rgba5658 | Kind::Rgba5658Rle => 3,
        }
    }
    /// Bytes per row of an uncompressed image: rows are padded to 4 bytes.
    pub fn stride(self, w: u16) -> usize {
        align4(w as usize * self.bpp())
    }
    pub fn is_rle(self) -> bool {
        matches!(self, Kind::Rgb565Rle | Kind::Rgba5658Rle)
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rgb565 => "RGB565",
            Kind::Rgb565Rle => "RGB565 RLE",
            Kind::Rgba5658 => "RGBA5658",
            Kind::Rgba5658Rle => "RGBA5658 RLE",
        }
    }
}

fn err(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

// ---------------------------------------------------------------- pixel codec

/// Split one row-table entry into `(offset, length)`.
#[inline]
pub fn row_entry(e: u32) -> (usize, usize) {
    (((e & 0xFFFF) | ((e >> 16) & 0x1F) << 16) as usize, (e >> 21) as usize)
}

fn px_to_rgba(p: &[u8], out: &mut [u8]) {
    let (a, hi, lo) = if p.len() == 3 { (p[0], p[1], p[2]) } else { (0xFF, p[0], p[1]) };
    let v = (hi as u16) << 8 | lo as u16;
    let (r, g, b) = ((v >> 11) as u8, ((v >> 5) & 0x3F) as u8, (v & 0x1F) as u8);
    out[0] = r << 3 | r >> 2;
    out[1] = g << 2 | g >> 4;
    out[2] = b << 3 | b >> 2;
    out[3] = a;
}

fn rgba_to_px(p: &[u8], bpp: usize, out: &mut Vec<u8>) {
    // Opaque formats have no alpha channel: flatten over the AMOLED's black.
    let mix = |c: u8| if bpp == 2 { (c as u16 * p[3] as u16 / 255) as u8 } else { c };
    let v = (mix(p[0]) as u16 >> 3) << 11 | (mix(p[1]) as u16 >> 2) << 5 | mix(p[2]) as u16 >> 3;
    if bpp == 3 {
        out.push(p[3]);
    }
    out.push((v >> 8) as u8);
    out.push(v as u8);
}

/// Pixel count of one RLE row, or `None` if the stream is malformed.
fn row_width(d: &[u8], bpp: usize) -> Option<usize> {
    let (mut i, mut n) = (0, 0);
    while i < d.len() {
        let c = d[i];
        let k = (c & 0x7F) as usize;
        if k == 0 {
            return None;
        }
        i += 1 + if c & 0x80 != 0 { bpp } else { bpp * k };
        n += k;
    }
    (i == d.len()).then_some(n)
}

/// Decode an image blob. RLE rows are addressed through the row table, so trailing slack in
/// `blob` is harmless.
pub fn decode(blob: &[u8], w: u16, h: u16, kind: Kind) -> Option<Image> {
    let (wu, hu, bpp) = (w as usize, h as usize, kind.bpp());
    if wu == 0 || hu == 0 {
        return None;
    }
    let mut rgba = vec![0u8; wu * hu * 4];
    if !kind.is_rle() {
        let stride = kind.stride(w);
        let src = blob.get(..stride * hu)?;
        for (row, out) in src.chunks_exact(stride).zip(rgba.chunks_exact_mut(wu * 4)) {
            for (p, o) in row.chunks_exact(bpp).zip(out.chunks_exact_mut(4)) {
                px_to_rgba(p, o);
            }
        }
    } else {
        for y in 0..hu {
            let (off, len) = row_entry(u32le(blob.get(..hu * 4)?, y * 4));
            let d = blob.get(off..off + len)?;
            if row_width(d, bpp)? != wu {
                return None;
            }
            let mut row = rgba[y * wu * 4..(y + 1) * wu * 4].chunks_exact_mut(4);
            let mut i = 0;
            while i < d.len() {
                let (run, k) = (d[i] & 0x80 != 0, (d[i] & 0x7F) as usize);
                i += 1;
                for _ in 0..k {
                    px_to_rgba(&d[i..i + bpp], row.next()?);
                    if !run {
                        i += bpp;
                    }
                }
                if run {
                    i += bpp;
                }
            }
        }
    }
    Some(Image { w: w as u32, h: h as u32, rgba })
}

fn encode_row(px: &[u8], bpp: usize, min_run: usize, out: &mut Vec<u8>) {
    let n = px.len() / bpp;
    let at = |i: usize| &px[i * bpp..(i + 1) * bpp];
    let run_at = |i: usize| {
        let mut r = 1;
        while i + r < n && r < 127 && at(i + r) == at(i) {
            r += 1;
        }
        r
    };
    let mut i = 0;
    while i < n {
        let r = run_at(i);
        if r >= min_run {
            out.push(0x80 | r as u8);
            out.extend_from_slice(at(i));
            i += r;
        } else {
            let s = i;
            while i < n && i - s < 127 && run_at(i) < min_run {
                i += 1;
            }
            out.push((i - s) as u8);
            out.extend_from_slice(&px[s * bpp..i * bpp]);
        }
    }
}

/// Encode an image. Uses the vendor's run threshold (3) unless the tighter one is smaller.
pub fn encode(img: &Image, kind: Kind) -> io::Result<Vec<u8>> {
    let (w, h, bpp) = (img.w as usize, img.h as usize, kind.bpp());
    if w == 0 || h == 0 || img.rgba.len() != w * h * 4 {
        return Err(err("imagen vacía o inconsistente"));
    }
    let mut px = Vec::with_capacity(w * h * bpp);
    for p in img.rgba.chunks_exact(4) {
        rgba_to_px(p, bpp, &mut px);
    }
    if !kind.is_rle() {
        let stride = kind.stride(img.w as u16);
        let mut out = Vec::with_capacity(stride * h);
        for row in px.chunks_exact(w * bpp) {
            out.extend_from_slice(row);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        return Ok(out);
    }
    let build = |min_run| -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; h * 4];
        for y in 0..h {
            let off = out.len();
            encode_row(&px[y * w * bpp..(y + 1) * w * bpp], bpp, min_run, &mut out);
            let len = out.len() - off;
            // 21-bit offset / 11-bit length are hard limits of the row table.
            if off >= 1 << 21 || len >= 1 << 11 {
                return Err(err("imagen demasiado grande para la tabla de filas"));
            }
            let e = (off as u32 & 0xFFFF) | (off as u32 >> 16) << 16 | (len as u32) << 21;
            out[y * 4..y * 4 + 4].copy_from_slice(&e.to_le_bytes());
        }
        Ok(out)
    };
    let (a, b) = (build(3)?, build(2)?);
    Ok(if b.len() < a.len() { b } else { a })
}

// ------------------------------------------------------------------ container

/// One image located inside a pack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub off: usize,
    pub w: u16,
    pub h: u16,
    pub kind: Kind,
    pub size: usize,
}

#[derive(Clone)]
pub struct UiPack {
    pub data: Vec<u8>,
    pub name: String,
    pub version: String,
    pub build: String,
    pub entries: Vec<Entry>,
    /// Byte ranges not recognised as a compressed image (raw bitmaps, tables, padding).
    pub gaps: Vec<(usize, usize)>,
}

/// Recognise a compressed image at `off` from its row table.
pub fn sniff(d: &[u8], off: usize) -> Option<Entry> {
    let (first, len0) = row_entry(u32le(d.get(off..off + 4)?, 0));
    if len0 == 0 || first < 4 || first % 4 != 0 || first / 4 > 2000 {
        return None;
    }
    let h = first / 4;
    let table = d.get(off..off + first)?;
    let mut pos = first;
    for y in 0..h {
        let (o, l) = row_entry(u32le(table, y * 4));
        if o != pos || l == 0 {
            return None;
        }
        pos += l;
    }
    let blob = d.get(off..off + pos)?;
    for kind in [Kind::Rgba5658Rle, Kind::Rgb565Rle] {
        let row = |y: usize| {
            let (o, l) = row_entry(u32le(table, y * 4));
            row_width(&blob[o..o + l], kind.bpp())
        };
        if let Some(w) = row(0).filter(|w| (1..=2000).contains(w)) {
            if (1..h).all(|y| row(y) == Some(w)) {
                return Some(Entry { off, w: w as u16, h: h as u16, kind, size: pos });
            }
        }
    }
    None
}

fn cstr(b: &[u8]) -> String {
    b.iter().take_while(|&&c| (32..127).contains(&c)).map(|&c| c as char).collect()
}
fn align4(n: usize) -> usize {
    (n + 3) & !3
}

impl UiPack {
    pub fn parse(data: Vec<u8>) -> io::Result<UiPack> {
        if data.len() < HEADER_LEN || &data[..3] != b"UI\0" {
            return Err(err("no es un paquete UI (falta la firma 'UI\\0')"));
        }
        let mut p = UiPack {
            name: cstr(&data[0x03..0x13]),
            version: cstr(&data[0x13..0x18]),
            build: cstr(&data[0x18..0x27]),
            data,
            entries: Vec::new(),
            gaps: Vec::new(),
        };
        p.rescan();
        Ok(p)
    }

    pub fn open(path: impl AsRef<std::path::Path>) -> io::Result<UiPack> {
        UiPack::parse(std::fs::read(path)?)
    }

    pub fn rescan(&mut self) {
        self.entries.clear();
        self.gaps.clear();
        let (mut off, mut gap) = (HEADER_LEN, None);
        while off + 4 <= self.data.len() {
            if let Some(e) = sniff(&self.data, off) {
                if let Some(g) = gap.take() {
                    self.gaps.push((g, off - g));
                }
                self.entries.push(e);
                off = align4(off + e.size);
            } else {
                gap.get_or_insert(off);
                off += 4;
            }
        }
        if let Some(g) = gap {
            self.gaps.push((g, self.data.len() - g));
        }
    }

    pub fn declared_len(&self) -> u32 {
        u32le(&self.data, 0x38)
    }
    pub fn declared_crc(&self) -> u32 {
        u32le(&self.data, 0x3C)
    }
    pub fn computed_crc(&self) -> u16 {
        crc16(&self.data[CRC_FROM..], 0)
    }
    /// `None` when the header carries no length/CRC at all (seen in G6 v0.2.4).
    pub fn integrity(&self) -> Option<bool> {
        if self.declared_len() == 0 && self.declared_crc() == 0 {
            return None;
        }
        Some(
            self.declared_len() as usize == self.data.len()
                && self.declared_crc() == self.computed_crc() as u32,
        )
    }
    /// Rewrite the header length and CRC.
    pub fn seal(&mut self) {
        let len = self.data.len() as u32;
        let crc = self.computed_crc() as u32;
        self.data[0x38..0x3C].copy_from_slice(&len.to_le_bytes());
        self.data[0x3C..0x40].copy_from_slice(&crc.to_le_bytes());
    }

    pub fn blob(&self, e: &Entry) -> &[u8] {
        &self.data[e.off..e.off + e.size]
    }
    pub fn image(&self, e: &Entry) -> Option<Image> {
        decode(self.blob(e), e.w, e.h, e.kind)
    }

    /// Bytes available at entry `i` without touching its neighbour (its 4-byte-aligned slot).
    pub fn slot_len(&self, i: usize) -> usize {
        let e = self.entries[i];
        (align4(e.off + e.size)).min(self.data.len()) - e.off
    }

    /// Replace entry `i` in place, keeping every offset (hence every firmware descriptor) valid.
    /// Dimensions must match and the encoding must fit the existing slot.
    pub fn replace(&mut self, i: usize, img: &Image) -> io::Result<()> {
        let e = *self.entries.get(i).ok_or_else(|| err("índice de imagen fuera de rango"))?;
        if (img.w, img.h) != (e.w as u32, e.h as u32) {
            return Err(err(format!(
                "la imagen mide {}×{} y el hueco es {}×{}",
                img.w, img.h, e.w, e.h
            )));
        }
        let new = encode(img, e.kind)?;
        let slot = self.slot_len(i);
        if new.len() > slot {
            return Err(err(format!(
                "la imagen comprimida ocupa {} B y el hueco es de {} B; simplifícala o usa 'append'",
                new.len(),
                slot
            )));
        }
        self.data[e.off..e.off + slot].fill(0);
        self.data[e.off..e.off + new.len()].copy_from_slice(&new);
        // The entry keeps its original size: it is the image's fingerprint for descriptor matching.
        self.seal();
        Ok(())
    }

    /// Append a brand-new image at the end of the pack. The caller must point a firmware
    /// descriptor at it ([`crate::fw_ui::set_external_descriptor`]).
    pub fn append(&mut self, img: &Image, kind: Kind) -> io::Result<Entry> {
        let new = encode(img, kind)?;
        self.data.resize(align4(self.data.len()), 0);
        let e = Entry {
            off: self.data.len(),
            w: img.w as u16,
            h: img.h as u16,
            kind,
            size: new.len(),
        };
        self.data.extend_from_slice(&new);
        self.entries.push(e);
        self.seal();
        Ok(e)
    }

    /// A fresh, empty pack with a valid header.
    pub fn new(name: &str, version: &str, build: &str, len: usize) -> UiPack {
        let mut data = vec![0u8; len.max(HEADER_LEN)];
        data[..0x40].fill(0xFF);
        data[..3].copy_from_slice(b"UI\0");
        data[3..0x13].fill(0);
        for (range, s) in [(0x03..0x13, name), (0x13..0x18, version), (0x18..0x27, build)] {
            for (d, s) in data[range].iter_mut().zip(s.bytes()) {
                *d = s;
            }
        }
        data[0x37] = 0;
        let mut p = UiPack {
            data,
            name: name.into(),
            version: version.into(),
            build: build.into(),
            entries: Vec::new(),
            gaps: Vec::new(),
        };
        p.seal();
        p
    }
}

// ----------------------------------------------------- matching to a firmware

/// What a firmware descriptor asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Want {
    pub off: usize,
    pub w: u16,
    pub h: u16,
    pub kind: Kind,
    pub size: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    /// Same offset as the descriptor: the pack belongs to this firmware (or shares this region).
    InPlace,
    /// Same dimensions, format **and compressed size**: treated as the same image.
    Exact,
    /// Same dimensions and format at the equivalent position, different contents.
    Similar,
}

#[derive(Clone, Copy, Debug)]
pub struct Match {
    pub pack: usize,
    pub entry: usize,
    pub quality: Quality,
}

type ExactKey = (u16, u16, Kind, usize);

/// Longest common subsequence of two key lists, as index pairs.
fn lcs<K: PartialEq>(a: &[K], b: &[K]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    let mut t = vec![0u16; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Find, for each descriptor, the best image among `packs` (in order of preference).
///
/// Sibling packs list the same artwork in the same order but with insertions, so absolute
/// offsets drift. We align both sequences on (w, h, format, compressed size), fall back to that
/// same fingerprint anywhere, and finally to a same-shape image between two aligned anchors.
pub fn match_descriptors(wants: &[Want], packs: &[&UiPack]) -> Vec<Option<Match>> {
    let mut order: Vec<usize> = (0..wants.len()).collect();
    order.sort_by_key(|&i| wants[i].off);
    let mut res: Vec<Option<Match>> = vec![None; wants.len()];
    let wkey = |i: usize| -> ExactKey {
        let w = &wants[i];
        (w.w, w.h, w.kind, w.size)
    };
    let mut similar: Vec<Option<Match>> = vec![None; wants.len()];

    for (pi, pack) in packs.iter().enumerate() {
        let ek = |e: &Entry| -> ExactKey { (e.w, e.h, e.kind, e.size) };
        let keys_w: Vec<ExactKey> = order.iter().map(|&i| wkey(i)).collect();
        let keys_e: Vec<ExactKey> = pack.entries.iter().map(ek).collect();
        let anchors = lcs(&keys_w, &keys_e);
        for &(oi, j) in &anchors {
            let i = order[oi];
            if res[i].is_none() {
                let quality = if pack.entries[j].off == wants[i].off {
                    Quality::InPlace
                } else {
                    Quality::Exact
                };
                res[i] = Some(Match { pack: pi, entry: j, quality });
            }
        }
        // Same-shape candidates inside each interval between anchors.
        let mut prev = (0usize, 0usize);
        let ends = anchors.iter().map(|&(a, b)| (a, b)).chain([(order.len(), keys_e.len())]);
        for (oe, je) in ends {
            let shape_w: Vec<_> = (prev.0..oe).map(|o| (keys_w[o].0, keys_w[o].1, keys_w[o].2)).collect();
            let shape_e: Vec<_> = (prev.1..je).map(|j| (keys_e[j].0, keys_e[j].1, keys_e[j].2)).collect();
            if !shape_w.is_empty() && !shape_e.is_empty() {
                for (a, b) in lcs(&shape_w, &shape_e) {
                    let i = order[prev.0 + a];
                    if similar[i].is_none() {
                        similar[i] =
                            Some(Match { pack: pi, entry: prev.1 + b, quality: Quality::Similar });
                    }
                }
            }
            prev = ((oe + 1).min(order.len()), (je + 1).min(keys_e.len()));
        }
    }
    // Fingerprint anywhere in any pack.
    let mut by_key: HashMap<ExactKey, (usize, usize)> = HashMap::new();
    for (pi, pack) in packs.iter().enumerate() {
        for (j, e) in pack.entries.iter().enumerate() {
            by_key.entry((e.w, e.h, e.kind, e.size)).or_insert((pi, j));
        }
    }
    for i in 0..wants.len() {
        if res[i].is_none() && wants[i].kind.is_rle() {
            if let Some(&(pack, entry)) = by_key.get(&wkey(i)) {
                res[i] = Some(Match { pack, entry, quality: Quality::Exact });
            } else {
                res[i] = similar[i];
            }
        }
    }
    res
}

/// Uncompressed images carry no fingerprint of their own. They are taken from a pack only when the
/// compressed images right before and right after them matched exactly, are consecutive in that
/// pack too, and leave exactly the same gap. Returns `(wants index, pack, offset in the pack)`.
pub fn match_raw(wants: &[Want], packs: &[&UiPack], m: &[Option<Match>]) -> Vec<(usize, usize, usize)> {
    let mut order: Vec<usize> = (0..wants.len()).filter(|&i| wants[i].kind.is_rle()).collect();
    order.sort_by_key(|&i| wants[i].off);
    let end = |i: usize| align4(wants[i].off + wants[i].size);
    let mut out = Vec::new();
    for pair in order.windows(2) {
        let (Some(a), Some(b)) = (m[pair[0]], m[pair[1]]) else { continue };
        if a.pack != b.pack || b.entry != a.entry + 1 || [a, b].iter().any(|m| m.quality == Quality::Similar) {
            continue;
        }
        let p = packs[a.pack];
        let (ea, eb) = (p.entries[a.entry], p.entries[b.entry]);
        let start = align4(ea.off + ea.size);
        if eb.off - start != wants[pair[1]].off.saturating_sub(end(pair[0])) {
            continue;
        }
        for (i, w) in wants.iter().enumerate() {
            if !w.kind.is_rle() && w.off >= end(pair[0]) && w.off + w.size <= wants[pair[1]].off {
                out.push((i, a.pack, start + w.off - end(pair[0])));
            }
        }
    }
    out
}

/// Outcome of [`rebuild_for_firmware`].
#[derive(Clone, Debug, Default)]
pub struct RebuildReport {
    pub exact: usize,
    pub similar: usize,
    /// Similar images that could not be squeezed into the original slot.
    pub too_big: usize,
    pub missing: usize,
}

/// Lay out a pack at the exact offsets `wants` expects, filled from sibling packs.
///
/// With `strict`, only exact matches are used and every other slot is left as erased flash.
/// Useful as a stand-in for the watch's own image bank (simulator, or as base for edits). It is
/// a byte-faithful flashable pack only if `similar + too_big + missing == 0`.
pub fn rebuild_for_firmware(
    wants: &[Want],
    packs: &[&UiPack],
    name: &str,
    version: &str,
    build: &str,
    strict: bool,
) -> (UiPack, RebuildReport) {
    let end = wants.iter().map(|w| w.off + w.size).max().unwrap_or(HEADER_LEN);
    let mut out = UiPack::new(name, version, build, align4(end));
    if strict {
        out.data[HEADER_LEN..].fill(0xFF);
    }
    let mut rep = RebuildReport::default();
    let matches = match_descriptors(wants, packs);
    let raw = match_raw(wants, packs, &matches);
    for &(i, p, o) in &raw {
        let w = wants[i];
        out.data[w.off..w.off + w.size].copy_from_slice(&packs[p].data[o..o + w.size]);
        rep.exact += 1;
    }
    for (i, (w, m)) in wants.iter().zip(matches).enumerate() {
        if raw.iter().any(|r| r.0 == i) {
            continue;
        }
        let Some(m) = m.filter(|m| !strict || m.quality != Quality::Similar) else {
            rep.missing += 1;
            continue;
        };
        let e = packs[m.pack].entries[m.entry];
        if e.size > align4(w.size) {
            rep.too_big += 1;
            continue;
        }
        if m.quality == Quality::Similar {
            rep.similar += 1;
        } else {
            rep.exact += 1;
        }
        out.data[w.off..w.off + e.size].copy_from_slice(packs[m.pack].blob(&e));
    }
    out.seal();
    out.rescan();
    (out, rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(w: u32, h: u32) -> Image {
        let mut s = 7u32;
        let rgba = (0..w * h)
            .flat_map(|i| {
                if i % 5 != 0 {
                    s = s.wrapping_mul(1103515245).wrapping_add(12345);
                }
                // Only values representable in RGBA5658, so the round trip is exact.
                let v = (s >> 16) as u16;
                let mut o = [0; 4];
                px_to_rgba(&[(s >> 8) as u8, (v >> 8) as u8, v as u8], &mut o);
                o
            })
            .collect();
        Image { w, h, rgba }
    }

    #[test]
    fn codec_round_trips() {
        for (w, h) in [(1, 1), (22, 30), (466, 466), (300, 3), (17, 5)] {
            let mut img = noise(w, h);
            for k in [Kind::Rgba5658, Kind::Rgba5658Rle] {
                let b = encode(&img, k).unwrap();
                assert_eq!(decode(&b, w as u16, h as u16, k).unwrap().rgba, img.rgba);
            }
            img.rgba.chunks_mut(4).for_each(|p| p[3] = 255);
            for k in [Kind::Rgb565, Kind::Rgb565Rle] {
                let b = encode(&img, k).unwrap();
                assert_eq!(decode(&b, w as u16, h as u16, k).unwrap().rgba, img.rgba);
            }
        }
    }

    #[test]
    fn pack_append_replace_and_seal() {
        let mut p = UiPack::new("TEST", "0.0.1", "20260101_000000", HEADER_LEN);
        let (a, b) = (noise(20, 10), noise(8, 8));
        p.append(&a, Kind::Rgba5658Rle).unwrap();
        p.append(&b, Kind::Rgb565Rle).unwrap();
        let mut q = UiPack::parse(p.data.clone()).unwrap();
        assert_eq!(q.name, "TEST");
        assert_eq!(q.integrity(), Some(true));
        assert_eq!(q.entries, p.entries);
        let flat = Image { w: 20, h: 10, rgba: vec![255; 800] };
        q.replace(0, &flat).unwrap();
        assert_eq!(q.integrity(), Some(true));
        assert_eq!(q.entries[1].off, p.entries[1].off);
        assert_eq!(q.image(&q.entries[0]).unwrap().rgba, flat.rgba);
        assert!(q.replace(0, &b).is_err());
    }

    /// Real packs (not distributed): every image decodes and our encoder never grows one.
    #[test]
    fn real_packs_when_present() {
        let dir = std::path::Path::new("../../../../docs/ui_packages/downloads");
        for (f, n) in [("G6_v0.2.2_UI.bin", 2280), ("X6_v0.2.5_UI.bin", 1392)] {
            let Ok(p) = UiPack::open(dir.join(f)) else { continue };
            assert_eq!(p.entries.len(), n, "{f}");
            assert_eq!(p.integrity(), Some(true), "{f}");
            let (mut same, mut grown) = (0, 0);
            for (i, e) in p.entries.iter().enumerate() {
                let img = p.image(e).expect("decode");
                let enc = encode(&img, e.kind).unwrap();
                assert_eq!(decode(&enc, e.w, e.h, e.kind).unwrap().rgba, img.rgba);
                same += (enc == p.blob(e)) as usize;
                grown += (enc.len() > p.slot_len(i)) as usize;
            }
            println!("{f}: {same}/{n} byte-identical, {grown} larger than slot");
            assert_eq!(grown, 0, "{f}");
        }
    }
}
