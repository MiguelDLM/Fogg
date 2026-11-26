//! The radio: find the watch, connect, and speak both protocols over one connection.

use std::time::Duration;

use btleplug::api::{Central, CharPropFlags, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::{sleep, timeout, Instant};

use crate::{rcsp, sma};

pub type Res<T> = Result<T, String>;

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

/// Something heard while scanning.
#[derive(Clone, Debug)]
pub struct Found {
    pub address: String,
    pub name: String,
    pub rssi: Option<i16>,
    /// Advertises the watch protocol (Nordic UART) or JieLi's (AE00).
    pub sma: bool,
    pub rcsp: bool,
    /// A watch in its update loader: the address it had before.
    pub loader: bool,
    pub loader_data: Option<Vec<u8>>,
}

pub async fn adapter() -> Res<Adapter> {
    let m = Manager::new().await.map_err(e)?;
    m.adapters().await.map_err(e)?.into_iter().next().ok_or_else(|| "no hay adaptador Bluetooth".into())
}

/// Listen for `secs` seconds; most likely watches first.
pub async fn scan(secs: u64) -> Res<Vec<Found>> {
    let a = adapter().await?;
    a.start_scan(ScanFilter::default()).await.map_err(e)?;
    sleep(Duration::from_secs(secs)).await;
    let _ = a.stop_scan().await;
    let mut out = Vec::new();
    for p in a.peripherals().await.map_err(e)? {
        let Ok(Some(pr)) = p.properties().await else { continue };
        let m = pr.manufacturer_data.get(&rcsp::COMPANY).cloned();
        out.push(Found {
            address: pr.address.to_string(),
            name: pr.local_name.unwrap_or_default(),
            rssi: pr.rssi,
            sma: pr.services.contains(&sma::SERVICE),
            rcsp: pr.services.contains(&rcsp::SERVICE),
            loader: m.as_deref().is_some_and(|m| rcsp::is_loader(m, None)),
            loader_data: m,
        });
    }
    out.sort_by_key(|f| (!(f.sma || f.loader), -(f.rssi.unwrap_or(-200) as i32)));
    Ok(out)
}

/// Wait for a loader whose advertisement carries `old` (any loader if None).
pub async fn find_loader(old: Option<&str>, secs: u64) -> Res<String> {
    let a = adapter().await?;
    a.start_scan(ScanFilter::default()).await.map_err(e)?;
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for p in a.peripherals().await.map_err(e)? {
            if let Ok(Some(pr)) = p.properties().await {
                if pr.manufacturer_data.get(&rcsp::COMPANY).is_some_and(|m| rcsp::is_loader(m, old)) {
                    let _ = a.stop_scan().await;
                    return Ok(pr.address.to_string());
                }
            }
        }
        sleep(Duration::from_millis(500)).await;
    }
    let _ = a.stop_scan().await;
    Err("no aparece el cargador de actualización".into())
}

enum Transport {
    Btleplug {
        p: Peripheral,
        sma_w: Option<Characteristic>,
        rcsp_w: Option<Characteristic>,
    },
    #[cfg(target_os = "linux")]
    L2cap(crate::l2cap::L2capLink),
}

pub struct Watch {
    pub address: String,
    io: Transport,
    sma_rx: UnboundedReceiver<Vec<u8>>,
    rcsp_rx: UnboundedReceiver<Vec<u8>>,
    reader: sma::Reader,
    pending: Vec<sma::Frame>,
    /// Bytes per write; BlueZ negotiates the MTU on its own and does not say which.
    pub chunk: usize,
    pub log: bool,
}

impl Watch {
    /// Connect to the device at this address (it has to be advertising; scan briefly first).
    pub async fn connect(address: &str) -> Res<Watch> {
        #[cfg(target_os = "linux")]
        if let Ok((link, sma_rx, rcsp_rx)) = crate::l2cap::connect(address).await {
            let chunk = link.chunk;
            return Ok(Watch {
                address: address.to_uppercase(),
                io: Transport::L2cap(link),
                sma_rx,
                rcsp_rx,
                reader: sma::Reader::default(),
                pending: Vec::new(),
                chunk,
                log: false,
            });
        }
        let a = adapter().await?;
        a.start_scan(ScanFilter::default()).await.map_err(e)?;
        let end = Instant::now() + Duration::from_secs(15);
        let p = loop {
            let mut hit = None;
            for p in a.peripherals().await.map_err(e)? {
                if p.address().to_string().eq_ignore_ascii_case(address) {
                    hit = Some(p);
                }
            }
            if let Some(p) = hit {
                break p;
            }
            if Instant::now() > end {
                let _ = a.stop_scan().await;
                return Err(format!("{address} no aparece (¿está conectado al teléfono? solo admite una conexión)"));
            }
            sleep(Duration::from_millis(300)).await;
        };
        let _ = a.stop_scan().await;
        timeout(Duration::from_secs(20), p.connect()).await.map_err(|_| "no conecta".to_string())?.map_err(e)?;
        p.discover_services().await.map_err(e)?;
        let chars = p.characteristics();
        let find = |u| chars.iter().find(|c| c.uuid == u).cloned();
        let (sma_w, sma_n, rcsp_w, rcsp_n) = (find(sma::WRITE), find(sma::NOTIFY), find(rcsp::WRITE), find(rcsp::NOTIFY));
        if sma_n.is_none() && rcsp_n.is_none() {
            let _ = p.disconnect().await;
            return Err("ni el servicio del reloj (6E400001) ni el de JieLi (AE00)".into());
        }
        let mut stream = p.notifications().await.map_err(e)?;
        for c in [&sma_n, &rcsp_n].into_iter().flatten() {
            p.subscribe(c).await.map_err(e)?;
        }
        let (ts, sma_rx) = unbounded_channel();
        let (tr, rcsp_rx) = unbounded_channel();
        tokio::spawn(async move {
            while let Some(n) = stream.next().await {
                let _ = if n.uuid == sma::NOTIFY { ts.send(n.value) } else if n.uuid == rcsp::NOTIFY { tr.send(n.value) } else { Ok(()) };
            }
        });
        let chunk = if sma_w.as_ref().or(rcsp_w.as_ref()).is_some_and(|c| c.properties.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE)) { 180 } else { 20 };
        Ok(Watch {
            address: address.to_uppercase(),
            io: Transport::Btleplug { p, sma_w, rcsp_w },
            sma_rx,
            rcsp_rx,
            reader: sma::Reader::default(),
            pending: Vec::new(),
            chunk,
            log: false,
        })
    }

    pub fn has_sma(&self) -> bool {
        match &self.io {
            Transport::Btleplug { sma_w, .. } => sma_w.is_some(),
            #[cfg(target_os = "linux")]
            Transport::L2cap(l) => l.sma_w.is_some(),
        }
    }
    pub fn has_rcsp(&self) -> bool {
        match &self.io {
            Transport::Btleplug { rcsp_w, .. } => rcsp_w.is_some(),
            #[cfg(target_os = "linux")]
            Transport::L2cap(l) => l.rcsp_w.is_some(),
        }
    }

    pub async fn disconnect(self) {
        match self.io {
            Transport::Btleplug { p, .. } => {
                let _ = p.disconnect().await;
            }
            #[cfg(target_os = "linux")]
            Transport::L2cap(l) => l.close(),
        }
    }

    async fn write(&mut self, rcsp_side: bool, bytes: &[u8]) -> Res<()> {
        if self.log {
            eprintln!("> {}{}", if rcsp_side { "R " } else { "S " }, hex(bytes));
        }
        match &self.io {
            Transport::Btleplug { p, sma_w, rcsp_w } => {
                let c = if rcsp_side { rcsp_w.clone() } else { sma_w.clone() }.ok_or("ese servicio no está")?;
                let mut i = 0;
                while i < bytes.len() {
                    let n = self.chunk.min(bytes.len() - i);
                    match p.write(&c, &bytes[i..i + n], WriteType::WithoutResponse).await {
                        Ok(()) => i += n,
                        Err(err) if self.chunk > 20 => {
                            // Larger than this link takes: fall back to the minimum ATT size.
                            if self.log {
                                eprintln!("  escritura de {n} B rechazada ({err}); paso a 20 B");
                            }
                            self.chunk = 20;
                        }
                        Err(err) => return Err(e(err)),
                    }
                }
            }
            #[cfg(target_os = "linux")]
            Transport::L2cap(l) => {
                let h = if rcsp_side { l.rcsp_w } else { l.sma_w }.ok_or("ese servicio no está")?;
                let mut i = 0;
                while i < bytes.len() {
                    let n = self.chunk.min(bytes.len() - i);
                    l.write_without_response(h, &bytes[i..i + n])?;
                    i += n;
                }
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------- the watch protocol

    /// Next frame from the watch; what it sends on its own is acknowledged like the app does.
    async fn frame(&mut self, until: Instant) -> Res<sma::Frame> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let chunk = timeout(left, self.sma_rx.recv()).await.map_err(|_| "el reloj no contesta".to_string())?.ok_or("desconectado")?;
            for f in self.reader.feed(&chunk) {
                if self.log {
                    eprintln!("< S {:04X} op {:02X} {}{}", f.key, f.op, if f.is_reply() { "(resp) " } else { "" }, hex(&f.data));
                }
                if !f.is_reply() && f.key != 0x0609 {
                    let a = sma::ack(f.key, f.op);
                    self.write(false, &a).await?;
                }
                self.pending.push(f);
            }
            if !self.pending.is_empty() {
                return Ok(self.pending.remove(0));
            }
        }
    }

    /// A request and the watch's reply to that key.
    pub async fn request(&mut self, key: u16, op: u8, data: &[u8]) -> Res<sma::Frame> {
        self.write(false, &sma::frame(key, op, data, false)).await?;
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let f = self.frame(until).await?;
            if f.key == key && f.is_reply() {
                return Ok(f);
            }
        }
    }

    /// `0302` create, as the app opens every connection.
    pub async fn session(&mut self) -> Res<()> {
        let f = self.request(0x0302, sma::OP_CREATE, &[0xFF; 4]).await?;
        if f.op == sma::OP_DELETE {
            return Err("el reloj no está emparejado con nadie: emparéjalo antes con la app".into());
        }
        Ok(())
    }

    /// A file under a 07xx key, block by block as the watch confirms.
    pub async fn send_file(&mut self, key: u16, file: &[u8], mut progress: impl FnMut(u64, u64)) -> Res<()> {
        let mut off = 0usize;
        let mut tries = 0;
        while off < file.len() {
            self.write(false, &sma::file_block(key, file, off)).await?;
            let until = Instant::now() + Duration::from_secs(10);
            let f = loop {
                match self.frame(until).await {
                    Ok(f) if f.key == key && f.is_reply() => break Ok(f),
                    Ok(_) => continue,
                    Err(x) => break Err(x),
                }
            };
            let f = match f {
                Ok(f) => f,
                Err(_) if tries < 3 => {
                    tries += 1;
                    continue;
                }
                Err(x) => return Err(x),
            };
            tries = 0;
            let (code, total, done) = sma::file_ack(&f).ok_or("respuesta de bloque corta")?;
            if code != 0 {
                return Err(format!("el reloj paró el envío: {code:#04x} {}", sma::file_error(code)));
            }
            progress(done as u64, total as u64);
            if done as usize <= off && off != 0 {
                return Err(format!("el reloj no avanza (va por {done})"));
            }
            off = done as usize;
        }
        Ok(())
    }

    /// A read that comes in several frames (op 10, then 11 while there is more): their data.
    pub async fn read_all(&mut self, key: u16, max: usize) -> Res<Vec<sma::Frame>> {
        let mut out = vec![self.request(key, sma::OP_READ, &[]).await?];
        while out.len() < max {
            let f = self.request(key, sma::OP_READ_ON, &[]).await?;
            // 0706 answers a lone byte when there is nothing left.
            let empty = f.data.len() <= 1;
            out.push(f);
            if empty {
                break;
            }
        }
        Ok(out)
    }

    // -------------------------------------------------------------- RCSP

    /// Run an RCSP session (challenge, information and, with a file, the update) until it
    /// says it is over. `on` sees every event; Ready comes back once the watch is described.
    pub async fn rcsp(&mut self, s: &mut rcsp::Session, quiet: Duration, mut on: impl FnMut(&rcsp::Event)) -> Res<rcsp::Event> {
        let mut pending = s.start();
        loop {
            for ev in std::mem::take(&mut pending) {
                on(&ev);
                match ev {
                    rcsp::Event::Write(b) => self.write(true, &b).await?,
                    rcsp::Event::Progress(..) => {}
                    rcsp::Event::Ready if !s.updating() => return Ok(rcsp::Event::Ready),
                    rcsp::Event::Ready => {}
                    other => return Ok(other),
                }
            }
            let chunk = timeout(quiet, self.rcsp_rx.recv()).await.map_err(|_| "el reloj no contesta por AE00".to_string())?.ok_or("desconectado")?;
            if self.log {
                eprintln!("< R {}", hex(&chunk));
            }
            pending = s.received(&chunk);
        }
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
