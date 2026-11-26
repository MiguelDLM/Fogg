//! State shared by the panels: the firmware's extracted tables, and the visual designer for new
//! SDK screens. (The watch itself is `emu_view`.)

use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::Path;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use jlufw::fw_ui::{extract_firmware_ui, FirmwareUiData};
use jlufw::{scan_app_features, AppFeatureSummary};

/// Visual widget placed on a custom/SDK screen in the Visual Screen Composer.
#[derive(Clone, PartialEq, Debug)]
pub enum CustomWidgetKind {
    TitleBanner,
    DigitalMetric,
    ProgressArc,
    ProgressBar,
    EmbeddedSprite(usize), // index into fw_ui.embedded_images (0..20)
    ActionButton,
}

#[derive(Clone, Debug)]
pub struct CustomWidget {
    pub id: String,
    pub kind: CustomWidgetKind,
    pub label: String,
    pub value_text: String,
    pub x: i32, // relative to center (-140..140)
    pub y: i32, // relative to center (-140..140)
    pub w: i32,
    pub h: i32,
    pub color_rgb: [u8; 3],
}

pub struct SimulatorState {
    pub lang_idx: usize,
    pub summary: Option<AppFeatureSummary>,
    pub fw_ui: FirmwareUiData,
    /// Bumped whenever the firmware bytes change.
    pub fw_gen: u64,
    pub sdk_screens: Vec<(String, String)>,
    /// SDK screen being designed, if the stage should show it instead of the watch.
    pub designing: Option<(String, String)>,
    pub custom_widgets: Vec<CustomWidget>,
    pub selected_widget: Option<usize>,
    pub embedded_textures: Vec<Option<egui::TextureHandle>>,
    last_hash: u64,
    last_sdk_dir: String,
}

impl Default for SimulatorState {
    fn default() -> Self {
        Self {
            lang_idx: 2, // ES
            summary: None,
            fw_ui: FirmwareUiData::default(),
            fw_gen: 0,
            sdk_screens: Vec::new(),
            designing: None,
            custom_widgets: vec![
                CustomWidget {
                    id: "HEADER_TXT".into(),
                    kind: CustomWidgetKind::TitleBanner,
                    label: "MONITOR PERSONAL".into(),
                    value_text: String::new(),
                    x: 0,
                    y: -92,
                    w: 180,
                    h: 24,
                    color_rgb: [56, 189, 248],
                },
                CustomWidget {
                    id: "GAUGE_ARC".into(),
                    kind: CustomWidgetKind::ProgressArc,
                    label: "Meta".into(),
                    value_text: "75%".into(),
                    x: 0,
                    y: -12,
                    w: 112,
                    h: 112,
                    color_rgb: [52, 211, 153],
                },
                CustomWidget {
                    id: "MAIN_VAL".into(),
                    kind: CustomWidgetKind::DigitalMetric,
                    label: "BPM".into(),
                    value_text: "72".into(),
                    x: 0,
                    y: -12,
                    w: 120,
                    h: 40,
                    color_rgb: [255, 255, 255],
                },
                CustomWidget {
                    id: "ACTION_BTN".into(),
                    kind: CustomWidgetKind::ActionButton,
                    label: "Actualizar".into(),
                    value_text: String::new(),
                    x: 0,
                    y: 84,
                    w: 116,
                    h: 30,
                    color_rgb: [234, 88, 12],
                },
            ],
            selected_widget: Some(0),
            embedded_textures: Vec::new(),
            last_hash: 0,
            last_sdk_dir: String::new(),
        }
    }
}

/// FNV-1a of the whole image: any edit counts.
fn signature(bytes: &[u8]) -> u64 {
    bytes.chunks(8).fold(0xcbf2_9ce4_8422_2325, |h, c| {
        let mut w = [0; 8];
        w[..c.len()].copy_from_slice(c);
        (h ^ u64::from_le_bytes(w)).wrapping_mul(0x0100_0000_01b3).rotate_left(17)
    })
}

impl SimulatorState {
    pub fn sync_firmware(&mut self, app_bytes: Option<&[u8]>, sdk_dir: &str) {
        if let Some(bytes) = app_bytes {
            let sig = signature(bytes);
            if sig != self.last_hash {
                self.summary = Some(scan_app_features(bytes));
                self.fw_ui = extract_firmware_ui(bytes);
                self.embedded_textures.clear();
                self.last_hash = sig;
                self.fw_gen += 1;
            }
        }
        if sdk_dir != self.last_sdk_dir {
            self.last_sdk_dir = sdk_dir.to_string();
            self.sdk_screens = scan_sdk_ui_handlers(Path::new(sdk_dir));
        }
    }

    pub fn ensure_embedded_textures(&mut self, ctx: &egui::Context) {
        if self.embedded_textures.len() == self.fw_ui.embedded_images.len() {
            return;
        }
        self.embedded_textures = self
            .fw_ui
            .embedded_images
            .iter()
            .map(|em| {
                let ci = egui::ColorImage::from_rgba_unmultiplied(
                    [em.image.w as usize, em.image.h as usize],
                    &em.image.rgba,
                );
                Some(ctx.load_texture(
                    format!("fw_emb_{}", em.index),
                    ci,
                    egui::TextureOptions::LINEAR,
                ))
            })
            .collect();
    }

    /// Designer canvas for a new SDK screen (the user's own design, not firmware content).
    pub fn design_stage(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(format!("Diseño propio: {name}")).small().weak());
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(380.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 172.0, Color32::BLACK);
            ui.painter().circle_stroke(rect.center(), 174.0, Stroke::new(3.0, Color32::from_rgb(70, 78, 92)));
            self.paint_sdk_screen(ui, rect.center(), name);
        });
    }

    /// Paint the interactive Visual Screen Composer preview for SDK screens (`apps/watch/ui/`),
    /// allowing users to see and drag/click their custom widgets live on the watch!
    fn paint_sdk_screen(&mut self, ui: &mut egui::Ui, center: Pos2, handler: &str) {
        let len = self.custom_widgets.len();
        for idx in 0..len {
            let w = self.custom_widgets[idx].clone();
            let pos = Pos2::new(center.x + w.x as f32, center.y + w.y as f32);
            let col = Color32::from_rgb(w.color_rgb[0], w.color_rgb[1], w.color_rgb[2]);
            let is_sel = self.selected_widget == Some(idx);

            let hit = Rect::from_center_size(pos, Vec2::new(w.w.max(24) as f32, w.h.max(20) as f32));
            let resp = ui.interact(hit, ui.id().with(("sdk_w", idx)), Sense::click_and_drag());
            if resp.clicked() {
                self.selected_widget = Some(idx);
            }
            if resp.dragged() {
                self.selected_widget = Some(idx);
                let d = resp.drag_delta();
                self.custom_widgets[idx].x = (self.custom_widgets[idx].x + d.x.round() as i32).clamp(-135, 135);
                self.custom_widgets[idx].y = (self.custom_widgets[idx].y + d.y.round() as i32).clamp(-135, 135);
            }

            let p = ui.painter();
            match w.kind {
                CustomWidgetKind::TitleBanner => {
                    p.text(
                        pos,
                        Align2::CENTER_CENTER,
                        if w.label.is_empty() { handler } else { &w.label },
                        FontId::proportional(12.5),
                        col,
                    );
                }
                CustomWidgetKind::DigitalMetric => {
                    p.text(
                        pos - Vec2::new(0.0, 4.0),
                        Align2::CENTER_CENTER,
                        &w.value_text,
                        FontId::proportional(30.0),
                        col,
                    );
                    p.text(
                        pos + Vec2::new(0.0, 17.0),
                        Align2::CENTER_CENTER,
                        &w.label,
                        FontId::proportional(10.0),
                        Color32::from_rgb(148, 163, 184),
                    );
                }
                CustomWidgetKind::ProgressArc => {
                    let r = (w.w.min(w.h) as f32 * 0.5).max(20.0);
                    draw_arc(p, pos, r, -FRAC_PI_2, -FRAC_PI_2 + TAU, 0.75, col);
                }
                CustomWidgetKind::ProgressBar => {
                    let br = Rect::from_center_size(pos, Vec2::new(w.w as f32, w.h.max(10) as f32));
                    p.rect_filled(br, Rounding::same(5.0), Color32::from_rgb(26, 32, 44));
                    let fill = Rect::from_min_size(br.min, Vec2::new(br.width() * 0.72, br.height()));
                    p.rect_filled(fill, Rounding::same(5.0), col);
                }
                CustomWidgetKind::EmbeddedSprite(sp_idx) => {
                    if let Some(Some(tex)) = self.embedded_textures.get(sp_idx) {
                        let sr = Rect::from_center_size(pos, Vec2::new(w.w as f32, w.h as f32));
                        p.image(
                            tex.id(),
                            sr,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        p.rect_filled(hit, Rounding::same(6.0), col);
                    }
                }
                CustomWidgetKind::ActionButton => {
                    let br = Rect::from_center_size(pos, Vec2::new(w.w as f32, w.h as f32));
                    p.rect_filled(br, Rounding::same(14.0), col);
                    p.text(
                        pos,
                        Align2::CENTER_CENTER,
                        &w.label,
                        FontId::proportional(11.5),
                        Color32::WHITE,
                    );
                }
            }
            if is_sel {
                p.rect_stroke(
                    hit.expand(3.0),
                    Rounding::same(4.0),
                    Stroke::new(1.0, Color32::from_rgb(56, 189, 248)),
                );
            }
        }
    }
}

fn draw_arc(
    p: &egui::Painter,
    center: Pos2,
    radius: f32,
    start: f32,
    end: f32,
    frac: f32,
    col: Color32,
) {
    let steps = 28;
    let bg_pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = start + (end - start) * (i as f32 / steps as f32);
            center + Vec2::new(t.cos() * radius, t.sin() * radius)
        })
        .collect();
    p.add(egui::Shape::line(
        bg_pts,
        Stroke::new(4.0, Color32::from_rgb(26, 32, 44)),
    ));

    let active_end = start + (end - start) * frac.clamp(0.04, 1.0);
    let fg_pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = start + (active_end - start) * (i as f32 / steps as f32);
            center + Vec2::new(t.cos() * radius, t.sin() * radius)
        })
        .collect();
    p.add(egui::Shape::line(fg_pts, Stroke::new(4.0, col)));
}

/// Scan `apps/watch/ui` inside an SDK directory for `REGISTER_UI_EVENT_HANDLER(...)` entries.
pub fn scan_sdk_ui_handlers(sdk: &Path) -> Vec<(String, String)> {
    let ui_root = sdk.join("apps/watch/ui");
    if !ui_root.exists() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![ui_root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|e| e.to_str()) == Some("c") {
                if let Ok(txt) = std::fs::read_to_string(&p) {
                    for line in txt.lines() {
                        if let Some(rest) = line.trim().strip_prefix("REGISTER_UI_EVENT_HANDLER(") {
                            if let Some(name) = rest.split(')').next() {
                                let rel = p
                                    .strip_prefix(&ui_root)
                                    .unwrap_or(&p)
                                    .to_string_lossy()
                                    .into_owned();
                                out.push((name.trim().to_string(), rel));
                            }
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

/// Generate clean, compilable JieLi `br28` SDK C code (`ui_action_<name>.c`) from the Visual Screen Composer widgets.
pub fn generate_sdk_c_from_widgets(screen_name: &str, widgets: &[CustomWidget]) -> String {
    let clean: String = screen_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let clean = if clean.is_empty() {
        "custom_app".to_string()
    } else {
        clean
    };
    let layout = format!("{}_LAYOUT", clean.to_ascii_uppercase());

    let mut s = String::new();
    s.push_str(&format!(
        "/* ==========================================================================\n\
         * Pantalla SDK br28 generada por Fogg Watch Studio: ui_action_{clean}.c\n\
         * Layout principal: {layout} ({} widgets configurados)\n\
         * ========================================================================== */\n\
         #include \"app_config.h\"\n\
         #include \"ui/ui_api.h\"\n\
         #include \"ui/ui.h\"\n\
         #include \"ui/ui_style.h\"\n\n\
         #define STYLE_NAME  JL\n\n\
         /* Coordenadas relativas al centro de la pantalla 466x466 (centro = 233, 233) */\n",
        widgets.len()
    ));

    for (i, w) in widgets.iter().enumerate() {
        let abs_x = (233 + w.x - w.w / 2).max(0);
        let abs_y = (233 + w.y - w.h / 2).max(0);
        s.push_str(&format!(
            "#define WIDGET_{i}_{}_X   {abs_x}\n\
             #define WIDGET_{i}_{}_Y   {abs_y}\n\
             #define WIDGET_{i}_{}_W   {}\n\
             #define WIDGET_{i}_{}_H   {}\n",
            w.id.to_ascii_uppercase(),
            w.id.to_ascii_uppercase(),
            w.id.to_ascii_uppercase(),
            w.w,
            w.id.to_ascii_uppercase(),
            w.h,
        ));
    }

    s.push_str(&format!(
        "\nstatic int {clean}_timer_id = 0;\n\n\
         static void {clean}_refresh_cb(void *priv)\n\
         {{\n\
             if (!{clean}_timer_id) {{\n\
                 return;\n\
             }}\n"
    ));
    for w in widgets {
        match w.kind {
            CustomWidgetKind::DigitalMetric => {
                s.push_str(&format!(
                    "    /* Actualizar lectura numérica: {} ({}) */\n\
                     ui_text_set_textu_by_id({}, \"{}\", strlen(\"{}\"), FONT_DEFAULT);\n",
                    w.label, w.id, w.id, w.value_text, w.value_text
                ));
            }
            CustomWidgetKind::ProgressArc | CustomWidgetKind::ProgressBar => {
                s.push_str(&format!(
                    "    /* Actualizar progreso: {} */\n\
                     ui_progress_set_persent_by_id({}, 75);\n",
                    w.id, w.id
                ));
            }
            _ => {}
        }
    }
    s.push_str("}\n\n");

    s.push_str(&format!(
        "static int {clean}_onchange(void *ctr, enum element_change_event e, void *arg)\n\
         {{\n\
             struct element *elm = (struct element *)ctr;\n\
             switch (e) {{\n\
             case ON_CHANGE_INIT:\n\
                 if (!{clean}_timer_id) {{\n\
                     {clean}_timer_id = sys_timer_add(NULL, {clean}_refresh_cb, 1000);\n\
                 }}\n\
                 break;\n\
             case ON_CHANGE_FIRST_SHOW:\n\
                 {clean}_refresh_cb(NULL);\n\
                 break;\n\
             case ON_CHANGE_RELEASE:\n\
                 if ({clean}_timer_id) {{\n\
                     sys_timer_del({clean}_timer_id);\n\
                     {clean}_timer_id = 0;\n\
                 }}\n\
                 break;\n\
             default:\n\
                 return false;\n\
             }}\n\
             return false;\n\
         }}\n\n\
         static int {clean}_ontouch(void *ctr, struct element_touch_event *e)\n\
         {{\n\
             switch (e->event) {{\n\
             case ELM_EVENT_TOUCH_DOWN:\n\
                 return true;\n\
             case ELM_EVENT_TOUCH_UP:\n\
                 {clean}_refresh_cb(NULL);\n\
                 return true;\n\
             case ELM_EVENT_TOUCH_R_MOVE:\n\
                 UI_HIDE_CURR_WINDOW();\n\
                 UI_SHOW_WINDOW(ID_WINDOW_VMENU);\n\
                 return true;\n\
             }}\n\
             return false;\n\
         }}\n\n\
         static int {clean}_onkey(void *ctr, struct element_key_event *e)\n\
         {{\n\
             if (e->event == KEY_EVENT_CLICK) {{\n\
                 switch (e->value) {{\n\
                 case KEY_UI_HOME:\n\
                     UI_HIDE_CURR_WINDOW();\n\
                     UI_SHOW_WINDOW(ID_WINDOW_BT);\n\
                     return true;\n\
                 case KEY_UI_SHORTCUT:\n\
                     {clean}_refresh_cb(NULL);\n\
                     return true;\n\
                 }}\n\
             }}\n\
             return false;\n\
         }}\n\n\
         REGISTER_UI_EVENT_HANDLER({layout})\n\
             .onchange = {clean}_onchange,\n\
             .onkey    = {clean}_onkey,\n\
             .ontouch  = {clean}_ontouch,\n\
         }};\n"
    ));
    s
}
