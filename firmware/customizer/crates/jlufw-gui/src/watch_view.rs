//! "Reloj" tab: the watch over Bluetooth, like the phone app (jlufw-ble).

use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, Color32};
use jlufw_ble::link::{self, Watch};
use jlufw_ble::{ops, rcsp, sma};

use crate::{pick_dir, pick_open, pick_save};

enum Msg {
    Line(String),
    Progress(u64, u64),
    Found(Vec<link::Found>),
    Product(Option<String>),
    End(Result<String, String>),
}

pub struct WatchState {
    found: Vec<link::Found>,
    address: String,
    product: Option<String>,
    lines: Vec<String>,
    progress: Option<(u64, u64)>,
    job: Option<Receiver<Msg>>,
    kind: usize,
    file: String,
    region: usize,
    start: String,
    len: String,
    fw: String,
    understood: bool,
    log: bool,
}

impl Default for WatchState {
    fn default() -> Self {
        WatchState {
            found: vec![],
            address: String::new(),
            product: None,
            lines: vec![],
            progress: None,
            job: None,
            kind: 0,
            file: String::new(),
            region: 0,
            start: "0x594000".into(),
            len: "4096".into(),
            fw: String::new(),
            understood: false,
            log: false,
        }
    }
}

const KINDS: [(&str, u16); 5] = [("Esfera", 0x0701), ("AGPS", 0x0702), ("Fuente", 0x0703), ("Pack UI", 0x0705), ("Firmware GPS", 0x070E)];
const REGIONS: [&str; 3] = ["flash externa", "flash interna", "RAM"];

fn num(s: &str) -> Option<u32> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x") {
        u32::from_str_radix(h, 16).ok()
    } else {
        t.parse().ok()
    }
}

/// Run `f` on its own runtime; it reports through the channel.
fn spawn<F, Fut>(f: F) -> Receiver<Msg>
where
    F: FnOnce(Sender<Msg>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<String, String>>,
{
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = match tokio::runtime::Runtime::new() {
            Ok(rt) => rt.block_on(f(tx.clone())),
            Err(e) => Err(e.to_string()),
        };
        let _ = tx.send(Msg::End(out));
    });
    rx
}

async fn connect(address: &str, log: bool) -> Result<Watch, String> {
    let mut w = Watch::connect(address).await?;
    w.log = log;
    Ok(w)
}

impl WatchState {
    pub fn set_firmware(&mut self, path: String) {
        self.fw = path;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.job {
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Line(l) => self.lines.push(l),
                    Msg::Progress(d, t) => self.progress = Some((d, t)),
                    Msg::Found(f) => self.found = f,
                    Msg::Product(p) => self.product = p,
                    Msg::End(r) => {
                        self.lines.push(match r {
                            Ok(s) => s,
                            Err(e) => format!("[X] {e}"),
                        });
                        self.job = None;
                        self.progress = None;
                        break;
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        let busy = self.job.is_some();
        ui.heading("Reloj por Bluetooth");
        ui.label("Lo mismo que hace la app: sesión, ajustes, ficheros 07xx y actualizaciones por RCSP. El reloj solo admite una conexión: cierra antes la app del teléfono.");
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy, egui::Button::new("Buscar")).clicked() {
                self.job = Some(spawn(|tx| async move {
                    let f = link::scan(6).await?;
                    let n = f.len();
                    let _ = tx.send(Msg::Found(f));
                    Ok(format!("{n} dispositivos"))
                }));
            }
            ui.label("MAC:");
            ui.text_edit_singleline(&mut self.address);
            ui.checkbox(&mut self.log, "registro de paquetes (terminal)");
        });
        egui::ScrollArea::vertical().id_source("found").max_height(140.0).show(ui, |ui| {
            for f in &self.found {
                let kind = if f.loader { "  CARGADOR" } else if f.sma { "  reloj" } else { "" };
                let t = format!("{}  {:>4} dBm  {}{kind}", f.address, f.rssi.unwrap_or(0), f.name);
                if ui.selectable_label(self.address == f.address, t).clicked() {
                    self.address = f.address.clone();
                }
            }
        });
        ui.separator();
        let (addr, log) = (self.address.clone(), self.log);
        let ready = !busy && !addr.is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new("Información")).clicked() {
                let addr = addr.clone();
                self.job = Some(spawn(move |tx| async move {
                    let mut w = connect(&addr, log).await?;
                    let r = ops::info(&mut w).await;
                    w.disconnect().await;
                    let r = r?;
                    let _ = tx.send(Msg::Product(r.product()));
                    let custom_caps = r.custom_caps_label();
                    let mut s = format!("{}: {}", r.address, r.identity.join(" | "));
                    if let Some(v) = r.firmware {
                        s += &format!("\n  firmware {v}");
                    }
                    if let Some(b) = r.battery {
                        s += &format!(", batería {b} %");
                    }
                    if let Some(u) = r.ui_pack {
                        s += &format!(", pack UI {u}");
                    }
                    s += &format!(", GPS {}", r.gps.as_deref().unwrap_or("sin firmware"));
                    if let Some(c) = custom_caps {
                        s += &format!("\n  mods Fogg: {c}");
                    }
                    if let Some(v) = &r.fogg_version {
                        s += &format!("\n  Fogg {v}");
                    }
                    if let Some(i) = r.rcsp {
                        s += &format!("\n  RCSP autenticado: versión {:?}, {} copia(s), {}cargador", i.version, if i.double_backup { 2 } else { 1 }, if i.need_loader { "con " } else { "sin " });
                    }
                    for n in r.notes {
                        s += &format!("\n  {n}");
                    }
                    Ok(s)
                }));
            }
            if ui.add_enabled(ready, egui::Button::new("Volcado de errores…")).on_hover_text("0706; el reloj lo borra al leerlo").clicked() {
                if let Some(out) = pick_save("volcado.bin") {
                    let addr = addr.clone();
                    self.job = Some(spawn(move |_| async move {
                        let mut w = connect(&addr, log).await?;
                        let d = ops::crash_dump(&mut w).await;
                        w.disconnect().await;
                        let d = d?;
                        std::fs::write(&out, &d).map_err(|e| e.to_string())?;
                        Ok(format!("volcado de errores: {} B → {out}", d.len()))
                    }));
                }
            }
        });
        ui.separator();
        ui.label("Enviar un fichero");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_source("kind").selected_text(KINDS[self.kind].0).show_ui(ui, |ui| {
                for (i, k) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.kind, i, k.0);
                }
            });
            ui.text_edit_singleline(&mut self.file);
            if ui.button("…").clicked() {
                if let Some(p) = pick_open(false) {
                    self.file = p;
                }
            }
            if ui.add_enabled(ready && !self.file.is_empty(), egui::Button::new("Enviar")).clicked() {
                let (key, path) = (KINDS[self.kind].1, self.file.clone());
                let addr = addr.clone();
                self.job = Some(spawn(move |tx| async move {
                    let f = std::fs::read(&path).map_err(|e| e.to_string())?;
                    if let Some(p) = ops::file_problem(key, &f) {
                        return Err(format!("no se envía: {p}"));
                    }
                    let mut w = connect(&addr, log).await?;
                    w.session().await?;
                    let r = w.send_file(key, &f, |d, t| {
                        let _ = tx.send(Msg::Progress(d, t));
                    })
                    .await;
                    w.disconnect().await;
                    r?;
                    Ok(format!("enviado: {} B a {key:04X}", f.len()))
                }));
            }
        });
        ui.separator();
        ui.label("Leer memoria (necesita el mod «mem-read» instalado)");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_source("region").selected_text(REGIONS[self.region]).show_ui(ui, |ui| {
                for (i, r) in REGIONS.iter().enumerate() {
                    ui.selectable_value(&mut self.region, i, *r);
                }
            });
            ui.label("desde");
            ui.add(egui::TextEdit::singleline(&mut self.start).desired_width(90.0));
            ui.label("bytes");
            ui.add(egui::TextEdit::singleline(&mut self.len).desired_width(90.0));
            let args = num(&self.start).zip(num(&self.len));
            if ui.add_enabled(ready && args.is_some(), egui::Button::new("Leer…")).clicked() {
                if let (Some((start, len)), Some(out)) = (args, pick_save("memoria.bin")) {
                    let region = self.region as u8;
                    let addr = addr.clone();
                    self.job = Some(spawn(move |tx| async move {
                        let mut w = connect(&addr, log).await?;
                        let r = ops::mem_read(&mut w, region, start, len, |d, t| {
                            let _ = tx.send(Msg::Progress(d, t));
                        })
                        .await;
                        w.disconnect().await;
                        let d = r?;
                        std::fs::write(&out, &d).map_err(|e| e.to_string())?;
                        Ok(format!("{} B de {start:#x} → {out}", d.len()))
                    }));
                }
            }
            if ui
                .add_enabled(ready, egui::Button::new("Backup completo…"))
                .on_hover_text("Vuelca flash interna (2 MB) + flash externa (16 MB) reanudable y extrae ui_pack.bin, brand.bin, gps_fw.bin, fonts.bin y dial.bin")
                .clicked()
            {
                if let Some(dir) = pick_dir() {
                    let addr = addr.clone();
                    self.job = Some(spawn(move |tx| async move {
                        use std::io::Write;
                        let dir = std::path::PathBuf::from(dir);
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        for (label, region, len, fname) in [
                            ("Flash interna (2 MB)", ops::MEM_INTERNAL, 0x20_0000u32, "internal_flash_2mb.bin"),
                            ("Flash externa (16 MB)", ops::MEM_EXTERNAL, 0x100_0000u32, "external_flash_16mb.bin"),
                        ] {
                            let path = dir.join(fname);
                            let mut done = std::fs::metadata(&path).map(|m| m.len() as u32).unwrap_or(0);
                            if done == len {
                                let _ = tx.send(Msg::Line(format!("{label}: ya completo ({done} B)")));
                                continue;
                            }
                            let _ = tx.send(Msg::Line(format!("Volcando {label} desde {done} B…")));
                            let mut out = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&path)
                                .map_err(|e| e.to_string())?;
                            let mut w = connect(&addr, log).await?;
                            let mut retries = 0u32;
                            while done < len {
                                let step = (len - done).min(65536);
                                let base = done;
                                match ops::mem_read(&mut w, region, base, step, |p, _| {
                                    let _ = tx.send(Msg::Progress((base as u64) + p, len as u64));
                                })
                                .await
                                {
                                    Ok(chunk) => {
                                        out.write_all(&chunk).map_err(|e| e.to_string())?;
                                        out.flush().map_err(|e| e.to_string())?;
                                        done += chunk.len() as u32;
                                        retries = 0;
                                    }
                                    Err(e) if retries < 50 && (e.contains("desconectado") || e.contains("no contesta")) => {
                                        retries += 1;
                                        let _ = tx.send(Msg::Line(format!("reconectando en {done}/{len} ({e}, intento {retries})…")));
                                        w.disconnect().await;
                                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                                        w = connect(&addr, log).await?;
                                    }
                                    Err(e) => {
                                        w.disconnect().await;
                                        return Err(e);
                                    }
                                }
                            }
                            w.disconnect().await;
                        }
                        let ext = std::fs::read(dir.join("external_flash_16mb.bin")).map_err(|e| e.to_string())?;
                        if ext.len() >= 0x100_0000 {
                            let ui = &ext[0x594000..];
                            if ui.len() >= 0x40 && &ui[..3] == b"UI\0" {
                                let n = u32::from_le_bytes(ui[0x38..0x3C].try_into().unwrap()) as usize;
                                if n > 0x40 && n <= ui.len() {
                                    std::fs::write(dir.join("ui_pack.bin"), &ui[..n]).map_err(|e| e.to_string())?;
                                    let _ = tx.send(Msg::Line(format!("extraído ui_pack.bin ({n} B)")));
                                }
                            }
                            fn trim_ff(d: &[u8]) -> &[u8] {
                                &d[..d.iter().rposition(|&b| b != 0xFF).map(|i| i + 1).unwrap_or(0)]
                            }
                            let fonts = trim_ff(&ext[0x12D000..0x4A4000]);
                            if fonts.starts_with(b"UFL") {
                                std::fs::write(dir.join("fonts.bin"), fonts).map_err(|e| e.to_string())?;
                            }
                            let dial = trim_ff(&ext[0x4A4000..0x594000]);
                            if !dial.is_empty() {
                                std::fs::write(dir.join("dial.bin"), dial).map_err(|e| e.to_string())?;
                            }
                        }
                        Ok(format!("backup completo listo en {}", dir.display()))
                    }));
                }
            }
        });
        ui.separator();
        ui.label("Firmware (.ufw) por RCSP");
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.fw);
            if ui.button("…").clicked() {
                if let Some(p) = pick_open(true) {
                    self.fw = p;
                }
            }
        });
        ui.checkbox(&mut self.understood, "Entiendo que el reloj solo comprueba CRC: un firmware que no arranque no se recupera sin cable");
        ui.horizontal(|ui| {
            let can = !busy && self.understood && !self.fw.is_empty();
            let product = self.product.clone();
            for (label, repair) in [("Instalar", false), ("Reparar (reloj en su cargador)", true)] {
                if ui.add_enabled(can && (repair || !addr.is_empty()), egui::Button::new(label)).clicked() {
                    let (path, addr, product) = (self.fw.clone(), addr.clone(), product.clone());
                    self.job = Some(spawn(move |tx| async move {
                        let f = std::fs::read(&path).map_err(|e| e.to_string())?;
                        jlufw_ble::ufw::check(&f, product.as_deref().or(Some(jlufw_ble::ufw::THUNDER))).map_err(|e| format!("no se instala: {e}"))?;
                        let target = (!repair).then_some(addr.as_str());
                        ops::update(target, f, product.as_deref(), log, |e| {
                            let _ = tx.send(match e {
                                rcsp::Event::Progress(s, d, t) => {
                                    let _ = tx.send(Msg::Line(if *s == 1 { "paso 1/2: cargador".into() } else { "paso 2/2: firmware".into() }));
                                    Msg::Progress(*d, *t)
                                }
                                rcsp::Event::Ready => Msg::Line("autenticado".into()),
                                rcsp::Event::Reconnect(_) => Msg::Line("se reinicia en su cargador; buscándolo…".into()),
                                other => Msg::Line(format!("{other:?}").chars().take(80).collect()),
                            });
                        })
                        .await?;
                        Ok("firmware instalado; el reloj se reinicia".into())
                    }));
                }
            }
        });
        if let Some((d, t)) = self.progress {
            ui.add(egui::ProgressBar::new(if t > 0 { d as f32 / t as f32 } else { 0.0 }).text(format!("{d} / {t}")));
        } else if busy {
            ui.spinner();
        }
        ui.separator();
        egui::ScrollArea::vertical().id_source("watchlog").stick_to_bottom(true).show(ui, |ui| {
            for l in &self.lines {
                let c = if l.starts_with("[X]") { Color32::LIGHT_RED } else { ui.visuals().text_color() };
                ui.colored_label(c, l);
            }
        });
        let _ = sma::OP_READ;
    }
}
