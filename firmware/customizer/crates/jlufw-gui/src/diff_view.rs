//! Diff view between two `.ufw` firmware images.

use eframe::egui;
use jlufw::{diff_firmwares, DiffReport, DiffRow, DiffStatus, Firmware};

use crate::{human, pick_open};

#[derive(Default)]
pub struct DiffState {
    pub other_path: String,
    pub report: Option<DiffReport>,
    pub error: String,
}

impl DiffState {
    pub fn run(&mut self, base_path: &str) {
        self.error.clear();
        let p = self.other_path.trim();
        if p.is_empty() {
            self.error = "Selecciona un segundo fichero .ufw para comparar.".into();
            return;
        }
        let fa = match Firmware::open(base_path) {
            Ok(f) => f,
            Err(e) => {
                self.error = format!("Error abriendo A: {e}");
                return;
            }
        };
        let fb = match Firmware::open(p) {
            Ok(f) => f,
            Err(e) => {
                self.error = format!("Error abriendo B: {e}");
                return;
            }
        };
        match diff_firmwares(&fa, &fb) {
            Ok(rep) => self.report = Some(rep),
            Err(e) => self.error = format!("Error comparando: {e}"),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, base_path: Option<&str>) {
        ui.heading("Comparar firmwares (.ufw diff)");
        let Some(a_path) = base_path else {
            ui.label("Abre primero un firmware base (A) arriba.");
            return;
        };

        ui.horizontal(|ui| {
            ui.label("Firmware B:");
            ui.add(
                egui::TextEdit::singleline(&mut self.other_path)
                    .desired_width(420.0)
                    .hint_text("ruta al segundo .ufw…"),
            );
            if ui.button("…").clicked() {
                if let Some(p) = pick_open(true) {
                    self.other_path = p;
                }
            }
            if ui.button("Comparar").clicked() {
                self.run(a_path);
            }
        });

        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::from_rgb(220, 90, 70), &self.error);
        }

        let Some(rep) = &self.report else {
            ui.add_space(8.0);
            ui.label("Elige otro .ufw (p. ej. Kronos Quantum o un build modificado) y pulsa Comparar.");
            return;
        };

        ui.add_space(6.0);
        ui.label(format!(
            "A: chip {} · key {:#06x} · {}    |    B: chip {} · key {:#06x} · {}",
            rep.a_chip,
            rep.a_key,
            human(rep.a_total),
            rep.b_chip,
            rep.b_key,
            human(rep.b_total),
        ));
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            draw_table(ui, "diff_ufw", "Miembros del contenedor .ufw", &rep.ufw_members);
            ui.add_space(12.0);
            draw_table(ui, "diff_app", "Área de aplicación (app)", &rep.app_files);
        });
    }
}

fn draw_table(ui: &mut egui::Ui, id: &str, title: &str, rows: &[DiffRow]) {
    ui.label(egui::RichText::new(title).strong());
    egui::Grid::new(id).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
        ui.strong("Estado");
        ui.strong("Nombre");
        ui.strong("Tamaño A");
        ui.strong("CRC A");
        ui.strong("Tamaño B");
        ui.strong("CRC B");
        ui.end_row();

        for r in rows {
            let (tag, col) = match r.status {
                DiffStatus::Same => ("igual", egui::Color32::from_rgb(80, 175, 95)),
                DiffStatus::Diff => ("DIFF", egui::Color32::from_rgb(230, 170, 60)),
                DiffStatus::AOnly => ("solo A", egui::Color32::from_rgb(130, 170, 230)),
                DiffStatus::BOnly => ("solo B", egui::Color32::from_rgb(200, 130, 220)),
            };
            ui.colored_label(col, tag);
            ui.monospace(&r.name);
            ui.monospace(r.a.map(|x| human(x.0)).unwrap_or_else(|| "-".into()));
            ui.monospace(r.a.map(|x| format!("{:#06x}", x.1)).unwrap_or_else(|| "-".into()));
            ui.monospace(r.b.map(|x| human(x.0)).unwrap_or_else(|| "-".into()));
            ui.monospace(r.b.map(|x| format!("{:#06x}", x.1)).unwrap_or_else(|| "-".into()));
            ui.end_row();
        }
    });
}
