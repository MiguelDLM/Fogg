//! Clean-room extractor & in-place editor for the real UI structures embedded inside
//! a decrypted `app.bin` (Kronos Thunder / JL701N / AC701N `br28`, `ENTRY_VA = 0x06000120`):
//!
//! 1. **18-language UTF-16LE localized UI string tables** (`0x0bd8a4..0x0fd370` → UTF-16LE pool
//!    `0x0bcb80..0x0ec000`), including English (idx 0), Russian (1), Spanish (2), Japanese (3),
//!    German (4), French (5), Italian (6), Portuguese (7), etc.
//! 2. **Real Watch Menus & Lists**:
//!    - Main App Menu (26 apps at `0x0fbc20..0x0fbc88`, including Stock Market / Bolsa de Valores,
//!      Cycle tracking / Salud femenina, AI Voice / Voz, Compass, Altimeter, Barometer, Tool,
//!      Blood Pressure, SpO2, Heart Rate, Sleep, Sports, Game health record, Record, Call menu,
//!      Alarm, Weather, Stopwatch, Timer, Music, Camera, Breathing, Stress, Find My Phone, Contact,
//!      Activity).
//!    - Tool Submenu (4 apps at `0x0ace88..0x0ace98`: Flashlight / Linterna, Calculator / Calculadora
//!      with keypad string `"789/456*123-.0=+"` at `0x0ef764`, Calendar / Calendario, World Clock / Reloj mundial).
//!    - Settings Menu (10 entries at `0x0ace60..0x0ace88`; actions in the jump table at `0x06201c`:
//!      Adjust brightness, Password, Do Not Disturb, Language switch, Menu style, System menu,
//!      Standby Dial, Raise to wake, App QR code, About).
//!    - Horizontal Swipe Component Cards (9 cards at `0x0f4100..0x0f414c`: count `u32 = 9`,
//!      9 RAM window pointers, 9 localized title table VAs).
//!    - 5 Menu Styles (`0x0ebb58..0x0ebb6c` titles:
//!      List / lista, Cellular / Panal, Rolling / Voluta, Kaleidoscope / Kaléidoscope, Roller / Flujo de cascadas).
//!    - 24 Notification Apps (`0x0fbbc0..0x0fbc20`: Telephone, Message, E-mail, WhatsApp, Telegram, TikTok, etc.).
//!    - 108 Workouts + Game (`0x0fd1b8..0x0fd370`: 107 sports + `Game / Juego`).
//! 3. **133 `CdGuiWindow` structs** in `.data` (`0x1781ec..0x179cf0`, stride `0x34` = 52 B,
//!    `RAM_VA = file_off - 0x0264dc`).
//! 4. **Image descriptors**, 16 bytes each: `{ loc, off, w, h, kind, size }`. `loc = 0xFFFFFFFE`
//!    means `off` is a code address (images embedded in `app.bin`: 19 RGB565-RLE glyphs, one
//!    RGB565 illustration, one 8×8 RGBA5658 mask); `loc = 0xFFFFFFFF` means `off` is an absolute
//!    offset in the external-flash UI pack (see [`crate::uipack`]).

use std::io;

use crate::dial::Image;
use crate::uipack::{self, Kind, Want};

pub const APP_CODE_BASE: u32 = 0x0600_0120;
pub const DATA_FILE_TO_RAM_DELTA: u32 = 0x0002_64DC; // file_off = ram_va + 0x0264dc in .data
pub const LANG_COUNT: usize = 18;

pub const LANG_NAMES: [&str; LANG_COUNT] = [
    "EN (English)",
    "RU (Русский)",
    "ES (Español)",
    "JP (日本語)",
    "DE (Deutsch)",
    "FR (Français)",
    "IT (Italiano)",
    "PT (Português)",
    "PL (Polski)",
    "TR (Türkçe)",
    "NL (Nederlands)",
    "EL (Ελληνικά)",
    "CS (Čeština)",
    "AR (العربية)",
    "TH (ไทย)",
    "VI (Tiếng Việt)",
    "ID (Indonesia)",
    "ZH (中文)",
];

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Convert a code/rodata virtual address (`0x06000120..`) into a file offset inside `app.bin`.
#[inline]
pub fn va_to_off(va: u32, len: usize) -> Option<usize> {
    let off = va.checked_sub(APP_CODE_BASE)? as usize;
    if off < len {
        Some(off)
    } else {
        None
    }
}

/// One UTF-16LE string slot inside `app.bin`.
#[derive(Clone, Debug)]
pub struct Utf16Slot {
    pub file_off: usize,
    pub max_units: usize, // original UTF-16 code units (excluding trailing NUL)
    pub text: String,
}

/// One 18-language localized string table in `app.bin`.
#[derive(Clone, Debug)]
pub struct LocalizedStringTable {
    pub table_off: usize,
    pub table_va: u32,
    pub langs: Vec<Utf16Slot>, // 18 entries
}

impl LocalizedStringTable {
    pub fn en(&self) -> &str {
        self.langs.first().map(|s| s.text.as_str()).unwrap_or("")
    }
    pub fn es(&self) -> &str {
        self.langs
            .get(2)
            .filter(|s| !s.text.is_empty())
            .or_else(|| self.langs.first())
            .map(|s| s.text.as_str())
            .unwrap_or("")
    }
}

/// Category of a real menu/table extracted from `app.bin`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuTableKind {
    MainMenu,      // 0x0fbc20 (26 items)
    ToolsMenu,     // 0x0ace88 (4 items)
    SettingsMenu,  // 0x0ace60 titles + 0x0f4d98 window ptrs (10 items)
    SwipeCards,    // 0x0f4104 window ptrs + 0x0f4128 titles (9 items)
    MenuStyles,    // 0x0ebb58 titles + 0x0f0500 window ptrs (5 items)
    Notifications, // 0x0fbbc0 (24 items)
    Workouts,      // 0x0fd1b8 (108 items)
}

impl MenuTableKind {
    pub fn label(self) -> &'static str {
        match self {
            MenuTableKind::MainMenu => "Menú Principal (26 apps)",
            MenuTableKind::ToolsMenu => "Submenú Herramientas (4 apps)",
            MenuTableKind::SettingsMenu => "Menú Ajustes (10 pantallas)",
            MenuTableKind::SwipeCards => "Tarjetas Rápidas Swipe (9 tarjetas)",
            MenuTableKind::MenuStyles => "Estilos de Menú (5 vistas)",
            MenuTableKind::Notifications => "Apps de Notificación (24 apps)",
            MenuTableKind::Workouts => "Deportes y Juegos (108 modos)",
        }
    }
}

/// One entry in a real firmware menu or card table.
#[derive(Clone, Debug)]
pub struct FirmwareMenuEntry {
    pub index: usize,
    pub ptr_file_off: usize,          // file offset of the u32 title-table VA pointer
    pub title_table_va: u32,          // VA of the 18-language string table
    pub title_table_off: usize,       // file offset of the 18-language string table
    pub window_ptr_off: Option<usize>, // optional file offset of the paired RAM window pointer
    pub window_ram_va: Option<u32>,   // optional RAM address of the CdGuiWindow struct
    /// Byte of the jump table that selects what this entry opens (Settings).
    pub action_off: Option<usize>,
    /// Descriptor of the entry's icon in the external UI pack.
    pub icon_desc_off: Option<usize>,
    pub title_en: String,
    pub title_es: String,
    pub langs: Vec<Utf16Slot>,
}

const WINDOW_START: usize = 0x17_81EC;
const WINDOW_STRIDE: usize = 0x34;
const WINDOW_COUNT: usize = 133;

/// One `CdGuiWindow` screen descriptor extracted from `.data`.
#[derive(Clone, Debug)]
pub struct CdGuiWindowInfo {
    pub index: usize,
    pub file_off: usize,
    pub ram_va: u32,
    /// Widget array (32 B each; draw callback at +0x14, touch at +0x18). In BSS for lists built
    /// at run time.
    pub widgets_va: u32,
    pub widget_count: u8,
    pub handlers: Vec<u32>,
    pub linked_label: Option<String>,
}

/// An image embedded directly in `app.bin` (descriptor `loc == 0xFFFFFFFE`).
#[derive(Clone)]
pub struct EmbeddedAppImage {
    pub index: usize,
    pub desc_off: usize,
    pub data_off: usize,
    /// Bytes that may be overwritten without touching the next image.
    pub data_size: usize,
    pub w: u16,
    pub h: u16,
    pub kind: Kind,
    pub label: String,
    pub image: Image,
}

/// A 16-byte external-flash (UI pack) image descriptor in `app.bin`:
/// `{ loc:u32 = 0xFFFFFFFF, off:u32, w:u16, h:u16, kind:u8, size:u24 }`.
#[derive(Clone, Copy, Debug)]
pub struct ExternalImageDescriptor {
    pub index: usize,
    pub desc_off: usize,
    pub ext_offset: u32,
    /// Compressed size; 0 in the firmware for raw images, filled in here.
    pub size: u32,
    pub w: u16,
    pub h: u16,
    pub kind: Kind,
}

impl ExternalImageDescriptor {
    pub fn want(&self) -> Want {
        Want {
            off: self.ext_offset as usize,
            w: self.w,
            h: self.h,
            kind: self.kind,
            size: self.size as usize,
        }
    }
}

/// Complete real UI data extracted from `app.bin`.
#[derive(Clone, Default)]
pub struct FirmwareUiData {
    pub valid: bool,
    pub main_menu: Vec<FirmwareMenuEntry>,
    pub tools_menu: Vec<FirmwareMenuEntry>,
    pub settings_menu: Vec<FirmwareMenuEntry>,
    pub swipe_cards: Vec<FirmwareMenuEntry>,
    pub menu_styles: Vec<FirmwareMenuEntry>,
    pub notifications: Vec<FirmwareMenuEntry>,
    pub workouts: Vec<FirmwareMenuEntry>,
    pub all_strings: Vec<LocalizedStringTable>,
    pub windows: Vec<CdGuiWindowInfo>,
    pub embedded_images: Vec<EmbeddedAppImage>,
    pub external_descriptors: Vec<ExternalImageDescriptor>,
    pub calc_keypad_off: Option<usize>,
    pub calc_keypad: String,
}

/// Read a NUL-terminated UTF-16LE string at `file_off` inside `app_bytes`.
pub fn read_utf16le_slot(app_bytes: &[u8], file_off: usize) -> Option<Utf16Slot> {
    if file_off + 2 > app_bytes.len() {
        return None;
    }
    let mut units = Vec::new();
    let mut p = file_off;
    while p + 2 <= app_bytes.len() && units.len() < 128 {
        let u = u16le(app_bytes, p);
        if u == 0 {
            break;
        }
        if u == 0xFFFF {
            return None;
        }
        units.push(u);
        p += 2;
    }
    if units.is_empty() {
        return None;
    }
    let text = String::from_utf16(&units).ok()?;
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return None;
    }
    Some(Utf16Slot {
        file_off,
        max_units: units.len(),
        text,
    })
}

/// Parse an 18-language localized string table at `table_off` (`table_va = APP_CODE_BASE + table_off`).
pub fn read_string_table(app_bytes: &[u8], table_off: usize) -> Option<LocalizedStringTable> {
    if table_off + LANG_COUNT * 4 > app_bytes.len() {
        return None;
    }
    let mut langs = Vec::with_capacity(LANG_COUNT);
    for i in 0..LANG_COUNT {
        let str_va = u32le(app_bytes, table_off + i * 4);
        let str_off = va_to_off(str_va, app_bytes.len())?;
        // UTF-16LE string pool lives inside app.bin
        let slot = read_utf16le_slot(app_bytes, str_off)?;
        langs.push(slot);
    }
    Some(LocalizedStringTable {
        table_off,
        table_va: APP_CODE_BASE + table_off as u32,
        langs,
    })
}

fn parse_menu_range(
    app_bytes: &[u8],
    ptr_start: usize,
    count: usize,
    win_ptr_start: Option<usize>,
) -> Vec<FirmwareMenuEntry> {
    let mut out = Vec::new();
    if ptr_start + count * 4 > app_bytes.len() {
        return out;
    }
    for i in 0..count {
        let ptr_file_off = ptr_start + i * 4;
        let title_table_va = u32le(app_bytes, ptr_file_off);
        let Some(title_table_off) = va_to_off(title_table_va, app_bytes.len()) else {
            continue;
        };
        let Some(tbl) = read_string_table(app_bytes, title_table_off) else {
            continue;
        };
        let (window_ptr_off, window_ram_va) = match win_ptr_start {
            Some(ws) if ws + (i + 1) * 4 <= app_bytes.len() => {
                let woff = ws + i * 4;
                (Some(woff), Some(u32le(app_bytes, woff)))
            }
            _ => (None, None),
        };
        out.push(FirmwareMenuEntry {
            index: i,
            ptr_file_off,
            title_table_va,
            title_table_off,
            window_ptr_off,
            window_ram_va,
            action_off: None,
            icon_desc_off: None,
            title_en: tbl.en().to_string(),
            title_es: tbl.es().to_string(),
            langs: tbl.langs,
        });
    }
    out
}

fn descriptor_at(app: &[u8], p: usize) -> Option<(u32, u32, u16, u16, Kind, u32)> {
    let ts = u32le(app, p + 12);
    let (w, h) = (u16le(app, p + 8), u16le(app, p + 10));
    if w == 0 || h == 0 || w > 2000 || h > 2000 {
        return None;
    }
    let kind = Kind::from_code(ts as u8)?;
    Some((u32le(app, p), u32le(app, p + 4), w, h, kind, ts >> 8))
}

/// Every internal-flash image: its descriptor must point at data that decodes.
fn scan_embedded_images(app: &[u8]) -> Vec<EmbeddedAppImage> {
    const GLYPHS: [&str; 19] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ".", ":", "/", "-", "'", "\"", "%", "am", "pm",
    ];
    let mut out = Vec::new();
    for p in (0..app.len().saturating_sub(15)).step_by(4) {
        if u32le(app, p) != 0xFFFF_FFFE {
            continue;
        }
        let Some((_, va, w, h, kind, _)) = descriptor_at(app, p) else { continue };
        let Some(data_off) = va_to_off(va, app.len()) else { continue };
        let data_size = if kind.is_rle() {
            match uipack::sniff(app, data_off) {
                Some(e) if (e.w, e.h, e.kind) == (w, h, kind) => (e.size + 3) & !3,
                _ => continue,
            }
        } else {
            kind.stride(w) * h as usize
        };
        let Some(blob) = app.get(data_off..data_off + data_size) else { continue };
        let Some(image) = uipack::decode(blob, w, h, kind) else { continue };
        let index = out.len();
        let what = if (0x099BB8..0x099CE8).contains(&p) {
            format!("Glifo «{}»", GLYPHS[(p - 0x099BB8) / 16])
        } else {
            "Imagen interna".into()
        };
        let label = format!("{what} ({w}×{h}, {})", kind.label());
        out.push(EmbeddedAppImage { index, desc_off: p, data_off, data_size, w, h, kind, label, image });
    }
    out
}

/// Every descriptor that points into the external-flash UI pack.
pub fn scan_external_descriptors(app: &[u8]) -> Vec<ExternalImageDescriptor> {
    let mut out: Vec<ExternalImageDescriptor> = Vec::new();
    let mut p = 0;
    while p + 16 <= app.len() {
        let d = (u32le(app, p) == 0xFFFF_FFFF).then(|| descriptor_at(app, p)).flatten();
        if let Some((_, off, w, h, kind, size)) = d {
            let raw = (kind.stride(w) * h as usize) as u32;
            let plausible = if kind.is_rle() { size >= h as u32 * 5 } else { size == 0 || size == raw };
            if plausible && off % 4 == 0 && (0x50..0x0100_0000).contains(&off) {
                out.push(ExternalImageDescriptor {
                    index: out.len(),
                    desc_off: p,
                    ext_offset: off,
                    size: if kind.is_rle() { size } else { raw },
                    w,
                    h,
                    kind,
                });
                p += 16;
                continue;
            }
        }
        p += 4;
    }
    out
}

/// Point an external descriptor of `app.bin` at a (new) pack image.
pub fn set_external_descriptor(
    app: &mut [u8],
    desc_off: usize,
    e: &uipack::Entry,
) -> io::Result<()> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidInput, m.to_string());
    if desc_off + 16 > app.len() || u32le(app, desc_off) != 0xFFFF_FFFF {
        return Err(bad("no hay un descriptor externo en ese offset"));
    }
    if e.off >= 0x0100_0000 || e.size >= 0x0100_0000 {
        return Err(bad("offset o tamaño fuera de rango"));
    }
    let size = if e.kind.is_rle() { e.size as u32 } else { 0 };
    app[desc_off + 4..desc_off + 8].copy_from_slice(&(e.off as u32).to_le_bytes());
    app[desc_off + 8..desc_off + 10].copy_from_slice(&e.w.to_le_bytes());
    app[desc_off + 10..desc_off + 12].copy_from_slice(&e.h.to_le_bytes());
    app[desc_off + 12..desc_off + 16]
        .copy_from_slice(&(size << 8 | e.kind.code() as u32).to_le_bytes());
    Ok(())
}

/// Main-menu app icons: index into the 43 × 80×80 icon array at `0x0ae100`.
const MAIN_MENU_ICONS: &[(&str, usize)] = &[
    ("Sports", 0), ("Record", 1), ("Call menu", 2), ("Contact", 3), ("Heart Rate", 4),
    ("Stress", 5), ("Sleep", 6), ("Blood Pressure", 7), ("SpO2", 8), ("Breathing Exercise", 9),
    ("Music", 12), ("Weather", 13), ("Camera", 14), ("Stopwatch", 16), ("Timer", 17),
    ("AI Voice", 19), ("Stock Market", 20), ("Alarm", 21), ("Activity", 25),
    ("Cycle tracking", 35), ("Tool", 36), ("Game health record", 37), ("Compass", 40),
    ("Altimeter", 41), ("Barometer", 42),
];

const SETTINGS_JUMP_TABLE: usize = 0x0606_213C - APP_CODE_BASE as usize;
/// Jump-table byte → window opened (decoded from the switch at VA `0x0606213a`).
const SETTINGS_WINDOWS: [(u8, u32); 10] = [
    (0x05, 0x1532CC), (0x08, 0x153368), (0x0B, 0x153300), (0x0E, 0x153334), (0x11, 0x153508),
    (0x14, 0x15346C), (0x17, 0x1534D4), (0x1D, 0x153438), (0x1F, 0x151FB4), (0x1A, 0x153264),
];

/// Extract all real UI menus, 18-language UTF-16LE strings, `CdGuiWindow` screen structs,
/// and embedded/external image descriptors from `app.bin`.
pub fn extract_firmware_ui(app_bytes: &[u8]) -> FirmwareUiData {
    let mut ui = FirmwareUiData::default();
    if app_bytes.len() < 0x100000 {
        return ui;
    }

    // 1. Parse the real menus & tables. Icons are parallel arrays of external descriptors.
    let with_icons = |mut v: Vec<FirmwareMenuEntry>, base: usize| {
        for e in &mut v {
            e.icon_desc_off = Some(base + e.index * 16);
        }
        v
    };
    ui.main_menu = parse_menu_range(app_bytes, 0x0FBC20, 26, None);
    for e in &mut ui.main_menu {
        let icon = MAIN_MENU_ICONS.iter().find(|(t, _)| *t == e.title_en);
        e.icon_desc_off = icon.map(|&(_, i)| 0x0AE100 + i * 16);
    }
    ui.tools_menu = with_icons(parse_menu_range(app_bytes, 0x0ACE88, 4, None), 0x0B0250);
    ui.settings_menu = with_icons(parse_menu_range(app_bytes, 0x0ACE60, 10, None), 0x0AF910);
    // What each Settings row opens: `tbb` jump table inside the list callback (VA 0x0606212e).
    for e in &mut ui.settings_menu {
        e.action_off = Some(SETTINGS_JUMP_TABLE + e.index);
        let va = app_bytes.get(SETTINGS_JUMP_TABLE + e.index).and_then(|b| {
            SETTINGS_WINDOWS.iter().find(|(c, _)| c == b).map(|&(_, w)| w)
        });
        e.window_ram_va = va;
    }
    ui.swipe_cards = with_icons(parse_menu_range(app_bytes, 0x0F4128, 9, Some(0x0F4104)), 0x0AFB00);
    ui.menu_styles = with_icons(parse_menu_range(app_bytes, 0x0EBB58, 5, None), 0x0AFAB0);
    ui.notifications = with_icons(parse_menu_range(app_bytes, 0x0FBBC0, 24, None), 0x0AE3B0);
    ui.workouts = with_icons(parse_menu_range(app_bytes, 0x0FD1B8, 108, None), 0x0B1BA0);

    // Calculator keypad layout string at 0x0ef764 ("789/456*123-.0=+")
    if 0x0EF764 + 16 <= app_bytes.len() {
        let slice = &app_bytes[0x0EF764..0x0EF764 + 16];
        if slice.iter().all(|&c| (32..127).contains(&c)) {
            ui.calc_keypad_off = Some(0x0EF764);
            ui.calc_keypad = String::from_utf8_lossy(slice).into_owned();
        }
    }

    // 2. Scan all 18-language UTF-16LE string tables across 0x0BD000..0x0FD400
    let scan_end = app_bytes.len().min(0x0FD400);
    let mut off = 0x0BD000;
    while off + LANG_COUNT * 4 <= scan_end {
        let first_va = u32le(app_bytes, off);
        if (0x060B_CC00..0x060E_C100).contains(&first_va) {
            if let Some(tbl) = read_string_table(app_bytes, off) {
                ui.all_strings.push(tbl);
                off += LANG_COUNT * 4;
                continue;
            }
        }
        off += 4;
    }

    // Menu lists are arrays of pointers to tables and can pass for text; editing one as if it were
    // a string would corrupt the menu. A real table never points into another.
    let starts: Vec<usize> = ui.all_strings.iter().map(|t| t.table_off).collect();
    let in_table = |o: usize| {
        let i = starts.partition_point(|&t| t <= o);
        i > 0 && o < starts[i - 1] + LANG_COUNT * 4
    };
    ui.all_strings.retain(|t| !t.langs.iter().any(|l| in_table(l.file_off)));

    // Build a lookup from window RAM VA -> human title
    let mut win_labels = std::collections::BTreeMap::<u32, String>::new();
    for entry in ui
        .settings_menu
        .iter()
        .chain(ui.swipe_cards.iter())
        .chain(ui.menu_styles.iter())
    {
        if let Some(wva) = entry.window_ram_va {
            win_labels.insert(wva, format!("{} / {}", entry.title_en, entry.title_es));
        }
    }

    // 3. The 133 window structs in .data: { widgets*, count|flags, rt, rt, rt, 8 callbacks }.
    for idx in 0..WINDOW_COUNT {
        let fo = WINDOW_START + idx * WINDOW_STRIDE;
        if fo + WINDOW_STRIDE > app_bytes.len() {
            break;
        }
        let ram_va = fo as u32 - DATA_FILE_TO_RAM_DELTA;
        let handlers: Vec<u32> = (5..13)
            .map(|w| u32le(app_bytes, fo + w * 4))
            .filter(|f| (0x0600_0120..0x0619_0000).contains(f))
            .collect();
        let widgets_va = u32le(app_bytes, fo);
        ui.windows.push(CdGuiWindowInfo {
            index: idx,
            file_off: fo,
            ram_va,
            widgets_va,
            widget_count: u32le(app_bytes, fo + 4) as u8,
            handlers,
            linked_label: win_labels.get(&ram_va).cloned(),
        });
    }

    // 4. Image descriptors, internal (`0xFFFFFFFE`) and external (`0xFFFFFFFF`).
    ui.embedded_images = scan_embedded_images(app_bytes);
    ui.external_descriptors = scan_external_descriptors(app_bytes);

    ui.valid = !ui.main_menu.is_empty();
    ui
}

/// Patch a localized UTF-16LE string in-place inside `app.bin`.
/// Zero-pads with `0x0000` if shorter than `max_units`, and refuses if longer than `max_units`
/// so adjacent strings and pointers in `app.bin` are never corrupted.
pub fn patch_utf16le_inplace(
    app_bytes: &mut [u8],
    file_off: usize,
    max_units: usize,
    new_text: &str,
) -> io::Result<()> {
    let encoded: Vec<u16> = new_text.encode_utf16().collect();
    if encoded.len() > max_units {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "El texto ({} caracteres UTF-16) supera el espacio original ({} caracteres)",
                encoded.len(),
                max_units
            ),
        ));
    }
    let byte_len = max_units * 2;
    if file_off + byte_len > app_bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Offset UTF-16 fuera de rango en app.bin",
        ));
    }
    for i in 0..max_units {
        let unit = encoded.get(i).copied().unwrap_or(0);
        let bytes = unit.to_le_bytes();
        app_bytes[file_off + i * 2] = bytes[0];
        app_bytes[file_off + i * 2 + 1] = bytes[1];
    }
    Ok(())
}

/// Swap two entries (`idx_a` and `idx_b`) inside a firmware menu/card table in `app.bin`.
/// If the table also has a parallel RAM window pointer array (Settings, Swipe Cards, Menu Styles),
/// both the title-table pointer and the window pointer are swapped together so the menu stays consistent.
pub fn swap_menu_entries_inplace(
    app_bytes: &mut [u8],
    entry_a: &FirmwareMenuEntry,
    entry_b: &FirmwareMenuEntry,
) -> io::Result<()> {
    for (a, b, len) in movable_parts(entry_a, entry_b)? {
        check_range(app_bytes, a, len)?;
        check_range(app_bytes, b, len)?;
        for k in 0..len {
            app_bytes.swap(a + k, b + k);
        }
    }
    Ok(())
}

/// Make `target` a copy of `donor` (title, icon and what it opens).
pub fn remap_menu_entry_inplace(
    app_bytes: &mut [u8],
    target: &FirmwareMenuEntry,
    donor: &FirmwareMenuEntry,
) -> io::Result<()> {
    for (t, d, len) in movable_parts(target, donor)? {
        check_range(app_bytes, t, len)?;
        check_range(app_bytes, d, len)?;
        app_bytes.copy_within(d..d + len, t);
    }
    Ok(())
}

fn check_range(app: &[u8], off: usize, len: usize) -> io::Result<()> {
    if off + len > app.len() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "tabla de menú fuera de app.bin"));
    }
    Ok(())
}

/// `(offset in a, offset in b, length)` of everything that makes up a menu entry.
///
/// Refuses tables whose action is unknown: moving only the title would leave a row that says one
/// thing and opens another.
fn movable_parts(
    a: &FirmwareMenuEntry,
    b: &FirmwareMenuEntry,
) -> io::Result<Vec<(usize, usize, usize)>> {
    let mut v = vec![(a.ptr_file_off, b.ptr_file_off, 4)];
    match (a.window_ptr_off.zip(b.window_ptr_off), a.action_off.zip(b.action_off)) {
        (Some((x, y)), _) => v.push((x, y, 4)),
        (None, Some((x, y))) => v.push((x, y, 1)),
        (None, None) => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "en esta lista solo se conoce el rótulo, no la acción: cambiarla dejaría filas que \
                 dicen una cosa y abren otra (edita el texto, o reordena Ajustes / Tarjetas)",
            ))
        }
    }
    if let (Some(x), Some(y)) = (a.icon_desc_off, b.icon_desc_off) {
        v.push((x, y, 16));
    }
    Ok(v)
}

/// Replace an internal-flash image embedded in `app.bin` in-place.
pub fn replace_embedded_image_inplace(
    app_bytes: &mut [u8],
    slot: &EmbeddedAppImage,
    new_img: &Image,
) -> io::Result<()> {
    if new_img.w != slot.w as u32 || new_img.h != slot.h as u32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Dimensiones {}×{} no coinciden con el hueco original {}×{}",
                new_img.w, new_img.h, slot.w, slot.h
            ),
        ));
    }
    if slot.data_off + slot.data_size > app_bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Offset de imagen fuera de rango en app.bin",
        ));
    }
    let encoded = uipack::encode(new_img, slot.kind)?;
    if encoded.len() > slot.data_size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "La imagen comprimida ({} B) supera el hueco original ({} B)",
                encoded.len(),
                slot.data_size
            ),
        ));
    }
    app_bytes[slot.data_off..slot.data_off + slot.data_size].fill(0);
    app_bytes[slot.data_off..slot.data_off + encoded.len()].copy_from_slice(&encoded);
    Ok(())
}
