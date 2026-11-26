//! JieLi "ENC" cipher — a clean-room reimplementation.
//!
//! The cipher is a stream XOR whose keystream is produced by a 16-bit LFSR using
//! the CRC-16 polynomial 0x1021. This was derived by observing firmware bytes, not
//! from any vendor source.

/// XOR `data` with the LFSR keystream seeded with `key` (restarted at the start of `data`).
///
/// Keystream byte sequence: emit `key & 0xFF`, then `key = (key << 1) ^ (0x1021 if bit15 else 0)`.
pub fn xor_key(data: &[u8], mut key: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        out.push(b ^ (key as u8));
        key = (key << 1) ^ if key & 0x8000 != 0 { 0x1021 } else { 0 };
    }
    out
}

/// In-place variant of [`xor_key`].
pub fn xor_key_inplace(data: &mut [u8], mut key: u16) {
    for b in data.iter_mut() {
        *b ^= key as u8;
        key = (key << 1) ^ if key & 0x8000 != 0 { 0x1021 } else { 0 };
    }
}

/// Address-keyed mode: each aligned 32-byte block at address `A` is XORed with the
/// keystream seeded with `chipkey ^ ((A >> 2) & 0xFFFF)`. Being a XOR, the same
/// function both encrypts and decrypts.
///
/// `addr` is the address of `data[0]` within its own address space (the whole `.ufw`
/// for top-level members, or the app-area base for app files).
pub fn enc_blocks(data: &[u8], chipkey: u16, addr: usize) -> Vec<u8> {
    const BLK: usize = 32;
    let pad = addr % BLK;
    let start = addr - pad;
    let mut buf = vec![0u8; pad];
    buf.extend_from_slice(data);
    let mut out = Vec::with_capacity(buf.len());
    let mut o = 0;
    while o < buf.len() {
        let a = start + o;
        let key = chipkey ^ ((a >> 2) & 0xFFFF) as u16;
        let end = (o + BLK).min(buf.len());
        out.extend_from_slice(&xor_key(&buf[o..end], key));
        o += BLK;
    }
    out[pad..pad + data.len()].to_vec()
}
