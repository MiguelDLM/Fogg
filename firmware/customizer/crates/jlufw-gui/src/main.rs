//! `jlufw-gui` — **Fogg Watch Studio**: visual smartwatch firmware editor, simulator & SDK builder.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod diff_view;
mod emu_view;
mod mods_view;
mod pack_view;
mod projects_view;
mod sdk_build;
mod simulator;
mod watch_view;
mod welcome_view;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Rounding, Stroke, Visuals};
use jlufw::fw_ui::{
    patch_utf16le_inplace, remap_menu_entry_inplace, replace_embedded_image_inplace,
    swap_menu_entries_inplace, FirmwareMenuEntry, MenuTableKind, LANG_NAMES,
};
use jlufw::{pack, pad_app_bin, patch_string_inplace, Budget, Firmware, UnpackReport};

use diff_view::DiffState;
use emu_view::{EmuView, Goto};
use jlufw_emu::watch::Menu;
use mods_view::ModsState;
use pack_view::PackState;
use sdk_build::SdkBuildState;
use simulator::{
    generate_sdk_c_from_widgets, CustomWidget, CustomWidgetKind, SimulatorState,
};

fn main() -> eframe::Result<()> {
    let arg = std::env::args().nth(1);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1380.0, 840.0])
            .with_min_inner_size([980.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Fogg Watch Studio",
        opts,
        Box::new(move |cc| {
            apply_studio_theme(&cc.egui_ctx);
            let mut app = App::default();
            app.packs.autoload();
            if let Some(p) = arg {
                app.open(&p);
            } else {
                // Auto-open the default OEM Kronos Thunder .ufw if present in the repo
                for candidate in [
                    "firmware/1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw",
                    "../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw",
                ] {
                    if Path::new(candidate).exists() {
                        app.open(candidate);
                        break;
                    }
                }
            }
            Ok(Box::new(app))
        }),
    )
}

fn apply_studio_theme(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = Color32::from_rgb(18, 21, 28);
    v.window_fill = Color32::from_rgb(22, 26, 35);
    v.extreme_bg_color = Color32::from_rgb(12, 14, 19);
    v.faint_bg_color = Color32::from_rgb(26, 31, 42);
    v.selection.bg_fill = Color32::from_rgb(24, 96, 138);
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(56, 189, 248));
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(24, 28, 38);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(42, 49, 64));
    v.widgets.inactive.bg_fill = Color32::from_rgb(31, 37, 50);
    v.widgets.inactive.rounding = Rounding::same(6.0);
    v.widgets.hovered.bg_fill = Color32::from_rgb(42, 51, 68);
    v.widgets.hovered.rounding = Rounding::same(6.0);
    v.widgets.active.bg_fill = Color32::from_rgb(30, 110, 155);
    v.widgets.active.rounding = Rounding::same(6.0);
    v.window_rounding = Rounding::same(8.0);
    ctx.set_visuals(v);
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId {
    pub area: String, // "ufw" | "flash" | "app"
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum LeftTab {
    #[default]
    Features,
    Tree,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum RightTab {
    #[default]
    Welcome,
    Projects,
    Edit,
    Assets,
    Pack,
    Mods,
    ScreenStudio,
    Sim,
    SdkBuild,
    Inspector,
    Diff,
    Watch,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FirmwareEditSubTab {
    #[default]
    Menus,
    Strings18,
    Windows,
    QuickAscii,
}

struct Loaded {
    fw: Firmware,
    report: UnpackReport,
    budget: Option<Budget>,
    path: String,
}

struct App {
    left_tab: LeftTab,
    right_tab: RightTab,
    edit_subtab: FirmwareEditSubTab,
    loaded: Option<Loaded>,
    selected: Option<NodeId>,
    preview: Option<(NodeId, Option<Vec<u8>>)>,
    status: String,
    // staging & export/import
    stage: Option<PathBuf>,
    changed: BTreeSet<NodeId>,
    export_path: String,
    import_path: String,
    save_path: String,
    action_msg: String,
    // Firmware Menus & Tables editor state
    menu_kind: MenuTableKind,
    remap_donor_idx: usize,
    calc_keypad_edit: String,
    // 18-language UTF-16LE strings editor state
    str_filter: String,
    str_edit_lang: usize,
    selected_str_tbl: usize,
    utf16_edit_buf: String,
    // Embedded / External assets editor state
    selected_emb_img: usize,
    tint_rgb: [u8; 3],
    loaded_res_pack: Option<(String, jlufw::res::ResPack)>,
    res_textures: Vec<egui::TextureHandle>,
    // Visual Screen & C Code Studio state
    new_screen_name: String,
    active_c_rel_path: String,
    c_code_buffer: String,
    new_widget_kind: usize,
    // Quick ASCII string patcher
    patch_target: String,
    patch_find: String,
    patch_replace: String,
    // modals
    show_safety_help: bool,
    show_about: bool,
    // sub-views
    sdk_build: SdkBuildState,
    diff: DiffState,
    simulator: SimulatorState,
    packs: PackState,
    projects: projects_view::ProjectsState,
    welcome: welcome_view::WelcomeState,
    mods: ModsState,
    emu: EmuView,
    watch: watch_view::WatchState,
    config: Vec<(String, Vec<u8>)>,
}

impl Default for App {
    fn default() -> Self {
        let mut s = Self {
            left_tab: LeftTab::Features,
            right_tab: RightTab::Welcome,
            edit_subtab: FirmwareEditSubTab::Menus,
            loaded: None,
            selected: None,
            preview: None,
            status: String::new(),
            stage: None,
            changed: BTreeSet::new(),
            export_path: String::new(),
            import_path: String::new(),
            save_path: String::new(),
            action_msg: String::new(),
            menu_kind: MenuTableKind::MainMenu,
            remap_donor_idx: 0,
            calc_keypad_edit: "789/456*123-.0=+".into(),
            str_filter: String::new(),
            str_edit_lang: 2, // ES
            selected_str_tbl: 0,
            utf16_edit_buf: String::new(),
            selected_emb_img: 19, // 112x157 RGB565 watch illustration by default
            tint_rgb: [56, 189, 248],
            loaded_res_pack: None,
            res_textures: Vec::new(),
            new_screen_name: "monitor_pro".into(),
            active_c_rel_path: String::new(),
            c_code_buffer: String::new(),
            new_widget_kind: 1,
            patch_target: "app.bin".into(),
            patch_find: String::new(),
            patch_replace: String::new(),
            show_safety_help: false,
            show_about: false,
            sdk_build: SdkBuildState::default(),
            diff: DiffState::default(),
            simulator: SimulatorState::default(),
            packs: PackState::default(),
            projects: projects_view::ProjectsState::default(),
            welcome: welcome_view::WelcomeState::default(),
            mods: ModsState::default(),
            emu: EmuView::default(),
            watch: Default::default(),
            config: Vec::new(),
        };
        s.c_code_buffer = generate_sdk_c_from_widgets(&s.new_screen_name, &s.simulator.custom_widgets);
        s
    }
}

impl App {
    fn load_backup_dir(&mut self, bdir: &Path) {
        let ui_p = bdir.join("ui_pack.bin");
        if ui_p.is_file() {
            let _ = self.packs.load(&ui_p.to_string_lossy());
        }
        let fnt_p = bdir.join("fonts.bin");
        if fnt_p.is_file() {
            let _ = self.emu.load_font(&fnt_p.to_string_lossy());
        }
        let dial_p = bdir.join("dial.bin");
        if dial_p.is_file() {
            let _ = self.emu.load_dial(&dial_p.to_string_lossy());
        }
    }

    fn handle_project_action(&mut self, act: projects_view::ProjectAction) {
        match act {
            projects_view::ProjectAction::LoadProject { ufw, backup } => {
                if let Some(bdir) = backup {
                    self.load_backup_dir(&bdir);
                }
                self.open(&ufw.to_string_lossy());
            }
            projects_view::ProjectAction::OpenInSim { ufw, backup } => {
                if let Some(bdir) = backup {
                    self.load_backup_dir(&bdir);
                }
                self.open(&ufw.to_string_lossy());
                self.right_tab = RightTab::Sim;
            }
            projects_view::ProjectAction::SendToWatch { ufw } => {
                self.watch.set_firmware(ufw.to_string_lossy().into_owned());
                self.right_tab = RightTab::Watch;
            }
        }
    }

    fn open(&mut self, path: &str) {
        match Firmware::open(path) {
            Ok(fw) => {
                let key = fw.chipkey();
                match fw.analyze(key) {
                    Ok(report) => {
                        let budget = fw.budget(key);
                        self.config = fw.config_items(key);
                        self.status = format!(
                            "{}  ·  chip {}  ·  key {:#06x}  ·  {} miembros",
                            Path::new(path)
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(path),
                            report.chip,
                            report.chipkey,
                            report.count
                        );
                        self.loaded = Some(Loaded {
                            fw,
                            report,
                            budget,
                            path: path.to_string(),
                        });
                        self.selected = Some(NodeId {
                            area: "app".into(),
                            name: "app.bin".into(),
                        });
                        self.preview = None;
                        self.changed.clear();
                        self.action_msg.clear();
                        let dir = std::env::temp_dir()
                            .join(format!("jlufw-stage-{}", std::process::id()));
                        let _ = std::fs::remove_dir_all(&dir);
                        self.stage = Some(dir);
                        self.save_path = format!("{path}.mod.ufw");
                    }
                    Err(e) => self.status = format!("Error analizando .ufw: {e}"),
                }
            }
            Err(e) => self.status = format!("Error abriendo .ufw: {e}"),
        }
    }

    fn staged_path(&self, n: &NodeId) -> Option<PathBuf> {
        self.stage.as_ref().map(|d| d.join(&n.area).join(&n.name))
    }

    fn node_len(&self, n: &NodeId) -> Option<u32> {
        let r = &self.loaded.as_ref()?.report;
        match n.area.as_str() {
            "ufw" => r.members.iter().find(|m| m.name == n.name).map(|m| m.len),
            "flash" => r
                .flash_files
                .iter()
                .find(|f| f.name == n.name)
                .map(|f| f.len),
            "app" => r.app_files.iter().find(|f| f.name == n.name).map(|f| f.len),
            _ => None,
        }
    }

    fn importable(&self, n: &NodeId) -> bool {
        match n.area.as_str() {
            "ufw" => true,
            "app" => self
                .loaded
                .as_ref()
                .map(|l| {
                    l.report
                        .app_files
                        .iter()
                        .any(|f| f.name == n.name && f.attr == 0x82)
                })
                .unwrap_or(false),
            _ => false,
        }
    }

    fn node_bytes(&self, n: &NodeId) -> Option<Vec<u8>> {
        if let Some(p) = self.staged_path(n) {
            if let Ok(b) = std::fs::read(&p) {
                return Some(b);
            }
        }
        let l = self.loaded.as_ref()?;
        l.fw.file_bytes(&n.area, &n.name, l.report.chipkey)
    }

    fn app_bin_node() -> NodeId {
        NodeId {
            area: "app".into(),
            name: "app.bin".into(),
        }
    }

    fn ensure_preview(&mut self) {
        let Some(sel) = self.selected.clone() else {
            return;
        };
        let stale = self.preview.as_ref().map(|(n, _)| n != &sel).unwrap_or(true);
        if stale {
            let bytes = self.node_bytes(&sel);
            self.preview = Some((sel, bytes));
        }
    }

    fn stage_bytes(&mut self, n: &NodeId, bytes: &[u8], msg: String) {
        let Some(dst) = self.staged_path(n) else {
            return;
        };
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&dst, bytes) {
            Ok(_) => {
                self.changed.insert(n.clone());
                self.preview = None;
                self.action_msg = msg;
            }
            Err(e) => self.action_msg = format!("Error preparando edición: {e}"),
        }
    }

    fn revert_all(&mut self) {
        if let Some(dir) = &self.stage {
            let _ = std::fs::remove_dir_all(dir);
        }
        self.changed.clear();
        self.preview = None;
        self.action_msg = "Cambios descartados (vuelto al firmware original).".into();
    }

    fn current_menu_entries(&self) -> Vec<FirmwareMenuEntry> {
        let fw = &self.simulator.fw_ui;
        match self.menu_kind {
            MenuTableKind::MainMenu => fw.main_menu.clone(),
            MenuTableKind::ToolsMenu => fw.tools_menu.clone(),
            MenuTableKind::SettingsMenu => fw.settings_menu.clone(),
            MenuTableKind::SwipeCards => fw.swipe_cards.clone(),
            MenuTableKind::MenuStyles => fw.menu_styles.clone(),
            MenuTableKind::Notifications => fw.notifications.clone(),
            MenuTableKind::Workouts => fw.workouts.clone(),
        }
    }

    fn swap_menu_pair(&mut self, idx_a: usize, idx_b: usize) {
        let entries = self.current_menu_entries();
        let (Some(a), Some(b)) = (entries.get(idx_a), entries.get(idx_b)) else {
            return;
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        match swap_menu_entries_inplace(&mut bytes, a, b) {
            Ok(()) => {
                let msg = format!(
                    "Intercambiados #{} ({}) ↔ #{} ({}) en {}",
                    idx_a + 1,
                    a.title_es,
                    idx_b + 1,
                    b.title_es,
                    self.menu_kind.label()
                );
                self.stage_bytes(&node, &bytes, msg);
            }
            Err(e) => self.action_msg = format!("Error al reordenar menú: {e}"),
        }
    }

    fn remap_menu_slot(&mut self, target_idx: usize, donor_idx: usize) {
        let entries = self.current_menu_entries();
        let (Some(target), Some(donor)) = (entries.get(target_idx), entries.get(donor_idx)) else {
            return;
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        match remap_menu_entry_inplace(&mut bytes, target, donor) {
            Ok(()) => {
                let msg = format!(
                    "Entrada #{} reemplazada por '{}' en app.bin ({:#08x})",
                    target_idx + 1,
                    donor.title_es,
                    target.ptr_file_off
                );
                self.stage_bytes(&node, &bytes, msg);
            }
            Err(e) => self.action_msg = format!("Error al reasignar entrada: {e}"),
        }
    }

    fn apply_utf16_patch(&mut self, file_off: usize, max_units: usize, new_text: &str) {
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        match patch_utf16le_inplace(&mut bytes, file_off, max_units, new_text) {
            Ok(()) => {
                let msg = format!(
                    "Texto UTF-16LE actualizado @ {file_off:#08x} → '{}' (máx {} chars)",
                    new_text, max_units
                );
                self.stage_bytes(&node, &bytes, msg);
            }
            Err(e) => self.action_msg = format!("Error UTF-16LE: {e}"),
        }
    }

    fn apply_calc_keypad_patch(&mut self) {
        if self.calc_keypad_edit.len() != 16 || !self.calc_keypad_edit.is_ascii() {
            self.action_msg =
                "El teclado de la calculadora debe tener exactamente 16 caracteres ASCII (4x4).".into();
            return;
        }
        let Some(off) = self.simulator.fw_ui.calc_keypad_off else {
            return;
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        bytes[off..off + 16].copy_from_slice(self.calc_keypad_edit.as_bytes());
        self.stage_bytes(
            &node,
            &bytes,
            format!(
                "Teclado de calculadora actualizado @ {off:#08x} → '{}'",
                self.calc_keypad_edit
            ),
        );
    }

    fn apply_inplace_string_patch(&mut self) {
        let target_name = if self.patch_target.is_empty() {
            "app.bin".to_string()
        } else {
            self.patch_target.clone()
        };
        let node = NodeId {
            area: "app".into(),
            name: target_name.clone(),
        };
        let Some(mut bytes) = self.node_bytes(&node) else {
            self.action_msg = format!("No se pudo leer app/{target_name}.");
            return;
        };
        match patch_string_inplace(&mut bytes, self.patch_find.trim(), self.patch_replace.trim()) {
            Ok(0) => {
                self.action_msg =
                    format!("No se encontró '{}' en app/{target_name}.", self.patch_find.trim());
            }
            Ok(n) => {
                let rep = self.patch_replace.trim().to_string();
                let msg = format!(
                    "Parche in situ aplicado en app/{target_name}: {n} reemplazo(s) ('{}' → '{rep}').",
                    self.patch_find.trim()
                );
                self.stage_bytes(&node, &bytes, msg);
            }
            Err(e) => self.action_msg = format!("Error de parche: {e}"),
        }
    }

    fn tint_selected_embedded_image(&mut self) {
        let Some(slot) = self
            .simulator
            .fw_ui
            .embedded_images
            .get(self.selected_emb_img)
            .cloned()
        else {
            return;
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        let mut tinted = slot.image.clone();
        let [tr, tg, tb] = self.tint_rgb;
        for px in tinted.rgba.chunks_mut(4) {
            if px[3] > 0 {
                let lum = (px[0] as u32 * 77 + px[1] as u32 * 150 + px[2] as u32 * 29) >> 8;
                if lum > 16 {
                    px[0] = ((lum * tr as u32) / 255).min(255) as u8;
                    px[1] = ((lum * tg as u32) / 255).min(255) as u8;
                    px[2] = ((lum * tb as u32) / 255).min(255) as u8;
                }
            }
        }
        match replace_embedded_image_inplace(&mut bytes, &slot, &tinted) {
            Ok(()) => {
                self.stage_bytes(
                    &node,
                    &bytes,
                    format!(
                        "Sprite interno #{} ({}) recoloreado in situ @ {:#08x}",
                        slot.index, slot.label, slot.data_off
                    ),
                );
            }
            Err(e) => self.action_msg = format!("Error codificando sprite en app.bin: {e}"),
        }
    }

    fn invert_selected_embedded_image(&mut self) {
        let Some(slot) = self
            .simulator
            .fw_ui
            .embedded_images
            .get(self.selected_emb_img)
            .cloned()
        else {
            return;
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        let mut inv = slot.image.clone();
        for px in inv.rgba.chunks_mut(4) {
            if px[3] > 0 && (px[0] > 8 || px[1] > 8 || px[2] > 8) {
                px[0] = 255 - px[0];
                px[1] = 255 - px[1];
                px[2] = 255 - px[2];
            }
        }
        match replace_embedded_image_inplace(&mut bytes, &slot, &inv) {
            Ok(()) => {
                self.stage_bytes(
                    &node,
                    &bytes,
                    format!(
                        "Sprite interno #{} ({}) invertido in situ @ {:#08x}",
                        slot.index, slot.label, slot.data_off
                    ),
                );
            }
            Err(e) => self.action_msg = format!("Error codificando sprite en app.bin: {e}"),
        }
    }

    fn import_into_embedded_image(&mut self, path: &str) {
        let Some(slot) = self
            .simulator
            .fw_ui
            .embedded_images
            .get(self.selected_emb_img)
            .cloned()
        else {
            return;
        };
        let new_img = match pack_view::load_image_file(path) {
            Ok(i) => i,
            Err(e) => {
                self.action_msg = format!("Error: {e}");
                return;
            }
        };
        let node = Self::app_bin_node();
        let Some(mut bytes) = self.node_bytes(&node) else {
            return;
        };
        match replace_embedded_image_inplace(&mut bytes, &slot, &new_img) {
            Ok(()) => {
                self.stage_bytes(
                    &node,
                    &bytes,
                    format!(
                        "Sprite interno #{} ({}) reemplazado desde {path}",
                        slot.index, slot.label
                    ),
                );
            }
            Err(e) => self.action_msg = format!("Error reemplazando sprite: {e}"),
        }
    }

    fn load_sdk_c_file(&mut self, rel_path: &str) {
        let sdk = Path::new(self.sdk_build.sdk_dir.trim());
        let full = sdk.join("apps/watch/ui").join(rel_path);
        match std::fs::read_to_string(&full) {
            Ok(txt) => {
                self.active_c_rel_path = rel_path.to_string();
                self.c_code_buffer = txt;
                self.action_msg = format!("Cargado {} en el editor de código C.", full.display());
            }
            Err(e) => {
                self.action_msg = format!("No se pudo abrir {}: {e}", full.display());
            }
        }
    }

    fn save_sdk_c_file(&mut self) {
        let sdk = Path::new(self.sdk_build.sdk_dir.trim());
        let rel = if self.active_c_rel_path.trim().is_empty() {
            let clean: String = self
                .new_screen_name
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let clean = if clean.is_empty() {
                "custom_app".to_string()
            } else {
                clean
            };
            format!("lcd/STYLE_WATCH_NEW/ui_action_{clean}.c")
        } else {
            self.active_c_rel_path.trim().to_string()
        };
        let full = sdk.join("apps/watch/ui").join(&rel);
        if let Some(parent) = full.parent() {
            if !parent.exists() {
                self.action_msg = format!(
                    "No existe el directorio del SDK: {} (verifica la pestaña SDK & Budget).",
                    parent.display()
                );
                return;
            }
        }
        match std::fs::write(&full, &self.c_code_buffer) {
            Ok(_) => {
                self.active_c_rel_path = rel.clone();
                self.simulator.sdk_screens = simulator::scan_sdk_ui_handlers(sdk);
                let layout = format!(
                    "{}_LAYOUT",
                    self.new_screen_name.trim().to_ascii_uppercase()
                );
                self.simulator.designing = Some((layout, rel));
                self.action_msg = format!("Guardado {} en el SDK.", full.display());
            }
            Err(e) => self.action_msg = format!("Error guardando archivo C: {e}"),
        }
    }

    fn do_export(&mut self, n: &NodeId) {
        if self.export_path.trim().is_empty() {
            self.action_msg = "Indica una ruta de exportación.".into();
            return;
        }
        match self.node_bytes(n) {
            Some(b) => match std::fs::write(self.export_path.trim(), &b) {
                Ok(_) => {
                    self.action_msg =
                        format!("Exportado {} bytes → {}", b.len(), self.export_path.trim())
                }
                Err(e) => self.action_msg = format!("Error al exportar: {e}"),
            },
            None => {
                self.action_msg =
                    "Este nodo es una cabecera o partición reservada (sin bytes en el OTA).".into()
            }
        }
    }

    fn do_import(&mut self, n: &NodeId) {
        let src = self.import_path.trim().to_string();
        if src.is_empty() {
            self.action_msg = "Indica el fichero a importar.".into();
            return;
        }
        let raw = match std::fs::read(&src) {
            Ok(b) => b,
            Err(e) => {
                self.action_msg = format!("No se pudo leer {src}: {e}");
                return;
            }
        };
        let want = self.node_len(n).unwrap_or(0) as usize;
        if n.area == "app" && n.name == "app.bin" && raw.len() <= want {
            let orig_len = raw.len();
            match pad_app_bin(&raw, want) {
                Ok(padded) => {
                    let msg = if orig_len < want {
                        format!(
                            "Importado app.bin ({orig_len} B → padding 0xFF a {want} B). Listo para empaquetar."
                        )
                    } else {
                        format!("Importado app.bin ({want} B). Listo para empaquetar.")
                    };
                    self.stage_bytes(n, &padded, msg);
                }
                Err(e) => self.action_msg = format!("Error: {e}"),
            }
            return;
        }
        if raw.len() != want {
            self.action_msg = format!("Tamaño {} ≠ original {} (solo in situ).", raw.len(), want);
            return;
        }
        let msg = format!(
            "Importado {} ({} bytes). Listo para empaquetar.",
            n.name,
            raw.len()
        );
        self.stage_bytes(n, &raw, msg);
    }

    fn pick_dial(&mut self) {
        if let Some(p) = pick_open(false) {
            self.action_msg = match self.emu.load_dial(&p) {
                Ok(()) => "Esfera cargada en la partición de esferas; la dibuja el firmware.".into(),
                Err(e) => format!("Error cargando esfera: {e}"),
            };
        }
    }

    fn do_pack(&mut self) {
        let Some(l) = &self.loaded else {
            return;
        };
        let Some(stage) = &self.stage else {
            return;
        };
        if self.changed.is_empty() {
            self.action_msg = "No hay cambios que empaquetar.".into();
            return;
        }
        if self.save_path.trim().is_empty() {
            if let Some(p) = pick_save("firmware.mod.ufw") {
                self.save_path = p;
            } else {
                return;
            }
        }
        match pack(
            Path::new(&l.path),
            stage,
            Path::new(self.save_path.trim()),
            l.report.chipkey,
        ) {
            Ok(res) => {
                self.action_msg = format!(
                    "Empaquetado {} ({} B) · cambios: {}",
                    self.save_path.trim(),
                    res.out_len,
                    if res.changed.is_empty() {
                        "ninguno".into()
                    } else {
                        res.changed.join(", ")
                    }
                );
            }
            Err(e) => self.action_msg = format!("Error al empaquetar: {e}"),
        }
    }
}

/// What a menu row opens on the watch, when the firmware's own handler is known.
fn goto_for(kind: MenuTableKind, e: &FirmwareMenuEntry) -> Option<Goto> {
    let i = e.index as u32;
    match kind {
        MenuTableKind::MainMenu => Some(Goto::Item(Menu::Main, i)),
        MenuTableKind::ToolsMenu => Some(Goto::Item(Menu::Tools, i)),
        MenuTableKind::SettingsMenu => Some(Goto::Item(Menu::Settings, i)),
        MenuTableKind::SwipeCards => e.window_ram_va.map(Goto::Window),
        _ => None,
    }
}

pub fn pick_open(ufw_only: bool) -> Option<String> {
    let mut d = rfd::AsyncFileDialog::new();
    if ufw_only {
        d = d.add_filter("firmware", &["ufw"]);
    }
    pollster::block_on(d.pick_file()).map(|h| h.path().to_string_lossy().into_owned())
}

pub fn pick_save(suggested: &str) -> Option<String> {
    pollster::block_on(
        rfd::AsyncFileDialog::new()
            .set_file_name(suggested)
            .save_file(),
    )
    .map(|h| h.path().to_string_lossy().into_owned())
}

pub fn pick_dir() -> Option<String> {
    pollster::block_on(rfd::AsyncFileDialog::new().pick_folder())
        .map(|h| h.path().to_string_lossy().into_owned())
}

fn crc_badge(ui: &mut egui::Ui, ok: Option<bool>) {
    let (txt, col) = match ok {
        Some(true) => ("ok", Color32::from_rgb(52, 211, 153)),
        Some(false) => ("crc!", Color32::from_rgb(248, 113, 113)),
        None => ("meta", Color32::from_rgb(100, 116, 139)),
    };
    ui.colored_label(col, txt);
}

pub fn human(n: u32) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MiB", n as f64 / (1u32 << 20) as f64)
    } else if n >= 1 << 10 {
        format!("{:.1} KiB", n as f64 / (1u32 << 10) as f64)
    } else {
        format!("{n} B")
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.sdk_build.running || self.mods.running() || self.emu.active() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(f) = dropped.into_iter().next() {
            if let Some(p) = f.path {
                self.open(&p.to_string_lossy());
            }
        }

        let app_bytes = self.node_bytes(&Self::app_bin_node());
        self.simulator.sync_firmware(app_bytes.as_deref(), &self.sdk_build.sdk_dir);
        self.simulator.ensure_embedded_textures(ctx);
        self.packs.sync(&self.simulator);
        self.emu.sync(
            self.simulator.fw_gen,
            app_bytes.as_deref(),
            &self.config,
            &self.packs.packs(),
            self.packs.version(),
        );

        // --- 1. Top Menu Bar + Studio Toolbar -------------------
        // Standard desktop shortcuts: Ctrl+N, Ctrl+O, Ctrl+S, F5, F6.
        let (sc_new, sc_open, sc_save, sc_sim, sc_val) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (
                ctrl && i.key_pressed(egui::Key::N),
                ctrl && i.key_pressed(egui::Key::O),
                ctrl && i.key_pressed(egui::Key::S),
                i.key_pressed(egui::Key::F5),
                i.key_pressed(egui::Key::F6),
            )
        });
        if sc_new {
            self.welcome.show_new_dialog = true;
            if self.welcome.new_name.is_empty() {
                self.welcome.new_name = "Mi App".into();
            }
            self.right_tab = RightTab::Welcome;
        }
        if sc_open {
            if let Some(d) = pick_dir() {
                if let Some(a) = self.projects.open_dir(Path::new(&d)) {
                    self.handle_project_action(a);
                }
                self.right_tab = RightTab::Projects;
            }
        }
        if sc_save && self.projects.has_current() {
            self.projects.save_current();
        }
        if sc_sim && self.projects.has_current() && !self.projects.running() {
            self.projects.trigger_build(false);
            self.right_tab = RightTab::Projects;
        }
        if sc_val && self.projects.has_current() && !self.projects.running() {
            self.projects.trigger_build(true);
            self.right_tab = RightTab::Projects;
        }

        egui::TopBottomPanel::top("menu_and_toolbar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Archivo", |ui| {
                    if ui.button("Nuevo proyecto...      Ctrl+N").clicked() {
                        ui.close_menu();
                        self.welcome.show_new_dialog = true;
                        if self.welcome.new_name.is_empty() {
                            self.welcome.new_name = "Mi App".into();
                        }
                        self.right_tab = RightTab::Welcome;
                    }
                    if ui.button("Nuevo proyecto base desde backup...").clicked() {
                        ui.close_menu();
                        if let Some(d) = pick_dir() {
                            self.welcome.base_backup_dir = Some(PathBuf::from(d));
                            self.welcome.base_name = "Mi Reloj Base".into();
                            self.welcome.show_base_dialog = true;
                            self.right_tab = RightTab::Welcome;
                        }
                    }
                    if ui.button("Abrir proyecto...      Ctrl+O").clicked() {
                        ui.close_menu();
                        if let Some(d) = pick_dir() {
                            if let Some(a) = self.projects.open_dir(Path::new(&d)) {
                                self.handle_project_action(a);
                            }
                            self.right_tab = RightTab::Projects;
                        }
                    }
                    let avail = self.projects.available_projects().to_vec();
                    if !avail.is_empty() {
                        ui.menu_button("Proyectos en workspace", |ui| {
                            for p in avail {
                                let label = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                                if ui.button(label).clicked() {
                                    ui.close_menu();
                                    if let Some(a) = self.projects.open_dir(&p) {
                                        self.handle_project_action(a);
                                    }
                                    self.right_tab = RightTab::Projects;
                                }
                            }
                        });
                    }
                    let save_txt = if self.projects.is_dirty() {
                        "Guardar proyecto *     Ctrl+S"
                    } else {
                        "Guardar proyecto       Ctrl+S"
                    };
                    if ui.add_enabled(self.projects.has_current(), egui::Button::new(save_txt)).clicked() {
                        ui.close_menu();
                        self.projects.save_current();
                    }
                    if ui.button("Pantalla de bienvenida").clicked() {
                        ui.close_menu();
                        self.right_tab = RightTab::Welcome;
                    }
                    ui.separator();
                    if ui.button("Abrir firmware .ufw…").clicked() {
                        ui.close_menu();
                        if let Some(p) = pick_open(true) {
                            self.open(&p);
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.changed.is_empty(),
                            egui::Button::new("Empaquetar / Guardar .ufw…"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        if let Some(p) = pick_save("firmware.mod.ufw") {
                            self.save_path = p;
                            self.do_pack();
                        }
                    }
                    ui.separator();
                    if ui.button("Salir").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Editar", |ui| {
                    if ui.button("Proyecto actual (textos, iconos, opciones)").clicked() {
                        self.right_tab = RightTab::Projects;
                        ui.close_menu();
                    }
                    if ui.button("Pack UI (imágenes reales)").clicked() {
                        self.right_tab = RightTab::Pack;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Menús y Cadenas UTF-16LE (app.bin)").clicked() {
                        self.right_tab = RightTab::Edit;
                        ui.close_menu();
                    }
                    if ui.button("Sprites Internos e Imágenes").clicked() {
                        self.right_tab = RightTab::Assets;
                        ui.close_menu();
                    }
                    if ui.button("Mods sueltos (compilador avanzado)").clicked() {
                        self.right_tab = RightTab::Mods;
                        ui.close_menu();
                    }
                    if ui.button("Diseñador Visual y Código C (SDK)").clicked() {
                        self.right_tab = RightTab::ScreenStudio;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            !self.changed.is_empty(),
                            egui::Button::new("Descartar cambios de .ufw"),
                        )
                        .clicked()
                    {
                        self.revert_all();
                        ui.close_menu();
                    }
                });

                ui.menu_button("Compilar", |ui| {
                    let can = self.projects.has_current() && !self.projects.running();
                    if ui.add_enabled(can, egui::Button::new("Compilar y abrir en Simulador   F5")).clicked() {
                        ui.close_menu();
                        self.projects.trigger_build(false);
                        self.right_tab = RightTab::Projects;
                    }
                    if ui.add_enabled(can, egui::Button::new("Validar en emulador (tests)     F6")).clicked() {
                        ui.close_menu();
                        self.projects.trigger_build(true);
                        self.right_tab = RightTab::Projects;
                    }
                    let validated = self.projects.validated_ufw().cloned();
                    if ui.add_enabled(validated.is_some(), egui::Button::new("Enviar proyecto al reloj (OTA)…")).clicked() {
                        ui.close_menu();
                        if let Some(u) = validated {
                            self.watch.set_firmware(u.to_string_lossy().into_owned());
                            self.right_tab = RightTab::Watch;
                        }
                    }
                    ui.separator();
                    if ui.button("SDK, Toolchain y Budget…").clicked() {
                        self.right_tab = RightTab::SdkBuild;
                        ui.close_menu();
                    }
                });

                ui.menu_button("Herramientas", |ui| {
                    if ui.button("Reloj por Bluetooth (Info, Backup, OTA)").clicked() {
                        self.right_tab = RightTab::Watch;
                        ui.close_menu();
                    }
                    if ui.button("Simulador interactivo (pi32v2)").clicked() {
                        self.right_tab = RightTab::Sim;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Comparar dos .ufw (Diff)").clicked() {
                        self.right_tab = RightTab::Diff;
                        ui.close_menu();
                    }
                    if ui.button("Inspector Hex / Árbol .ufw").clicked() {
                        self.left_tab = LeftTab::Tree;
                        self.right_tab = RightTab::Inspector;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Cargar esfera (.bin)…").clicked() {
                        ui.close_menu();
                        self.pick_dial();
                    }
                    if ui.button("Cargar pack UI (gráficos reales)…").clicked() {
                        ui.close_menu();
                        if let Some(p) = pick_open(false) {
                            self.right_tab = RightTab::Pack;
                            if let Err(e) = self.packs.load(&p) {
                                self.action_msg = format!("Error cargando pack UI: {e}");
                            }
                        }
                    }
                });

                ui.menu_button("Ayuda", |ui| {
                    if ui
                        .button("Seguridad y Recuperación (Leer antes de flashear)")
                        .clicked()
                    {
                        self.show_safety_help = true;
                        ui.close_menu();
                    }
                    if ui.button("Acerca de Fogg Watch Studio").clicked() {
                        self.show_about = true;
                        ui.close_menu();
                    }
                });
            });

            ui.separator();
            ui.horizontal(|ui| {
                // Focused primary workflow tabs (Welcome -> Project -> Simulate -> Pack UI -> Watch).
                if ui.selectable_label(self.right_tab == RightTab::Welcome, "Inicio").clicked() {
                    self.right_tab = RightTab::Welcome;
                }
                let proj_lbl = match self.projects.current_name() {
                    Some(n) if self.projects.is_dirty() => format!("Proyecto: {n} *"),
                    Some(n) => format!("Proyecto: {n}"),
                    None => "Proyecto".into(),
                };
                if ui.selectable_label(self.right_tab == RightTab::Projects, proj_lbl).clicked() {
                    self.right_tab = RightTab::Projects;
                }
                if ui.selectable_label(self.right_tab == RightTab::Sim, "Simular").clicked() {
                    self.right_tab = RightTab::Sim;
                }
                if ui.selectable_label(self.right_tab == RightTab::Pack, "Pack UI").clicked() {
                    self.right_tab = RightTab::Pack;
                }
                if ui.selectable_label(self.right_tab == RightTab::Watch, "Reloj").clicked() {
                    self.right_tab = RightTab::Watch;
                }
                ui.separator();
                ui.menu_button("Avanzado", |ui| {
                    if ui.selectable_label(self.right_tab == RightTab::Edit, "Menús & Textos (app.bin)").clicked() {
                        self.right_tab = RightTab::Edit;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::Assets, "Sprites & Recursos").clicked() {
                        self.right_tab = RightTab::Assets;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::Mods, "Mods sueltos").clicked() {
                        self.right_tab = RightTab::Mods;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::ScreenStudio, "Diseñador & Código C").clicked() {
                        self.right_tab = RightTab::ScreenStudio;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::SdkBuild, "SDK & Budget").clicked() {
                        self.right_tab = RightTab::SdkBuild;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::Diff, "Diff .ufw").clicked() {
                        self.right_tab = RightTab::Diff;
                        ui.close_menu();
                    }
                    if ui.selectable_label(self.right_tab == RightTab::Inspector, "Inspector Hex").clicked() {
                        self.right_tab = RightTab::Inspector;
                        ui.close_menu();
                    }
                });
                let n = self.changed.len();
                if n > 0 {
                    ui.separator();
                    if ui.button(format!("Empaquetar .ufw ({n})")).clicked() {
                        self.do_pack();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Seguridad").clicked() {
                        self.show_safety_help = true;
                    }
                });
            });
        });

        // --- 2. Bottom Status Bar -------------------------------------------
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if !self.action_msg.is_empty() {
                    ui.colored_label(Color32::from_rgb(56, 189, 248), &self.action_msg);
                } else {
                    let s = if self.status.is_empty() {
                        "Sin firmware cargado (arrastra un .ufw o pulsa Abrir)"
                    } else {
                        &self.status
                    };
                    ui.label(egui::RichText::new(s).small().weak());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(b) = self.loaded.as_ref().and_then(|l| l.budget.as_ref()) {
                        ui.label(
                            egui::RichText::new(format!(
                                "Slot app.bin: {} / {} ({} libre)",
                                human(b.app_used),
                                human(b.app_slot),
                                human(b.app_free)
                            ))
                            .small()
                            .weak(),
                        );
                    }
                });
            });
        });

        // --- 3. Left Panel: Real Extracted Menus/Apps or .ufw Tree -----------------
        egui::SidePanel::left("left_panel")
            .resizable(true)
            .default_width(285.0)
            .min_width(230.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.left_tab, LeftTab::Features, "Pantallas Reales");
                    ui.selectable_value(&mut self.left_tab, LeftTab::Tree, "Árbol .ufw");
                });
                ui.separator();
                match self.left_tab {
                    LeftTab::Features => self.ui_left_features(ui),
                    LeftTab::Tree => self.ui_left_tree(ui),
                }
            });

        // --- 4. Right Panel: Studio Editors ---------------------------------
        egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(470.0)
            .min_width(340.0)
            .max_width(560.0)
            .show(ctx, |ui| match self.right_tab {
                RightTab::Welcome => {
                    if let Some(act) = self.welcome.ui(ui, &self.projects) {
                        match act {
                            welcome_view::WelcomeAction::GoWatch => self.right_tab = RightTab::Watch,
                            welcome_view::WelcomeAction::BuildMemReadAndGoWatch => {
                                match self.projects.build_mem_read_ufw() {
                                    Ok(p) => {
                                        self.welcome.notice = format!("Compilado {}. Precargado en la pestaña Reloj.", p.display());
                                        self.welcome.notice_err = false;
                                        self.watch.set_firmware(p.to_string_lossy().into_owned());
                                        self.right_tab = RightTab::Watch;
                                    }
                                    Err(e) => {
                                        self.welcome.notice = e;
                                        self.welcome.notice_err = true;
                                    }
                                }
                            }
                            welcome_view::WelcomeAction::CreateBaseFromBackup { name, backup_dir } => {
                                match self.projects.create_from_backup(&name, &backup_dir) {
                                    Ok(opt) => {
                                        if let Some(a) = opt {
                                            self.handle_project_action(a);
                                        }
                                        self.welcome.notice = format!("Proyecto base '{name}' creado (copia segura desde backup).");
                                        self.welcome.notice_err = false;
                                        self.right_tab = RightTab::Projects;
                                    }
                                    Err(e) => {
                                        self.welcome.notice = e;
                                        self.welcome.notice_err = true;
                                    }
                                }
                            }
                            welcome_view::WelcomeAction::PickBackupForBaseProject => {
                                if let Some(d) = pick_dir() {
                                    self.welcome.base_backup_dir = Some(PathBuf::from(d));
                                    self.welcome.base_name = "Mi Reloj Base".into();
                                    self.welcome.show_base_dialog = true;
                                }
                            }
                            welcome_view::WelcomeAction::OpenProject(p) => {
                                if let Some(a) = self.projects.open_dir(&p) {
                                    self.handle_project_action(a);
                                }
                                self.right_tab = RightTab::Projects;
                            }
                            welcome_view::WelcomeAction::PickProjectDir => {
                                if let Some(d) = pick_dir() {
                                    if let Some(a) = self.projects.open_dir(Path::new(&d)) {
                                        self.handle_project_action(a);
                                    }
                                    self.right_tab = RightTab::Projects;
                                }
                            }
                            welcome_view::WelcomeAction::CreateProject(name) => {
                                match self.projects.create_new(&name) {
                                    Ok(opt) => {
                                        if let Some(a) = opt {
                                            self.handle_project_action(a);
                                        }
                                        self.welcome.notice = format!("Proyecto '{name}' creado.");
                                        self.welcome.notice_err = false;
                                        self.right_tab = RightTab::Projects;
                                    }
                                    Err(e) => {
                                        self.welcome.notice = e;
                                        self.welcome.notice_err = true;
                                    }
                                }
                            }
                            welcome_view::WelcomeAction::OpenUfw => {
                                if let Some(p) = pick_open(true) {
                                    self.open(&p);
                                    self.right_tab = RightTab::Sim;
                                }
                            }
                            welcome_view::WelcomeAction::OpenUiPack => {
                                if let Some(p) = pick_open(false) {
                                    let _ = self.packs.load(&p);
                                    self.right_tab = RightTab::Pack;
                                }
                            }
                            welcome_view::WelcomeAction::ShowSafety => self.show_safety_help = true,
                        }
                    }
                }
                RightTab::Projects => {
                    if let Some(act) = self.projects.ui(ui) {
                        self.handle_project_action(act);
                    }
                    if self.projects.running() {
                        ui.ctx().request_repaint();
                    }
                }
                RightTab::Edit => self.ui_right_editor(ui),
                RightTab::Assets => self.ui_right_assets(ui),
                RightTab::Pack => self.packs.ui(ui, &self.simulator),
                RightTab::Mods => {
                    let path = self.loaded.as_ref().map(|l| l.path.clone());
                    if let Some(p) = self.mods.ui(ui, path.as_deref(), self.changed.len()) {
                        self.open(&p);
                    }
                }
                RightTab::ScreenStudio => self.ui_right_screen_studio(ui),
                RightTab::Sim => self.emu.controls(ui),
                RightTab::SdkBuild => {
                    let budget = self.loaded.as_ref().and_then(|l| l.budget.as_ref());
                    if let Some(padded) = self.sdk_build.ui(ui, budget) {
                        let node = Self::app_bin_node();
                        let len = padded.len();
                        self.stage_bytes(
                            &node,
                            &padded,
                            format!(
                                "app.bin compilado preparado ({len} B con padding 0xFF). Pulsa Empaquetar."
                            ),
                        );
                    }
                }
                RightTab::Inspector => self.ui_right_inspector(ui),
                RightTab::Diff => {
                    let base = self.loaded.as_ref().map(|l| l.path.as_str());
                    self.diff.ui(ui, base);
                }
                RightTab::Watch => self.watch.ui(ui),
            });

        // --- 5. Center Main Stage: Realistic Watch Simulator ----------------
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some((name, _)) = self.simulator.designing.clone() {
                    if ui.button("Volver al reloj").clicked() {
                        self.simulator.designing = None;
                    }
                    self.simulator.design_stage(ui, &name);
                } else {
                    self.emu.stage(ui);
                }
            });
        });

        // --- 6. Help / Safety Modals ----------------------------------------
        if self.show_safety_help {
            egui::Window::new("Precauciones de Seguridad y Recuperación")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(520.0);
                    ui.label("1. Parte siempre de un .ufw original (OEM) del mismo reloj como base.");
                    ui.label("2. Nunca flashees la imagen cruda generada por `make` del SDK (su uboot nativo brickea por OTA). `Empaquetar .ufw` conserva el uboot OEM.");
                    ui.label("3. No deshabilites BLE ni RCSP en `app.bin` para mantener vivo el canal OTA.");
                    ui.label("4. Antes de flashear en hardware real, ten probada la recuperación por cable (Forced Upgrade 4.0 por serie o dongle Pi Pico USB-ISP en DP/DM/GND).");
                    ui.label("5. Flashea con batería ≥ 30% para evitar cortes a mitad de escritura.");
                    ui.add_space(10.0);
                    if ui.button("Entendido").clicked() {
                        self.show_safety_help = false;
                    }
                });
        }
        if self.show_about {
            egui::Window::new("Acerca de Fogg Watch Studio")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("Editor de firmware, extractor de tablas UI/UTF-16LE/RU21 de app.bin, diseñador de pantallas C y simulador visual para relojes JieLi JL701N / AC701N (br28).");
                    ui.add_space(8.0);
                    if ui.button("Cerrar").clicked() {
                        self.show_about = false;
                    }
                });
        }
    }
}

impl App {
    /// Left sidebar listing every real menu, tool, swipe card, setting, and SDK screen extracted from `app.bin`.
    fn ui_left_features(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if !self.simulator.fw_ui.valid {
                ui.label("Abre un .ufw OEM para extraer los menús, 18 idiomas y pantallas reales de app.bin.");
                ui.add_space(6.0);
                if ui.button("Abrir firmware .ufw...").clicked() {
                    if let Some(p) = pick_open(true) {
                        self.open(&p);
                    }
                }
                return;
            }

            let fw = self.simulator.fw_ui.clone();
            let lang = self.simulator.lang_idx;

            for (name, kind, list) in [
                ("Menú principal", MenuTableKind::MainMenu, &fw.main_menu),
                ("Herramientas", MenuTableKind::ToolsMenu, &fw.tools_menu),
                ("Tarjetas", MenuTableKind::SwipeCards, &fw.swipe_cards),
                ("Ajustes", MenuTableKind::SettingsMenu, &fw.settings_menu),
            ] {
                ui.collapsing(egui::RichText::new(format!("{name} ({})", list.len())).strong(), |ui| {
                    for e in list {
                        let title = e.langs.get(lang).map_or(e.title_es.as_str(), |s| s.text.as_str());
                        if ui.selectable_label(false, format!("{:02}  {title}", e.index + 1)).clicked() {
                            self.emu.goto = goto_for(kind, e);
                            self.simulator.designing = None;
                        }
                    }
                });
            }
            ui.collapsing(
                egui::RichText::new(format!("Todas las ventanas ({})", fw.windows.len())).strong(),
                |ui| {
                    for w in &fw.windows {
                        if ui.selectable_label(false, format!("{:03}  {:#x}", w.index, w.ram_va)).clicked() {
                            self.emu.goto = Some(Goto::Window(w.ram_va));
                            self.simulator.designing = None;
                        }
                    }
                },
            );

            // 7. SDK C screens
            if !self.simulator.sdk_screens.is_empty() {
                ui.separator();
                ui.collapsing(
                    egui::RichText::new(format!(
                        "Pantallas SDK C ({})",
                        self.simulator.sdk_screens.len()
                    ))
                    .strong(),
                    |ui| {
                        for (handler, file) in self.simulator.sdk_screens.clone() {
                            if ui
                                .selectable_label(false, format!("[SDK] {handler}"))
                                .clicked()
                            {
                                self.load_sdk_c_file(&file);
                                self.right_tab = RightTab::ScreenStudio;
                                self.simulator.designing = Some((handler, file));
                            }
                        }
                    },
                );
            }
        });
    }

    fn ui_left_tree(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let Some(l) = &self.loaded else {
                ui.label("Abre un firmware .ufw para explorar su estructura.");
                return;
            };
            let r: &UnpackReport = &l.report;
            let mut click: Option<NodeId> = None;
            let sel = self.selected.clone();
            let changed = self.changed.clone();

            let row = |ui: &mut egui::Ui,
                       area: &str,
                       name: &str,
                       len: u32,
                       crc: Option<bool>,
                       click: &mut Option<NodeId>| {
                let id = NodeId {
                    area: area.into(),
                    name: name.into(),
                };
                ui.horizontal(|ui| {
                    let mark = if changed.contains(&id) { "● " } else { "" };
                    let size_txt = if len == u32::MAX {
                        "dir".into()
                    } else {
                        human(len)
                    };
                    let label = format!("{mark}{name}  ({size_txt})");
                    if ui
                        .selectable_label(sel.as_ref() == Some(&id), label)
                        .clicked()
                    {
                        *click = Some(id);
                    }
                    crc_badge(ui, crc);
                });
            };

            ui.collapsing(egui::RichText::new("Contenedor .ufw").strong(), |ui| {
                for m in &r.members {
                    row(ui, "ufw", &m.name, m.len, Some(m.crc_ok), &mut click);
                }
            });
            ui.collapsing(egui::RichText::new("flash.bin · raíz").strong(), |ui| {
                for f in &r.flash_files {
                    row(ui, "flash", &f.name, f.len, f.crc_ok, &mut click);
                }
            });
            ui.collapsing(
                egui::RichText::new(format!("app area @ {:#x}", r.app_base)).strong(),
                |ui| {
                    for f in &r.app_files {
                        row(ui, "app", &f.name, f.len, f.crc_ok, &mut click);
                    }
                },
            );

            if let Some(c) = click {
                self.selected = Some(c);
                self.right_tab = RightTab::Inspector;
            }
        });
    }

    /// Right Tab 1: Real Firmware Menus, 18-Language UTF-16LE String Tables, Calculator Keypad & CdGuiWindow Inspector.
    fn ui_right_editor(&mut self, ui: &mut egui::Ui) {
        ui.heading("Personalizador de Menús y Textos (app.bin)");
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.edit_subtab,
                FirmwareEditSubTab::Menus,
                "Menús & Tarjetas",
            );
            ui.selectable_value(
                &mut self.edit_subtab,
                FirmwareEditSubTab::Strings18,
                "Textos 18 Idiomas (UTF-16)",
            );
            ui.selectable_value(
                &mut self.edit_subtab,
                FirmwareEditSubTab::Windows,
                "Ventanas (CdGuiWindow)",
            );
            ui.selectable_value(
                &mut self.edit_subtab,
                FirmwareEditSubTab::QuickAscii,
                "Parche ASCII",
            );
        });
        ui.separator();

        if !self.simulator.fw_ui.valid && self.edit_subtab != FirmwareEditSubTab::QuickAscii {
            ui.label("Abre un firmware .ufw para editar sus tablas reales.");
            return;
        }

        egui::ScrollArea::vertical().show(ui, |ui| match self.edit_subtab {
            FirmwareEditSubTab::Menus => {
                ui.label(
                    egui::RichText::new(
                        "Reordena o intercambia las entradas reales de los menús y tarjetas en app.bin, o edita el teclado de la calculadora.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                egui::ComboBox::from_id_source("menu_table_kind")
                    .selected_text(self.menu_kind.label())
                    .show_ui(ui, |ui| {
                        for k in [
                            MenuTableKind::MainMenu,
                            MenuTableKind::ToolsMenu,
                            MenuTableKind::SwipeCards,
                            MenuTableKind::SettingsMenu,
                            MenuTableKind::MenuStyles,
                            MenuTableKind::Notifications,
                            MenuTableKind::Workouts,
                        ] {
                            ui.selectable_value(&mut self.menu_kind, k, k.label());
                        }
                    });

                ui.add_space(6.0);
                let entries = self.current_menu_entries();
                let mut swap_req: Option<(usize, usize)> = None;
                let mut remap_req: Option<(usize, usize)> = None;

                let movable =
                    entries.first().is_some_and(|e| e.window_ptr_off.is_some() || e.action_off.is_some());
                if !movable {
                    ui.label(
                        egui::RichText::new(
                            "De esta lista solo se conoce el rótulo, no la acción de cada fila: puedes editar sus textos, pero no reordenarla.",
                        )
                        .small()
                        .color(Color32::from_rgb(251, 191, 36)),
                    );
                }
                if movable {
                    ui.horizontal(|ui| {
                        ui.label("Donante para reemplazar una ranura:");
                        let donor_idx = self.remap_donor_idx.min(entries.len() - 1);
                        egui::ComboBox::from_id_source("remap_donor")
                            .selected_text(format!(
                                "#{:02} {}",
                                donor_idx + 1,
                                entries[donor_idx].title_es
                            ))
                            .show_ui(ui, |ui| {
                                for (i, e) in entries.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.remap_donor_idx,
                                        i,
                                        format!("#{:02} {} ({})", i + 1, e.title_es, e.title_en),
                                    );
                                }
                            });
                    });
                }

                ui.separator();
                for (i, e) in entries.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.monospace(format!("#{:02}", i + 1))
                            .on_hover_text(format!("puntero de título @ {:#08x}", e.ptr_file_off));
                        if ui
                            .add_enabled(movable && i > 0, egui::Button::new("Subir").small())
                            .clicked()
                        {
                            swap_req = Some((i, i - 1));
                        }
                        if ui
                            .add_enabled(
                                movable && i + 1 < entries.len(),
                                egui::Button::new("Bajar").small(),
                            )
                            .clicked()
                        {
                            swap_req = Some((i, i + 1));
                        }
                        let target = goto_for(self.menu_kind, e);
                        if ui.add_enabled(target.is_some(), egui::Button::new("Ver").small()).clicked() {
                            self.emu.goto = target;
                        }
                        if ui
                            .add_enabled(movable, egui::Button::new("Sustituir").small())
                            .on_hover_text("Copiar aquí la entrada donante (título, icono y acción)")
                            .clicked()
                        {
                            remap_req = Some((i, self.remap_donor_idx.min(entries.len() - 1)));
                        }
                        ui.label(
                            egui::RichText::new(format!("{} / {}", e.title_es, e.title_en))
                                .strong(),
                        );
                    });
                }

                if let Some((a, b)) = swap_req {
                    self.swap_menu_pair(a, b);
                }
                if let Some((t, d)) = remap_req {
                    self.remap_menu_slot(t, d);
                }

                ui.separator();
                ui.label(
                    egui::RichText::new("Teclado de la Calculadora en app.bin (@ 0x0ef764, 16 teclas 4×4)")
                        .strong(),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.calc_keypad_edit)
                            .desired_width(160.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    if ui.button("Aplicar teclado").clicked() {
                        self.apply_calc_keypad_patch();
                    }
                    if ui.button("Abrir Calculadora").clicked() {
                        self.emu.goto = Some(Goto::Item(Menu::Tools, 1));
                    }
                });
            }
            FirmwareEditSubTab::Strings18 => {
                let all = self.simulator.fw_ui.all_strings.clone();
                ui.label(
                    egui::RichText::new(format!(
                        "{} tablas de cadenas localizadas × 18 idiomas UTF-16LE en app.bin. Edita cualquier traducción in situ y obsérvala en vivo en el reloj.",
                        all.len()
                    ))
                    .small()
                    .weak(),
                );
                ui.horizontal(|ui| {
                    ui.label("Buscar texto:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.str_filter)
                            .desired_width(180.0)
                            .hint_text("Stock, Calculator, Ritmo..."),
                    );
                    egui::ComboBox::from_id_source("edit_lang_cb")
                        .selected_text(LANG_NAMES[self.str_edit_lang])
                        .show_ui(ui, |ui| {
                            for (i, n) in LANG_NAMES.iter().enumerate() {
                                if ui.selectable_value(&mut self.str_edit_lang, i, *n).clicked() {
                                    self.simulator.lang_idx = i;
                                }
                            }
                        });
                });

                ui.separator();
                let filter_lc = self.str_filter.trim().to_lowercase();
                for (idx, tbl) in all.iter().enumerate() {
                    let en = tbl.en();
                    let es = tbl.es();
                    let cur_slot = tbl.langs.get(self.str_edit_lang);
                    let cur_txt = cur_slot.map(|s| s.text.as_str()).unwrap_or("");
                    if !filter_lc.is_empty()
                        && !en.to_lowercase().contains(&filter_lc)
                        && !es.to_lowercase().contains(&filter_lc)
                        && !cur_txt.to_lowercase().contains(&filter_lc)
                    {
                        continue;
                    }
                    let is_sel = self.selected_str_tbl == idx;
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{:#08x}", tbl.table_off));
                        if ui
                            .selectable_label(
                                is_sel,
                                format!(
                                    "[{}] {}  |  EN: {}",
                                    LANG_NAMES[self.str_edit_lang]
                                        .split_whitespace()
                                        .next()
                                        .unwrap_or(""),
                                    cur_txt,
                                    en
                                ),
                            )
                            .clicked()
                        {
                            self.selected_str_tbl = idx;
                            self.utf16_edit_buf = cur_txt.to_string();
                        }
                    });
                    if is_sel {
                        if let Some(slot) = cur_slot {
                            ui.indent(("utf16_edit", idx), |ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Offset UTF-16LE: {:#08x} · Longitud máx: {} caracteres UTF-16 ({} B)",
                                        slot.file_off,
                                        slot.max_units,
                                        slot.max_units * 2
                                    ))
                                    .small()
                                    .weak(),
                                );
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.utf16_edit_buf)
                                            .desired_width(210.0),
                                    );
                                    if ui.button("Guardar en app.bin").clicked() {
                                        let new_t = self.utf16_edit_buf.clone();
                                        self.apply_utf16_patch(
                                            slot.file_off,
                                            slot.max_units,
                                            &new_t,
                                        );
                                    }
                                });
                            });
                        }
                    }
                }
            }
            FirmwareEditSubTab::Windows => {
                let wins = &self.simulator.fw_ui.windows;
                ui.label(
                    egui::RichText::new(format!(
                        "{} estructuras CdGuiWindow extraídas de .data (0x1781ec..0x179cf0, 52 B cada una) con sus callbacks de código en app.bin.",
                        wins.len()
                    ))
                    .small()
                    .weak(),
                );
                ui.separator();
                let mut open = None;
                for w in wins {
                    let title = w
                        .linked_label
                        .as_deref()
                        .unwrap_or("Ventana interna / subpantalla");
                    ui.collapsing(
                        format!(
                            "Win #{:03} · RAM {:#08x} (file {:#08x}) · {}",
                            w.index, w.ram_va, w.file_off, title
                        ),
                        |ui| {
                            if ui.small_button("Abrir en el reloj").clicked() {
                                open = Some(Goto::Window(w.ram_va));
                            }
                            ui.monospace(format!("Widgets: {} @ {:#08x}", w.widget_count, w.widgets_va));
                            for (hi, &fn_va) in w.handlers.iter().enumerate() {
                                let foff = fn_va.saturating_sub(jlufw::fw_ui::APP_CODE_BASE);
                                ui.monospace(format!(
                                    "Handler[{hi}]: VA {fn_va:#010x} (app.bin offset {foff:#08x})"
                                ));
                            }
                        },
                    );
                }
                if open.is_some() {
                    self.emu.goto = open;
                }
            }
            FirmwareEditSubTab::QuickAscii => {
                ui.label(
                    egui::RichText::new(
                        "Parche rápido de cadenas ASCII in situ (nombre Bluetooth, versión, identificadores en app.bin / cfg_tool.bin).",
                    )
                    .small()
                    .weak(),
                );
                ui.horizontal(|ui| {
                    ui.label("Fichero:");
                    ui.selectable_value(&mut self.patch_target, "app.bin".into(), "app.bin");
                    ui.selectable_value(
                        &mut self.patch_target,
                        "cfg_tool.bin".into(),
                        "cfg_tool.bin",
                    );
                });
                if let Some(sum) = &self.simulator.summary {
                    if !sum.version_hints.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for h in sum.version_hints.iter().take(6) {
                                if ui.small_button(h).clicked() {
                                    self.patch_find = h.clone();
                                    self.patch_replace = h.clone();
                                }
                            }
                        });
                    }
                }
                egui::Grid::new("patch_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Buscar:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.patch_find)
                                .desired_width(240.0)
                                .hint_text("p. ej. Kronos_Thunder_V006"),
                        );
                        ui.end_row();
                        ui.label("Reemplazar:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.patch_replace)
                                .desired_width(240.0)
                                .hint_text("≤ longitud original"),
                        );
                        ui.end_row();
                    });
                if ui.button("Aplicar parche ASCII in situ").clicked() {
                    self.apply_inplace_string_patch();
                }
            }
        });
    }

    /// Right Tab 2: Firmware Graphics & Assets Editor (20 internal-flash images in `app.bin` + 2,037 external descriptors + `.bin`/`.res`/`.view`).
    fn ui_right_assets(&mut self, ui: &mut egui::Ui) {
        ui.heading("Sprites Internos y Recursos Gráficos");
        egui::ScrollArea::vertical().show(ui, |ui| {
            let emb = self.simulator.fw_ui.embedded_images.clone();
            let ext_count = self.simulator.fw_ui.external_descriptors.len();

            ui.label(
                egui::RichText::new(format!(
                    "1. Sprites embebidos en flash interna (app.bin): {} imágenes decodificadas",
                    emb.len()
                ))
                .strong(),
            );
            ui.label(
                egui::RichText::new(
                    "Estos gráficos viven dentro de app.bin (loc = 0xFFFFFFFE): 19 glifos RGB565 RLE, la ilustración RGB565 112×157 y una máscara 8×8. Puedes recolorearlos, invertirlos o reemplazarlos in situ.",
                )
                .small()
                .weak(),
            );
            ui.add_space(6.0);

            if !emb.is_empty() {
                let sel_idx = self.selected_emb_img.min(emb.len() - 1);
                egui::ComboBox::from_id_source("emb_img_select")
                    .selected_text(format!("#{:02} · {}", sel_idx, emb[sel_idx].label))
                    .show_ui(ui, |ui| {
                        for (i, item) in emb.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.selected_emb_img,
                                i,
                                format!(
                                    "#{:02} · {} ({} B @ {:#08x})",
                                    i, item.label, item.data_size, item.data_off
                                ),
                            );
                        }
                    });

                let cur = &emb[self.selected_emb_img.min(emb.len() - 1)];
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if let Some(Some(tex)) = self.simulator.embedded_textures.get(cur.index) {
                        let scale = (110.0 / cur.w.max(cur.h) as f32).clamp(1.0, 2.2);
                        let sz = egui::Vec2::new(cur.w as f32 * scale, cur.h as f32 * scale);
                        egui::Frame::canvas(ui.style())
                            .fill(Color32::from_rgb(10, 12, 18))
                            .show(ui, |ui| {
                                ui.image((tex.id(), sz));
                            });
                    }
                    ui.vertical(|ui| {
                        ui.monospace(format!("Descriptor: {:#08x}", cur.desc_off));
                        ui.monospace(format!("Datos pixel: {:#08x}", cur.data_off));
                        ui.monospace(format!(
                            "Tamaño: {}×{} px ({} B)",
                            cur.w, cur.h, cur.data_size
                        ));
                        ui.monospace(format!(
                            "Formato: {}",
cur.kind.label()
                        ));
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Color tinte:");
                    ui.color_edit_button_srgb(&mut self.tint_rgb);
                    if ui.button("Recolorear en app.bin").clicked() {
                        self.tint_selected_embedded_image();
                    }
                    if ui.button("Invertir colores").clicked() {
                        self.invert_selected_embedded_image();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Exportar PNG…").clicked() {
                        if let Some(p) =
                            pick_save(&format!("sprite_{}_{}x{}.png", cur.index, cur.w, cur.h))
                        {
                            let im = &cur.image;
                            match image::save_buffer(&p, &im.rgba, im.w, im.h, image::ColorType::Rgba8) {
                                Ok(_) => {
                                    self.action_msg =
                                        format!("Exportado sprite #{} a {p}", cur.index)
                                }
                                Err(e) => self.action_msg = format!("Error: {e}"),
                            }
                        }
                    }
                    if ui.button("Importar PNG…").clicked() {
                        if let Some(p) = pick_open(false) {
                            self.import_into_embedded_image(&p);
                        }
                    }
                });
            }

            ui.separator();
            ui.label(egui::RichText::new("2. Paquetes .res (RU30) del SDK").strong());
            ui.horizontal(|ui| {
                if ui.button("Inspeccionar paquete .res (RU30)…").clicked() {
                    if let Some(p) = pick_open(false) {
                        if let Ok(bytes) = std::fs::read(&p) {
                            if let Some(pack) = jlufw::res::ResPack::parse(&bytes) {
                                self.res_textures = pack
                                    .images
                                    .iter()
                                    .take(48)
                                    .map(|ri| {
                                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                                            [ri.img.w as usize, ri.img.h as usize],
                                            &ri.img.rgba,
                                        );
                                        ui.ctx().load_texture(
                                            format!("res_{}", ri.id),
                                            ci,
                                            egui::TextureOptions::LINEAR,
                                        )
                                    })
                                    .collect();
                                self.loaded_res_pack = Some((p, pack));
                            } else {
                                self.action_msg = "El fichero no es un paquete RU30 (.res) válido.".into();
                            }
                        }
                    }
                }
            });

            if let Some((path, pack)) = &self.loaded_res_pack {
                ui.label(format!(
                    "Paquete RU30 cargado: {} ({} imágenes)",
                    path,
                    pack.images.len()
                ));
                ui.horizontal_wrapped(|ui| {
                    for (i, tex) in self.res_textures.iter().enumerate() {
                        if let Some(ri) = pack.images.get(i) {
                            ui.vertical(|ui| {
                                ui.image((tex.id(), egui::Vec2::new(42.0, 42.0)));
                                ui.monospace(format!("{}×{}", ri.w, ri.h));
                            });
                        }
                    }
                });
            }

            ui.separator();
            ui.collapsing(
                egui::RichText::new(format!(
                    "3. Tabla de {} descriptores de flash externa (res.bin) en app.bin",
                    ext_count
                ))
                .strong(),
                |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Descriptores de 16 bytes con loc = 0xFFFFFFFF: posición de cada imagen dentro del pack UI (pestaña «Pack UI»).",
                        )
                        .small()
                        .weak(),
                    );
                    for d in self.simulator.fw_ui.external_descriptors.iter().take(120) {
                        ui.monospace(format!(
                            "#{:04} @{:#08x} -> ext_off {:#09x} | {:3}×{:3} px | {:6} B | {}",
                            d.index, d.desc_off, d.ext_offset, d.w, d.h, d.size, d.kind.label()
                        ));
                    }
                },
            );
        });
    }

    /// Right Tab 3: Visual Screen Composer & Integrated C Code Editor for SDK (`apps/watch/ui/`).
    fn ui_right_screen_studio(&mut self, ui: &mut egui::Ui) {
        ui.heading("Diseñador Visual de Pantallas y Código C (SDK)");
        ui.label(
            egui::RichText::new(
                "Compón visualmente widgets (gráficas, métricas, barras, sprites de app.bin y botones), arrástralos directamente sobre la pantalla del reloj y edita o genera el código C real del SDK br28.",
            )
            .small()
            .weak(),
        );
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Nombre pantalla:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_screen_name)
                        .desired_width(130.0)
                        .hint_text("monitor_pro"),
                );
                if ui.button("Previsualizar en Reloj").clicked() {
                    let layout = format!(
                        "{}_LAYOUT",
                        self.new_screen_name.trim().to_ascii_uppercase()
                    );
                    self.simulator.designing = Some((layout, format!("lcd/STYLE_WATCH_NEW/ui_action_{}.c", self.new_screen_name.trim())));
                }
                if ui.button("Sincronizar Widgets → Código C").clicked() {
                    self.c_code_buffer = generate_sdk_c_from_widgets(
                        &self.new_screen_name,
                        &self.simulator.custom_widgets,
                    );
                    let layout = format!(
                        "{}_LAYOUT",
                        self.new_screen_name.trim().to_ascii_uppercase()
                    );
                    self.simulator.designing = Some((layout, format!("lcd/STYLE_WATCH_NEW/ui_action_{}.c", self.new_screen_name.trim())));
                }
            });

            ui.separator();
            ui.label(egui::RichText::new("1. Compositor Visual de Widgets (arrastrables en el reloj)").strong());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_source("new_widget_kind")
                    .selected_text(match self.new_widget_kind {
                        0 => "Título / Cabecera",
                        1 => "Lectura Numérica (BPM/Pasos)",
                        2 => "Gráfica Circular (Arco)",
                        3 => "Barra de Progreso",
                        4 => "Sprite Interno de app.bin",
                        _ => "Botón Táctil",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.new_widget_kind, 0, "Título / Cabecera");
                        ui.selectable_value(&mut self.new_widget_kind, 1, "Lectura Numérica (BPM/Pasos)");
                        ui.selectable_value(&mut self.new_widget_kind, 2, "Gráfica Circular (Arco)");
                        ui.selectable_value(&mut self.new_widget_kind, 3, "Barra de Progreso");
                        ui.selectable_value(&mut self.new_widget_kind, 4, "Sprite Interno de app.bin");
                        ui.selectable_value(&mut self.new_widget_kind, 5, "Botón Táctil");
                    });
                if ui.button("+ Añadir Widget").clicked() {
                    let idx = self.simulator.custom_widgets.len();
                    let w = match self.new_widget_kind {
                        0 => CustomWidget {
                            id: format!("TITLE_{idx}"),
                            kind: CustomWidgetKind::TitleBanner,
                            label: "NUEVA PANTALLA".into(),
                            value_text: String::new(),
                            x: 0,
                            y: -90,
                            w: 160,
                            h: 24,
                            color_rgb: [56, 189, 248],
                        },
                        1 => CustomWidget {
                            id: format!("METRIC_{idx}"),
                            kind: CustomWidgetKind::DigitalMetric,
                            label: "KCAL".into(),
                            value_text: "342".into(),
                            x: 0,
                            y: 0,
                            w: 110,
                            h: 40,
                            color_rgb: [255, 255, 255],
                        },
                        2 => CustomWidget {
                            id: format!("ARC_{idx}"),
                            kind: CustomWidgetKind::ProgressArc,
                            label: "Progreso".into(),
                            value_text: "75%".into(),
                            x: 0,
                            y: 0,
                            w: 110,
                            h: 110,
                            color_rgb: [52, 211, 153],
                        },
                        3 => CustomWidget {
                            id: format!("BAR_{idx}"),
                            kind: CustomWidgetKind::ProgressBar,
                            label: "Nivel".into(),
                            value_text: "72%".into(),
                            x: 0,
                            y: 42,
                            w: 140,
                            h: 12,
                            color_rgb: [56, 189, 248],
                        },
                        4 => CustomWidget {
                            id: format!("SPRITE_{idx}"),
                            kind: CustomWidgetKind::EmbeddedSprite(19),
                            label: "Sprite".into(),
                            value_text: String::new(),
                            x: 0,
                            y: -10,
                            w: 72,
                            h: 100,
                            color_rgb: [255, 255, 255],
                        },
                        _ => CustomWidget {
                            id: format!("BTN_{idx}"),
                            kind: CustomWidgetKind::ActionButton,
                            label: "Acción".into(),
                            value_text: String::new(),
                            x: 0,
                            y: 84,
                            w: 112,
                            h: 28,
                            color_rgb: [234, 88, 12],
                        },
                    };
                    self.simulator.custom_widgets.push(w);
                    self.simulator.selected_widget = Some(idx);
                    self.c_code_buffer = generate_sdk_c_from_widgets(
                        &self.new_screen_name,
                        &self.simulator.custom_widgets,
                    );
                    let layout = format!(
                        "{}_LAYOUT",
                        self.new_screen_name.trim().to_ascii_uppercase()
                    );
                    self.simulator.designing = Some((layout, format!("lcd/STYLE_WATCH_NEW/ui_action_{}.c", self.new_screen_name.trim())));
                }
            });

            let mut delete_idx: Option<usize> = None;
            let mut changed_widgets = false;
            for (i, w) in self.simulator.custom_widgets.iter_mut().enumerate() {
                let is_sel = self.simulator.selected_widget == Some(i);
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(is_sel, format!("#{} {}", i + 1, w.id))
                        .clicked()
                    {
                        self.simulator.selected_widget = Some(i);
                    }
                    ui.label(&w.label);
                    if ui.small_button("Eliminar").clicked() {
                        delete_idx = Some(i);
                    }
                });
                if is_sel {
                    ui.indent(("w_prop", i), |ui| {
                        egui::Grid::new(("w_grid", i))
                            .num_columns(2)
                            .spacing([6.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("ID C:");
                                if ui.text_edit_singleline(&mut w.id).changed() {
                                    changed_widgets = true;
                                }
                                ui.end_row();
                                ui.label("Etiqueta:");
                                if ui.text_edit_singleline(&mut w.label).changed() {
                                    changed_widgets = true;
                                }
                                ui.end_row();
                                if matches!(w.kind, CustomWidgetKind::DigitalMetric) {
                                    ui.label("Valor:");
                                    if ui.text_edit_singleline(&mut w.value_text).changed() {
                                        changed_widgets = true;
                                    }
                                    ui.end_row();
                                }
                                if let CustomWidgetKind::EmbeddedSprite(ref mut sp_idx) = w.kind {
                                    ui.label("Sprite app.bin:");
                                    if ui.add(egui::Slider::new(sp_idx, 0..=19)).changed() {
                                        changed_widgets = true;
                                    }
                                    ui.end_row();
                                }
                                ui.label("Posición X / Y:");
                                ui.horizontal(|ui| {
                                    if ui.add(egui::Slider::new(&mut w.x, -135..=135)).changed() {
                                        changed_widgets = true;
                                    }
                                    if ui.add(egui::Slider::new(&mut w.y, -135..=135)).changed() {
                                        changed_widgets = true;
                                    }
                                });
                                ui.end_row();
                                ui.label("Tamaño W / H:");
                                ui.horizontal(|ui| {
                                    if ui.add(egui::Slider::new(&mut w.w, 16..=220)).changed() {
                                        changed_widgets = true;
                                    }
                                    if ui.add(egui::Slider::new(&mut w.h, 10..=220)).changed() {
                                        changed_widgets = true;
                                    }
                                });
                                ui.end_row();
                                ui.label("Color:");
                                if ui.color_edit_button_srgb(&mut w.color_rgb).changed() {
                                    changed_widgets = true;
                                }
                                ui.end_row();
                            });
                    });
                }
            }
            if let Some(d) = delete_idx {
                self.simulator.custom_widgets.remove(d);
                self.simulator.selected_widget = None;
                changed_widgets = true;
            }
            if changed_widgets {
                self.c_code_buffer = generate_sdk_c_from_widgets(
                    &self.new_screen_name,
                    &self.simulator.custom_widgets,
                );
            }

            ui.separator();
            ui.label(
                egui::RichText::new("2. Editor de Código Fuente C del SDK (apps/watch/ui/)")
                    .strong(),
            );
            if !self.simulator.sdk_screens.is_empty() {
                egui::ComboBox::from_id_source("sdk_file_picker")
                    .selected_text(if self.active_c_rel_path.is_empty() {
                        "Cargar pantalla existente del SDK…"
                    } else {
                        &self.active_c_rel_path
                    })
                    .show_ui(ui, |ui| {
                        for (handler, rel) in self.simulator.sdk_screens.clone() {
                            if ui
                                .selectable_label(
                                    self.active_c_rel_path == rel,
                                    format!("{handler} ({rel})"),
                                )
                                .clicked()
                            {
                                self.load_sdk_c_file(&rel);
                            }
                        }
                    });
            }
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut self.c_code_buffer)
                    .code_editor()
                    .desired_rows(16)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Guardar .c en SDK").clicked() {
                    self.save_sdk_c_file();
                }
                if ui.button("Ir a Compilar SDK → app.bin").clicked() {
                    self.save_sdk_c_file();
                    self.right_tab = RightTab::SdkBuild;
                }
            });
        });
    }

    fn ui_right_inspector(&mut self, ui: &mut egui::Ui) {
        self.ensure_preview();
        let Some(node) = self.selected.clone() else {
            ui.label("Selecciona un elemento en 'Árbol .ufw' (panel izquierdo) para inspeccionarlo.");
            return;
        };
        ui.heading(format!("{} / {}", node.area, node.name));
        let len = self.node_len(&node).unwrap_or(0);
        if len == u32::MAX {
            ui.label("Cabecera de directorio (puntero a app area; sin payload directo).");
        } else {
            ui.label(format!("{} ({} bytes)", human(len), len));
        }

        ui.separator();
        let bytes_opt = self.preview.as_ref().and_then(|(_, b)| b.clone());
        let has_bytes = bytes_opt.is_some();

        egui::Grid::new("io")
            .num_columns(3)
            .spacing([6.0, 6.0])
            .show(ui, |ui| {
                ui.label("Exportar:");
                ui.add_enabled_ui(has_bytes, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.export_path)
                            .desired_width(185.0)
                            .hint_text("ruta salida"),
                    );
                });
                ui.add_enabled_ui(has_bytes, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("…").clicked() {
                            if let Some(p) = pick_save(&node.name) {
                                self.export_path = p;
                            }
                        }
                        if ui.button("Exportar").clicked() {
                            self.do_export(&node);
                        }
                    });
                });
                ui.end_row();

                ui.label("Importar:");
                ui.add_enabled_ui(self.importable(&node), |ui| {
                    let hint = if node.area == "app" && node.name == "app.bin" {
                        "≤ slot (auto-pad 0xFF)"
                    } else {
                        "mismo tamaño"
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut self.import_path)
                            .desired_width(185.0)
                            .hint_text(hint),
                    );
                });
                ui.add_enabled_ui(self.importable(&node), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("…").clicked() {
                            if let Some(p) = pick_open(false) {
                                self.import_path = p;
                            }
                        }
                        if ui.button("Importar").clicked() {
                            self.do_import(&node);
                        }
                    });
                });
                ui.end_row();
            });

        ui.separator();
        match bytes_opt {
            Some(bytes) => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.monospace(hexdump(&bytes, 0x400));
                    ui.separator();
                    ui.label(egui::RichText::new("strings").strong());
                    ui.monospace(strings(&bytes, 6, 120));
                });
            }
            None => {
                ui.colored_label(
                    Color32::from_rgb(148, 163, 184),
                    "Este nodo es una entrada de directorio o partición reservada (VM / PRCT / DEBUG / BTIF / EXIF) que no contiene bytes en el paquete OTA.",
                );
            }
        }
    }
}

fn hexdump(data: &[u8], max: usize) -> String {
    let n = data.len().min(max);
    let mut s = String::new();
    for off in (0..n).step_by(16) {
        s.push_str(&format!("{off:08x}  "));
        for i in 0..16 {
            if off + i < n {
                s.push_str(&format!("{:02x} ", data[off + i]));
            } else {
                s.push_str("   ");
            }
        }
        s.push(' ');
        for i in 0..16 {
            if off + i < n {
                let c = data[off + i];
                s.push(if (32..127).contains(&c) {
                    c as char
                } else {
                    '.'
                });
            }
        }
        s.push('\n');
    }
    if data.len() > n {
        s.push_str(&format!("… (+{} bytes)\n", data.len() - n));
    }
    s
}

fn strings(data: &[u8], min: usize, max_lines: usize) -> String {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for &b in data {
        if (32..127).contains(&b) {
            cur.push(b);
        } else {
            if cur.len() >= min {
                out.push(String::from_utf8_lossy(&cur).into_owned());
                if out.len() >= max_lines {
                    break;
                }
            }
            cur.clear();
        }
    }
    if cur.len() >= min && out.len() < max_lines {
        out.push(String::from_utf8_lossy(&cur).into_owned());
    }
    out.join("\n")
}
