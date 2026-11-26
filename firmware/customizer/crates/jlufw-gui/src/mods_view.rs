//! "Mods" tab: compile C mods with the pi32v2 toolchain and inject them into the OEM firmware.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, Color32};
use jlufw_mods::lang::LANG_CODES;
use jlufw_mods::{build_ufw, find_toolchain, list_mods, BuildReport, Mod, Target};

use crate::{pick_dir, pick_save};

struct Item {
    on: bool,
    m: Mod,
}

pub struct ModsState {
    root: String,
    toolchain: String,
    items: Vec<Item>,
    keep: [bool; LANG_CODES.len()],
    job: Option<Receiver<Result<(String, BuildReport), String>>>,
    result: String,
    failed: bool,
    built: Option<String>,
}

/// First existing directory for `rel`, whatever the working directory inside the repo.
fn locate(rel: &str) -> String {
    ["firmware", "..", ".", "../.."]
        .iter()
        .map(|b| Path::new(b).join(rel))
        .find(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Default for ModsState {
    fn default() -> Self {
        let mut keep = [false; LANG_CODES.len()];
        keep[0] = true; // EN: fallback, mandatory
        keep[2] = true; // ES
        let mut s = Self {
            root: locate("mods"),
            toolchain: locate("sdk-build/toolchain"),
            items: Vec::new(),
            keep,
            job: None,
            result: String::new(),
            failed: false,
            built: None,
        };
        s.reload();
        s
    }
}

impl ModsState {
    fn reload(&mut self) {
        self.items.clear();
        for m in list_mods(Path::new(&self.root)) {
            match m {
                Ok(m) => self.items.push(Item { on: false, m }),
                Err(e) => {
                    self.result = e;
                    self.failed = true;
                }
            }
        }
    }

    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    /// Returns the path of a freshly built `.ufw` when the user asks to open it.
    pub fn ui(&mut self, ui: &mut egui::Ui, ufw: Option<&str>, staged: usize) -> Option<String> {
        self.poll();
        let mut open = None;
        ui.heading("Mods: funciones nuevas en el firmware OEM");
        ui.label(
            egui::RichText::new(
                "Cada mod es C compilado con el toolchain pi32v2 e inyectado en el app.bin original: \
                 el espacio sale de los idiomas que descartes y el arranque, el BLE y la OTA no se tocan.",
            )
            .small()
            .weak(),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (label, value) in [("Mods:", &mut self.root), ("Toolchain:", &mut self.toolchain)] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(value).desired_width(230.0));
                    if ui.small_button("…").clicked() {
                        if let Some(d) = pick_dir() {
                            *value = d;
                        }
                    }
                });
            }
            if ui.button("Recargar mods").clicked() {
                self.reload();
            }
            let tc = find_toolchain(Path::new(&self.toolchain));
            if tc.is_none() {
                ui.colored_label(
                    Color32::from_rgb(251, 191, 36),
                    "No encuentro el toolchain pi32v2: ejecuta firmware/sdk-build/setup-toolchain.sh o indica su carpeta.",
                );
            }
            ui.separator();

            for it in &mut self.items {
                ui.checkbox(&mut it.on, egui::RichText::new(&it.m.name).strong());
                if it.on {
                    ui.indent(&it.m.name, |ui| {
                        egui::Grid::new(("opts", &it.m.name)).num_columns(2).show(ui, |ui| {
                            for (k, v) in it.m.defines.iter_mut().chain(&mut it.m.qrs) {
                                ui.monospace(k.as_str());
                                ui.add(egui::TextEdit::singleline(v).desired_width(220.0));
                                ui.end_row();
                            }
                        });
                    });
                }
            }
            if self.items.is_empty() {
                ui.label("No hay mods en esa carpeta.");
            }
            ui.separator();
            ui.label("Idiomas que se conservan (el resto muestra inglés):");
            ui.horizontal_wrapped(|ui| {
                for (i, c) in LANG_CODES.iter().enumerate() {
                    ui.add_enabled(i != 0, egui::Checkbox::new(&mut self.keep[i], *c));
                }
            });
            ui.separator();

            if staged > 0 {
                ui.colored_label(
                    Color32::from_rgb(251, 191, 36),
                    "Los mods se aplican al .ufw en disco: tus cambios sin empaquetar no se incluyen. \
                     Compila primero, abre el resultado y edita después.",
                );
            }
            let any = self.items.iter().any(|i| i.on);
            let ready = any && ufw.is_some() && tc.is_some() && self.job.is_none();
            if ui.add_enabled(ready, egui::Button::new("Compilar e inyectar…")).clicked() {
                if let (Some(u), Some(tc), Some(out)) = (ufw, tc, pick_save("firmware.mod.ufw")) {
                    self.start(u, out, tc);
                }
            }
            if self.job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Compilando…");
                });
            }
            if !self.result.is_empty() {
                let c = if self.failed { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(74, 222, 128) };
                ui.add(egui::Label::new(egui::RichText::new(&self.result).monospace().small().color(c)).wrap());
            }
            if let Some(b) = &self.built {
                if ui.button("Abrir el firmware resultante").clicked() {
                    open = Some(b.clone());
                }
                ui.colored_label(
                    Color32::from_rgb(251, 191, 36),
                    "Sin probar en hardware: ten lista una vía de recuperación por cable antes de flashear.",
                );
            }
        });
        open
    }

    fn start(&mut self, ufw: &str, out: String, tc: PathBuf) {
        let mods: Vec<Mod> = self.items.iter().filter(|i| i.on).map(|i| i.m.clone()).collect();
        let keep: Vec<String> =
            LANG_CODES.iter().zip(self.keep).filter(|(_, k)| *k).map(|(c, _)| c.to_string()).collect();
        let (root, ufw) = (PathBuf::from(&self.root), PathBuf::from(ufw));
        let (tx, rx) = channel();
        self.job = Some(rx);
        self.result.clear();
        self.built = None;
        std::thread::spawn(move || {
            let work = std::env::temp_dir().join(format!("jlufw-mod-{}", std::process::id()));
            let r = Target::load(&root.join(format!("targets/{}.txt", mods[0].target))).and_then(|t| {
                if Path::new(&out) == ufw {
                    return Err("elige otro nombre: no se sobrescribe el firmware de origen".into());
                }
                build_ufw(&ufw, Path::new(&out), &t, &mods, &keep, &tc, &work).map(|r| (out, r))
            });
            let _ = std::fs::remove_dir_all(&work);
            let _ = tx.send(r);
        });
    }

    fn poll(&mut self) {
        let Some(r) = self.job.as_ref().and_then(|j| j.try_recv().ok()) else { return };
        self.job = None;
        self.failed = r.is_err();
        match r {
            Err(e) => self.result = e,
            Ok((out, r)) => {
                let mut s = format!(
                    "{}Liberados {} B ({} textos).\n",
                    r.log, r.trim.bytes_freed, r.trim.strings_freed
                );
                for (n, off, len) in &r.placed {
                    s += &format!("{n}: {len} B en app.bin+{off:#x}\n");
                }
                for (slot, off, old, new) in &r.hooks {
                    s += &format!("{slot} @ {off:#x}: {old:#010x} → {new:#010x}\n");
                }
                self.result = s + &format!("Escrito {out}; todos los CRC verificados.");
                self.built = Some(out);
            }
        }
    }
}
