//! What can be done to a watch, start to end: shared by `jlufw ble …` and the GUI.

use std::time::Duration;

use rand::RngCore;

use crate::link::{self, Res, Watch};
use crate::{rcsp, sma, ufw};

/// What the watch says about itself.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub address: String,
    pub identity: Vec<String>,
    pub firmware: Option<String>,
    pub battery: Option<u8>,
    pub ui_pack: Option<String>,
    pub gps: Option<String>,
    pub custom_caps: Option<u32>,
    /// Fogg version from 07FE (ver 2), e.g. "1.0.0 es-en"; "desarrollo" for a hand-built firmware.
    pub fogg_version: Option<String>,
    pub rcsp: Option<rcsp::Info>,
    pub notes: Vec<String>,
}

/// The Fogg version a 07FE reply of format 2 carries (bytes 17..21: major, minor, patch, variant).
pub fn fogg_version(d: &[u8]) -> Option<String> {
    if d.len() < 21 || &d[..4] != b"FOGG" || d[4] < 2 {
        return None;
    }
    let variant = match d[20] {
        0 => return Some("desarrollo (compilado a mano)".into()),
        1 => "intl".to_string(),
        2 => "es-en".to_string(),
        v => format!("variante {v}"),
    };
    Some(format!("{}.{}.{} {variant}", d[17], d[18], d[19]))
}

impl Report {
    /// The firmware flag (model mark) it reported, e.g. G6_NEW_Kronos_Thunder.
    pub fn product(&self) -> Option<String> {
        self.identity.iter().find(|s| s.contains('_') && !s.contains("_V0")).cloned()
    }

    /// Human-readable list of custom firmware capabilities announced via 07FE.
    pub fn custom_caps_label(&self) -> Option<String> {
        let mask = self.custom_caps?;
        let mut names = Vec::new();
        if mask & 0x01 != 0 {
            names.push("mem-read (07F0)");
        }
        if mask & 0x02 != 0 {
            names.push("ext-image (07F1)");
        }
        if mask & 0x04 != 0 {
            names.push("second-tz");
        }
        if mask & 0x08 != 0 {
            names.push("my-qr");
        }
        if names.is_empty() {
            Some(format!("máscara {mask:#010x}"))
        } else {
            Some(format!("{} ({mask:#010x})", names.join(", ")))
        }
    }
}

fn challenge() -> [u8; 16] {
    let mut c = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut c);
    c
}

/// Session, identity, versions and battery; then RCSP's challenge and its description.
pub async fn info(w: &mut Watch) -> Res<Report> {
    let mut r = Report { address: w.address.clone(), ..Default::default() };
    if w.has_sma() {
        w.session().await?;
        if let Ok(f) = w.request(0x023E, sma::OP_READ, &[]).await {
            r.identity = sma::printable(&f.data);
        }
        if let Ok(f) = w.request(0x0204, sma::OP_READ, &[]).await {
            r.firmware = Some(f.data.iter().map(|b| b.to_string()).collect::<Vec<_>>().join("."));
        }
        if let Ok(f) = w.request(0x0203, sma::OP_READ, &[]).await {
            r.battery = f.data.first().copied();
        }
        if let Ok(f) = w.request(0x0217, sma::OP_READ, &[]).await {
            r.ui_pack = Some(if f.data.len() == 3 && f.data.iter().all(|&b| b < 0x20) {
                format!("{}.{}.{}", f.data[0], f.data[1], f.data[2])
            } else {
                String::from_utf8_lossy(&f.data).into_owned()
            });
        }
        if let Ok(f) = w.request(0x0264, sma::OP_READ, &[]).await {
            r.gps = (f.data.len() >= 3 && f.data[..3] != [0xFF; 3]).then(|| format!("{}.{}.{}", f.data[0], f.data[1], f.data[2]));
        }
        if let Ok(f) = w.request(0x07FE, sma::OP_READ, &[]).await {
            if f.data.len() >= 9 && &f.data[0..4] == b"FOGG" {
                r.custom_caps = Some(u32::from_be_bytes([f.data[5], f.data[6], f.data[7], f.data[8]]));
                r.fogg_version = fogg_version(&f.data);
            }
        }
    } else {
        r.notes.push("sin el servicio del reloj: ¿está en su cargador de actualización?".into());
    }
    if w.has_rcsp() {
        let mut s = rcsp::Session::new(None, challenge()).with_sn(rand::random());
        match w.rcsp(&mut s, Duration::from_secs(8), |_| {}).await {
            Ok(_) => r.rcsp = s.info,
            Err(x) => r.notes.push(format!("RCSP: {x}")),
        }
    }
    Ok(r)
}

/// Biggest file each key's flash region takes (docs/01, the app's WatchPack).
pub fn capacity(key: u16) -> usize {
    match key {
        0x0701 => 0xF0000,
        0x0702 => 0x80000,
        0x0703 => 3_633_152,
        0x0705 => 10_928_128,
        0x070E => 352_256,
        _ => usize::MAX,
    }
}

/// The UI pack version this firmware draws (config.dat); any other and no image shows.
pub const UI_BUILD: &str = "0.0.1_20240330_172129";

/// Why the watch could not use this file under this key, as the app refuses it.
pub fn file_problem(key: u16, f: &[u8]) -> Option<String> {
    if f.is_empty() || f.len() > capacity(key) {
        return Some(format!("{} B no caben en su zona ({} B)", f.len(), capacity(key)));
    }
    let txt = |a: usize, n: usize| String::from_utf8_lossy(&f[a..a + n]).into_owned();
    match key {
        0x070E => {
            let (total, boot) = (u32::from_le_bytes(f[0..4].try_into().ok()?), u32::from_le_bytes(f[4..8].try_into().ok()?));
            (f.len() < 16 || boot == 0 || boot >= total || total as usize + 16 != f.len())
                .then(|| "no es un firmware de GPS (cabecera de 16 B)".into())
        }
        0x0705 => {
            if f.len() < 0x50 || &f[..3] != b"UI\0" {
                Some("no es un pack UI".into())
            } else if format!("{}_{}", txt(0x13, 5), txt(0x18, 15)) != UI_BUILD {
                Some(format!("es el pack {}_{}; este firmware solo dibuja {UI_BUILD}", txt(0x13, 5), txt(0x18, 15)))
            } else {
                None
            }
        }
        0x0703 => (f.len() < 4 || &f[..3] != b"UFL").then(|| "no es una fuente".into()),
        _ => None,
    }
}

/// The crash dump (`0706`): the DEBUG zone, 4 KB. The watch erases it once read.
pub async fn crash_dump(w: &mut Watch) -> Res<Vec<u8>> {
    w.session().await?;
    let frames = w.read_all(0x0706, 64).await?;
    let mut out = Vec::new();
    for f in frames {
        // 0, time u32, 0 u32, 1, total u32, offset u32, bytes
        if f.data.len() > 18 {
            out.extend_from_slice(&f.data[18..]);
        }
    }
    Ok(out)
}

pub const MEM_KEY: u16 = 0x07F0;
pub const MEM_EXTERNAL: u8 = 0;
pub const MEM_INTERNAL: u8 = 1;
pub const MEM_RAM: u8 = 2;

/// Memory through the `mem-read` mod (firmware/mods/mem-read): region, start, length.
pub async fn mem_read(w: &mut Watch, region: u8, start: u32, len: u32, mut progress: impl FnMut(u64, u64)) -> Res<Vec<u8>> {
    w.session().await?;
    let mut out = Vec::with_capacity(len as usize);
    while (out.len() as u32) < len {
        let a = start + out.len() as u32;
        let n = (len - out.len() as u32).min(1000) as u16;
        let mut q = vec![region];
        q.extend(a.to_be_bytes());
        q.extend(n.to_be_bytes());
        let f = w.request(MEM_KEY, sma::OP_READ, &q).await?;
        let d = &f.data;
        if d.len() < 8 {
            return Err("el reloj no lleva el mod «mem-read» (contesta vacío a 07F0)".into());
        }
        match d[0] {
            0 => {}
            1 => return Err(format!("región {region} desconocida")),
            _ => return Err(format!("{a:#x}+{n} fuera de lo que el mod deja leer")),
        }
        out.extend_from_slice(&d[8..]);
        progress(out.len() as u64, len as u64);
        if d.len() == 8 {
            return Err("respuesta sin datos".into());
        }
    }
    Ok(out)
}

/// The PSRAM heap's bookkeeping, in internal RAM (docs/01 §5) [L]: two spans of the Thunder V006's
/// memory that the `mem-read` mod can read. Block `a` starts at the "PSRAM present" byte and ends
/// after the two LCD buffer pointers; block `b` is the allocator's counters.
pub const PSRAM_A: (u32, u32) = (0x15_C49C, 100);
pub const PSRAM_B: (u32, u32) = (0x15_C830, 28);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsramHeap {
    /// The firmware found a PSRAM chip (`GUI+2220`).
    pub present: bool,
    /// `sSlideBuff` and `sOneScreenBuff` (0 = not allocated).
    pub slide: u32,
    pub screen: u32,
    /// The heap's end block; 0 while the heap is down (screen off).
    pub end: u32,
    pub free: u32,
    /// The least that has been free since the heap was last set up.
    pub min_free: u32,
    pub allocs: u32,
    pub live: u32,
    pub frees: u32,
}

impl PsramHeap {
    /// `a` and `b`: the bytes of `PSRAM_A` and `PSRAM_B`.
    pub fn parse(a: &[u8], b: &[u8]) -> Res<PsramHeap> {
        if a.len() != PSRAM_A.1 as usize || b.len() != PSRAM_B.1 as usize {
            return Err("lectura incompleta del gestor de PSRAM".into());
        }
        let w = |d: &[u8], o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        Ok(PsramHeap {
            present: a[0] != 0,
            slide: w(a, 2308 - 2220),
            screen: w(a, 2316 - 2220),
            end: w(b, 0),
            free: w(b, 4),
            min_free: w(b, 8),
            allocs: w(b, 12),
            live: w(b, 3152 - 3136),
            frees: w(b, 3160 - 3136),
        })
    }
}

/// Through the `mem-read` mod. The model must be the Thunder V006: the addresses are its own.
pub async fn psram_heap(w: &mut Watch) -> Res<PsramHeap> {
    let a = mem_read(w, MEM_RAM, PSRAM_A.0, PSRAM_A.1, |_, _| {}).await?;
    let b = mem_read(w, MEM_RAM, PSRAM_B.0, PSRAM_B.1, |_, _| {}).await?;
    PsramHeap::parse(&a, &b)
}

/// A firmware update. `product`: the model mark the watch reported (refuses other models).
/// Stage events go to `on`. With `repair`, looks for any loader instead of `address`.
pub async fn update(address: Option<&str>, file: Vec<u8>, product: Option<&str>, log: bool, mut on: impl FnMut(&rcsp::Event)) -> Res<()> {
    ufw::check(&file, product.or(Some(ufw::THUNDER)))?;
    let mut target = match address {
        Some(a) => a.to_string(),
        None => link::find_loader(None, 60).await?,
    };
    let old = target.clone();
    for round in 0..2 {
        let mut w = Watch::connect(&target).await?;
        w.log = log;
        let mut s = rcsp::Session::new(Some(file.clone()), challenge()).with_sn(rand::random());
        let end = w.rcsp(&mut s, Duration::from_secs(25), &mut on).await;
        w.disconnect().await;
        match end? {
            rcsp::Event::Done => return Ok(()),
            rcsp::Event::Reconnect(_) if round == 0 => {
                // It restarts into the loader, which advertises the old address.
                tokio::time::sleep(Duration::from_secs(3)).await;
                target = link::find_loader(Some(&old), 60).await?;
            }
            rcsp::Event::Failed(why) => return Err(why),
            other => return Err(format!("se detuvo: {other:?}")),
        }
    }
    Err("el cargador pidió reconectar otra vez".into())
}

// ------------------------------------------------------------------ Fogg apps (mod app-host, 07F4)

use jlufw::fapp;

async fn apps_query(w: &mut Watch, q: &[u8]) -> Res<Vec<u8>> {
    let f = w.request(fapp::KEY, sma::OP_READ, q).await?;
    if f.data.is_empty() {
        return Err("el reloj no lleva el mod «app-host» (contesta vacío a 07F4)".into());
    }
    Ok(f.data)
}

/// The store and memory of the watch: what is used, the biggest app that fits, PSRAM.
pub async fn apps_memory(w: &mut Watch) -> Res<fapp::Memory> {
    fapp::Memory::parse(&apps_query(w, &[fapp::CMD_MEM]).await?)
}

/// Every installed app.
pub async fn apps_list(w: &mut Watch) -> Res<Vec<fapp::Entry>> {
    let mut out = Vec::new();
    loop {
        let (total, page) = fapp::parse_list(&apps_query(w, &[fapp::CMD_LIST, out.len() as u8]).await?)?;
        let n = page.len();
        out.extend(page);
        if n == 0 || out.len() as u32 >= total {
            return Ok(out);
        }
    }
}

/// Install a package: checked against the watch's memory first, then placed where the watch says,
/// relocated there and sent. Returns the address.
pub async fn apps_install(w: &mut Watch, p: &fapp::Package, progress: impl FnMut(u64, u64)) -> Res<u32> {
    let m = apps_memory(w).await?;
    if let Some(why) = m.refuse(p) {
        return Err(format!("no se instala: {why}"));
    }
    let mut q = vec![fapp::CMD_ALLOC];
    q.extend(p.footprint().to_be_bytes());
    q.extend(p.ram_size.to_be_bytes());
    let d = apps_query(w, &q).await?;
    if d.len() < 5 || d[0] != 0 {
        return Err(format!("el reloj no le da sitio: {}", fapp::status(d[0])));
    }
    let addr = u32::from_be_bytes(d[1..5].try_into().unwrap());
    w.send_file(fapp::KEY, &p.install_blob(addr), progress).await?;
    if !apps_list(w).await?.iter().any(|e| e.addr == addr) {
        return Err("el envío terminó pero la app no aparece instalada".into());
    }
    Ok(addr)
}

/// Send an app its data (ABI 2): what the app reads with data_read(), replacing what it had.
pub async fn apps_data(w: &mut Watch, addr: u32, data: &[u8], progress: impl FnMut(u64, u64)) -> Res<()> {
    let blob = fapp::data_blob(data);
    let d = apps_query(w, &fapp::data_query(addr, blob.len() as u32)).await?;
    if d.is_empty() || d[0] != 0 {
        let room = if d.len() >= 5 { u32::from_be_bytes(d[1..5].try_into().unwrap()) } else { 0 };
        return Err(format!("el reloj no acepta los datos: {} (espacio de datos: {room} B)", fapp::status(d.first().copied().unwrap_or(0xEE))));
    }
    w.send_file(fapp::KEY, &blob, progress).await
}

/// Remove the app at `addr`.
pub async fn apps_remove(w: &mut Watch, addr: u32) -> Res<()> {
    let mut q = vec![fapp::CMD_REMOVE];
    q.extend(addr.to_be_bytes());
    q.push(fapp::REMOVE_CONFIRM);
    let d = apps_query(w, &q).await?;
    match d[0] {
        0 => Ok(()),
        s => Err(format!("no se quitó: {}", fapp::status(s))),
    }
}
