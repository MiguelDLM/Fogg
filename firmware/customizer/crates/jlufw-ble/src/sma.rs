//! The watch's own protocol (SMA), over the Nordic UART service.
//!
//! Frame (firmware/docs/04 §1; dispatcher `0x60478D4`):
//! `AB | flags | length u16 BE (= data + 3) | CRC u16 BE | command | key | op | data`.
//! CRC-16/MODBUS from the command on. `flags & 0x10` = reply. Ops: 00 write, 10 read,
//! 11 read on, 20 create, 30 delete, 40 reset. Before `0302` (session) the watch only sends `0609`.

use uuid::Uuid;

pub const SERVICE: Uuid = Uuid::from_u128(0x6e400001_b5a3_f393_e0a9_e50e24dcca9e);
pub const WRITE: Uuid = Uuid::from_u128(0x6e400002_b5a3_f393_e0a9_e50e24dcca9e);
pub const NOTIFY: Uuid = Uuid::from_u128(0x6e400003_b5a3_f393_e0a9_e50e24dcca9e);

pub const OP_WRITE: u8 = 0x00;
pub const OP_READ: u8 = 0x10;
pub const OP_READ_ON: u8 = 0x11;
pub const OP_CREATE: u8 = 0x20;
pub const OP_DELETE: u8 = 0x30;

/// File blocks (`0x6055242`): 1018 bytes, in order.
pub const BLOCK: usize = 1018;

/// CRC-16/MODBUS (poly 0xA001 reflected, init 0).
pub fn crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in d {
        c ^= b as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    c
}

pub fn frame(key: u16, op: u8, data: &[u8], reply: bool) -> Vec<u8> {
    let mut body = vec![(key >> 8) as u8, key as u8, op];
    body.extend_from_slice(data);
    let crc = crc16(&body);
    let mut f = vec![0xAB, if reply { 0x11 } else { 0x01 }];
    f.extend(((data.len() + 3) as u16).to_be_bytes());
    f.extend(crc.to_be_bytes());
    f.extend(body);
    f
}

/// The answer to something the watch sent on its own: reply flag, same key and op, `00`
/// (BleManager.sendAck).
pub fn ack(key: u16, op: u8) -> Vec<u8> {
    frame(key, op, &[0], true)
}

/// What the app sends to open the session: `0302` create with `FFFFFFFF` (BleManager's
/// HANDSHAKE_CMD, taken from a capture of the original app).
pub fn session() -> Vec<u8> {
    frame(0x0302, OP_CREATE, &[0xFF; 4], false)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub flags: u8,
    pub key: u16,
    pub op: u8,
    pub data: Vec<u8>,
}

impl Frame {
    pub fn is_reply(&self) -> bool {
        self.flags & 0x10 != 0
    }
}

/// Gathers notifications into frames; a frame can span several.
#[derive(Default)]
pub struct Reader {
    buf: Vec<u8>,
}

impl Reader {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<Frame> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            match self.buf.iter().position(|&b| b == 0xAB) {
                Some(0) => {}
                Some(i) => {
                    self.buf.drain(..i);
                }
                None => {
                    self.buf.clear();
                    break;
                }
            }
            if self.buf.len() < 9 {
                break;
            }
            let len = u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize;
            if len < 3 || len > 0x4000 {
                self.buf.remove(0);
                continue;
            }
            if self.buf.len() < len + 6 {
                break;
            }
            let body = &self.buf[6..6 + len];
            if crc16(body) != u16::from_be_bytes([self.buf[4], self.buf[5]]) {
                self.buf.remove(0);
                continue;
            }
            out.push(Frame {
                flags: self.buf[1],
                key: u16::from_be_bytes([body[0], body[1]]),
                op: body[2],
                data: body[3..].to_vec(),
            });
            self.buf.drain(..len + 6);
        }
        out
    }
}

/// One block of a file under a `07xx` key: `0, total u32, offset u32, bytes` (BE).
pub fn file_block(key: u16, file: &[u8], offset: usize) -> Vec<u8> {
    let end = (offset + BLOCK).min(file.len());
    let mut d = vec![0u8];
    d.extend((file.len() as u32).to_be_bytes());
    d.extend((offset as u32).to_be_bytes());
    d.extend_from_slice(&file[offset..end]);
    frame(key, OP_WRITE, &d, false)
}

/// The watch's answer to a block: (code, total, received). Code 0 = go on.
pub fn file_ack(f: &Frame) -> Option<(u8, u32, u32)> {
    let d = &f.data;
    if d.len() < 9 {
        return None;
    }
    Some((d[0], u32::from_be_bytes([d[1], d[2], d[3], d[4]]), u32::from_be_bytes([d[5], d[6], d[7], d[8]])))
}

pub fn file_error(code: u8) -> &'static str {
    match code {
        0x11 => "clave no admitida",
        0x12 => "demasiado grande para su zona",
        0x13 => "bloque fuera de orden",
        0x14 => "la ventana correspondiente está abierta en el reloj",
        0x15 => "fallo de flash",
        _ => "código desconocido",
    }
}

/// Keys of the files the watch takes (docs/07 §1).
pub fn file_key(name: &str) -> Option<u16> {
    Some(match name {
        "dial" | "esfera" => 0x0701,
        "agps" => 0x0702,
        "font" | "fuente" => 0x0703,
        "ui" => 0x0705,
        "gps" => 0x070E,
        _ => return u16::from_str_radix(name.trim_start_matches("0x"), 16).ok().filter(|k| k >> 8 == 7),
    })
}

/// Device information (`023E`, V2): platform, prototype, firmware flag, full version… as
/// strings separated in the payload by NULs; the firmware builds it at `0x605478C`.
pub fn printable(d: &[u8]) -> Vec<String> {
    d.split(|&b| b == 0)
        .map(|s| s.iter().filter(|b| b.is_ascii_graphic() || **b == b' ').map(|&b| b as char).collect::<String>())
        .filter(|s| s.len() >= 2)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_frame_is_the_captured_one() {
        // BleManager.HANDSHAKE_CMD: AB 01 00 07 B1 B2 03 02 20 FF FF FF FF
        assert_eq!(session(), [0xAB, 0x01, 0x00, 0x07, 0xB1, 0xB2, 0x03, 0x02, 0x20, 0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn frames_survive_being_split() {
        let a = frame(0x0204, OP_READ, &[], true);
        let b = frame(0x0701, OP_WRITE, &[0, 0, 0, 0, 10, 0, 0, 0, 10, 0], true);
        let mut all = vec![0x00, 0x55];
        all.extend(&a);
        all.extend(&b);
        let mut r = Reader::default();
        let mut got = r.feed(&all[..7]);
        got.extend(r.feed(&all[7..]));
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].key, got[0].op, got[0].is_reply()), (0x0204, 0x10, true));
        assert_eq!(file_ack(&got[1]), Some((0, 10, 10)));
    }

    #[test]
    fn a_block_is_what_the_app_sends() {
        let file: Vec<u8> = (0..2000u32).map(|i| i as u8).collect();
        let f = file_block(0x0701, &file, 1018);
        assert_eq!(&f[6..9], [0x07, 0x01, 0x00]);
        assert_eq!(&f[9..18], [0, 0, 0, 0x07, 0xD0, 0, 0, 0x03, 0xFA]);
        assert_eq!(f.len(), 18 + 982);
    }
}
