//! Faithful decoder/renderer for AM05/HK89 smartwatch dial (`.bin`) files.
//!
//! Format per `docs/DIAL_FORMAT_GUIDE.md` (the up-to-date spec in this repo): header,
//! 20-byte metadata blocks, a u32 PLTable of per-frame compressed sizes, then RLE streams.
//! Pixels are RGB565 big-endian, or RGBA5658 (1 alpha byte + RGB565 BE) for transparent
//! layers (type high-bit `0x80`). This is a clean-room reimplementation of the format so the
//! simulator can render REAL dials pixel-faithfully (466×466) instead of an approximation.

/// A decoded RGBA image (straight alpha, row-major, 4 bytes/px).
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// One dial layer (metadata block) plus its decoded frames.
#[derive(Clone)]
pub struct Layer {
    pub kind: u8,       // base type (type & 0x7F)
    pub rgba_fmt: bool, // type high bit set → RGBA5658
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub frames: u8,
    pub align: u8,      // alnx at byte +16 (9/0 = left, 10 = horizontal center, 12 = right)
    pub comp: u8,
    pub ctx: u8,
    pub cty: u8,
    pub imgs: Vec<Image>, // one per frame (w × h each)
}

/// Complete state values used when compositing a watchface dial.
#[derive(Clone, Copy, Debug)]
pub struct DialRenderState {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub weekday: u32, // 0 = Sun .. 6 = Sat
    pub steps: u32,
    pub kcal: u32,
    pub hr_bpm: u32,
    pub distance_tenths_km: u32,
    pub battery: u32,
    pub temp_c: i32,
    pub weather_idx: u32,
    pub connected: bool,
}

impl Default for DialRenderState {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 5,
            day: 23,
            hour: 10,
            minute: 8,
            second: 30,
            weekday: 6,
            steps: 6420,
            kcal: 342,
            hr_bpm: 72,
            distance_tenths_km: 48,
            battery: 86,
            temp_c: 22,
            weather_idx: 1,
            connected: true,
        }
    }
}

/// Compute horizontal top-left X coordinate from firmware `x`, `total_w` (`n_glyphs * w`), and `align` (`d[o+16]`).
/// - `align == 10` (`align & 0x02 != 0`): horizontal center (`x - total_w / 2`)
/// - `align == 12` (`align & 0x04 != 0`): right-aligned (`x - total_w`)
/// - `align == 9` or `0`: left-aligned (`x`)
#[inline]
pub fn aligned_x(x: u16, total_w: i32, align: u8) -> i32 {
    if align & 0x02 != 0 {
        x as i32 - total_w / 2
    } else if align & 0x04 != 0 {
        x as i32 - total_w
    } else {
        x as i32
    }
}

pub struct Dial {
    pub layers: Vec<Layer>,
    pub screen: u32, // 466 for AM05
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[inline]
fn rgb565_be(hi: u8, lo: u8) -> [u8; 3] {
    let v = ((hi as u16) << 8) | lo as u16;
    [
        (((v >> 11) & 0x1F) as u8) << 3,
        (((v >> 5) & 0x3F) as u8) << 2,
        ((v & 0x1F) as u8) << 3,
    ]
}

/// Decode one RLE frame (`data` = the frame's compressed bytes) into w×h RGBA.
/// `rgba` selects 3-byte (A,hi,lo) vs 2-byte (hi,lo) pixels. Mirrors the firmware RLE.
/// Shared by the dial format and the RU30 `.res` UI image pack.
pub fn decode_rle(data: &[u8], w: u32, h: u32, rgba: bool) -> Image {
    decode_frame(data, w, h, rgba)
}

fn decode_frame(data: &[u8], w: u32, h: u32, rgba: bool) -> Image {
    let total = (w * h) as usize;
    let mut out = vec![0u8; total * 4];
    if data.len() < 2 {
        return Image { w, h, rgba: out };
    }
    let bpp = if rgba { 3usize } else { 2usize };
    let skip = (data[0] as usize) | ((data[1] as usize) << 8);
    let mut off = if skip >= 2 && skip < data.len() { skip } else { 2 };
    let mut px = 0usize;
    let put = |out: &mut [u8], px: usize, p: &[u8]| {
        let (a, rgb) = if p.len() == 3 {
            (p[0], rgb565_be(p[1], p[2]))
        } else {
            (0xFF, rgb565_be(p[0], p[1]))
        };
        let i = px * 4;
        out[i] = rgb[0];
        out[i + 1] = rgb[1];
        out[i + 2] = rgb[2];
        out[i + 3] = a;
    };
    while px < total && off < data.len() {
        let count = data[off];
        off += 1;
        if count == 0 {
            if off + bpp <= data.len() {
                put(&mut out, px, &data[off..off + bpp]);
                px += 1;
            }
            off += bpp;
        } else if count & 0x80 != 0 {
            let rep = (count & 0x7F) as usize;
            if off + bpp <= data.len() {
                for _ in 0..rep {
                    if px >= total {
                        break;
                    }
                    put(&mut out, px, &data[off..off + bpp]);
                    px += 1;
                }
            }
            off += bpp;
        } else {
            for _ in 0..count as usize {
                if off + bpp <= data.len() && px < total {
                    put(&mut out, px, &data[off..off + bpp]);
                    px += 1;
                }
                off += bpp;
            }
        }
    }
    Image { w, h, rgba: out }
}

impl Dial {
    pub fn parse(d: &[u8]) -> Option<Dial> {
        if d.len() < 4 {
            return None;
        }
        let pltable_size = u16le(d, 0) as usize;
        let num_blocks = d[2] as usize;
        // header 4B, then num_blocks*20, then pltable (pltable_size*4), then image data
        let blk_base = 4usize;
        let plt_base = blk_base + num_blocks * 20;
        if plt_base + pltable_size * 4 > d.len() {
            return None;
        }
        let plt: Vec<u32> = (0..pltable_size).map(|i| u32le(d, plt_base + i * 4)).collect();
        let mut layers = Vec::new();
        for b in 0..num_blocks {
            let o = blk_base + b * 20;
            let img_off = u32le(d, o) as usize;
            let pic_idx = d[o + 4] as usize;
            let w = u16le(d, o + 6);
            let h = u16le(d, o + 8);
            let x = u16le(d, o + 10);
            let y = u16le(d, o + 12);
            let frames = d[o + 14];
            let typ = d[o + 15];
            let align = d[o + 16];
            let comp = d[o + 17];
            let ctx = d[o + 18];
            let cty = d[o + 19];
            let rgba_fmt = typ & 0x80 != 0;
            let mut imgs = Vec::new();
            if comp == 0 {
                // raw RGBA (hands): w*h*3 bytes at img_off
                let n = (w as usize) * (h as usize) * 3;
                if img_off + n <= d.len() {
                    let mut im = Image { w: w as u32, h: h as u32, rgba: vec![0; w as usize * h as usize * 4] };
                    for p in 0..(w as usize * h as usize) {
                        let s = img_off + p * 3;
                        let rgb = rgb565_be(d[s + 1], d[s + 2]);
                        im.rgba[p * 4] = rgb[0];
                        im.rgba[p * 4 + 1] = rgb[1];
                        im.rgba[p * 4 + 2] = rgb[2];
                        im.rgba[p * 4 + 3] = d[s]; // alpha
                    }
                    imgs.push(im);
                }
            } else {
                let mut fp = img_off;
                for f in 0..frames as usize {
                    let sz = *plt.get(pic_idx + f).unwrap_or(&0) as usize;
                    if sz == 0 || fp + sz > d.len() {
                        break;
                    }
                    imgs.push(decode_frame(&d[fp..fp + sz], w as u32, h as u32, rgba_fmt));
                    fp += sz;
                }
            }
            layers.push(Layer { kind: typ & 0x7F, rgba_fmt, x, y, w, h, frames, align, comp, ctx, cty, imgs });
        }
        Some(Dial { layers, screen: 466 })
    }

    /// Composite a faithful preview at `screen`×`screen` (RGBA), for a sample time.
    pub fn render(&self, hour: u32, minute: u32, second: u32) -> Image {
        let st = DialRenderState {
            hour,
            minute,
            second,
            ..DialRenderState::default()
        };
        self.render_with_state(&st)
    }

    /// Composite a faithful preview at `screen`×`screen` (RGBA) with full watch state
    /// (multi-digit numbers, horizontal alignment `align`, progress strips, and analog hands).
    pub fn render_with_state(&self, st: &DialRenderState) -> Image {
        let s = self.screen as usize;
        let mut out = vec![0u8; s * s * 4];
        // opaque black base
        for px in out.chunks_mut(4) {
            px[3] = 0xFF;
        }
        // A dial has a real background layer if any block has kind == 0x02 with decoded pixels.
        // Note: on dials like AM05_Kronos Thunder_7242.bin, the 0x82 background layer is an
        // overlay with <25% non-transparent pixels ("KCAL"/"STEPS"/icons) over black + progress
        // arcs, so we must NOT require >25% opacity or it would falsely trigger preview_mode.
        let has_bg = self.layers.iter().any(|l| {
            l.kind == 0x02
                && l.imgs
                    .first()
                    .map(|im| im.rgba.chunks(4).any(|p| p[3] > 0))
                    .unwrap_or(false)
        });
        let preview_mode = !has_bg
            && self
                .layers
                .iter()
                .find(|l| l.kind == 0x01)
                .and_then(|l| l.imgs.first())
                .is_some();
        if preview_mode {
            if let Some(prev) = self
                .layers
                .iter()
                .find(|l| l.kind == 0x01)
                .and_then(|l| l.imgs.first())
            {
                blit_scaled(&mut out, s, prev);
            }
        }
        // Paint in the firmware's z-order (background → gauges/progress → digits → hands → cap),
        // keeping relative file order within the same priority class.
        let zpri = |k: u8| -> i32 {
            match k {
                0x02 => 0,                                     // background
                0x17 => 1,                                     // animation
                0x18 | 0x19 | 0x1E | 0x20 | 0x21 => 2,         // gauges/strips/weather/progress
                0x03 | 0x04 | 0x05 => 4,                       // analog hands (hour, min, sec)
                0x16 => if has_bg { 3 } else { 5 },            // bigyo (colon separator or center cap)
                0x01 => 99,                                    // preview thumbnail — never on live face
                _ => 3,                                        // digits / date / status
            }
        };
        let mut order: Vec<usize> = (0..self.layers.len()).collect();
        order.sort_by_key(|&i| (zpri(self.layers[i].kind), i));

        for &li in &order {
            let l = &self.layers[li];
            let base = l.kind;
            if zpri(base) == 99 || l.imgs.is_empty() {
                continue;
            }
            if preview_mode && !matches!(base, 0x03 | 0x04 | 0x05 | 0x16) {
                continue;
            }
            match base {
                0x01 => continue,
                0x03 | 0x04 | 0x05 => {
                    // Analog hour (0x03), minute (0x04), and second (0x05) hands.
                    // Firmware pivot rule (verified against OEM dials & CanvasWatchface.tsx):
                    //   cty (byte +19) = horizontal pivot X from the left edge of the hand image
                    //   ctx (byte +18) = vertical pivot distance from the BOTTOM edge (piv_y = h - ctx)
                    if let Some(im) = l.imgs.first() {
                        let frac = match base {
                            0x03 => (st.hour % 12) as f32 / 12.0 + (st.minute % 60) as f32 / 720.0,
                            0x04 => (st.minute % 60) as f32 / 60.0 + (st.second % 60) as f32 / 3600.0,
                            _ => (st.second % 60) as f32 / 60.0,
                        };
                        let piv_x = if l.cty > 0 && (l.cty as u32) < im.w {
                            l.cty as i32
                        } else {
                            (im.w / 2) as i32
                        };
                        let piv_y = if l.ctx > 0 && (l.ctx as u32) <= im.h {
                            (im.h as i32 - l.ctx as i32).clamp(0, im.h as i32 - 1)
                        } else {
                            (im.h / 2) as i32
                        };
                        blit_rotated(
                            &mut out,
                            s,
                            im,
                            l.x as i32,
                            l.y as i32,
                            piv_x,
                            piv_y,
                            frac * std::f32::consts::TAU,
                        );
                    }
                }
                // Multi-digit numeric layers (10..12 frames: digits 0..9 + optional punctuation)
                0x06 | 0x08 | 0x09 | 0x0A | 0x0B | 0x0E | 0x0F | 0x10 | 0x11 | 0x12 | 0x1A
                | 0x07
                    if l.frames >= 10 && !(base == 0x07 && l.frames == 12) =>
                {
                    let indices = numeric_glyph_indices(base, l.frames, st);
                    let glyph_w = l.w as i32;
                    let total_w = indices.len() as i32 * glyph_w;
                    let start_x = aligned_x(l.x, total_w, l.align);
                    for (i, idx) in indices.into_iter().enumerate() {
                        if let Some(im) = l.imgs.get(idx.min(l.imgs.len() - 1)) {
                            blit(&mut out, s, im, start_x + (i as i32) * glyph_w, l.y as i32);
                        }
                    }
                }
                // Single-frame or state-indexed layers (background, progress strips, weekdays, split digits, colon/cap)
                _ => {
                    let f = state_frame_index(base, l.frames, st);
                    if let Some(im) = l.imgs.get(f.min(l.imgs.len() - 1)) {
                        let draw_x = if base == 0x02 {
                            l.x as i32
                        } else {
                            aligned_x(l.x, im.w as i32, l.align)
                        };
                        blit(&mut out, s, im, draw_x, l.y as i32);
                    }
                }
            }
        }
        Image { w: self.screen, h: self.screen, rgba: out }
    }
}

/// Produce the sequence of glyph frame indices (`0..9`, or `10` for separator/decimal) for a numeric layer.
fn numeric_glyph_indices(kind: u8, frames: u8, st: &DialRenderState) -> Vec<usize> {
    let digits_of = |s: &str| -> Vec<usize> {
        s.bytes()
            .filter_map(|b| match b {
                b'0'..=b'9' => Some((b - b'0') as usize),
                b'.' | b'-' if frames > 10 => Some(10),
                _ => None,
            })
            .collect()
    };
    match kind {
        0x06 => digits_of(&format!("{:04}", st.year)),
        0x07 => digits_of(&format!("{:02}", st.month.clamp(1, 12))),
        0x08 => digits_of(&format!("{:02}", st.day.clamp(1, 31))),
        0x09 => digits_of(&format!("{:02}", st.hour % 24)),
        0x0A => digits_of(&format!("{:02}", st.minute % 60)),
        0x0B => digits_of(&format!("{:02}", st.second % 60)),
        0x0E => digits_of(&format!("{}", st.steps)),
        0x0F => digits_of(&format!("{}", st.hr_bpm)),
        0x10 => digits_of(&format!("{}", st.kcal)),
        0x11 => {
            if frames >= 11 {
                digits_of(&format!("{}.{}", st.distance_tenths_km / 10, st.distance_tenths_km % 10))
            } else {
                digits_of(&format!("{}", (st.distance_tenths_km / 10).max(1)))
            }
        }
        0x12 => digits_of(&format!("{}", st.battery.min(100))),
        0x1A => digits_of(&format!("{}", st.temp_c)),
        _ => vec![0],
    }
}

/// Pick the active frame index for single-sprite / status-strip / split-digit layers.
fn state_frame_index(kind: u8, frames: u8, st: &DialRenderState) -> usize {
    let n = (frames.max(1)) as usize;
    match kind {
        0x07 => (st.month.saturating_sub(1) as usize) % n, // 12-frame named month strip
        0x0C => if (st.hour % 24) >= 12 { 1.min(n - 1) } else { 0 }, // AM/PM
        0x0D => (st.weekday as usize) % n,                 // weekday (0=Sun..6=Sat)
        0x13 => if st.connected { 1.min(n - 1) } else { 0 }, // BT connection
        0x18 | 0x21 => ((st.battery.min(100) as usize) * (n - 1)) / 100, // battery level strip
        0x19 => (st.weather_idx as usize) % n,             // weather condition
        0x1E => ((st.steps.min(10000) as usize) * (n - 1)) / 10000, // progress2 (steps arc)
        0x20 => ((st.kcal.min(500) as usize) * (n - 1)) / 500,      // progress1 (kcal arc)
        0x27 => ((st.hour % 24) % 10) as usize % n,        // hour ones (hour_lo)
        0x28 => ((st.hour % 24) / 10) as usize % n,        // hour tens (hour_hi)
        0x29 => ((st.minute % 60) / 10) as usize % n,      // minute tens (min_hi)
        0x2A => ((st.minute % 60) % 10) as usize % n,      // minute ones (min_lo)
        _ => 0,
    }
}

/// Scale `im` to fill the s×s canvas (nearest-neighbour) as an opaque base.
fn blit_scaled(out: &mut [u8], s: usize, im: &Image) {
    if im.w == 0 || im.h == 0 {
        return;
    }
    for dy in 0..s {
        let sy = dy * im.h as usize / s;
        for dx in 0..s {
            let sx = dx * im.w as usize / s;
            let si = (sy * im.w as usize + sx) * 4;
            let a = im.rgba[si + 3] as u32;
            let di = (dy * s + dx) * 4;
            if a == 0 {
                continue;
            }
            for c in 0..3 {
                out[di + c] = ((im.rgba[si + c] as u32 * a + out[di + c] as u32 * (255 - a)) / 255) as u8;
            }
            out[di + 3] = 0xFF;
        }
    }
}

/// Alpha-blend `im` at (x,y) top-left into the s×s canvas.
fn blit(out: &mut [u8], s: usize, im: &Image, x: i32, y: i32) {
    for iy in 0..im.h as i32 {
        for ix in 0..im.w as i32 {
            let (dx, dy) = (x + ix, y + iy);
            if dx < 0 || dy < 0 || dx >= s as i32 || dy >= s as i32 {
                continue;
            }
            let si = ((iy as u32 * im.w + ix as u32) * 4) as usize;
            let a = im.rgba[si + 3] as u32;
            if a == 0 {
                continue;
            }
            let di = ((dy as usize) * s + dx as usize) * 4;
            for c in 0..3 {
                out[di + c] = ((im.rgba[si + c] as u32 * a + out[di + c] as u32 * (255 - a)) / 255) as u8;
            }
            out[di + 3] = 0xFF;
        }
    }
}

/// Blit `im` rotated by `ang` radians, pivot (ctx,cty) in the image placed at (px,py).
/// Anti-aliased: each destination pixel averages a 3×3 grid of sub-samples, so thin
/// rotated strips (e.g. the second hand) render as clean lines instead of dashes.
fn blit_rotated(out: &mut [u8], s: usize, im: &Image, px: i32, py: i32, ctx: i32, cty: i32, ang: f32) {
    let (sin, cos) = ang.sin_cos();
    const SS: i32 = 3; // sub-samples per axis
    let inv = 1.0 / (SS * SS) as f32;
    for dy in 0..s as i32 {
        for dx in 0..s as i32 {
            let (mut acc_r, mut acc_g, mut acc_b, mut acc_a) = (0f32, 0f32, 0f32, 0f32);
            for sj in 0..SS {
                for si_ in 0..SS {
                    let fx = dx as f32 + (si_ as f32 + 0.5) / SS as f32 - 0.5 - px as f32;
                    let fy = dy as f32 + (sj as f32 + 0.5) / SS as f32 - 0.5 - py as f32;
                    let sx = (fx * cos + fy * sin) + ctx as f32;
                    let sy = (-fx * sin + fy * cos) + cty as f32;
                    if sx < 0.0 || sy < 0.0 || sx >= im.w as f32 || sy >= im.h as f32 {
                        continue;
                    }
                    let idx = ((sy as u32 * im.w + sx as u32) * 4) as usize;
                    let a = im.rgba[idx + 3] as f32;
                    acc_r += im.rgba[idx] as f32 * a;
                    acc_g += im.rgba[idx + 1] as f32 * a;
                    acc_b += im.rgba[idx + 2] as f32 * a;
                    acc_a += a;
                }
            }
            let cov = acc_a * inv; // 0..255 average alpha coverage
            if cov < 1.0 {
                continue;
            }
            let di = ((dy as usize) * s + dx as usize) * 4;
            let (sr, sg, sb) = (acc_r / acc_a, acc_g / acc_a, acc_b / acc_a);
            let a = cov / 255.0;
            out[di] = (sr * a + out[di] as f32 * (1.0 - a)) as u8;
            out[di + 1] = (sg * a + out[di + 1] as f32 * (1.0 - a)) as u8;
            out[di + 2] = (sb * a + out[di + 2] as f32 * (1.0 - a)) as u8;
            out[di + 3] = 0xFF;
        }
    }
}
