//! Decoder for the JieLi **RU21** UI screen file (`.view`) — clean-room RE.
//!
//! A `.view` embeds an RU30-style image record (`type 0x30`, w×h) that is a faithful
//! **preview of that screen** (watchface, app, sidebar…). The image is row-indexed:
//! the first `h` u32 entries are a scanline table whose per-row byte offset is
//! `(e & 0xFFFF) | (((e >> 16) & 0xF) << 16)`; each row is then RLE with **3-byte
//! RGBA5658 pixels** (alpha, then RGB565 big-endian). This lets the simulator show the
//! real design of each firmware screen.

use crate::dial::Image;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[inline]
fn row_offset(e: u32) -> usize {
    ((e & 0xFFFF) | (((e >> 16) & 0xF) << 16)) as usize
}

/// Decode one row of `w` pixels (3-byte RGBA5658 RLE) into RGBA, written at `out`.
fn decode_row(data: &[u8], w: usize, out: &mut [u8]) {
    let mut o = 0usize;
    let mut px = 0usize;
    let put = |out: &mut [u8], px: usize, p: &[u8]| {
        let v = ((p[1] as u16) << 8) | p[2] as u16;
        let i = px * 4;
        out[i] = (((v >> 11) & 0x1F) as u8) << 3;
        out[i + 1] = (((v >> 5) & 0x3F) as u8) << 2;
        out[i + 2] = ((v & 0x1F) as u8) << 3;
        out[i + 3] = p[0]; // alpha
    };
    while px < w && o < data.len() {
        let c = data[o];
        o += 1;
        if c & 0x80 != 0 {
            let r = (c & 0x7F) as usize;
            if o + 3 <= data.len() {
                for _ in 0..r {
                    if px >= w {
                        break;
                    }
                    put(out, px, &data[o..o + 3]);
                    px += 1;
                }
            }
            o += 3;
        } else {
            for _ in 0..c as usize {
                if o + 3 <= data.len() && px < w {
                    put(out, px, &data[o..o + 3]);
                    px += 1;
                }
                o += 3;
            }
        }
    }
}

/// Decode the main screen preview image embedded in a `.view` file.
pub fn decode_view(d: &[u8]) -> Option<Image> {
    if d.len() < 0x40 || &d[0..4] != b"RU21" {
        return None;
    }
    // Scan the header for the type-0x30 image record, picking the largest image
    // (the full-screen preview). Record: byte o+7 == 0x30, w@o+8, h@o+10, size@o+12, off@o+16.
    let mut best: Option<(u16, u16, usize, usize)> = None;
    let mut o = 0x10;
    while o + 20 <= d.len().min(0x300) {
        if d[o + 7] == 0x30 {
            let w = u16le(d, o + 8);
            let h = u16le(d, o + 10);
            let size = u32le(d, o + 12) as usize;
            let off = u32le(d, o + 16) as usize;
            if w > 0 && h > 0 && w <= 480 && h <= 480 && off >= 0x40 && off + size <= d.len() {
                let area = w as usize * h as usize;
                if best.map(|(bw, bh, _, _)| area > bw as usize * bh as usize).unwrap_or(true) {
                    best = Some((w, h, size, off));
                }
            }
        }
        o += 4;
    }
    let (w, h, size, off) = best?;
    let f = &d[off..off + size];
    if f.len() < h as usize * 4 {
        return None;
    }
    let ents: Vec<u32> = (0..h as usize).map(|i| u32le(f, i * 4)).collect();
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let start = row_offset(ents[y]);
        let end = if y + 1 < h as usize { row_offset(ents[y + 1]) } else { f.len() };
        if start <= end && end <= f.len() {
            let row = &mut rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
            decode_row(&f[start..end], w as usize, row);
        }
    }
    Some(Image { w: w as u32, h: h as u32, rgba })
}
