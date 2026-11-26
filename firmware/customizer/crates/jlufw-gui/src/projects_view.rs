//! "Proyectos" tab: AI-friendly firmware project workspace, light editor, save-back,
//! automated emulator validation, interactive simulator launch, and gated OTA handoff.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, Color32};
use jlufw::uipack::UiPack;
use jlufw::Firmware;
use jlufw_emu::watch::{external_flash, Core, Menu, Watch};
use jlufw_mods::lang::LANG_CODES;
use jlufw_mods::{build_ufw, find_toolchain, BuildReport, Mod, Target};

use crate::{pick_dir, pick_open};

#[derive(Clone, Debug)]
pub struct CheckResult {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub enum ProjectAction {
    /// Load project firmware + backup/assets immediately into the center simulator (keeping current tab).
    LoadProject { ufw: PathBuf, backup: Option<PathBuf> },
    /// Load project firmware + backup/assets and switch right panel to Simular.
    OpenInSim { ufw: PathBuf, backup: Option<PathBuf> },
    SendToWatch { ufw: PathBuf },
}

#[derive(Clone, Debug)]
struct ProjectMod {
    rel_path: String,
    enabled: bool,
    m: Mod,
}

#[derive(Clone, Debug)]
struct Project {
    dir: PathBuf,
    name: String,
    target: String,
    oem: String,
    backup: String,
    keep: [bool; LANG_CODES.len()],
    mods: Vec<ProjectMod>,
}

enum JobOut {
    Built { ufw: PathBuf, log: String, open_sim: bool },
    Validated { ufw: PathBuf, checks: Vec<CheckResult> },
    Err(String),
}

pub struct ProjectsState {
    root: String,
    toolchain: String,
    targets_dir: String,
    available: Vec<PathBuf>,
    current: Option<Project>,
    dirty: bool,
    status: String,
    status_err: bool,
    built_ufw: Option<PathBuf>,
    checks: Vec<CheckResult>,
    job: Option<Receiver<JobOut>>,
}

fn firmware_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("firmware"),
        PathBuf::from(".."),
        PathBuf::from("../.."),
        PathBuf::from("."),
    ];
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().skip(1).take(6) {
            roots.push(anc.to_path_buf());
            roots.push(anc.join("firmware"));
        }
    }
    roots
}

fn locate(rel: &str) -> String {
    firmware_roots()
        .into_iter()
        .map(|b| b.join(rel))
        .find(|p| p.is_dir())
        .map(|p| p.canonicalize().unwrap_or(p).to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn locate_oem_ufw() -> Option<PathBuf> {
    for base in firmware_roots() {
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "ufw") && p.to_string_lossy().contains("Thunder_V006") {
                    return Some(p.canonicalize().unwrap_or(p));
                }
            }
        }
    }
    None
}

fn resolve(base: &Path, p: &str) -> PathBuf {
    let pb = PathBuf::from(p);
    if pb.is_absolute() { pb } else { base.join(pb) }
}

fn slug(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    if out.is_empty() { "project".into() } else { out }
}

impl Project {
    fn load(dir: &Path) -> Result<Self, String> {
        let manifest = dir.join("project.txt");
        let text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
        let mut name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut target = String::from("thunder_v006");
        let mut oem = String::new();
        let mut backup = String::new();
        let mut keep = [false; LANG_CODES.len()];
        keep[0] = true;
        keep[2] = true;
        let mut mod_paths = Vec::new();

        for raw in text.lines() {
            let line = raw.split(" #").next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 {
                continue;
            }
            let rest = parts[1..].join(" ");
            match parts[0] {
                "name" => name = rest,
                "target" => target = rest,
                "oem" => oem = rest,
                "backup" => backup = rest,
                "keep" => {
                    keep = [false; LANG_CODES.len()];
                    keep[0] = true;
                    for tok in rest.split([',', ' ']).filter(|s| !s.is_empty()) {
                        if let Some(i) = LANG_CODES.iter().position(|c| c.eq_ignore_ascii_case(tok)) {
                            keep[i] = true;
                        }
                    }
                }
                "mod" => mod_paths.push(rest),
                _ => {}
            }
        }

        let mut mods = Vec::new();
        for rel in mod_paths {
            let mdir = resolve(dir, &rel);
            let m = Mod::load(&mdir)?;
            mods.push(ProjectMod { rel_path: rel, enabled: true, m });
        }
        Ok(Project { dir: dir.to_path_buf(), name, target, oem, backup, keep, mods })
    }

    fn save(&self) -> Result<(), String> {
        let mut s = String::from("# Proyecto de firmware personalizado — editable en jlufw-gui o por agentes de IA.\n");
        let _ = writeln!(s, "name        {}", self.name);
        let _ = writeln!(s, "target      {}", self.target);
        if !self.oem.is_empty() {
            let _ = writeln!(s, "oem         {}", self.oem);
        }
        if !self.backup.is_empty() {
            let _ = writeln!(s, "backup      {}", self.backup);
        }
        let keep_str: Vec<&str> = LANG_CODES
            .iter()
            .zip(self.keep)
            .filter(|(_, on)| *on)
            .map(|(c, _)| *c)
            .collect();
        let _ = writeln!(s, "keep        {}", keep_str.join(","));
        for pm in &self.mods {
            if pm.enabled {
                let _ = writeln!(s, "mod         {}", pm.rel_path);
            }
            pm.m.save()?;
        }
        let manifest = self.dir.join("project.txt");
        std::fs::write(&manifest, s).map_err(|e| format!("{}: {e}", manifest.display()))
    }

    fn oem_path(&self) -> PathBuf {
        let p = resolve(&self.dir, &self.oem);
        if p.is_file() {
            return p;
        }
        // Fallback: look for the same filename or the OEM Thunder V006 .ufw in firmware roots.
        if let Some(fname) = Path::new(&self.oem).file_name() {
            for r in firmware_roots() {
                let cand = r.join(fname);
                if cand.is_file() {
                    return cand.canonicalize().unwrap_or(cand);
                }
            }
        }
        locate_oem_ufw().unwrap_or(p)
    }

    fn backup_path(&self) -> Option<PathBuf> {
        (!self.backup.trim().is_empty()).then(|| resolve(&self.dir, &self.backup))
    }

    fn out_ufw_path(&self) -> PathBuf {
        self.dir.join("build").join(format!("{}.ufw", slug(&self.name)))
    }
}

impl Default for ProjectsState {
    fn default() -> Self {
        let mut s = Self {
            root: locate("projects"),
            toolchain: locate("sdk-build/toolchain"),
            targets_dir: locate("mods/targets"),
            available: Vec::new(),
            current: None,
            dirty: false,
            status: String::new(),
            status_err: false,
            built_ufw: None,
            checks: Vec::new(),
            job: None,
        };
        s.reload_list();
        s
    }
}

impl ProjectsState {
    pub fn running(&self) -> bool {
        self.job.is_some()
    }

    pub fn root_dir(&self) -> &str {
        &self.root
    }

    pub fn toolchain_ready(&self) -> bool {
        find_toolchain(Path::new(&self.toolchain)).is_some()
    }

    pub fn available_projects(&self) -> &[PathBuf] {
        &self.available
    }

    pub fn has_current(&self) -> bool {
        self.current.is_some()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn validated_ufw(&self) -> Option<&PathBuf> {
        (!self.dirty && self.all_passed()).then(|| self.built_ufw.as_ref()).flatten()
    }

    pub fn current_name(&self) -> Option<&str> {
        self.current.as_ref().map(|p| p.name.as_str())
    }

    pub fn reload_list(&mut self) {
        self.available.clear();
        let root = Path::new(&self.root);
        if let Ok(rd) = std::fs::read_dir(root) {
            for e in rd.flatten() {
                let p = e.path();
                if p.join("project.txt").is_file() {
                    self.available.push(p);
                }
            }
            self.available.sort();
        }
    }

    pub fn open_dir(&mut self, dir: &Path) -> Option<ProjectAction> {
        match Project::load(dir) {
            Ok(proj) => {
                let backup = proj.backup_path().filter(|d| d.is_dir());
                let built = proj.out_ufw_path();
                let ufw = if built.is_file() { built } else { proj.oem_path() };
                self.current = Some(proj);
                self.dirty = false;
                self.checks.clear();
                self.built_ufw = None;
                self.status = format!("Proyecto cargado: {}", dir.display());
                self.status_err = false;
                if ufw.is_file() {
                    Some(ProjectAction::LoadProject { ufw, backup })
                } else {
                    self.status = format!("Proyecto cargado, pero no se encontró el .ufw OEM: {}", ufw.display());
                    self.status_err = true;
                    None
                }
            }
            Err(e) => {
                self.status = e;
                self.status_err = true;
                None
            }
        }
    }

    pub fn save_current(&mut self) {
        if let Some(proj) = &self.current {
            match proj.save() {
                Ok(()) => {
                    self.dirty = false;
                    self.status = "Proyecto guardado en disco (listo para revisión o agente de IA).".into();
                    self.status_err = false;
                }
                Err(e) => {
                    self.status = e;
                    self.status_err = true;
                }
            }
        }
    }

    pub fn trigger_build(&mut self, validate: bool) {
        let Some(tc) = find_toolchain(Path::new(&self.toolchain)) else {
            self.status = "Falta el toolchain pi32v2.".into();
            self.status_err = true;
            return;
        };
        let Some(proj) = self.current.clone() else { return };
        let _ = proj.save();
        self.dirty = false;
        self.start_job(proj, tc, validate);
    }

    /// Create a new project folder under `self.root` from the `hello-app` template.
    pub fn create_new(&mut self, name: &str) -> Result<Option<ProjectAction>, String> {
        let folder = slug(name);
        let root = if self.root.is_empty() { PathBuf::from("firmware/projects") } else { PathBuf::from(&self.root) };
        let dir = root.join(&folder);
        if dir.exists() {
            return Err(format!("ya existe la carpeta {}", dir.display()));
        }
        let mod_dst = dir.join("mods/hello-app");
        std::fs::create_dir_all(&mod_dst).map_err(|e| e.to_string())?;
        // Copy hello-app template if available
        let tpl = Path::new(&self.targets_dir).parent().unwrap_or(Path::new("firmware/mods")).join("hello-app");
        if tpl.is_dir() {
            for f in ["mod.txt", "main.c", "icon.png"] {
                let s = tpl.join(f);
                if s.is_file() {
                    std::fs::copy(&s, mod_dst.join(f)).map_err(|e| e.to_string())?;
                }
            }
        } else {
            return Err("no encuentro la plantilla firmware/mods/hello-app".into());
        }
        // Locate OEM .ufw and dumps dir relative to firmware/
        let oem = locate_oem_ufw()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw".into());
        let backup = locate("dumps");
        let mut s = String::from("# Proyecto de firmware personalizado — editable en jlufw-gui o por agentes de IA.\n");
        let _ = writeln!(s, "name        {name}");
        let _ = writeln!(s, "target      thunder_v006");
        let _ = writeln!(s, "oem         {oem}");
        if !backup.is_empty() {
            let _ = writeln!(s, "backup      {backup}");
        }
        let _ = writeln!(s, "keep        EN,ES");
        let _ = writeln!(s, "mod         mods/hello-app");
        std::fs::write(dir.join("project.txt"), s).map_err(|e| e.to_string())?;
        self.root = root.to_string_lossy().into_owned();
        self.reload_list();
        Ok(self.open_dir(&dir))
    }

    /// Create a clean base project by copying editable assets from a backup folder
    /// (leaving the original backup folder untouched).
    pub fn create_from_backup(&mut self, name: &str, backup_dir: &Path) -> Result<Option<ProjectAction>, String> {
        let folder = slug(name);
        let root = if self.root.is_empty() { PathBuf::from("firmware/projects") } else { PathBuf::from(&self.root) };
        let dir = root.join(&folder);
        if dir.exists() {
            return Err(format!("ya existe la carpeta {}", dir.display()));
        }
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
        let mut copied = 0usize;
        for f in ["ui_pack.bin", "fonts.bin", "dial.bin", "brand.bin", "gps_fw.bin"] {
            let src = backup_dir.join(f);
            if src.is_file() {
                std::fs::copy(&src, assets.join(f)).map_err(|e| e.to_string())?;
                copied += 1;
            }
        }
        if copied == 0 {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("no se encontraron ficheros de backup (ui_pack.bin, fonts.bin, ...) en {}", backup_dir.display()));
        }
        let oem = locate_oem_ufw()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw".into());
        let mut s = String::from("# Proyecto base creado desde backup (copia segura; el dump original no se toca).\n");
        let _ = writeln!(s, "name        {name}");
        let _ = writeln!(s, "target      thunder_v006");
        let _ = writeln!(s, "oem         {oem}");
        let _ = writeln!(s, "backup      assets");
        let _ = writeln!(s, "keep        EN,ES");
        std::fs::write(dir.join("project.txt"), s).map_err(|e| e.to_string())?;
        self.root = root.to_string_lossy().into_owned();
        self.reload_list();
        Ok(self.open_dir(&dir))
    }

    /// Build `mem-read` directly into `out_path` for the guided first-time backup flow.
    pub fn build_mem_read_ufw(&self) -> Result<PathBuf, String> {
        let tc = find_toolchain(Path::new(&self.toolchain)).ok_or("falta el toolchain pi32v2")?;
        let targets = Path::new(&self.targets_dir);
        let mods_root = targets.parent().ok_or("carpeta de mods no encontrada")?;
        let target = Target::load(&targets.join("thunder_v006.txt"))?;
        let m = Mod::load(&mods_root.join("mem-read"))?;
        let oem = locate_oem_ufw().ok_or("no encuentro el .ufw OEM de Kronos Thunder V006")?;
        let out = oem.parent().unwrap_or(Path::new(".")).join("kronos_thunder_v006_mem_read.ufw");
        let work = std::env::temp_dir().join(format!("jlufw-memread-{}", std::process::id()));
        build_ufw(&oem, &out, &target, &[m], &["EN".into(), "ES".into()], &tc, &work)?;
        let _ = std::fs::remove_dir_all(&work);
        Ok(out)
    }

    fn all_passed(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(|c| c.ok)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<ProjectAction> {
        let mut action = self.poll();
        ui.heading("Proyectos de firmware");
        ui.label(
            egui::RichText::new(
                "Abre un proyecto creado manualmente o por un agente de IA, ajusta textos/iconos, \
                 guarda los cambios en disco, pruébalo en el emulador con tu backup real y valídalo antes de enviarlo al reloj.",
            )
            .small()
            .weak(),
        );

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Carpeta de proyectos:");
                ui.add(egui::TextEdit::singleline(&mut self.root).desired_width(240.0));
                if ui.small_button("…").clicked() {
                    if let Some(d) = pick_dir() {
                        self.root = d;
                        self.reload_list();
                    }
                }
                if ui.button("Recargar").clicked() {
                    self.reload_list();
                }
            });

            if self.available.is_empty() {
                ui.colored_label(
                    Color32::from_rgb(251, 191, 36),
                    "No hay carpetas con project.txt aquí. Crea una en firmware/projects/<nombre>/.",
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    for p in self.available.clone() {
                        let label = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let selected = self.current.as_ref().is_some_and(|c| c.dir == p);
                        if ui.selectable_label(selected, label).clicked() {
                            if let Some(a) = self.open_dir(&p) {
                                action = Some(a);
                            }
                        }
                    }
                });
            }

            ui.separator();

            let busy = self.job.is_some();
            let tc = find_toolchain(Path::new(&self.toolchain));
            if tc.is_none() {
                ui.colored_label(
                    Color32::from_rgb(251, 191, 36),
                    "Falta el toolchain pi32v2 (firmware/sdk-build/setup-toolchain.sh).",
                );
            }

            let mut pending_job: Option<(Project, PathBuf, bool)> = None;
            let all_ok = self.all_passed();
            let has_built = self.built_ufw.is_some();

            if let Some(proj) = &mut self.current {
                let mut changed = false;
                egui::Grid::new("proj_meta").num_columns(2).show(ui, |ui| {
                    ui.label("Nombre:");
                    if ui.add(egui::TextEdit::singleline(&mut proj.name).desired_width(260.0)).changed() {
                        changed = true;
                    }
                    ui.end_row();
                    ui.label("Firmware OEM (.ufw):");
                    ui.horizontal(|ui| {
                        if ui.add(egui::TextEdit::singleline(&mut proj.oem).desired_width(240.0)).changed() {
                            changed = true;
                        }
                        if ui.small_button("…").clicked() {
                            if let Some(f) = pick_open(true) {
                                proj.oem = f;
                                changed = true;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Carpeta backup (UI/fuentes):");
                    ui.horizontal(|ui| {
                        if ui.add(egui::TextEdit::singleline(&mut proj.backup).desired_width(240.0)).changed() {
                            changed = true;
                        }
                        if ui.small_button("…").clicked() {
                            if let Some(d) = pick_dir() {
                                proj.backup = d;
                                changed = true;
                            }
                        }
                    });
                    ui.end_row();
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label("Idiomas:");
                    for (i, c) in LANG_CODES.iter().enumerate() {
                        if ui.add_enabled(i != 0, egui::Checkbox::new(&mut proj.keep[i], *c)).changed() {
                            changed = true;
                        }
                    }
                });

                ui.separator();
                ui.label(egui::RichText::new("Mods del proyecto (ajustes de texto, icono y opciones)").strong());
                for pm in &mut proj.mods {
                    if ui.checkbox(&mut pm.enabled, egui::RichText::new(&pm.m.name).strong()).changed() {
                        changed = true;
                    }
                    if pm.enabled {
                        ui.indent(&pm.rel_path, |ui| {
                            egui::Grid::new(("pmod", &pm.rel_path)).num_columns(2).show(ui, |ui| {
                                for (slot, lang, text) in &mut pm.m.menu_titles {
                                    ui.monospace(format!("título {slot} ({lang})"));
                                    if ui.add(egui::TextEdit::singleline(text).desired_width(220.0)).changed() {
                                        changed = true;
                                    }
                                    ui.end_row();
                                }
                                for (slot, file, _kind, _ext) in &mut pm.m.menu_icons {
                                    ui.monospace(format!("icono {slot}"));
                                    ui.horizontal(|ui| {
                                        ui.label(file.as_str());
                                        if ui.small_button("Cambiar PNG...").clicked() {
                                            if let Some(src) = pick_open(false) {
                                                let dst = pm.m.dir.join(file.as_str());
                                                if std::fs::copy(&src, &dst).is_ok() {
                                                    changed = true;
                                                }
                                            }
                                        }
                                    });
                                    ui.end_row();
                                }
                                for (name, file, _kind) in &mut pm.m.images {
                                    ui.monospace(format!("imagen {name}"));
                                    ui.horizontal(|ui| {
                                        ui.label(file.as_str());
                                        if ui.small_button("Cambiar PNG...").clicked() {
                                            if let Some(src) = pick_open(false) {
                                                let dst = pm.m.dir.join(file.as_str());
                                                if std::fs::copy(&src, &dst).is_ok() {
                                                    changed = true;
                                                }
                                            }
                                        }
                                    });
                                    ui.end_row();
                                }
                                for (k, v) in pm.m.defines.iter_mut().chain(&mut pm.m.qrs) {
                                    ui.monospace(k.as_str());
                                    if ui.add(egui::TextEdit::singleline(v).desired_width(220.0)).changed() {
                                        changed = true;
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                    }
                }

                if changed {
                    self.dirty = true;
                    self.checks.clear();
                }

                ui.separator();
                let mut do_save = false;
                let mut do_sim = false;
                let mut do_validate = false;
                let mut do_ota = false;

                ui.horizontal_wrapped(|ui| {
                    let save_label = if self.dirty { "Guardar proyecto *" } else { "Guardar proyecto" };
                    if ui.add_enabled(!busy, egui::Button::new(save_label)).clicked() {
                        do_save = true;
                    }
                    let has_mods = proj.mods.iter().any(|m| m.enabled);
                    let can_build = !busy && (!has_mods || tc.is_some());
                    let sim_label = if has_mods { "Compilar y abrir en Simulador" } else { "Abrir proyecto base en Simulador" };
                    if ui.add_enabled(can_build, egui::Button::new(sim_label)).clicked() {
                        do_sim = true;
                    }
                    if ui.add_enabled(can_build && tc.is_some(), egui::Button::new("Validar en emulador (tests)")).clicked() {
                        do_validate = true;
                    }
                    let can_ota = !busy && !self.dirty && all_ok && has_built;
                    if ui
                        .add_enabled(can_ota, egui::Button::new("Enviar al reloj (OTA) ->"))
                        .on_disabled_hover_text("Guarda y pasa todos los tests de validación antes de enviar al reloj")
                        .clicked()
                    {
                        do_ota = true;
                    }
                });

                if do_save {
                    match proj.save() {
                        Ok(()) => {
                            self.dirty = false;
                            self.status = "Proyecto guardado en disco (listo para revisión o agente de IA).".into();
                            self.status_err = false;
                        }
                        Err(e) => {
                            self.status = e;
                            self.status_err = true;
                        }
                    }
                }
                if do_sim || do_validate {
                    if let Some(tc) = tc {
                        let _ = proj.save();
                        self.dirty = false;
                        pending_job = Some((proj.clone(), tc, do_validate));
                    }
                }
                if do_ota {
                    if let Some(u) = &self.built_ufw {
                        action = Some(ProjectAction::SendToWatch { ufw: u.clone() });
                    }
                }
            }
            if let Some((p, tc, validate)) = pending_job {
                self.start_job(p, tc, validate);
            }

            if self.job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Compilando / ejecutando validación en emulador pi32v2…");
                });
            }
            if !self.status.is_empty() {
                let c = if self.status_err { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(74, 222, 128) };
                ui.colored_label(c, &self.status);
            }
            if !self.checks.is_empty() {
                ui.separator();
                ui.label(egui::RichText::new("Resultado de validación").strong());
                for ch in &self.checks {
                    let (mark, col) = if ch.ok {
                        ("[OK]", Color32::from_rgb(74, 222, 128))
                    } else {
                        ("[X]", Color32::from_rgb(248, 113, 113))
                    };
                    ui.horizontal(|ui| {
                        ui.colored_label(col, format!("{mark} {}", ch.name));
                        ui.label(egui::RichText::new(&ch.detail).small().weak());
                    });
                }
            }
        });
        action
    }

    fn start_job(&mut self, proj: Project, tc: PathBuf, validate: bool) {
        let targets_dir = PathBuf::from(&self.targets_dir);
        let (tx, rx) = channel();
        self.job = Some(rx);
        self.checks.clear();
        self.status.clear();
        std::thread::spawn(move || {
            let res = run_build_and_optionally_validate(&proj, &targets_dir, &tc, validate);
            let _ = tx.send(res);
        });
    }

    fn poll(&mut self) -> Option<ProjectAction> {
        let msg = self.job.as_ref().and_then(|j| j.try_recv().ok())?;
        self.job = None;
        match msg {
            JobOut::Err(e) => {
                self.status = e;
                self.status_err = true;
                None
            }
            JobOut::Built { ufw, log, open_sim } => {
                self.built_ufw = Some(ufw.clone());
                self.status = log;
                self.status_err = false;
                if open_sim {
                    let backup = self.current.as_ref().and_then(|p| p.backup_path()).filter(|d| d.is_dir());
                    Some(ProjectAction::OpenInSim { ufw, backup })
                } else {
                    None
                }
            }
            JobOut::Validated { ufw, checks } => {
                let ok = checks.iter().all(|c| c.ok);
                self.built_ufw = Some(ufw);
                self.checks = checks;
                self.status = if ok {
                    "Validación superada: listo para enviar al reloj (OTA).".into()
                } else {
                    "Validación con fallos: revisa los errores antes de flashear.".into()
                };
                self.status_err = !ok;
                None
            }
        }
    }
}

fn compile_project(proj: &Project, targets_dir: &Path, tc: &Path) -> Result<(PathBuf, Option<BuildReport>), String> {
    let oem = proj.oem_path();
    let mods: Vec<Mod> = proj.mods.iter().filter(|m| m.enabled).map(|m| m.m.clone()).collect();
    if mods.is_empty() {
        // Base project without mods: use OEM .ufw directly with the project's local assets/.
        if !oem.is_file() {
            return Err(format!("no se encuentra el firmware OEM: {}", oem.display()));
        }
        return Ok((oem, None));
    }
    let out = proj.out_ufw_path();
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let target = Target::load(&targets_dir.join(format!("{}.txt", proj.target)))?;
    let keep: Vec<String> = LANG_CODES
        .iter()
        .zip(proj.keep)
        .filter(|(_, on)| *on)
        .map(|(c, _)| c.to_string())
        .collect();
    let work = std::env::temp_dir().join(format!("jlufw-proj-{}", std::process::id()));
    let rep = build_ufw(&oem, &out, &target, &mods, &keep, tc, &work);
    let _ = std::fs::remove_dir_all(&work);
    Ok((out, Some(rep?)))
}

fn run_build_and_optionally_validate(proj: &Project, targets_dir: &Path, tc: &Path, validate: bool) -> JobOut {
    let (ufw_path, rep) = match compile_project(proj, targets_dir, tc) {
        Ok(x) => x,
        Err(e) => return JobOut::Err(e),
    };
    if !validate {
        let log = match &rep {
            Some(r) => format!(
                "Compilado {} ({} mod(s), {} B liberados, CRCs OK).",
                ufw_path.display(),
                r.placed.len(),
                r.trim.bytes_freed
            ),
            None => format!("Proyecto base abierto con {} y recursos reales del backup.", ufw_path.display()),
        };
        return JobOut::Built { ufw: ufw_path, log, open_sim: true };
    }

    let mut checks = Vec::new();
    let bytes = match std::fs::read(&ufw_path) {
        Ok(b) => b,
        Err(e) => return JobOut::Err(e.to_string()),
    };

    // 1. UFW integrity & model mark
    match jlufw_ble::ufw::check(&bytes, Some(jlufw_ble::ufw::THUNDER)) {
        Ok(n) => checks.push(CheckResult { name: "CRC y modelo .ufw".into(), ok: true, detail: format!("app.bin {n} B, G6_NEW_Kronos_Thunder OK") }),
        Err(e) => {
            checks.push(CheckResult { name: "CRC y modelo .ufw".into(), ok: false, detail: e });
            return JobOut::Validated { ufw: ufw_path, checks };
        }
    }

    // Load into pi32v2 emulator
    let fw = match Firmware::open(&ufw_path) {
        Ok(f) => f,
        Err(e) => {
            checks.push(CheckResult { name: "Arranque en emulador".into(), ok: false, detail: e.to_string() });
            return JobOut::Validated { ufw: ufw_path, checks };
        }
    };
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap_or_default();
    let cfg = fw.config_items(fw.chipkey());
    let mut packs = Vec::new();
    let mut font = None;
    if let Some(bdir) = proj.backup_path() {
        if let Ok(p) = UiPack::open(bdir.join("ui_pack.bin")) {
            packs.push(p);
        }
        font = std::fs::read(bdir.join("fonts.bin")).ok();
    }
    let pack_refs: Vec<&UiPack> = packs.iter().collect();
    let (ext, _) = external_flash(&app, &cfg, &pack_refs, font.as_deref());
    let mut w = match Watch::new(&app, cfg, tc) {
        Ok(w) => w,
        Err(e) => {
            checks.push(CheckResult { name: "Arranque en emulador".into(), ok: false, detail: e });
            return JobOut::Validated { ufw: ufw_path, checks };
        }
    };

    // 2. Boot to watchface
    match w.boot(ext, true).and_then(|_| w.tick(1500)) {
        Ok(()) => checks.push(CheckResult { name: "Arranque pi32v2".into(), ok: true, detail: format!("ventana inicial {:#x}", w.window()) }),
        Err(e) => {
            checks.push(CheckResult { name: "Arranque pi32v2".into(), ok: false, detail: e.msg });
            return JobOut::Validated { ufw: ufw_path, checks };
        }
    }

    // 3. All 5 main menu styles render without fault
    const CFG_BASE: u32 = 0x15_8058;
    const MENU_WIN: u32 = 0x15_1F4C;
    let menu_res: Result<(), String> = (|| {
        w.cpu.write(CFG_BASE + 1077, &[0]).map_err(|e| e)?;
        w.take_frames();
        w.load_window(MENU_WIN).map_err(|e| e.msg)?;
        w.tick(200).map_err(|e| e.msg)?;
        for style in 0u8..5 {
            if w.window() != MENU_WIN {
                return Err(format!("estilo {style} salió del menú ({:#x})", w.window()));
            }
            if w.take_frames().is_empty() {
                return Err(format!("estilo {style} no dibujó fotograma"));
            }
            if style < 4 {
                w.key(21, 6).map_err(|e| e.msg)?;
                w.tick(200).map_err(|e| e.msg)?;
            }
        }
        Ok(())
    })();
    checks.push(CheckResult {
        name: "5 estilos de menú".into(),
        ok: menu_res.is_ok(),
        detail: menu_res.err().unwrap_or_else(|| "Lista, Panal, Rueda, Burbujas y Rodillo OK".into()),
    });

    // 4. Custom app on Blood Pressure slot (if hooked)
    let has_bp = rep.as_ref().is_some_and(|r| r.hooks.iter().any(|(s, ..)| s.starts_with("bp_")));
    if has_bp {
        let bp_res: Result<(), String> = (|| {
            w.cpu.write(CFG_BASE + 1077, &[0])?;
            w.load_window(MENU_WIN).map_err(|e| e.msg)?;
            w.tick(150).map_err(|e| e.msg)?;
            w.open_item(Menu::Main, 3).map_err(|e| e.msg)?;
            w.tick(300).map_err(|e| e.msg)?;
            if w.window() != 0x15_2598 {
                return Err(format!("no abrió 0x152598 (quedó en {:#x})", w.window()));
            }
            w.touch(1, 233, 420).map_err(|e| e.msg)?;
            w.tick(30).map_err(|e| e.msg)?;
            w.touch(3, 233, 420).map_err(|e| e.msg)?;
            w.tick(100).map_err(|e| e.msg)?;
            w.key(21, 1).map_err(|e| e.msg)?;
            w.tick(300).map_err(|e| e.msg)?;
            if w.window() != MENU_WIN {
                return Err(format!("tecla atrás no volvió al menú ({:#x})", w.window()));
            }
            Ok(())
        })();
        checks.push(CheckResult {
            name: "App propia (abrir, toque y atrás)".into(),
            ok: bp_res.is_ok(),
            detail: bp_res.err().unwrap_or_else(|| "ventana 0x152598 OK".into()),
        });
    }

    // 5. BLE SMA dispatcher alive (0204 -> 000006)
    fn capture_tx(c: &mut Core) -> Result<(), String> {
        let (n, d) = (c.arg(0)? as usize, c.r[3]);
        let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
        c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
        c.r[0] = 1;
        Ok(())
    }
    w.cpu.hooks.insert(0x0600_1044, capture_tx);
    let pkt = jlufw_ble::sma::frame(0x0204, jlufw_ble::sma::OP_READ, &[], false);
    let ble_ok = w.cpu.write(0x4F_4000, &pkt).is_ok()
        && {
            w.put(0x15_BBF0 + 604, 0x4F_4000);
            w.cpu.host.log.clear();
            w.cpu.call(0x0604_78D4, &[0x4F_4000, pkt.len() as u32]).is_ok()
        }
        && w.cpu.host.log.iter().any(|l| l == "TX0204:000006");
    checks.push(CheckResult {
        name: "BLE activo (SMA 0204)".into(),
        ok: ble_ok,
        detail: if ble_ok { "responde 0.0.6 (canal OTA intacto)".into() } else { "sin respuesta BLE".into() },
    });

    JobOut::Validated { ufw: ufw_path, checks }
}
