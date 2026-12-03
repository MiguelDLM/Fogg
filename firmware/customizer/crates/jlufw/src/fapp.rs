//! Fogg apps: packages (`.fapp`, from `firmware/apps/sdk/build.py`) and the watch's app store
//! (`firmware/mods/app-host`, BLE key `07F4`). The phone side of `firmware/apps/sdk/fapp.h`.
//!
//! Install: ask the watch where the app fits (`alloc`), relocate the image to that address
//! ([`Package::install_blob`]), send the blob as a `07F4` file. The watch checks the header on the
//! first block, writes the image, and on the last block checks the CRC before marking it installed.

pub const KEY: u16 = 0x07F4;
/// The newest app interface the host runs; it also runs older ones (1: no app data).
pub const ABI: u16 = 4;
pub const HDR_SIZE: usize = 64;
pub const NAME_LEN: usize = 12;
pub const STATE_PENDING: u32 = 0xFFFF_FFFF;
pub const STATE_VALID: u32 = 0x4B4F_5041;
pub const HDR_MAGIC: u32 = 0x3144_4846;
pub const IMAGE_MAGIC: u32 = 0x5050_4146;
pub const CPU_WINDOW: u32 = 0x0400_0000;
pub const RAM_MAX: u32 = 0x4_0000;
pub const SECTOR: u32 = 0x1000;

pub const CMD_MEM: u8 = 1;
pub const CMD_LIST: u8 = 2;
pub const CMD_ALLOC: u8 = 3;
pub const CMD_REMOVE: u8 = 4;
/// ABI 2: the app's data follows as a 07F4 file (u32 length + bytes), see [`data_blob`].
pub const CMD_DATA: u8 = 5;
pub const REMOVE_CONFIRM: u8 = 0xA5;

/// CRC-32 (IEEE, zlib), as the host computes it.
pub fn crc32(d: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in d {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn u16le(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}
fn u32le(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
fn u32be(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes(d[o..o + 4].try_into().unwrap())
}

fn name_of(units: &[u16]) -> String {
    String::from_utf16_lossy(&units[..units.iter().position(|&c| c == 0).unwrap_or(units.len())])
}

#[derive(Clone, Debug)]
pub struct Package {
    pub abi: u16,
    pub version: u16,
    pub app_id: u32,
    pub ram_size: u32,
    pub name: [u16; NAME_LEN],
    pub relocs: Vec<u32>,
    /// Linked at 0.
    pub image: Vec<u8>,
    /// Bytes reserved after the image for the app's data (ABI 2; whole sectors, 0: none).
    pub data_size: u32,
}

impl Package {
    pub fn parse(d: &[u8]) -> Result<Package, String> {
        if d.len() < 64 || &d[..4] != b"FPK1" {
            return Err("no es un paquete de app Fogg (.fapp)".into());
        }
        let (abi, version, app_id, ram_size) = (u16le(d, 4), u16le(d, 6), u32le(d, 8), u32le(d, 12));
        let (len, n) = (u32le(d, 16) as usize, u32le(d, 20) as usize);
        let mut name = [0u16; NAME_LEN];
        for (i, c) in name.iter_mut().enumerate() {
            *c = u16le(d, 24 + 2 * i);
        }
        let start = 64 + 4 * n;
        if d.len() != start + len {
            return Err(format!("paquete truncado: {} B, esperados {}", d.len(), start + len));
        }
        let relocs: Vec<u32> = (0..n).map(|i| u32le(d, 64 + 4 * i)).collect();
        let image = d[start..].to_vec();
        let data_size = u32le(d, 48);
        if abi == 0 || abi > ABI {
            return Err(format!("la app es de la interfaz {abi}; se admiten hasta la {ABI}"));
        }
        if data_size % SECTOR != 0 || (abi < 2 && data_size != 0) {
            return Err(format!("espacio de datos no válido: {data_size} B"));
        }
        if ram_size > RAM_MAX {
            return Err(format!("pide {ram_size} B de RAM; el máximo es {RAM_MAX}"));
        }
        if image.len() < 32 || u32le(&image, 0) != IMAGE_MAGIC || u32le(&image, 8) != ram_size {
            return Err("la imagen no empieza con un fapp_t válido".into());
        }
        if relocs.iter().any(|&r| r as usize + 4 > image.len() || r % 2 != 0) {
            return Err("reubicación fuera de la imagen".into());
        }
        Ok(Package { abi, version, app_id, ram_size, name, relocs, image, data_size })
    }

    pub fn name(&self) -> String {
        name_of(&self.name)
    }

    /// Bytes of the header + image (the store header's `total`).
    pub fn total(&self) -> u32 {
        (HDR_SIZE + self.image.len()) as u32
    }

    /// What the app takes in the store: header + image in whole sectors, then its data area. This is
    /// the size to ask `CMD_ALLOC` for.
    pub fn footprint(&self) -> u32 {
        ((self.total() + SECTOR - 1) & !(SECTOR - 1)) + self.data_size
    }

    /// What goes over `07F4` to install at `addr` (external flash): the store header in state
    /// PENDING, then the image relocated to the CPU address it will run at.
    pub fn install_blob(&self, addr: u32) -> Vec<u8> {
        let base = CPU_WINDOW + addr + HDR_SIZE as u32;
        let mut img = self.image.clone();
        for &r in &self.relocs {
            let o = r as usize;
            let v = u32le(&img, o).wrapping_add(base);
            img[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        let mut h = Vec::with_capacity(HDR_SIZE);
        h.extend(STATE_PENDING.to_le_bytes());
        h.extend(HDR_MAGIC.to_le_bytes());
        h.extend(addr.to_le_bytes());
        h.extend(self.total().to_le_bytes());
        h.extend(crc32(&img).to_le_bytes());
        h.extend(self.ram_size.to_le_bytes());
        h.extend(self.app_id.to_le_bytes());
        h.extend(self.version.to_le_bytes());
        h.extend(self.abi.to_le_bytes());
        for c in self.name {
            h.extend(c.to_le_bytes());
        }
        h.extend(self.data_size.to_le_bytes());
        let crc = crc32(&h[4..60]);
        h.extend(crc.to_le_bytes());
        h.extend(img);
        h
    }
}

/// The store and memory as the watch reports them (`CMD_MEM`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub abi: u8,
    pub store_start: u32,
    pub store_end: u32,
    pub used: u32,
    /// The biggest app that can be installed now (header included, whole sectors).
    pub largest: u32,
    pub apps: u32,
    pub psram_free: u32,
    pub psram_min: u32,
    pub ram_max: u32,
    pub running: bool,
}

impl Memory {
    pub fn parse(d: &[u8]) -> Result<Memory, String> {
        if d.len() < 35 || d[0] != 0 {
            return Err("respuesta de memoria inválida (¿falta el mod app-host?)".into());
        }
        Ok(Memory {
            abi: d[1],
            store_start: u32be(d, 2),
            store_end: u32be(d, 6),
            used: u32be(d, 10),
            largest: u32be(d, 14),
            apps: u32be(d, 18),
            psram_free: u32be(d, 22),
            psram_min: u32be(d, 26),
            ram_max: u32be(d, 30),
            running: d[34] != 0,
        })
    }
    pub fn size(&self) -> u32 {
        self.store_end - self.store_start
    }
    pub fn free(&self) -> u32 {
        self.size() - self.used
    }
    /// Why `p` cannot be installed now, as the watch would refuse it.
    pub fn refuse(&self, p: &Package) -> Option<String> {
        let need = p.footprint();
        if p.abi as u8 > self.abi {
            Some(format!("la app es de la interfaz {}; este reloj solo admite hasta la {}", p.abi, self.abi))
        } else if self.running {
            Some("hay una app abierta en el reloj: ciérrala antes".into())
        } else if p.ram_size > self.ram_max {
            Some(format!("pide {} KB de RAM; el máximo es {} KB", p.ram_size / 1024, self.ram_max / 1024))
        } else if need > self.largest {
            Some(format!(
                "necesita {} KB y el mayor hueco libre es de {} KB ({} KB libres en total)",
                need / 1024,
                self.largest / 1024,
                self.free() / 1024
            ))
        } else {
            None
        }
    }
}

/// One installed app (`CMD_LIST`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub addr: u32,
    pub total: u32,
    pub ram_size: u32,
    pub app_id: u32,
    pub version: u16,
    pub name: String,
}

pub const ENTRY_LEN: usize = 18 + 2 * NAME_LEN;

/// `CMD_LIST` answer: (apps installed in total, the entries in this page).
pub fn parse_list(d: &[u8]) -> Result<(u32, Vec<Entry>), String> {
    if d.len() < 2 || d[0] != 0 {
        return Err("respuesta de lista inválida".into());
    }
    let mut out = Vec::new();
    let mut o = 2;
    while o + ENTRY_LEN <= d.len() {
        let units: Vec<u16> = (0..NAME_LEN).map(|i| u16le(d, o + 18 + 2 * i)).collect();
        out.push(Entry {
            addr: u32be(d, o),
            total: u32be(d, o + 4),
            ram_size: u32be(d, o + 8),
            app_id: u32be(d, o + 12),
            version: u16::from_be_bytes([d[o + 16], d[o + 17]]),
            name: name_of(&units),
        });
        o += ENTRY_LEN;
    }
    Ok((d[1] as u32, out))
}

pub fn status(code: u8) -> &'static str {
    match code {
        0 => "bien",
        1 => "orden desconocida",
        3 => "no hay hueco libre suficiente",
        4 => "pide más RAM de la permitida",
        5 => "no hay ninguna app en esa dirección",
        6 => "hay una app abierta en el reloj",
        7 => "petición inválida",
        _ => "código desconocido",
    }
}

/// `CMD_DATA` query: the app installed at `addr` will receive `blob.len()` bytes of data.
pub fn data_query(addr: u32, blob_len: u32) -> Vec<u8> {
    let mut q = vec![CMD_DATA];
    q.extend(addr.to_be_bytes());
    q.extend(blob_len.to_be_bytes());
    q
}

/// The 07F4 file with an app's data: its length (u32 LE), then the bytes.
pub fn data_blob(data: &[u8]) -> Vec<u8> {
    let mut b = (data.len() as u32).to_le_bytes().to_vec();
    b.extend_from_slice(data);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg() -> Package {
        let mut image = vec![0u8; 64];
        image[0..4].copy_from_slice(&IMAGE_MAGIC.to_le_bytes());
        image[4..6].copy_from_slice(&ABI.to_le_bytes());
        image[8..12].copy_from_slice(&16u32.to_le_bytes());
        image[12..16].copy_from_slice(&0x30u32.to_le_bytes()); // a pointer into the image, linked at 0
        let mut name = [0u16; NAME_LEN];
        for (i, c) in "Prueba".encode_utf16().enumerate() {
            name[i] = c;
        }
        Package { abi: ABI, version: 2, app_id: 7, ram_size: 16, name, relocs: vec![12], image, data_size: 0 }
    }

    #[test]
    fn crc32_matches_zlib() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn package_roundtrip_and_relocation() {
        let p = pkg();
        let mut d = b"FPK1".to_vec();
        d.extend(p.abi.to_le_bytes());
        d.extend(p.version.to_le_bytes());
        d.extend(p.app_id.to_le_bytes());
        d.extend(p.ram_size.to_le_bytes());
        d.extend((p.image.len() as u32).to_le_bytes());
        d.extend(1u32.to_le_bytes());
        for c in p.name {
            d.extend(c.to_le_bytes());
        }
        d.extend([0u8; 16]);
        d.extend(12u32.to_le_bytes());
        d.extend(&p.image);
        let q = Package::parse(&d).unwrap();
        assert_eq!(q.name(), "Prueba");
        let blob = q.install_blob(0xF8_3000);
        assert_eq!(blob.len(), 64 + 64);
        assert_eq!(u32le(&blob, 0), STATE_PENDING);
        assert_eq!(u32le(&blob, 8), 0xF8_3000);
        assert_eq!(u32le(&blob, 60), crc32(&blob[4..60]));
        assert_eq!(u32le(&blob, 16), crc32(&blob[64..]));
        // The pointer now points at the CPU address of the image + 0x30.
        assert_eq!(u32le(&blob, 64 + 12), CPU_WINDOW + 0xF8_3000 + 64 + 0x30);
    }

    #[test]
    fn memory_refuses_what_does_not_fit() {
        let m = Memory {
            abi: ABI as u8, store_start: 0xF8_1000, store_end: 0xFE_0000, used: 0, largest: 0x1000, apps: 0,
            psram_free: 300_000, psram_min: 200_000, ram_max: RAM_MAX, running: false,
        };
        let p = pkg();
        assert!(m.refuse(&p).is_none());
        let big = Package { image: vec![0; 0x2000], ..p.clone() };
        assert!(m.refuse(&big).unwrap().contains("mayor hueco"));
        let busy = Memory { running: true, ..m };
        assert!(busy.refuse(&p).is_some());
        // A watch whose app-host is older than the app's interface.
        let old = Memory { abi: 1, ..m };
        assert!(old.refuse(&p).unwrap().contains("interfaz"));
        // The data area counts: whole sectors of image, then the data.
        let with_data = Package { data_size: 0x1000, ..p.clone() };
        assert_eq!(with_data.footprint(), 0x2000);
        assert!(m.refuse(&with_data).unwrap().contains("mayor hueco"));
    }
}
