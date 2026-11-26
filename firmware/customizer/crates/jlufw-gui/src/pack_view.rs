//! "Pack UI" tab: browse, match, edit and save UI resource packs (external-flash images).

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, Color32, TextureHandle, Vec2};
use jlufw::dial::Image;
use jlufw::fw_ui::FirmwareUiData;
use jlufw::uipack::{match_descriptors, Match, Quality, UiPack};

use crate::simulator::SimulatorState;
use crate::{pick_open, pick_save};

const PAGE: usize = 96;

struct LoadedPack {
    label: String,
    pack: UiPack,
    dirty: bool,
}

#[derive(Default)]
pub struct PackState {
    packs: Vec<LoadedPack>,
    active: usize,
    page: usize,
    selected: Option<usize>,
    filter: String,
    thumbs: HashMap<(usize, usize), TextureHandle>,
    /// Match for every external descriptor of the open firmware, by descriptor offset.
    matches: HashMap<usize, Match>,
    /// Signature of what `matches` was computed for.
    matched_for: Option<(u64, usize)>,
    summary: String,
    /// Bumped on every image edit.
    edits: usize,
    pub msg: String,
}

pub fn to_texture(ctx: &egui::Context, name: String, img: &Image) -> TextureHandle {
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.w as usize, img.h as usize], &img.rgba);
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

pub fn load_image_file(path: &str) -> Result<Image, String> {
    let i = image::open(path).map_err(|e| format!("{path}: {e}"))?.to_rgba8();
    Ok(Image { w: i.width(), h: i.height(), rgba: i.into_raw() })
}

impl PackState {
    pub fn load(&mut self, path: &str) -> Result<(), String> {
        let pack = UiPack::open(path).map_err(|e| e.to_string())?;
        let label = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.msg = format!("{label}: {} imágenes", pack.entries.len());
        self.packs.push(LoadedPack { label, pack, dirty: false });
        self.active = self.packs.len() - 1;
        self.page = 0;
        self.selected = None;
        self.matched_for = None;
        Ok(())
    }

    /// Load the packs that ship in the repo (closest sibling first), if present.
    pub fn autoload(&mut self) {
        for base in ["docs/ui_packages/downloads", "../../docs/ui_packages/downloads", "../docs/ui_packages/downloads"] {
            for f in ["G6_v0.2.2_UI.bin", "FOXBOX_v0.0.7_UI.bin", "AM35_v0.0.5_UI.bin", "KW17_v0.0.3_UI.bin"] {
                let p = Path::new(base).join(f);
                if p.is_file() {
                    let _ = self.load(&p.to_string_lossy());
                }
            }
            if !self.packs.is_empty() {
                self.active = 0;
                return;
            }
        }
    }

    /// Recompute which image each firmware descriptor shows.
    pub fn sync(&mut self, sim: &SimulatorState) {
        let sig = (sim.fw_gen, self.packs.len());
        if self.matched_for == Some(sig) || self.packs.is_empty() || sim.fw_ui.external_descriptors.is_empty() {
            return;
        }
        self.matched_for = Some(sig);
        let descs = &sim.fw_ui.external_descriptors;
        let wants: Vec<_> = descs.iter().map(|d| d.want()).collect();
        let refs: Vec<&UiPack> = self.packs.iter().map(|p| &p.pack).collect();
        let m = match_descriptors(&wants, &refs);
        let count = |q: Quality| m.iter().flatten().filter(|m| m.quality == q).count();
        self.summary = format!(
            "{} imágenes que pide el firmware: {} en su sitio, {} idénticas, {} parecidas, {} sin fuente",
            m.len(),
            count(Quality::InPlace),
            count(Quality::Exact),
            count(Quality::Similar),
            m.iter().filter(|m| m.is_none()).count()
        );
        self.matches = descs.iter().zip(m).filter_map(|(d, m)| Some((d.desc_off, m?))).collect();
    }

    pub fn packs(&self) -> Vec<&UiPack> {
        self.packs.iter().map(|p| &p.pack).collect()
    }

    /// Changes whenever what the packs contain changes.
    pub fn version(&self) -> usize {
        self.packs.len() + 1000 * self.edits
    }

    fn thumb(&mut self, ctx: &egui::Context, i: usize) -> Option<TextureHandle> {
        let key = (self.active, i);
        if let Some(t) = self.thumbs.get(&key) {
            return Some(t.clone());
        }
        let p = &self.packs[self.active].pack;
        let t = to_texture(ctx, format!("pk_{}_{i}", self.active), &p.image(&p.entries[i])?);
        self.thumbs.insert(key, t.clone());
        Some(t)
    }

    /// Where the firmware uses image `i` of the active pack.
    fn used_by(&self, fw: &FirmwareUiData, i: usize) -> Vec<String> {
        let mut out = Vec::new();
        for d in &fw.external_descriptors {
            if !self.matches.get(&d.desc_off).is_some_and(|m| m.pack == self.active && m.entry == i) {
                continue;
            }
            let lists = [
                ("Menú", &fw.main_menu), ("Herramientas", &fw.tools_menu), ("Ajustes", &fw.settings_menu),
                ("Tarjeta", &fw.swipe_cards), ("Estilo", &fw.menu_styles),
                ("Notificación", &fw.notifications), ("Deporte", &fw.workouts),
            ];
            let named = lists.iter().find_map(|(n, l)| {
                let e = l.iter().find(|e| e.icon_desc_off == Some(d.desc_off))?;
                Some(format!("{n}: {}", e.title_es))
            });
            out.push(named.unwrap_or_else(|| format!("descriptor {:#x}", d.desc_off)));
        }
        out
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sim: &SimulatorState) {
        let ctx = ui.ctx().clone();
        ui.heading("Pack UI (imágenes de la flash externa)");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Abrir pack…").clicked() {
                if let Some(p) = pick_open(false) {
                    if let Err(e) = self.load(&p) {
                        self.msg = format!("Error: {e}");
                    }
                }
            }
            let names: Vec<String> = self
                .packs
                .iter()
                .map(|p| format!("{}{}", p.label, if p.dirty { " *" } else { "" }))
                .collect();
            if !names.is_empty() {
                let before = self.active;
                egui::ComboBox::from_id_source("pack_sel")
                    .selected_text(&names[self.active])
                    .show_index(ui, &mut self.active, names.len(), |i| names[i].clone());
                if before != self.active {
                    self.page = 0;
                    self.selected = None;
                }
                if ui.button("Guardar pack como…").clicked() {
                    self.save();
                }
            }
        });
        if !self.msg.is_empty() {
            ui.colored_label(Color32::from_rgb(56, 189, 248), &self.msg);
        }
        if self.packs.is_empty() {
            ui.label("Abre un pack UI (p. ej. docs/ui_packages/downloads/G6_v0.2.2_UI.bin) para ver los gráficos reales en el simulador.");
            return;
        }
        ui.label(egui::RichText::new(&self.summary).small());
        {
            let p = &self.packs[self.active].pack;
            let state = match p.integrity() {
                Some(true) => "cabecera correcta",
                Some(false) => "¡cabecera o CRC no cuadran!",
                None => "sin longitud/CRC en la cabecera",
            };
            ui.label(
                egui::RichText::new(format!(
                    "'{}' v{} ({}) · {} imágenes · {} B · {state}",
                    p.name, p.version, p.build, p.entries.len(), p.data.len()
                ))
                .small()
                .weak(),
            );
        }
        ui.colored_label(
            Color32::from_rgb(251, 191, 36),
            "No instales en el Thunder el pack de otro modelo: las posiciones cambian y las imágenes saldrían cruzadas.",
        );
        if let Some(i) = self.selected {
            ui.separator();
            self.ui_selected(ui, sim, i);
        }
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Filtrar tamaño:");
            if ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("80x80").desired_width(70.0)).changed() {
                self.page = 0;
            }
        });
        let f = self.filter.trim().replace('×', "x").to_lowercase();
        let idx: Vec<usize> = self.packs[self.active]
            .pack
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| f.is_empty() || format!("{}x{}", e.w, e.h).starts_with(&f))
            .map(|(i, _)| i)
            .collect();
        let pages = idx.len().div_ceil(PAGE).max(1);
        self.page = self.page.min(pages - 1);
        ui.horizontal(|ui| {
            if ui.add_enabled(self.page > 0, egui::Button::new("<")).clicked() {
                self.page -= 1;
            }
            ui.label(format!("{} / {pages}  ({} imágenes)", self.page + 1, idx.len()));
            if ui.add_enabled(self.page + 1 < pages, egui::Button::new(">")).clicked() {
                self.page += 1;
            }
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for &i in idx.iter().skip(self.page * PAGE).take(PAGE) {
                    let Some(t) = self.thumb(&ctx, i) else { continue };
                    let s = t.size_vec2();
                    let k = (52.0 / s.x.max(s.y)).min(1.0);
                    let b = egui::ImageButton::new((t.id(), s * k)).selected(self.selected == Some(i));
                    if ui.add(b).on_hover_text(format!("#{i}  {}×{}", s.x, s.y)).clicked() {
                        self.selected = Some(i);
                    }
                }
            });
        });
    }

    fn ui_selected(&mut self, ui: &mut egui::Ui, sim: &SimulatorState, i: usize) {
        let ctx = ui.ctx().clone();
        let e = self.packs[self.active].pack.entries[i];
        let slot = self.packs[self.active].pack.slot_len(i);
        ui.horizontal(|ui| {
            if let Some(t) = self.thumb(&ctx, i) {
                let s = t.size_vec2();
                let k = (130.0 / s.x.max(s.y)).min(2.0);
                egui::Frame::canvas(ui.style()).fill(Color32::BLACK).show(ui, |ui| {
                    ui.image((t.id(), Vec2::new(s.x * k, s.y * k)));
                });
            }
            ui.vertical(|ui| {
                ui.monospace(format!("#{i} · {}×{} · {}", e.w, e.h, e.kind.label()));
                ui.monospace(format!("offset {:#x} · {} B (hueco {slot})", e.off, e.size));
                for u in self.used_by(&sim.fw_ui, i).iter().take(3) {
                    ui.label(egui::RichText::new(u).small());
                }
                ui.horizontal(|ui| {
                    if ui.button("Exportar PNG…").clicked() {
                        self.export(i);
                    }
                    if ui.button("Reemplazar…").on_hover_text("PNG/JPG/BMP del mismo tamaño").clicked() {
                        if let Some(p) = pick_open(false) {
                            let r = load_image_file(&p).and_then(|img| {
                                let p = &mut self.packs[self.active];
                                p.pack.replace(i, &img).map_err(|e| e.to_string())?;
                                p.dirty = true;
                                Ok(())
                            });
                            match r {
                                Ok(()) => {
                                    self.thumbs.remove(&(self.active, i));
                                    self.edits += 1;
                                    self.msg = format!("Imagen #{i} reemplazada (guarda el pack para conservarla)");
                                }
                                Err(e) => self.msg = format!("Error: {e}"),
                            }
                        }
                    }
                });
            });
        });
    }

    fn export(&mut self, i: usize) {
        let p = &self.packs[self.active].pack;
        let e = p.entries[i];
        let (Some(img), Some(path)) =
            (p.image(&e), pick_save(&format!("ui_{i:04}_{}x{}.png", e.w, e.h)))
        else {
            return;
        };
        self.msg = match image::save_buffer(&path, &img.rgba, img.w, img.h, image::ColorType::Rgba8) {
            Ok(()) => format!("Exportada a {path}"),
            Err(e) => format!("Error: {e}"),
        };
    }

    fn save(&mut self) {
        let p = &mut self.packs[self.active];
        if let Some(path) = pick_save(&format!("mod_{}", p.label)) {
            self.msg = match std::fs::write(&path, &p.pack.data) {
                Ok(()) => {
                    p.dirty = false;
                    format!("Pack guardado en {path} (longitud y CRC al día)")
                }
                Err(e) => format!("Error: {e}"),
            };
        }
    }
}
