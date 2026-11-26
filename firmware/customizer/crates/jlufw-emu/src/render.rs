//! Executes the GPU jobs the firmware queues, on a 466×466 RGB565 framebuffer that lives in
//! emulated RAM (the firmware's own pixel callbacks draw straight into it).

use std::collections::{BTreeSet, HashMap};

use jlufw::dial::Image;
use jlufw::uipack::{self, Kind};

use crate::cpu::{Fault, APP, RAM_BASE};
use crate::watch::{Core, Task, EXT_WINDOW, GUI};

pub const SIZE: i32 = 466;
/// Framebuffer and scratch structs, above the emulator heap.
pub const FB: u32 = 0x48_0000;
const CB_ARG: u32 = 0x4F_1000;
const CB_LAYER: u32 = 0x4F_1100;

/// An image the firmware asked for and none of our files contains.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Missing {
    pub ext: u32,
    pub w: u16,
    pub h: u16,
}

#[derive(Default)]
pub struct Renderer {
    cache: HashMap<(u32, u16, u16, u8), Option<std::rc::Rc<Image>>>,
    pub missing: BTreeSet<Missing>,
    /// Job shapes not understood (none expected).
    pub unknown: BTreeSet<String>,
}

fn f32_at(t: &Task, o: usize) -> f32 {
    f32::from_bits(t.w(o))
}

struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Clip {
    fn of(t: &Task) -> Clip {
        let (x, y, w, h) = (t.w(96) as i32, t.w(100) as i32, t.w(104) as i32, t.w(108) as i32);
        Clip { x0: x.max(0), y0: y.max(0), x1: (x + w).min(SIZE), y1: (y + h).min(SIZE) }
    }
    fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
}

fn swapped(c: &Core) -> bool {
    c.b(GUI + 976).unwrap_or(0) != 0
}

fn get(c: &Core, x: i32, y: i32, sw: bool) -> [u8; 3] {
    let v = c.h(FB + ((y * SIZE + x) * 2) as u32).unwrap_or(0) as u16;
    let v = if sw { v.swap_bytes() } else { v };
    let (r, g, b) = ((v >> 11) as u8, (v >> 5 & 63) as u8, (v & 31) as u8);
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
}

fn put(c: &mut Core, x: i32, y: i32, p: [u8; 3], a: u8, sw: bool) {
    let p = if a == 255 {
        p
    } else {
        let d = get(c, x, y, sw);
        std::array::from_fn(|i| ((p[i] as u32 * a as u32 + d[i] as u32 * (255 - a as u32)) / 255) as u8)
    };
    let v = (p[0] as u16 >> 3) << 11 | (p[1] as u16 >> 2) << 5 | p[2] as u16 >> 3;
    let v = if sw { v.swap_bytes() } else { v };
    let _ = c.store(FB + ((y * SIZE + x) * 2) as u32, 2, v as u32);
}

impl Renderer {
    pub fn clear(&self, c: &mut Core) {
        let _ = c.write(FB, &vec![0; (SIZE * SIZE * 2) as usize]);
    }

    pub fn image_rgba(&self, c: &Core) -> Vec<u8> {
        let sw = swapped(c);
        let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let p = get(c, x, y, sw);
                out.extend([p[0], p[1], p[2], 255]);
            }
        }
        out
    }

    fn load(&mut self, c: &Core, t: &Task) -> Option<std::rc::Rc<Image>> {
        let (src, w, h) = (t.w(88), t.h(0), t.h(2));
        let rle = t.0[12] & 4 != 0;
        let alpha = t.w(152) == 8;
        let key = (src, w, h, alpha as u8 | (rle as u8) << 1);
        // The firmware copies what it rotates to RAM, so RAM contents change.
        let in_ram = src < EXT_WINDOW;
        if let Some(i) = self.cache.get(&key).filter(|_| !in_ram) {
            return i.clone();
        }
        let max = w as usize * h as usize * 3 + h as usize * 64;
        let blob: &[u8] = if src >= APP {
            let o = (src - crate::cpu::FLASH_BASE) as usize;
            c.flash.get(o..(o + max).min(c.flash.len())).unwrap_or(&[])
        } else if src >= EXT_WINDOW {
            let o = (src - EXT_WINDOW) as usize;
            c.host.ext.get(o..(o + max).min(c.host.ext.len())).unwrap_or(&[])
        } else {
            let o = src.checked_sub(RAM_BASE)? as usize;
            c.ram.get(o..(o + max).min(c.ram.len()))?
        };
        let kinds = match (alpha, rle) {
            (true, true) => [Kind::Rgba5658Rle, Kind::Rgba5658],
            (false, true) => [Kind::Rgb565Rle, Kind::Rgb565],
            (true, false) => [Kind::Rgba5658; 2],
            (false, false) => [Kind::Rgb565; 2],
        };
        let blank = blob.iter().take(16).all(|&b| b == 0xFF);
        let img = if blank {
            None
        } else if t.0[12] & 4 != 0 {
            uipack::decode(blob, w, h, kinds[0])
        } else {
            // Rotated jobs do not say how the source is stored; only uncompressed images reach
            // the rotator (compressed ones are refused by the firmware).
            uipack::decode(blob, w, h, kinds[1])
        };
        let img = img.map(std::rc::Rc::new);
        if img.is_none() && src < APP && !in_ram {
            self.missing.insert(Missing { ext: src - EXT_WINDOW, w, h });
        }
        self.cache.insert(key, img.clone());
        img
    }

    pub fn run(&mut self, c: &mut Core, tasks: &[Task]) -> Result<(), Fault> {
        for t in tasks {
            self.task(c, t)?;
        }
        Ok(())
    }

    fn task(&mut self, c: &mut Core, t: &Task) -> Result<(), Fault> {
        let clip = Clip::of(t);
        let sw = swapped(c);
        match t.w(160) {
            3 => {
                let v = t.w(88);
                let (r, g, b) = ((v >> 11 & 31) as u8, (v >> 5 & 63) as u8, (v & 31) as u8);
                let a = ((v >> 24) * 255 / 100).min(255) as u8;
                let p = [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2];
                for y in clip.y0..clip.y1 {
                    for x in clip.x0..clip.x1 {
                        put(c, x, y, p, a, sw);
                    }
                }
                Ok(())
            }
            1 if t.w(164) != 0 => self.callback(c, t),
            1 => {
                self.blit(c, t, &clip, sw);
                Ok(())
            }
            k => {
                self.unknown.insert(format!("tarea de tipo {k}"));
                Ok(())
            }
        }
    }

    /// Text, arcs, charts, QR…: the firmware supplies a function that draws pixels. Run it.
    fn callback(&mut self, c: &mut Core, t: &Task) -> Result<(), Fault> {
        let r = (|| -> Result<(), String> {
            for (o, v) in [(0, FB), (4, 0), (8, 0), (12, SIZE as u32), (16, SIZE as u32), (36, CB_LAYER)] {
                c.store(CB_ARG + o, 4, v)?;
            }
            c.write(CB_LAYER, &[0; 256])?;
            c.write(CB_LAYER + 72, &t.0[96..112])?;
            c.store(CB_LAYER + 136, 4, t.w(164))?;
            c.store(CB_LAYER + 140, 4, t.w(168))?;
            c.store(CB_LAYER + 144, 4, t.w(172))?;
            c.store(CB_LAYER + 148, 4, t.w(176))
        })();
        r.map_err(|m| c.fault(m))?;
        c.call(t.w(164), &[CB_ARG]).map(|_| ())
    }

    fn blit(&mut self, c: &mut Core, t: &Task, clip: &Clip, sw: bool) {
        let (w, h) = (t.h(0) as i32, t.h(2) as i32);
        let img = self.load(c, t);
        let flags = t.0[12];
        // Destination pixel → source pixel.
        let map: Box<dyn Fn(i32, i32) -> (i32, i32)> = if flags & 0x20 != 0 {
            // Rotation about a pivot: angle in whole degrees, clockwise.
            let (px, py) = (t.s(20) as f32, t.s(22) as f32);
            let a = (t.h(24) as f32).to_radians();
            let (dx, dy) = (t.s(26) as f32, t.s(28) as f32);
            let (s, k) = a.sin_cos();
            Box::new(move |x, y| {
                let (u, v) = (x as f32 - dx, y as f32 - dy);
                ((u * k + v * s + px).round() as i32, (-u * s + v * k + py).round() as i32)
            })
        } else {
            let (x0, y0) = (t.s(4), t.s(6));
            if flags & 8 != 0 {
                let (sx, sy) = (f32_at(t, 60), f32_at(t, 64));
                Box::new(move |x, y| (((x - x0) as f32 / sx) as i32, ((y - y0) as f32 / sy) as i32))
            } else {
                Box::new(move |x, y| (x - x0, y - y0))
            }
        };
        for y in clip.y0..clip.y1 {
            for x in clip.x0..clip.x1 {
                let (u, v) = map(x, y);
                if u < 0 || v < 0 || u >= w || v >= h || !clip.has(x, y) {
                    continue;
                }
                match &img {
                    Some(i) => {
                        let p = &i.rgba[((v * w + u) * 4) as usize..][..4];
                        if p[3] != 0 {
                            put(c, x, y, [p[0], p[1], p[2]], p[3], sw);
                        }
                    }
                    // Not in our files: say so, do not invent.
                    None => {
                        let edge = u == 0 || v == 0 || u == w - 1 || v == h - 1;
                        if edge || (u + v) % 8 == 0 {
                            put(c, x, y, [255, 0, 255], 255, sw);
                        }
                    }
                }
            }
        }
    }
}
