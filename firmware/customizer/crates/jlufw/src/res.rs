//! Decoder for the JieLi **RU30** UI image resource pack (`.res`) — the real glyphs/icons
//! the firmware draws on its app screens. Clean-room RE from sample `.res` files.
//!
//! Two container generations share the same 20-byte image record and the same RLE codec:
//!
//! * **"flat" RU30** — magic `RU30`, a header whose word at `0x2C` points to one record table
//!   (observed `0x44`) and whose next word's low 16 bits give the record size (`0x14` = 20).
//! * **"nested" RU30** (e.g. the SDK's `JL.res`, `ver 00 03 01 00`) — magic `RU30` + an index of
//!   N groups `(id:u32, offset:u32)` from `0x18`; **each group** carries its own 20-byte record
//!   table. Image `offset` fields are **file-absolute** in both generations.
//!
//! Each 20-byte record is `{id:u32 @0, idx @6, type:u8=0x30 @7, w:u16 @8, h:u16 @10,
//! size:u32 @12, offset:u32 @16}`; the bytes at `offset` are RLE (same codec as dials), RGBA5658.
//! To stay robust across both generations we **scan** the whole file for runs of valid type-0x30
//! records (file-absolute offsets) and de-duplicate by offset.

use crate::dial::{decode_rle, Image};

pub struct ResImage {
    pub id: u32,
    pub idx: u8,
    pub w: u16,
    pub h: u16,
    pub img: Image,
}

pub struct ResPack {
    pub images: Vec<ResImage>,
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

/// One 20-byte image record, validated.
struct Rec {
    id: u32,
    idx: u8,
    w: u16,
    h: u16,
    size: usize,
    off: usize,
}

/// Parse a single 20-byte record at `o` if it is a plausible type-0x30 image
/// with a file-absolute data range inside `d`.
fn rec_at(d: &[u8], o: usize) -> Option<Rec> {
    if o + 20 > d.len() || d[o + 7] != 0x30 {
        return None;
    }
    let w = u16le(d, o + 8);
    let h = u16le(d, o + 10);
    let size = u32le(d, o + 12) as usize;
    let off = u32le(d, o + 16) as usize;
    // Reject the degenerate / out-of-range cases. Data must sit past the header
    // area and fit in the file; dimensions bounded to a round-watch panel.
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    if size < 3 || off <= 0x18 || off.checked_add(size)? > d.len() {
        return None;
    }
    Some(Rec {
        id: u32le(d, o),
        idx: d[o + 6],
        w,
        h,
        size,
        off,
    })
}

impl ResPack {
    pub fn parse(d: &[u8]) -> Option<ResPack> {
        if d.len() < 0x44 || &d[0..4] != b"RU30" {
            return None;
        }
        // Scan the whole file for runs of >= 3 consecutive valid type-0x30 records
        // (covers both the flat and the nested generations), de-duplicating by data
        // offset so a record referenced from several tables is decoded once.
        use std::collections::BTreeMap;
        let mut recs: BTreeMap<usize, Rec> = BTreeMap::new();
        let mut i = 0usize;
        while i + 20 <= d.len() {
            // Count how long a valid record run starting here is.
            let mut p = i;
            let mut run = 0usize;
            while rec_at(d, p).is_some() {
                p += 20;
                run += 1;
            }
            if run >= 3 {
                let mut q = i;
                while let Some(r) = rec_at(d, q) {
                    recs.entry(r.off).or_insert(r);
                    q += 20;
                }
                i = p;
            } else {
                i += 1;
            }
        }
        let mut images: Vec<ResImage> = recs
            .into_values()
            .map(|r| ResImage {
                id: r.id,
                idx: r.idx,
                w: r.w,
                h: r.h,
                img: decode_rle(&d[r.off..r.off + r.size], r.w as u32, r.h as u32, true),
            })
            .collect();
        images.sort_by_key(|im| (im.id, im.idx));
        if images.is_empty() {
            None
        } else {
            Some(ResPack { images })
        }
    }
}
