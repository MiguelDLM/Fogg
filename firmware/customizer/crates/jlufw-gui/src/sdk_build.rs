//! Budget checker, SDK build orchestrator, and quick source patches (M1-style).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use jlufw::{pad_app_bin, Budget};

use crate::{human, pick_dir, pick_open};

pub struct SdkBuildState {
    pub candidate_app_path: String,
    pub candidate_app_len: Option<u64>,
    pub sdk_dir: String,
    pub tool_dir: String,
    pub bt_name_patch: String,
    pub build_log: String,
    pub running: bool,
    pub last_built_app: Option<PathBuf>,
    rx: Option<Receiver<BuildEvent>>,
}

enum BuildEvent {
    Line(String),
    Done(Result<Option<PathBuf>, String>),
}

impl Default for SdkBuildState {
    fn default() -> Self {
        let mut s = Self {
            candidate_app_path: String::new(),
            candidate_app_len: None,
            sdk_dir: String::new(),
            tool_dir: String::new(),
            bt_name_patch: "FOGG-W1".into(),
            build_log: String::new(),
            running: false,
            last_built_app: None,
            rx: None,
        };
        s.autodetect_paths();
        s
    }
}

impl SdkBuildState {
    pub fn autodetect_paths(&mut self) {
        let candidates_tc = [
            "firmware/sdk-build/toolchain",
            "../sdk-build/toolchain",
            "/tmp/claude-1000/-home-miguel-Documents-software-Fogg-1/54309e8b-0fc8-4f0e-9f20-1ddafdb19cc0/scratchpad/jieli_dl",
        ];
        if self.tool_dir.is_empty() {
            for base in candidates_tc {
                if let Ok(rd) = std::fs::read_dir(base) {
                    for ent in rd.flatten() {
                        let bin = ent.path().join("pi32v2/bin");
                        if bin.join("clang").exists() {
                            self.tool_dir = bin.to_string_lossy().into_owned();
                            break;
                        }
                    }
                }
                if !self.tool_dir.is_empty() {
                    break;
                }
            }
        }
        let candidates_sdk = [
            "/tmp/claude-1000/-home-miguel-Documents-software-Fogg-1/54309e8b-0fc8-4f0e-9f20-1ddafdb19cc0/scratchpad/watch_sdk",
            "firmware/sdk-build/sdks/ac701n_soundbox_sdk",
        ];
        if self.sdk_dir.is_empty() {
            for p in candidates_sdk {
                if Path::new(p).exists() {
                    self.sdk_dir = p.into();
                    break;
                }
            }
        }
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut finished = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                BuildEvent::Line(l) => {
                    self.build_log.push_str(&l);
                    self.build_log.push('\n');
                }
                BuildEvent::Done(res) => {
                    finished = true;
                    match res {
                        Ok(app) => {
                            if let Some(p) = app {
                                self.candidate_app_path = p.to_string_lossy().into_owned();
                                self.candidate_app_len = std::fs::metadata(&p).ok().map(|m| m.len());
                                self.last_built_app = Some(p);
                                self.build_log.push_str("[OK] Proceso finalizado con app.bin listo.\n");
                            } else {
                                self.build_log.push_str("[OK] Proceso finalizado.\n");
                            }
                        }
                        Err(e) => {
                            self.build_log.push_str(&format!("[ERROR] {e}\n"));
                        }
                    }
                }
            }
        }
        if finished {
            self.running = false;
            self.rx = None;
        }
    }

    fn spawn_script(&mut self, mut cmd: Command, expected_app: Option<PathBuf>) {
        self.build_log.clear();
        self.running = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
            match cmd.spawn() {
                Ok(mut child) => {
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    let tx_err = tx.clone();
                    let h_err = stderr.map(|s| {
                        thread::spawn(move || {
                            for line in BufReader::new(s).lines().map_while(Result::ok) {
                                let _ = tx_err.send(BuildEvent::Line(line));
                            }
                        })
                    });
                    if let Some(s) = stdout {
                        for line in BufReader::new(s).lines().map_while(Result::ok) {
                            let _ = tx.send(BuildEvent::Line(line));
                        }
                    }
                    if let Some(h) = h_err {
                        let _ = h.join();
                    }
                    match child.wait() {
                        Ok(st) if st.success() => {
                            let app = expected_app.filter(|p| p.exists());
                            let _ = tx.send(BuildEvent::Done(Ok(app)));
                        }
                        Ok(st) => {
                            let _ = tx.send(BuildEvent::Done(Err(format!("código de salida {st}"))));
                        }
                        Err(e) => {
                            let _ = tx.send(BuildEvent::Done(Err(e.to_string())));
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(BuildEvent::Done(Err(format!("no se pudo ejecutar: {e}"))));
                }
            }
        });
    }

    fn apply_bt_name_patch(&mut self) {
        let name = self.bt_name_patch.trim();
        if name.is_empty() || name.len() > 24 || !name.is_ascii() {
            self.build_log.push_str("[!] Nombre BT inválido (ASCII, 1..24 caracteres).\n");
            return;
        }
        let candidates = [
            Path::new(&self.sdk_dir).join("apps/watch/common/user_cfg.c"),
            Path::new(&self.sdk_dir).join("apps/watch/user_cfg.c"),
            Path::new(&self.sdk_dir).join("sdk/apps/soundbox/common/user_cfg.c"),
        ];
        let Some(cfg_path) = candidates.into_iter().find(|p| p.exists()) else {
            self.build_log.push_str("[!] No se encontró user_cfg.c en el SDK.\n");
            return;
        };
        let Ok(src) = std::fs::read_to_string(&cfg_path) else {
            self.build_log.push_str("[!] No se pudo leer user_cfg.c.\n");
            return;
        };
        let chars: Vec<String> = name.bytes().map(|b| format!("'{}'", b as char)).collect();
        let new_line = format!("    .edr_name        = {{{}}},", chars.join(", "));
        let mut replaced = false;
        let out: Vec<String> = src
            .lines()
            .map(|line| {
                if !replaced && line.trim_start().starts_with(".edr_name") {
                    replaced = true;
                    new_line.clone()
                } else {
                    line.to_string()
                }
            })
            .collect();
        if !replaced {
            self.build_log.push_str("[!] No se encontró `.edr_name` en user_cfg.c.\n");
            return;
        }
        match std::fs::write(&cfg_path, out.join("\n") + "\n") {
            Ok(_) => self.build_log.push_str(&format!("[OK] Parcheado .edr_name = '{name}' en {}\n", cfg_path.display())),
            Err(e) => self.build_log.push_str(&format!("[ERROR] {e}\n")),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, budget: Option<&Budget>) -> Option<Vec<u8>> {
        self.poll();
        let mut import_padded: Option<Vec<u8>> = None;

        ui.heading("Presupuesto de Flash (Budget) y Compilación SDK");
        ui.separator();

        // --- 1. Budget section ------------------------------------------------
        ui.label(egui::RichText::new("1. Presupuesto de código (app.bin)").strong());
        if let Some(b) = budget {
            let ratio = (b.app_used as f32 / b.app_slot.max(1) as f32).clamp(0.0, 1.0);
            ui.add(egui::ProgressBar::new(ratio).text(format!(
                "Actual en .ufw: {} / {} ({:.1}% lleno · libre {})",
                human(b.app_used),
                human(b.app_slot),
                ratio * 100.0,
                human(b.app_free),
            )));
            if let Some(vm) = b.vm_off {
                ui.label(format!("VM (datos usuario) en {vm:#x} desde 0x6000000 · app_area_head {}", human(b.area_len)));
            }
        } else {
            ui.label("Abre un .ufw arriba para ver el tamaño exacto de su slot.");
        }

        ui.horizontal(|ui| {
            ui.label("Probar app.bin:");
            ui.add(
                egui::TextEdit::singleline(&mut self.candidate_app_path)
                    .desired_width(380.0)
                    .hint_text("ruta a un app.bin compilado…"),
            );
            if ui.button("…").clicked() {
                if let Some(p) = pick_open(false) {
                    self.candidate_app_len = std::fs::metadata(&p).ok().map(|m| m.len());
                    self.candidate_app_path = p;
                }
            }
            if ui.button("Comprobar").clicked() {
                self.candidate_app_len = std::fs::metadata(self.candidate_app_path.trim()).ok().map(|m| m.len());
            }
        });

        if let (Some(b), Some(cand_len)) = (budget, self.candidate_app_len) {
            let slot = b.app_slot as u64;
            if cand_len <= slot {
                let margin = slot - cand_len;
                ui.colored_label(
                    egui::Color32::from_rgb(70, 185, 95),
                    format!("CABE: {} ({cand_len} B) · margen libre {} ({margin} B)", human(cand_len as u32), human(margin as u32)),
                );
                if ui.button("Pad con 0xFF y preparar en el .ufw (app/app.bin)").clicked() {
                    if let Ok(raw) = std::fs::read(self.candidate_app_path.trim()) {
                        match pad_app_bin(&raw, b.app_slot as usize) {
                            Ok(padded) => import_padded = Some(padded),
                            Err(e) => self.build_log.push_str(&format!("[ERROR] {e}\n")),
                        }
                    }
                }
            } else {
                let over = cand_len - slot;
                ui.colored_label(
                    egui::Color32::from_rgb(220, 85, 70),
                    format!("NO CABE: excede en {} ({over} B). Quita módulos o funciones.", human(over as u32)),
                );
            }
        }

        ui.separator();

        // --- 2. SDK Build + Toolchain ----------------------------------------
        ui.label(egui::RichText::new("2. Compilar SDK (pi32v2 + make)").strong());
        egui::Grid::new("sdk_cfg").num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Ruta SDK:");
            ui.add(egui::TextEdit::singleline(&mut self.sdk_dir).desired_width(420.0));
            if ui.button("Carpeta…").clicked() {
                if let Some(p) = pick_dir() {
                    self.sdk_dir = p;
                }
            }
            ui.end_row();

            ui.label("TOOL_DIR (pi32v2/bin):");
            ui.add(egui::TextEdit::singleline(&mut self.tool_dir).desired_width(420.0));
            if ui.button("Carpeta…").clicked() {
                if let Some(p) = pick_dir() {
                    self.tool_dir = p;
                }
            }
            ui.end_row();
        });

        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.running, |ui| {
                if ui.button("Instalar Toolchain (setup-toolchain.sh)").clicked() {
                    let mut cmd = Command::new("bash");
                    cmd.arg("firmware/sdk-build/setup-toolchain.sh");
                    self.spawn_script(cmd, None);
                }
                if ui.button("Clonar Soundbox br28").clicked() {
                    let mut cmd = Command::new("bash");
                    cmd.args(["firmware/sdk-build/clone-sdk.sh", "soundbox-br28"]);
                    self.spawn_script(cmd, None);
                }
                if ui.button("Compilar SDK -> app.bin").clicked() {
                    let mut cmd = Command::new("bash");
                    cmd.arg("firmware/sdk-build/build-sdk.sh").arg(self.sdk_dir.trim());
                    if !self.tool_dir.trim().is_empty() {
                        cmd.arg(self.tool_dir.trim());
                    }
                    let out_app = find_expected_app_bin(Path::new(self.sdk_dir.trim()));
                    self.spawn_script(cmd, out_app);
                }
            });
            if self.running {
                ui.spinner();
                ui.label("Ejecutando…");
            }
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Parche rápido BT (.edr_name):");
            ui.add(egui::TextEdit::singleline(&mut self.bt_name_patch).desired_width(160.0));
            if ui.button("Aplicar al SDK").clicked() {
                self.apply_bt_name_patch();
            }
        });

        ui.add_space(6.0);
        ui.label(egui::RichText::new("Salida de build / scripts:").weak());
        egui::ScrollArea::vertical().max_height(210.0).stick_to_bottom(true).show(ui, |ui| {
            ui.monospace(&self.build_log);
        });

        import_padded
    }
}

fn find_expected_app_bin(sdk: &Path) -> Option<PathBuf> {
    for rel in [
        "cpu/br28/tools/app.bin",
        "sdk/cpu/br28/tools/app.bin",
        "cpu/br35/tools/app.bin",
        "sdk/cpu/br35/tools/app.bin",
    ] {
        let p = sdk.join(rel);
        if p.parent().map(|d| d.exists()).unwrap_or(false) {
            return Some(p);
        }
    }
    Some(sdk.join("cpu/br28/tools/app.bin"))
}
