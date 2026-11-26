//! CRC-16/XMODEM (poly 0x1021, init 0, no reflection) — the checksum JieLi uses
//! across the whole container. Clean-room: this is a standard, well-known CRC.

/// Compute CRC-16/XMODEM of `data` starting from `init` (use 0 for the container).
pub fn crc16(data: &[u8], init: u16) -> u16 {
    let mut c = init;
    for &b in data {
        c ^= (b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}
