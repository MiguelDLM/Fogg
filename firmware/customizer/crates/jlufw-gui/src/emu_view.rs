//! The watch on screen: the firmware's own code running in `jlufw-emu`.
//!
//! Nothing here draws watch UI. Pixels, layouts, animations and behaviour come from `app.bin`;
//! this module only feeds it time, input and sensor values, and shows the framebuffer.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use chrono::{Datelike, Timelike};
use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Sense, Stroke, TextureHandle, Vec2};
use jlufw::uipack::UiPack;
use jlufw_emu::render::Missing;
use jlufw_emu::watch::{external_flash, Clock, Menu, Motion, Sensors, Sleep, Watch, EXT_DIAL, EXT_UI};

use crate::pick_open;

/// How far what a window shows can be trusted. Its layout and code are always the firmware's own.
fn trust(win: u32) -> (Color32, &'static str) {
    let real = Color32::from_rgb(74, 222, 128);
    let sim = Color32::from_rgb(250, 204, 21);
    let unk = Color32::from_rgb(148, 163, 184);
    match win {
        0x15_2598 => (sim, "Fórmula del firmware sobre un pulso simulado. Tampoco el reloj real mide la tensión."),
        0x15_25CC => (sim, "Fórmula del firmware sobre un pulso simulado. Tampoco el reloj real mide el estrés."),
        0x15_27D4 => (sim, "Movimiento nocturno simulado; fases calculadas por el firmware."),
        0x15_2738 | 0x15_2564 => (sim, "Valor del sensor simulado; el tratamiento es del firmware."),
        0x15_2600 => (sim, "Pasos simulados; distancia y calorías calculadas por el firmware."),
        0x15_2188 | 0x15_36DC | 0x15_2154 | 0x15_36A8 => (sim, "Deporte sin GPS ni movimiento real."),
        0x15_35A4 | 0x15_353C | 0x15_2B48 | 0x15_269C | 0x15_20EC | 0x15_1F4C | 0x15_1FE8 | 0x15_201C => {
            (real, "Comportamiento real, comprobado.")
        }
        _ => (unk, "Código real; función no comprobada (puede necesitar teléfono o sensores)."),
    }
}

/// Where the user wants to go.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Goto {
    Window(u32),
    Item(Menu, u32),
}

pub struct EmuView {
    watch: Option<Watch>,
    built_for: Option<(u64, usize, bool)>,
    error: Option<String>,
    frames: VecDeque<Vec<u8>>,
    tex: Option<TextureHandle>,
    last: Option<Instant>,
    touching: Option<(i32, i32)>,
    pub goto: Option<Goto>,
    bound: bool,
    running: bool,
    sensors: Sensors,
    motion: Motion,
    live_clock: bool,
    clock: Clock,
    steps: u32,
    steps_dirty: bool,
    /// Simulated night: in bed at / up at (minutes after 20:00), restlessness, random seed.
    bed: usize,
    up: usize,
    restless: f32,
    seed: u64,
    sleep: Sleep,
    hr_hourly: [(u8, u8); 24],
    sim_dirty: bool,
    sim_random_active: bool,
    battery_cv: u32,
    dial: Option<PathBuf>,
    font: Option<PathBuf>,
    toolchain: Option<PathBuf>,
    images: (usize, usize),
}

fn rng(seed: u64) -> impl FnMut() -> u64 {
    let mut x = seed | 1;
    move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x >> 9
    }
}

/// Seconds of arm movement per minute from 20:00 to 11:00.
fn night(bed: usize, up: usize, restless: f32, seed: u64) -> Vec<u8> {
    let mut next = rng(seed);
    let calm = 70 - (restless * 50.0) as usize;
    (0..900)
        .map(|m| {
            let (a, b) = (next(), next());
            match m {
                m if m < bed || m >= up => 20 + (a % 40) as u8,
                m if (m - bed) % 90 < calm && a % 50 != 0 => 0,
                m if (m - bed) % 90 < 87 => if a % 100 < 10 + (restless * 30.0) as u64 { 1 + (b % 8) as u8 } else { 0 },
                _ => 10 + (b % 25) as u8,
            }
        })
        .collect()
}

fn find(rel: &str) -> Option<PathBuf> {
    let mut bases = vec![PathBuf::from(""), PathBuf::from("../.."), PathBuf::from(".."), PathBuf::from("firmware")];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1).take(6) {
            bases.push(anc.to_path_buf());
            bases.push(anc.join("firmware"));
        }
    }
    bases.into_iter().map(|b| b.join(rel)).find(|p| p.exists())
}

impl Default for EmuView {
    fn default() -> Self {
        Self {
            watch: None,
            built_for: None,
            error: None,
            frames: VecDeque::new(),
            tex: None,
            last: None,
            touching: None,
            goto: None,
            bound: true,
            running: true,
            sensors: Sensors::default(),
            motion: Motion::default(),
            live_clock: true,
            clock: Clock::default(),
            steps: 6420,
            steps_dirty: true,
            bed: 180,
            up: 660,
            restless: 0.3,
            seed: 0x9E37_79B9_7F4A_7C15,
            sleep: Sleep::default(),
            hr_hourly: [(0, 0); 24],
            sim_dirty: true,
            sim_random_active: false,
            battery_cv: 400,
            dial: find("firmware/AM05_Kronos Thunder_7242.bin").or_else(|| find("AM05_Kronos Thunder_7242.bin")),
            font: find("docs/ui_packages/downloads/GoNotoCurrent_4bpp_H51_Font.bin"),
            toolchain: ["firmware/sdk-build/toolchain", "sdk-build/toolchain"]
                .iter()
                .filter_map(|r| find(r))
                .find_map(|p| jlufw_mods::find_toolchain(&p)),
            images: (0, 0),
        }
    }
}

impl EmuView {
    /// Reboot the watch when the firmware or the packs change.
    pub fn sync(&mut self, gen: u64, app: Option<&[u8]>, config: &[(String, Vec<u8>)], packs: &[&UiPack], packs_version: usize) {
        let Some(app) = app else {
            self.watch = None;
            self.built_for = None;
            return;
        };
        let key = (gen, packs_version, self.bound);
        if self.built_for == Some(key) {
            return;
        }
        self.built_for = Some(key);
        self.frames.clear();
        self.error = None;
        self.watch = None;
        let Some(tc) = self.toolchain.clone() else {
            self.error = Some(
                "Para ejecutar el firmware hace falta el desensamblador del toolchain pi32v2 \
                 (firmware/sdk-build/setup-toolchain.sh)."
                    .into(),
            );
            return;
        };
        let font = self.font.as_ref().and_then(|f| std::fs::read(f).ok());
        let (mut ext, rep) = external_flash(app, config, packs, font.as_deref());
        self.images = (rep.exact, rep.missing);
        let dial = self.dial.as_ref().and_then(|d| std::fs::read(d).ok()).filter(|d| EXT_DIAL + d.len() <= EXT_UI);
        if let Some(d) = &dial {
            ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(d);
        }
        match Watch::new(app, config.to_vec(), &tc) {
            Err(e) => self.error = Some(e),
            Ok(mut w) => {
                w.cpu.host.clock = self.now();
                w.cpu.host.sensors = self.sensors;
                w.cpu.host.motion = self.motion;
                w.cpu.host.battery_cv = self.battery_cv;
                let mut r = w.boot(ext, self.bound);
                if r.is_ok() && dial.is_some() {
                    r = w.use_custom_dial();
                }
                if let Err(e) = r {
                    self.fault(&e);
                }
                self.steps_dirty = true;
                self.sim_dirty = true;
                self.watch = Some(w);
            }
        }
    }

    fn fault(&mut self, e: &jlufw_emu::cpu::Fault) {
        self.error = Some(format!("El emulador se detuvo: {e}"));
        self.running = false;
    }

    fn now(&self) -> Clock {
        if !self.live_clock {
            return self.clock;
        }
        let n = chrono::Local::now();
        Clock {
            year: n.year() as u16,
            month: n.month() as u8,
            day: n.day() as u8,
            hour: n.hour() as u8,
            min: n.minute() as u8,
            sec: n.second() as u8,
        }
    }

    /// Run the firmware for the time elapsed since the last GUI frame.
    pub fn step(&mut self) {
        let dt = self.last.replace(Instant::now()).map_or(0, |t| t.elapsed().as_millis().min(100) as u64);
        let clock = self.now();
        let Some(w) = self.watch.as_mut().filter(|_| self.running) else { return };
        w.cpu.host.clock = clock;
        w.cpu.host.sensors = self.sensors;
        w.cpu.host.motion = self.motion;
        w.cpu.host.battery_cv = self.battery_cv;
        let mut r = w.tick(dt);
        // The firmware zeroes the day's totals when it first sees the date.
        if w.cpu.host.now > 2500 && std::mem::take(&mut self.steps_dirty) {
            w.set_steps(self.steps);
        }
        if w.cpu.host.now > 2500 && std::mem::take(&mut self.sim_dirty) {
            match w.sleep_night(&night(self.bed, self.up, self.restless, self.seed)) {
                Ok(s) => self.sleep = s,
                Err(e) => r = Err(e),
            }
            if self.hr_hourly.iter().any(|&(_, hi)| hi > 0) {
                w.set_hr_history(&self.hr_hourly);
                let mut stress = [0; 24];
                for (v, &(lo, hi)) in stress.iter_mut().zip(&self.hr_hourly).filter(|(_, h)| h.1 > 0) {
                    let mean = ((lo as u16 + hi as u16) / 2) as u8;
                    match w.stress_for(mean) {
                        Ok(s) => *v = s.unwrap_or(0),
                        Err(e) => r = Err(e),
                    }
                }
                w.set_stress_history(&stress);
            }
        }
        if r.is_ok() {
            r = match self.goto.take() {
                Some(Goto::Window(v)) => w.wake().and_then(|_| w.load_window(v)),
                Some(Goto::Item(m, i)) => w.wake().and_then(|_| w.open_item(m, i)),
                None => Ok(()),
            };
        }
        self.frames.extend(w.take_frames());
        if let Err(e) = r {
            self.fault(&e);
        }
    }

    fn send(&mut self, f: impl FnOnce(&mut Watch) -> Result<(), jlufw_emu::cpu::Fault>) {
        let Some(w) = self.watch.as_mut().filter(|_| self.running) else { return };
        let r = f(w);
        self.frames.extend(w.take_frames());
        if let Err(e) = r {
            self.fault(&e);
        }
    }

    pub fn stage(&mut self, ui: &mut egui::Ui) {
        self.step();
        let canvas = Vec2::new(560.0, 520.0);
        let (rect, _) = ui.allocate_exact_size(canvas.min(Vec2::new(ui.available_width(), 520.0)), Sense::hover());
        let c = Pos2::new(rect.center().x - 14.0, rect.center().y);
        let r = (rect.width().min(rect.height()) * 0.5 - 26.0).clamp(120.0, 233.0);

        // Case and buttons. Which physical button sends which key is not in the firmware files.
        let p = ui.painter().clone();
        p.circle_filled(c, r + 14.0, Color32::from_rgb(36, 41, 50));
        p.circle_stroke(c, r + 14.0, Stroke::new(2.0, Color32::from_rgb(90, 100, 116)));
        p.circle_filled(c, r + 4.0, Color32::BLACK);
        for (dy, key, tip) in [
            (-78.0, 23, "Tecla 23: desde la esfera abre Deportes; desde otra pantalla vuelve a la esfera"),
            (0.0, 21, "Tecla 21 (CD_KEY_POWER): menú / esfera. La rueda del ratón gira la corona (teclas 26 y 27)"),
            (78.0, 22, "Tecla 22: atrás; en la esfera, pantalla en reposo"),
        ] {
            let x = c.x + ((r + 14.0).powi(2) - dy * dy as f32).max(0.0).sqrt() + 7.0;
            let b = Rect::from_center_size(Pos2::new(x, c.y + dy), Vec2::new(14.0, 40.0));
            let resp = ui.interact(b, ui.id().with(("key", key)), Sense::click()).on_hover_text(tip);
            let col = if resp.hovered() { Color32::from_rgb(130, 142, 160) } else { Color32::from_rgb(86, 96, 112) };
            p.rect_filled(b, Rounding::same(5.0), col);
            if resp.clicked() {
                self.send(|w| w.key(key, 1));
            }
        }

        // Screen.
        while self.frames.len() > 12 {
            self.frames.pop_front();
        }
        if let Some(f) = self.frames.pop_front() {
            let img = egui::ColorImage::from_rgba_unmultiplied([466, 466], &f);
            match &mut self.tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ui.ctx().load_texture("watch", img, egui::TextureOptions::LINEAR)),
            }
        }
        let on = self.watch.as_ref().is_some_and(|w| w.screen_on());
        if let Some(t) = self.tex.as_ref().filter(|_| on) {
            let mut m = egui::Mesh::with_texture(t.id());
            m.colored_vertex(c, Color32::WHITE);
            m.vertices[0].uv = Pos2::new(0.5, 0.5);
            for i in 0..=128 {
                let (s, k) = (i as f32 / 128.0 * std::f32::consts::TAU).sin_cos();
                m.vertices.push(egui::epaint::Vertex {
                    pos: c + Vec2::new(k, s) * r,
                    uv: Pos2::new(0.5 + 0.5 * k, 0.5 + 0.5 * s),
                    color: Color32::WHITE,
                });
                if i > 0 {
                    m.add_triangle(0, i, i + 1);
                }
            }
            p.add(egui::Shape::mesh(m));
        } else if self.watch.is_some() {
            p.text(c, egui::Align2::CENTER_CENTER, "pantalla apagada\n(pulsa una tecla)", egui::FontId::proportional(13.0), Color32::from_rgb(90, 100, 116));
        }

        // Touch panel and crown.
        let area = Rect::from_center_size(c, Vec2::splat(r * 2.0));
        let resp = ui.interact(area, ui.id().with("touch"), Sense::click_and_drag());
        let to_watch = |q: Pos2| {
            let v = (q - c) / r * 233.0 + Vec2::splat(233.0);
            (v.x.clamp(0.0, 465.0) as i32, v.y.clamp(0.0, 465.0) as i32)
        };
        let down = resp.is_pointer_button_down_on();
        let pos = ui.input(|i| i.pointer.interact_pos()).map(to_watch);
        match (down, self.touching, pos) {
            (true, None, Some((x, y))) => {
                self.touching = Some((x, y));
                self.send(|w| w.touch(1, x, y));
            }
            (true, Some(old), Some((x, y))) if old != (x, y) => {
                self.touching = Some((x, y));
                self.send(|w| w.touch(2, x, y));
            }
            (false, Some((x, y)), _) => {
                self.touching = None;
                self.send(|w| w.touch(3, x, y));
            }
            _ => {}
        }
        if resp.hovered() {
            let s = ui.input(|i| i.raw_scroll_delta.y);
            if s.abs() > 2.0 {
                let key = if s < 0.0 { 26 } else { 27 };
                self.send(|w| w.key(key, 1));
            }
        }

        // Status.
        ui.horizontal_wrapped(|ui| {
            if let Some(e) = self.error.clone() {
                ui.colored_label(Color32::from_rgb(248, 113, 113), e);
            } else if let Some(w) = &self.watch {
                ui.label(
                    egui::RichText::new(format!("Ejecutando app.bin · ventana {:#x}", w.window())).small().weak(),
                );
                let (c, t) = trust(w.window());
                ui.label(egui::RichText::new(format!("• {t}")).small().color(c));
            } else {
                ui.label("Abre un .ufw para ejecutarlo.");
            }
            if ui.small_button("Reiniciar reloj").clicked() {
                self.built_for = None;
                self.running = true;
            }
        });
        let missing = self.missing();
        if !missing.is_empty() {
            ui.colored_label(
                Color32::from_rgb(232, 121, 249),
                format!(
                    "{} imágenes usadas por el firmware no están en ningún fichero (tramado magenta). Detalle en «Simular».",
                    missing.len()
                ),
            );
        }
    }

    pub fn active(&self) -> bool {
        self.running && self.watch.is_some()
    }

    fn missing(&self) -> Vec<Missing> {
        self.watch.as_ref().map(|w| w.cpu.host.gpu.missing.iter().copied().collect()).unwrap_or_default()
    }

    pub fn load_dial(&mut self, path: &str) -> Result<(), String> {
        let d = std::fs::read(path).map_err(|e| e.to_string())?;
        if jlufw::dial::Dial::parse(&d).is_none() {
            return Err("no es un .bin de esfera reconocible".into());
        }
        if EXT_DIAL + d.len() > EXT_UI {
            return Err(format!("la esfera ocupa {} B y la partición es de {} B", d.len(), EXT_UI - EXT_DIAL));
        }
        self.dial = Some(path.into());
        self.built_for = None;
        self.running = true;
        Ok(())
    }

    pub fn load_font(&mut self, path: &str) -> Result<(), String> {
        let _ = std::fs::read(path).map_err(|e| e.to_string())?;
        self.font = Some(path.into());
        self.built_for = None;
        Ok(())
    }

    /// Right panel: everything the outside world provides to the firmware.
    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Entradas del reloj");
        ui.label(
            egui::RichText::new(
                "El firmware decide qué hacer con estos datos; aquí solo se simula lo que le llega de fuera.",
            )
            .small()
            .weak(),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.separator();
            ui.checkbox(&mut self.live_clock, "Hora del sistema");
            if !self.live_clock {
                egui::Grid::new("clk").num_columns(2).show(ui, |ui| {
                    let k = &mut self.clock;
                    for (n, v, r) in [
                        ("Hora", &mut k.hour, 0..=23u8),
                        ("Minuto", &mut k.min, 0..=59),
                        ("Segundo", &mut k.sec, 0..=59),
                        ("Día", &mut k.day, 1..=28),
                        ("Mes", &mut k.month, 1..=12),
                    ] {
                        ui.label(n);
                        ui.add(egui::Slider::new(v, r));
                        ui.end_row();
                    }
                });
            }
            ui.separator();
            ui.label(egui::RichText::new("Sensor óptico").strong());
            let s = &mut self.sensors;
            ui.checkbox(&mut s.worn, "Reloj puesto en la muñeca");
            egui::Grid::new("sens").num_columns(2).show(ui, |ui| {
                for (n, v, r) in [
                    ("Pulso (BPM)", &mut s.hr, 40..=220u8),
                    ("SpO2 (%)", &mut s.spo2, 70..=100),
                ] {
                    ui.label(n);
                    ui.add(egui::Slider::new(v, r));
                    ui.end_row();
                }
                ui.label("Tarda en medir (ms)").on_hover_text(
                    "Depende del sensor físico: no está en el firmware. Todo lo demás de la medición sí.",
                );
                ui.add(egui::Slider::new(&mut s.settle_ms, 0..=30_000));
                ui.end_row();
            });
            ui.label(
                egui::RichText::new(
                    "La tensión y el estrés no se miden: el firmware los calcula a partir del pulso (ver FIRMWARE_INTERNALS.md). El estrés se toma solo, cada 10 minutos (hh:x7).",
                )
                .small()
                .weak(),
            );
            ui.separator();
            ui.label(egui::RichText::new("Acelerómetro y actividad").strong());
            egui::Grid::new("act").num_columns(2).show(ui, |ui| {
                ui.label("Pasos de hoy").on_hover_text("Las calorías y la distancia las calcula el firmware");
                self.steps_dirty |= ui.add(egui::Slider::new(&mut self.steps, 0..=40_000)).changed();
                ui.end_row();
                ui.label("Caminar (pasos/s)").on_hover_text("Alimenta el podómetro software del firmware a 25 Hz");
                ui.add(egui::Slider::new(&mut self.motion.cadence, 0.0..=3.5).fixed_decimals(1));
                ui.end_row();
                ui.label("Fuerza paso (g)");
                ui.add(egui::Slider::new(&mut self.motion.strength, 0.1..=1.2).fixed_decimals(2));
                ui.end_row();
                ui.label("Batería (V)");
                let mut v = self.battery_cv as f32 / 100.0;
                ui.add(egui::Slider::new(&mut v, 3.2..=4.35));
                self.battery_cv = (v * 100.0).round() as u32;
                ui.end_row();
            });
            ui.checkbox(&mut self.motion.face_up, "Esfera mirando hacia arriba");
            ui.separator();
            ui.label(egui::RichText::new("Sueño e históricos 24 h (simulados)").strong());
            ui.colored_label(
                Color32::from_rgb(250, 204, 21),
                egui::RichText::new(
                    "[!] Datos simulados, solo para ver cómo quedarían las pantallas: no son tuyos. El movimiento nocturno y el pulso son aleatorios; las fases del sueño y el estrés los calcula con ellos el código del firmware.",
                )
                .small(),
            );
            egui::Grid::new("sim_hist").num_columns(2).show(ui, |ui| {
                let clock = |m: &mut usize| format!("{}:{:02}", (20 + *m / 60) % 24, *m % 60);
                for (n, v, range) in [("Se acuesta", &mut self.bed, 60..=420usize), ("Se levanta", &mut self.up, 540..=840)] {
                    ui.label(n);
                    self.sim_dirty |=
                        ui.add(egui::Slider::new(v, range).step_by(5.0).custom_formatter(|x, _| clock(&mut (x as usize)))).changed();
                    ui.end_row();
                }
                ui.label("Inquietud");
                self.sim_dirty |= ui.add(egui::Slider::new(&mut self.restless, 0.0..=1.0)).changed();
                ui.end_row();
            });
            let s = &self.sleep;
            let hm = |m: u16| format!("{}:{:02}", m / 60, m % 60);
            ui.label(
                egui::RichText::new(if s.total == 0 {
                    "El clasificador del firmware no encontró sueño válido en esa noche.".into()
                } else {
                    format!(
                        "Lo que decidió el clasificador del firmware: {}–{}, profundo {} min, ligero {} min, {} registros.",
                        hm(s.asleep_at), hm(s.awake_at), s.deep, s.light, s.stages.len()
                    )
                })
                .small(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Generar noche, pulso y estrés aleatorios").clicked() {
                    let mut next = rng(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(1, |d| d.as_nanos() as u64),
                    );
                    self.seed = next();
                    self.bed = 120 + (next() % 180) as usize;
                    self.up = 600 + (next() % 150) as usize;
                    self.restless = (next() % 80) as f32 / 100.0;
                    let cur_h = self.now().hour.min(23) as usize;
                    for (h, v) in self.hr_hourly.iter_mut().enumerate() {
                        let lo = 56 + (next() % 18) as u8;
                        *v = if h <= cur_h { (lo, lo + 12 + (next() % 38) as u8) } else { (0, 0) };
                    }
                    self.sim_dirty = true;
                    self.sim_random_active = true;
                }
                if self.sim_random_active {
                    ui.label(egui::RichText::new("Usando muestra aleatoria").small().weak());
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cargar esfera .bin…").clicked() {
                    if let Some(p) = pick_open(false) {
                        if let Err(e) = self.load_dial(&p) {
                            self.error = Some(e);
                        }
                    }
                }
                if self.dial.is_some() && ui.button("Quitar esfera").clicked() {
                    self.dial = None;
                    self.built_for = None;
                }
                if ui.button("Fuente…").on_hover_text("Pack de fuente UFL").clicked() {
                    if let Some(p) = pick_open(false) {
                        self.font = Some(p.into());
                        self.built_for = None;
                    }
                }
                ui.checkbox(&mut self.bound, "Emparejado")
                    .on_hover_text("Sin emparejar, el firmware arranca en su QR de vinculación");
                ui.checkbox(&mut self.running, "En marcha");
            });
            ui.separator();
            ui.label(egui::RichText::new("Qué es exacto y qué falta").strong());
            let name = |p: &Option<PathBuf>| {
                p.as_ref().and_then(|p| p.file_name()).map_or("ninguna".into(), |n| n.to_string_lossy().into_owned())
            };
            for l in [
                "• Diseño, textos, animaciones, tiempos y navegación: código de app.bin, ejecutado.".to_string(),
                format!(
                    "• Imágenes: {} de {} que pide el firmware aparecen en los packs con idénticas dimensiones, formato y tamaño comprimido.",
                    self.images.0,
                    self.images.0 + self.images.1
                ),
                format!(
                    "• Fuente: {}. La del Thunder no está publicada; su partición (0x377000 B) descarta las que no caben.",
                    name(&self.font)
                ),
                format!(
                    "• Esfera: {}. Las 6 integradas usan arte exclusivo del Thunder que no está en los ficheros.",
                    name(&self.dial)
                ),
                "• No están en los ficheros: qué botón físico envía cada tecla y cuánto tarda el sensor.".into(),
                "• Datos del teléfono (tiempo, bolsa, notificaciones, contactos): sin conexión, como en el reloj.".into(),
            ] {
                ui.label(egui::RichText::new(l).small());
            }
            let missing = self.missing();
            if !missing.is_empty() {
                ui.collapsing(format!("Imágenes que faltan en lo visto hasta ahora ({})", missing.len()), |ui| {
                    for m in missing {
                        ui.monospace(format!("pack UI +{:#08x}  {}×{}", m.ext as usize - EXT_UI.min(m.ext as usize), m.w, m.h));
                    }
                });
            }
        });
    }
}
