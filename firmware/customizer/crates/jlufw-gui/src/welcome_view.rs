//! Welcome screen: guided first-time workflow (connect -> mem-read -> backup -> base project)
//! and quick access to firmware projects created manually or by AI agents.

use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText, Rounding, Stroke};

use crate::projects_view::ProjectsState;

pub enum WelcomeAction {
    GoWatch,
    BuildMemReadAndGoWatch,
    CreateBaseFromBackup { name: String, backup_dir: PathBuf },
    PickBackupForBaseProject,
    OpenProject(PathBuf),
    PickProjectDir,
    CreateProject(String),
    OpenUfw,
    OpenUiPack,
    ShowSafety,
}

#[derive(Default)]
pub struct WelcomeState {
    pub show_new_dialog: bool,
    pub new_name: String,
    pub show_base_dialog: bool,
    pub base_name: String,
    pub base_backup_dir: Option<PathBuf>,
    pub notice: String,
    pub notice_err: bool,
}

fn find_dumps_dir() -> Option<PathBuf> {
    let mut cands = vec![
        PathBuf::from("firmware/dumps"),
        PathBuf::from("../dumps"),
        PathBuf::from("dumps"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1).take(6) {
            cands.push(anc.join("dumps"));
            cands.push(anc.join("firmware/dumps"));
        }
    }
    cands
        .into_iter()
        .find(|p| p.join("ui_pack.bin").is_file())
        .map(|p| p.canonicalize().unwrap_or(p))
}

fn card(ui: &mut egui::Ui, title: &str, subtitle: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(Color32::from_rgb(24, 30, 42))
        .stroke(Stroke::new(1.0, Color32::from_rgb(48, 60, 82)))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(16.0).strong().color(Color32::WHITE));
            ui.label(RichText::new(subtitle).small().weak());
            ui.add_space(6.0);
            body(ui);
        });
}

fn badge(ui: &mut egui::Ui, ok: bool, text: &str) {
    let (bg, fg) = if ok {
        (Color32::from_rgb(20, 62, 42), Color32::from_rgb(74, 222, 128))
    } else {
        (Color32::from_rgb(66, 48, 18), Color32::from_rgb(251, 191, 36))
    };
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(fg));
        });
}

impl WelcomeState {
    pub fn ui(&mut self, ui: &mut egui::Ui, projects: &ProjectsState) -> Option<WelcomeAction> {
        let mut act = None;
        let dumps = find_dumps_dir();
        let has_tc = projects.toolchain_ready();

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Fogg Watch Studio").size(24.0).strong().color(Color32::WHITE));
            ui.label(
                RichText::new("Flujo completo para conectar tu smartwatch, hacer backup real, crear tu proyecto base, simular/validar y actualizar por OTA.")
                    .color(Color32::from_rgb(180, 192, 212)),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                badge(ui, has_tc, if has_tc { "[OK] Toolchain pi32v2 listo" } else { "[!] Falta toolchain pi32v2" });
                badge(
                    ui,
                    dumps.is_some(),
                    if dumps.is_some() { "[OK] Backup real detectado (ui_pack.bin)" } else { "[ ] Sin backup local todavía" },
                );
                if let Some(n) = projects.current_name() {
                    badge(ui, true, &format!("Proyecto activo: {n}"));
                }
            });

            if !self.notice.is_empty() {
                ui.add_space(6.0);
                let col = if self.notice_err { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(74, 222, 128) };
                ui.colored_label(col, &self.notice);
            }

            ui.add_space(12.0);

            // Card 1: Guided first-time setup with the physical watch
            card(
                ui,
                "1. Primera vez con tu reloj (Backup y proyecto base)",
                "Conecta el smartwatch por Bluetooth, instala mem-read, guarda tu backup y crea una copia como proyecto base (el backup original nunca se modifica).",
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Paso 1 · Conectar y leer info ->").clicked() {
                            act = Some(WelcomeAction::GoWatch);
                        }
                        if ui
                            .add_enabled(has_tc, egui::Button::new("Paso 2 · Compilar mem-read ->"))
                            .on_hover_text("Compila kronos_thunder_v006_mem_read.ufw y lo precarga en la pestaña Reloj")
                            .clicked()
                        {
                            act = Some(WelcomeAction::BuildMemReadAndGoWatch);
                        }
                        if ui.button("Paso 3 · Backup completo ->").clicked() {
                            act = Some(WelcomeAction::GoWatch);
                        }
                        if let Some(d) = &dumps {
                            if ui.button("Paso 4 · Crear proyecto base desde backup...").clicked() {
                                self.base_backup_dir = Some(d.clone());
                                self.base_name = "Mi Reloj Base".into();
                                self.show_base_dialog = true;
                            }
                        } else if ui.button("Paso 4 · Elegir carpeta de backup...").clicked() {
                            act = Some(WelcomeAction::PickBackupForBaseProject);
                        }
                    });
                },
            );

            ui.add_space(10.0);

            // Card 2: Projects (AI / manual)
            card(
                ui,
                "2. Proyectos de firmware personalizado",
                "Abre un proyecto base o uno diseñado con agentes de IA. Ajusta textos/iconos, guarda los cambios, simula, valida y envía al reloj.",
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("+ Nuevo proyecto con plantilla... (Ctrl+N)").clicked() {
                            self.show_new_dialog = true;
                            if self.new_name.is_empty() {
                                self.new_name = "Mi App".into();
                            }
                        }
                        if ui.button("Abrir proyecto... (Ctrl+O)").clicked() {
                            act = Some(WelcomeAction::PickProjectDir);
                        }
                    });

                    let list = projects.available_projects();
                    if !list.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("Proyectos en {}:", projects.root_dir())).small().weak());
                        ui.horizontal_wrapped(|ui| {
                            for p in list {
                                let label = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                if ui.button(label).clicked() {
                                    act = Some(WelcomeAction::OpenProject(p.clone()));
                                }
                            }
                        });
                    }
                },
            );

            ui.add_space(10.0);

            // Card 3: Quick tools
            card(
                ui,
                "3. Herramientas rápidas",
                "Acceso directo a archivos individuales y documentación de seguridad.",
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Abrir firmware .ufw...").clicked() {
                            act = Some(WelcomeAction::OpenUfw);
                        }
                        if ui.button("Abrir Pack UI (.bin)...").clicked() {
                            act = Some(WelcomeAction::OpenUiPack);
                        }
                        if ui.button("Seguridad y recuperación").clicked() {
                            act = Some(WelcomeAction::ShowSafety);
                        }
                    });
                },
            );
        });

        // Modal dialog for "+ Nuevo proyecto..."
        if self.show_new_dialog {
            let mut open = true;
            egui::Window::new("Nuevo proyecto de firmware")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label("Nombre del proyecto (se creará en firmware/projects/<nombre>/ con plantilla hello-app):");
                    ui.add(egui::TextEdit::singleline(&mut self.new_name).desired_width(280.0));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let valid = !self.new_name.trim().is_empty();
                        if ui.add_enabled(valid, egui::Button::new("Crear proyecto")).clicked() {
                            act = Some(WelcomeAction::CreateProject(self.new_name.trim().to_string()));
                            self.show_new_dialog = false;
                        }
                        if ui.button("Cancelar").clicked() {
                            self.show_new_dialog = false;
                        }
                    });
                });
            if !open {
                self.show_new_dialog = false;
            }
        }

        // Modal dialog for "Crear proyecto base desde backup..."
        if self.show_base_dialog {
            let mut open = true;
            egui::Window::new("Crear proyecto base desde backup")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    if let Some(b) = &self.base_backup_dir {
                        ui.label(RichText::new(format!("Backup origen (solo lectura): {}", b.display())).small().weak());
                    }
                    ui.label("Nombre del proyecto base (se copiarán ui_pack.bin, fonts.bin, dial.bin, brand.bin y gps_fw.bin):");
                    ui.add(egui::TextEdit::singleline(&mut self.base_name).desired_width(280.0));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let valid = !self.base_name.trim().is_empty() && self.base_backup_dir.is_some();
                        if ui.add_enabled(valid, egui::Button::new("Crear proyecto base")).clicked() {
                            if let Some(b) = self.base_backup_dir.clone() {
                                act = Some(WelcomeAction::CreateBaseFromBackup {
                                    name: self.base_name.trim().to_string(),
                                    backup_dir: b,
                                });
                            }
                            self.show_base_dialog = false;
                        }
                        if ui.button("Cancelar").clicked() {
                            self.show_base_dialog = false;
                        }
                    });
                });
            if !open {
                self.show_base_dialog = false;
            }
        }

        act
    }
}
