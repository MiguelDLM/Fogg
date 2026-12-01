//! Build C mods with JieLi's pi32v2 clang and inject them into an **OEM** `app.bin`.
//!
//! A mod is a folder with a `mod.txt` and C sources. The mod's code is linked at a free range of
//! flash ("cave", obtained by dropping UI languages, see [`lang`]) and reached by overwriting
//! function pointers the firmware already calls (widget draw callbacks and the like). Nothing
//! else in the OEM image changes, so the bootloader, BLE/RCSP and the OTA path stay intact.
//!
//! `mod.txt`, one directive per line (`#` starts a comment):
//!
//! ```text
//! name     Segunda zona horaria
//! target   thunder_v006            # targets/<name>.txt must match the firmware
//! source   main.c
//! define   TZ_OFFSET_MIN 420       # overridable from the UI / command line
//! qr       QR_DATA https://…       # QR_DATA_SIZE, QR_DATA_bits[]
//! image    PHOTO photo.png rgb565  # const fw_image_t PHOTO
//! hook     dial_draw on_dial_draw  # slot (named in the target) → C function
//! ```
//!
//! Inside the C code, `orig_<function>` is whatever the slot pointed at before, so several mods
//! can hook the same slot and chain.

pub mod elf;
pub mod lang;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use jlufw::crc::crc16;
use jlufw::fw_ui::{va_to_off, APP_CODE_BASE};
use jlufw::uipack::Kind;
use jlufw::Firmware;

use lang::{Cave, TrimReport};

pub type Res<T> = Result<T, String>;

/// Firmware-specific addresses (`targets/<name>.txt`).
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub name: String,
    pub app_len: usize,
    pub app_crc: u16,
    /// C symbol → virtual address.
    pub symbols: BTreeMap<String, u32>,
    /// Hookable pointer: name → (file offset in app.bin, OEM value).
    pub slots: BTreeMap<String, (usize, u32)>,
    /// Replaceable menu icon descriptor (16-byte fw_image_t in app.bin).
    pub icons: BTreeMap<String, usize>,
    /// Replaceable 18-language title pointer table (72 B in app.bin).
    pub titles: BTreeMap<String, usize>,
    /// Where the UI strings and their language tables are (`strings a b tables c d`); the Thunder's
    /// when absent.
    pub pool: lang::Pool,
    pub dir: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Mod {
    pub name: String,
    pub target: String,
    pub dir: PathBuf,
    pub sources: Vec<String>,
    pub defines: Vec<(String, String)>,
    pub qrs: Vec<(String, String)>,
    pub images: Vec<(String, String, Kind)>,
    pub hooks: Vec<(String, String)>,
    /// (target_icon_name, png_file, kind, optional external_flash_addr)
    pub menu_icons: Vec<(String, String, Kind, Option<u32>)>,
    /// (target_title_name, lang_code ("EN"|"ES"|...), text)
    pub menu_titles: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct BuildReport {
    pub trim: TrimReport,
    /// (mod name, file offset, bytes)
    pub placed: Vec<(String, usize, usize)>,
    /// (slot, file offset, old value, new value)
    pub hooks: Vec<(String, usize, u32, u32)>,
    pub log: String,
}

fn int(s: &str) -> Res<u32> {
    let r = match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.map_err(|_| format!("número no válido: '{s}'"))
}

fn lines(path: &Path) -> Res<Vec<(usize, Vec<String>)>> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(t.lines()
        .enumerate()
        .map(|(n, l)| {
            // '#' only starts a comment at the beginning or after a space (URLs may contain it).
            let l = l.split(" #").next().unwrap_or("").trim();
            let l = if l.starts_with('#') { "" } else { l };
            (n + 1, l.split_whitespace().map(String::from).collect::<Vec<_>>())
        })
        .filter(|(_, w)| !w.is_empty())
        .collect())
}

impl Target {
    pub fn load(path: &Path) -> Res<Target> {
        let mut t = Target {
            name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            dir: path.parent().unwrap_or(Path::new(".")).to_path_buf(),
            ..Default::default()
        };
        for (n, w) in lines(path)? {
            let bad = || format!("{}:{n}: directiva no válida", path.display());
            let w: Vec<&str> = w.iter().map(String::as_str).collect();
            match w[..] {
                ["app_len", v] => t.app_len = int(v)? as usize,
                ["app_crc", v] => t.app_crc = int(v)? as u16,
                ["sym", name, v] => {
                    t.symbols.insert(name.into(), int(v)?);
                }
                ["slot", name, off, oem] => {
                    t.slots.insert(name.into(), (int(off)? as usize, int(oem)?));
                }
                ["icon", name, off] => {
                    t.icons.insert(name.into(), int(off)? as usize);
                }
                ["title", name, off] => {
                    t.titles.insert(name.into(), int(off)? as usize);
                }
                ["strings", a, b, "tables", c, d] => {
                    t.pool = lang::Pool {
                        strings: int(a)? as usize..int(b)? as usize,
                        tables: int(c)? as usize..int(d)? as usize,
                    };
                }
                _ => return Err(bad()),
            }
        }
        Ok(t)
    }

    /// Refuse to touch a firmware the addresses were not extracted from.
    pub fn check(&self, app: &[u8]) -> Res<()> {
        let crc = crc16(app, 0);
        if app.len() != self.app_len || crc != self.app_crc {
            return Err(format!(
                "este app.bin ({} B, crc {crc:#06x}) no es el OEM de '{}' ({} B, crc {:#06x}); \
                 parte siempre del .ufw original",
                app.len(), self.name, self.app_len, self.app_crc
            ));
        }
        for (name, &(off, oem)) in &self.slots {
            if app.get(off..off + 4) != Some(&oem.to_le_bytes()[..]) {
                return Err(format!("el slot '{name}' no contiene el valor esperado {oem:#x}"));
            }
        }
        Ok(())
    }
}

impl Mod {
    pub fn load(dir: &Path) -> Res<Mod> {
        let path = dir.join("mod.txt");
        let mut m = Mod { dir: dir.to_path_buf(), ..Default::default() };
        for (n, w) in lines(&path)? {
            let bad = || format!("{}:{n}: directiva no válida", path.display());
            let rest = w[1..].join(" ");
            let get = |i: usize| w.get(i).cloned().ok_or_else(bad);
            match w[0].as_str() {
                "name" => m.name = rest,
                "target" => m.target = rest,
                "source" => m.sources.push(rest),
                "define" => m.defines.push((get(1)?, w[2..].join(" "))),
                "qr" => m.qrs.push((get(1)?, w[2..].join(" "))),
                "image" => {
                    let kind = match get(3)?.as_str() {
                        "rgb565" => Kind::Rgb565Rle,
                        "rgba5658" => Kind::Rgba5658Rle,
                        k => return Err(format!("{}:{n}: formato '{k}' (rgb565 | rgba5658)", path.display())),
                    };
                    m.images.push((get(1)?, get(2)?, kind));
                }
                "hook" => m.hooks.push((get(1)?, get(2)?)),
                "menu_icon" => {
                    let kind = match get(3)?.as_str() {
                        "rgb565" => Kind::Rgb565Rle,
                        "rgba5658" => Kind::Rgba5658Rle,
                        k => return Err(format!("{}:{n}: formato '{k}' (rgb565 | rgba5658)", path.display())),
                    };
                    let ext = w.get(4).map(|s| int(s)).transpose()?;
                    m.menu_icons.push((get(1)?, get(2)?, kind, ext));
                }
                "menu_title" => {
                    let slot = get(1)?;
                    let lang = get(2)?.to_uppercase();
                    let text = w.get(3..).filter(|s| !s.is_empty()).ok_or_else(bad)?.join(" ");
                    m.menu_titles.push((slot, lang, text));
                }
                _ => return Err(bad()),
            }
        }
        if m.name.is_empty() || m.target.is_empty() || m.sources.is_empty() || m.hooks.is_empty() {
            return Err(format!("{}: faltan name/target/source/hook", path.display()));
        }
        Ok(m)
    }

    /// Override a `define` or the text of a `qr`. Unknown names are an error.
    pub fn set(&mut self, name: &str, value: &str) -> Res<()> {
        for list in [&mut self.defines, &mut self.qrs] {
            if let Some(e) = list.iter_mut().find(|(n, _)| n == name) {
                e.1 = value.into();
                return Ok(());
            }
        }
        Err(format!("el mod '{}' no tiene la opción '{name}'", self.name))
    }

    /// Write `mod.txt` back to `self.dir/mod.txt` so edits in the GUI persist for review by
    /// humans or AI agents.
    pub fn save(&self) -> Res<()> {
        let mut s = String::new();
        let _ = writeln!(s, "name        {}", self.name);
        let _ = writeln!(s, "target      {}", self.target);
        for src in &self.sources {
            let _ = writeln!(s, "source      {src}");
        }
        for (k, v) in &self.defines {
            let _ = writeln!(s, "define      {k} {v}");
        }
        for (k, v) in &self.qrs {
            let _ = writeln!(s, "qr          {k} {v}");
        }
        for (n, f, kind) in &self.images {
            let k = if *kind == Kind::Rgb565Rle { "rgb565" } else { "rgba5658" };
            let _ = writeln!(s, "image       {n} {f} {k}");
        }
        for (slot, f, kind, ext) in &self.menu_icons {
            let k = if *kind == Kind::Rgb565Rle { "rgb565" } else { "rgba5658" };
            if let Some(a) = ext {
                let _ = writeln!(s, "menu_icon   {slot} {f} {k} {a:#x}");
            } else {
                let _ = writeln!(s, "menu_icon   {slot} {f} {k}");
            }
        }
        for (slot, lang, text) in &self.menu_titles {
            let _ = writeln!(s, "menu_title  {slot} {lang} {text}");
        }
        for (slot, func) in &self.hooks {
            let _ = writeln!(s, "hook        {slot} {func}");
        }
        let path = self.dir.join("mod.txt");
        std::fs::write(&path, s).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// All mods in `root` (each sub-folder with a `mod.txt`).
pub fn list_mods(root: &Path) -> Vec<Res<Mod>> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("mod.txt").is_file())
        .collect();
    dirs.sort();
    dirs.iter().map(|d| Mod::load(d)).collect()
}

/// Locate `pi32v2/bin` at or below `hint`.
pub fn find_toolchain(hint: &Path) -> Option<PathBuf> {
    fn has(p: &Path) -> bool {
        ["ld", "ld.exe"].iter().any(|l| p.join(l).is_file())
            && ["clang", "clang.exe"].iter().any(|c| p.join(c).is_file())
    }
    let mut dirs = vec![hint.to_path_buf(), hint.join("pi32v2/bin")];
    if let Ok(rd) = std::fs::read_dir(hint) {
        dirs.extend(rd.flatten().map(|e| e.path().join("pi32v2/bin")));
    }
    dirs.into_iter().find(|d| has(d)).and_then(|d| d.canonicalize().ok())
}

fn run(cmd: &mut Command, log: &mut String) -> Res<()> {
    let out = cmd.output().map_err(|e| format!("no se pudo ejecutar {:?}: {e}", cmd.get_program()))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    log.push_str(&text);
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{:?} falló:\n{text}", cmd.get_program()))
    }
}

fn ident(s: &str) -> Res<&str> {
    let ok = !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok { Ok(s) } else { Err(format!("identificador C no válido: '{s}'")) }
}

fn c_bytes(b: &[u8]) -> String {
    let mut s = String::new();
    for (i, v) in b.iter().enumerate() {
        let _ = write!(s, "{}{v},", if i % 20 == 0 { "\n" } else { "" });
    }
    s
}

/// `gen.h`: QR matrices and images as C constants.
pub fn generate_assets(m: &Mod) -> Res<String> {
    let mut h = String::from("#pragma once\n#include \"fogg.h\"\n");
    for (name, text) in &m.qrs {
        let name = ident(name)?;
        let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
            .map_err(|e| format!("QR {name}: {e}"))?;
        let n = qr.size() as usize;
        let mut bits = vec![0u8; (n * n).div_ceil(8)];
        for i in 0..n * n {
            if qr.get_module((i % n) as i32, (i / n) as i32) {
                bits[i / 8] |= 1 << (i % 8);
            }
        }
        let _ = writeln!(h, "#define {name}_SIZE {n}\nstatic const u8 {name}_bits[] = {{{}}};", c_bytes(&bits));
    }
    for (name, file, kind) in &m.images {
        let name = ident(name)?;
        let img = image::open(m.dir.join(file)).map_err(|e| format!("{file}: {e}"))?.to_rgba8();
        let (w, hgt) = (img.width(), img.height());
        if w > 466 || hgt > 466 {
            return Err(format!("{file}: {w}×{hgt} no cabe en la pantalla (466×466)"));
        }
        let blob = jlufw::uipack::encode(&jlufw::dial::Image { w, h: hgt, rgba: img.into_raw() }, *kind)
            .map_err(|e| format!("{file}: {e}"))?;
        // Internal images: loc = 0xFFFFFFFE and size 0, exactly like the OEM ones.
        let _ = writeln!(
            h,
            "static const u8 {name}_data[] __attribute__((aligned(4))) = {{{}}};\n\
             static const fw_image_t {name} = {{0xFFFFFFFE, (u32){name}_data, {w}, {hgt}, {}}};",
            c_bytes(&blob),
            kind.code()
        );
    }
    for (slot, file, kind, ext) in &m.menu_icons {
        let slot = ident(slot)?;
        let img = image::open(m.dir.join(file)).map_err(|e| format!("{file}: {e}"))?.to_rgba8();
        let (w, hgt) = (img.width(), img.height());
        if w > 466 || hgt > 466 {
            return Err(format!("{file}: {w}×{hgt} no cabe en la pantalla (466×466)"));
        }
        let blob = jlufw::uipack::encode(&jlufw::dial::Image { w, h: hgt, rgba: img.into_raw() }, *kind)
            .map_err(|e| format!("{file}: {e}"))?;
        let _ = writeln!(
            h,
            "#define __fogg_icon_{slot}_len {}u\n\
             const u8 __fogg_icon_{slot}_data[] __attribute__((used, aligned(4))) = {{{}}};",
            blob.len(),
            c_bytes(&blob)
        );
        if let Some(addr) = ext {
            let _ = writeln!(h, "#define __fogg_icon_{slot}_ext {addr:#x}u");
        }
    }
    for (slot, lang, text) in &m.menu_titles {
        let slot = ident(slot)?;
        let lang = ident(lang)?;
        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let body: String = units.iter().map(|u| format!("{u},")).collect();
        let _ = writeln!(
            h,
            "const u16 __fogg_title_{slot}_{lang}[] __attribute__((used, aligned(2))) = {{{body}}};"
        );
    }
    Ok(h)
}

struct Linked {
    code: Vec<u8>,
    elf: elf::Elf,
}

fn compile(m: &Mod, t: &Target, tc: &Path, work: &Path, log: &mut String) -> Res<Vec<PathBuf>> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    std::fs::write(work.join("gen.h"), generate_assets(m)?).map_err(|e| e.to_string())?;
    let mut objs = Vec::new();
    for (i, src) in m.sources.iter().enumerate() {
        let obj = work.join(format!("{i}.o"));
        let mut c = Command::new(tc.join("clang"));
        c.args(["-target", "pi32v2", "-mcpu=r3", "-integrated-as", "-Oz", "-ffreestanding", "-fno-common"])
            .args(["-fno-jump-tables", "-Wall", "-Werror=implicit-function-declaration"])
            .args(["-Werror=return-type", "-Werror=incompatible-pointer-types"])
            .arg("-I").arg(work).arg("-I").arg(&t.dir);
        for (k, v) in &m.defines {
            c.arg(format!("-D{}={v}", ident(k)?));
        }
        c.arg("-c").arg(m.dir.join(src)).arg("-o").arg(&obj);
        run(&mut c, log).map_err(|e| format!("[{}] {e}", m.name))?;
        objs.push(obj);
    }
    Ok(objs)
}

fn link(
    m: &Mod, t: &Target, tc: &Path, work: &Path, objs: &[PathBuf], addr: u32,
    orig: &BTreeMap<String, u32>, log: &mut String,
) -> Res<Linked> {
    let mut ld = String::new();
    for (n, v) in t.symbols.iter().chain(orig) {
        let _ = writeln!(ld, "{n} = {v:#x};");
    }
    let _ = write!(
        ld,
        "SECTIONS\n{{\n  . = {addr:#x};\n  .mod : {{ *(.text .text.*) *(.rodata .rodata.* .const .const.*) }}\n  \
         .rw : {{ *(.data .data.* .sdata .sdata.*) *(.bss .bss.* .sbss .sbss.*) *(COMMON) }}\n  \
         /DISCARD/ : {{ *(.comment) *(.note*) }}\n}}\n"
    );
    let (script, out) = (work.join("link.ld"), work.join("mod.elf"));
    std::fs::write(&script, ld).map_err(|e| e.to_string())?;
    let mut c = Command::new(tc.join("ld"));
    c.arg("-T").arg(&script).args(objs).arg("-o").arg(&out);
    run(&mut c, log).map_err(|e| format!("[{}] {e}", m.name))?;
    let elf = elf::Elf::parse(std::fs::read(&out).map_err(|e| e.to_string())?)
        .ok_or("el enlazador no produjo un ELF válido")?;
    // Mods live in flash: there is no RAM to give them, so writable globals cannot work.
    for s in &elf.sections {
        if s.alloc && s.size > 0 && (s.name != ".mod" || s.nobits) {
            return Err(format!(
                "[{}] usa {} B en la sección '{}'; los mods viven en flash: solo código y 'const'",
                m.name, s.size, s.name
            ));
        }
    }
    let s = elf.section(".mod").ok_or("el mod está vacío")?;
    if s.addr != addr {
        return Err(format!("el enlazador movió el mod a {:#x} (esperado {addr:#x})", s.addr));
    }
    let code = elf.bytes(s).ok_or("sección .mod truncada")?.to_vec();
    Ok(Linked { code, elf })
}

/// Build `mods` and inject them into `app` (the OEM `app.bin`).
pub fn build(
    app: &mut [u8], target: &Target, mods: &[Mod], keep_langs: &[String], toolchain: &Path, work: &Path,
) -> Res<BuildReport> {
    target.check(app)?;
    let mut rep = BuildReport { trim: lang::trim_in(app, &lang::drop_list(keep_langs)?, &target.pool), ..Default::default() };
    let mut caves: Vec<Cave> = rep.trim.caves.clone();

    for (i, m) in mods.iter().enumerate() {
        if m.target != target.name {
            return Err(format!("el mod '{}' es para '{}', no para '{}'", m.name, m.target, target.name));
        }
        let mut orig = BTreeMap::new();
        for (slot, func) in &m.hooks {
            let &(off, _) = target.slots.get(slot).ok_or_else(|| {
                let known: Vec<_> = target.slots.keys().map(String::as_str).collect();
                format!("[{}] slot desconocido '{slot}' (hay: {})", m.name, known.join(", "))
            })?;
            let cur = u32::from_le_bytes(app[off..off + 4].try_into().unwrap());
            orig.insert(format!("orig_{}", ident(func)?), cur);
        }
        let dir = work.join(format!("mod{i}"));
        let objs = compile(m, target, toolchain, &dir, &mut rep.log)?;
        // First link only measures; the second places the code in the tightest cave that fits.
        let probe = link(m, target, toolchain, &dir, &objs, APP_CODE_BASE, &orig, &mut rep.log)?;
        let need = (probe.code.len() + 3) & !3;
        let c = caves.iter().enumerate().filter(|(_, c)| c.len >= need).min_by_key(|(_, c)| c.len);
        let Some((ci, _)) = c else {
            return Err(format!(
                "[{}] necesita {need} B y el mayor hueco es de {} B; conserva menos idiomas o reduce el mod",
                m.name,
                caves.iter().map(|c| c.len).max().unwrap_or(0)
            ));
        };
        let off = caves[ci].off;
        let l = link(m, target, toolchain, &dir, &objs, APP_CODE_BASE + off as u32, &orig, &mut rep.log)?;
        if (l.code.len() + 3) & !3 > caves[ci].len {
            return Err(format!("[{}] creció al enlazarse en su dirección final", m.name));
        }
        app[off..off + l.code.len()].copy_from_slice(&l.code);
        let used = (l.code.len() + 3) & !3;
        caves[ci] = Cave { off: off + used, len: caves[ci].len - used };
        for (slot, func) in &m.hooks {
            let va = l.elf.symbol(func).ok_or_else(|| format!("[{}] no define '{func}'", m.name))?;
            if va_to_off(va, app.len()).is_none_or(|o| !(off..off + l.code.len()).contains(&o)) {
                return Err(format!("[{}] '{func}' no está dentro del mod", m.name));
            }
            let p = target.slots[slot].0;
            rep.hooks.push((slot.clone(), p, orig[&format!("orig_{func}")], va));
            app[p..p + 4].copy_from_slice(&va.to_le_bytes());
        }
        // Patch menu icon descriptors (16-byte fw_image_t).
        // When `ext` is Some(addr) (e.g. 0xF80000), use loc=0xFFFFFFFF so scaled menu styles
        // (`sub_605f48e`, which always adds 0x594000) read cleanly from external flash.
        for (slot, file, kind, ext) in &m.menu_icons {
            let &icon_off = target.icons.get(slot).ok_or_else(|| format!("[{}] icono desconocido '{slot}'", m.name))?;
            let sym = format!("__fogg_icon_{slot}_data");
            let va = l.elf.symbol(&sym).ok_or_else(|| format!("[{}] falta símbolo '{sym}'", m.name))?;
            let img = image::open(m.dir.join(file)).map_err(|e| format!("{file}: {e}"))?.to_rgba8();
            let (w, h) = (img.width() as u16, img.height() as u16);
            let mut desc = [0u8; 16];
            if let Some(ext_addr) = ext {
                if *ext_addr < 0x594000 || (*ext_addr & 3) != 0 {
                    return Err(format!("[{}] dirección externa no válida para icono: {ext_addr:#x}", m.name));
                }
                let blob = jlufw::uipack::encode(
                    &jlufw::dial::Image { w: w as u32, h: h as u32, rgba: img.into_raw() },
                    *kind,
                )
                .map_err(|e| format!("{file}: {e}"))?;
                let ks = (kind.code() as u32) | ((blob.len() as u32) << 8);
                desc[0..4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
                desc[4..8].copy_from_slice(&(ext_addr - 0x594000).to_le_bytes());
                desc[8..10].copy_from_slice(&w.to_le_bytes());
                desc[10..12].copy_from_slice(&h.to_le_bytes());
                desc[12..16].copy_from_slice(&ks.to_le_bytes());
            } else {
                desc[0..4].copy_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
                desc[4..8].copy_from_slice(&va.to_le_bytes());
                desc[8..10].copy_from_slice(&w.to_le_bytes());
                desc[10..12].copy_from_slice(&h.to_le_bytes());
                desc[12..16].copy_from_slice(&(kind.code() as u32).to_le_bytes());
            }
            app[icon_off..icon_off + 16].copy_from_slice(&desc);
        }
        // Patch 18-language menu title pointer tables (EN fallback for unspecified languages).
        let mut titles_by_slot: BTreeMap<&str, BTreeMap<&str, u32>> = BTreeMap::new();
        for (slot, lang, _) in &m.menu_titles {
            let sym = format!("__fogg_title_{slot}_{lang}");
            let va = l.elf.symbol(&sym).ok_or_else(|| format!("[{}] falta símbolo '{sym}'", m.name))?;
            titles_by_slot.entry(slot.as_str()).or_default().insert(lang.as_str(), va);
        }
        for (slot, langs) in titles_by_slot {
            let &title_off = target.titles.get(slot).ok_or_else(|| format!("[{}] título desconocido '{slot}'", m.name))?;
            let fallback = langs.get("EN").copied().or_else(|| langs.values().next().copied()).unwrap();
            for (li, code) in lang::LANG_CODES.iter().enumerate() {
                let va = langs.get(code).copied().unwrap_or(fallback);
                let p = title_off + li * 4;
                app[p..p + 4].copy_from_slice(&va.to_le_bytes());
            }
        }
        rep.placed.push((m.name.clone(), off, l.code.len()));
    }
    Ok(rep)
}

/// [`build`] on a `.ufw`, writing a repacked `.ufw` whose CRCs all verify.
pub fn build_ufw(
    ufw: &Path, out: &Path, target: &Target, mods: &[Mod], keep_langs: &[String], toolchain: &Path, work: &Path,
) -> Res<BuildReport> {
    let es = |e: std::io::Error| e.to_string();
    let fw = Firmware::open(ufw).map_err(es)?;
    let key = fw.chipkey();
    let mut app = fw.file_bytes("app", "app.bin", key).ok_or("el .ufw no contiene app.bin")?;
    let rep = build(&mut app, target, mods, keep_langs, toolchain, work)?;
    let dir = work.join("ufw");
    let _ = std::fs::remove_dir_all(&dir);
    fw.unpack_to(&dir, key).map_err(es)?;
    std::fs::write(dir.join("app/app.bin"), &app).map_err(es)?;
    jlufw::pack(ufw, &dir, out, key).map_err(es)?;
    // Verify what actually landed on disk.
    let back = Firmware::open(out).map_err(es)?;
    if !(back.header_crc_ok() && back.list_crc_ok()) || back.file_bytes("app", "app.bin", key).as_ref() != Some(&app) {
        let _ = std::fs::remove_file(out);
        return Err("el .ufw resultante no supera la verificación; descartado".into());
    }
    Ok(rep)
}
