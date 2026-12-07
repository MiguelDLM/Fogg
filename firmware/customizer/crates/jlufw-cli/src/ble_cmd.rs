//! `jlufw ble …`: the watch over Bluetooth, like the phone app.

use std::io::Write;

use jlufw_ble::link::{self, Watch};
use jlufw_ble::{ops, rcsp, sma};

use crate::fail;

pub const USAGE: &str = "\
\x20 jlufw ble scan     [segundos]\n\
\x20 jlufw ble info     <MAC>                         (sesión, identidad, versiones, batería; RCSP: desafío E1 y descripción)\n\
\x20 jlufw ble read     <MAC> <clave> [datos hex]     (p. ej. 0204, 023E, 0219)\n\
\x20 jlufw ble write    <MAC> <clave> <datos hex>\n\
\x20 jlufw ble send     <MAC> dial|agps|font|ui|gps|image|07NN <fichero>\n\
\x20 jlufw ble crashdump <MAC> <salida.bin>           (volcado de errores 0706; el reloj lo borra al leerlo)\n\
\x20 jlufw ble mem      <MAC> ext|int|ram <inicio> <longitud> <salida.bin>   (necesita el mod mem-read; reanudable)\n\
\x20 jlufw ble psram    <MAC> [lecturas]              (memoria PSRAM libre; mod mem-read, pantalla encendida)\n\
\x20 jlufw ble xip      <MAC> info|install|run [--yes] (sonda de ejecución desde la flash externa; mod xip-probe)\n\
\x20 jlufw ble apps     <MAC> mem|list             (tienda de apps Fogg; mod app-host)\n\
\x20 jlufw ble apps     <MAC> install <app.fapp>    (comprueba memoria, coloca, reubica y envía por 07F4)\n\
\x20 jlufw ble apps     <MAC> remove <dirección> --yes\n\
\x20 jlufw ble apps     <MAC> data <dirección> <fichero>  (los datos de una app de interfaz 2, p. ej. las notas)\n\
\x20 jlufw ble backup   <MAC> <carpeta>               (copia completa: flash int 2 MB + ext 16 MB + extracción UI/brand/GPS)\n\
\x20 jlufw ble update   <MAC> <fw.ufw> --yes           (instala un firmware por RCSP)\n\
\x20 jlufw ble repair   <fw.ufw> --yes                 (un reloj que se quedó en su cargador)\n\
\x20   --log: cada paquete. El reloj solo admite una conexión: cierra la app del teléfono antes.\n";

fn num(s: &str) -> u32 {
    let t = s.trim();
    let v = if let Some(h) = t.strip_prefix("0x") { u32::from_str_radix(h, 16) } else { t.parse() };
    v.unwrap_or_else(|_| fail(format!("número no válido: {s}")))
}

fn unhex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if s.len() % 2 != 0 {
        fail("datos hex con un número impar de cifras");
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn bar(done: u64, total: u64) {
    let pct = if total > 0 { done * 100 / total } else { 0 };
    eprint!("\r  {pct:3} %  {done}/{total}   ");
    let _ = std::io::stderr().flush();
}

async fn open(mac: &str, log: bool) -> Watch {
    let mut w = Watch::connect(mac).await.unwrap_or_else(|e| fail(e));
    w.log = log;
    w
}

async fn open_retry(mac: &str, log: bool, max_tries: u32) -> Watch {
    let mut last = String::new();
    for i in 1..=max_tries {
        match Watch::connect(mac).await {
            Ok(mut w) => {
                w.log = log;
                return w;
            }
            Err(e) => {
                last = e;
                eprintln!("  reconexión fallida ({i}/{max_tries}): {last}; reintentando…");
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        }
    }
    fail(last);
}

async fn dump_region(mac: &str, log: bool, region: u8, start: u32, len: u32, path: &std::path::Path) {
    let mut done = std::fs::metadata(path).map(|m| m.len() as u32).unwrap_or(0);
    if done > len {
        fail(format!("{} ya tiene {done} B (> {len} B)", path.display()));
    }
    if done == len {
        eprintln!("{} ya está completo ({done} B)", path.display());
        return;
    }
    if done > 0 {
        eprintln!("reanudando {} desde {done}/{len} B…", path.display());
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
    let mut w = open_retry(mac, log, 10).await;
    let mut retries = 0u32;
    while done < len {
        let step = (len - done).min(65536);
        let base = done;
        match ops::mem_read(&mut w, region, start + base, step, |p, _| bar((base as u64) + p, len as u64)).await {
            Ok(chunk) => {
                out.write_all(&chunk).unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
                out.flush().unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
                done += chunk.len() as u32;
                retries = 0;
            }
            Err(e) if retries < 50 && (e.contains("desconectado") || e.contains("no contesta")) => {
                retries += 1;
                eprintln!("\n  reconectando en {done}/{len} ({e}, intento {retries})…");
                w.disconnect().await;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                w = open_retry(mac, log, 10).await;
            }
            Err(e) => {
                w.disconnect().await;
                fail(e);
            }
        }
    }
    w.disconnect().await;
    eprintln!("\n{done} B de {start:#x} → {}", path.display());
}

fn trim_ff(d: &[u8]) -> &[u8] {
    let end = d.iter().rposition(|&b| b != 0xFF).map(|i| i + 1).unwrap_or(0);
    &d[..end]
}

fn extract_external_parts(ext: &[u8], dir: &std::path::Path) {
    if ext.len() < 0x1000000 {
        return;
    }
    let save = |name: &str, bytes: &[u8]| {
        if !bytes.is_empty() {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap_or_else(|e| fail(format!("{}: {e}", p.display())));
            println!("  extraído {name}: {} B", bytes.len());
        }
    };
    // UI pack (0x594000, 0705)
    let ui = &ext[0x594000..];
    if ui.len() >= 0x40 && &ui[..3] == b"UI\0" {
        let ui_len = u32::from_le_bytes(ui[0x38..0x3C].try_into().unwrap()) as usize;
        if ui_len > 0x40 && ui_len <= ui.len() {
            let slice = &ui[..ui_len];
            save("ui_pack.bin", slice);
            match jlufw::uipack::UiPack::parse(slice.to_vec()) {
                Ok(p) => println!(
                    "    pack UI '{}' {} build {}: {} imágenes, CRC {:#06x} ({})",
                    p.name,
                    p.version,
                    p.build,
                    p.entries.len(),
                    p.computed_crc(),
                    if p.integrity() == Some(true) { "OK" } else { "MISMATCH" }
                ),
                Err(e) => eprintln!("    aviso al verificar ui_pack.bin: {e}"),
            }
        }
    }
    // Brand (0x119000, 0708)
    let br = &ext[0x119000..0x12D000];
    if &br[..2] == b"BR" {
        let br_len = u32::from_le_bytes(br[4..8].try_into().unwrap()) as usize;
        if br_len > 0 && br_len <= br.len() {
            save("brand.bin", &br[..br_len]);
        }
    }
    // GPS firmware (0x0C3000, 070E)
    let gps = &ext[0x0C3000..0x119000];
    let gps_total = u32::from_le_bytes(gps[0..4].try_into().unwrap()) as usize;
    if gps_total > 0 && gps_total + 16 <= gps.len() {
        save("gps_fw.bin", &gps[..gps_total + 16]);
    }
    // Fonts (0x12D000, 0703) & Dial (0x4A4000, 0701)
    let fonts = trim_ff(&ext[0x12D000..0x4A4000]);
    if fonts.starts_with(b"UFL") {
        save("fonts.bin", fonts);
    }
    save("dial.bin", trim_ff(&ext[0x4A4000..0x594000]));
}

/// Keys whose write cannot be undone from here.
fn dangerous(key: u16, data: &[u8]) -> Option<&'static str> {
    match key {
        0x024C => Some("cambia la MAC del reloj, lo desempareja y reinicia"),
        0x0609 if data.first() == Some(&0x85) => Some("test de fábrica 85: borra y apaga"),
        0x0222 if data.first() == Some(&0) => Some("apaga el reloj"),
        _ => None,
    }
}

pub fn run(args: &[String]) {
    let log = args.iter().any(|a| a == "--log");
    let yes = args.iter().any(|a| a == "--yes");
    let pos: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    let arg = |i: usize| -> &str { pos.get(i).copied().unwrap_or_else(|| fail(format!("faltan argumentos\n{USAGE}"))) };
    let rt = tokio::runtime::Runtime::new().unwrap_or_else(|e| fail(e));
    rt.block_on(async {
        match arg(0) {
            "scan" => {
                let secs = pos.get(1).map(|s| num(s) as u64).unwrap_or(6);
                for f in link::scan(secs).await.unwrap_or_else(|e| fail(e)) {
                    let kind = if f.loader {
                        "CARGADOR (JLOTA)"
                    } else if f.sma {
                        "reloj"
                    } else if f.rcsp {
                        "JieLi"
                    } else {
                        ""
                    };
                    println!("{}  {:>4} dBm  {:<24} {kind}", f.address, f.rssi.unwrap_or(0), f.name);
                }
            }
            "info" => {
                let mut w = open(arg(1), log).await;
                let r = ops::info(&mut w).await.unwrap_or_else(|e| fail(e));
                w.disconnect().await;
                println!("{}", r.address);
                if !r.identity.is_empty() {
                    println!("  identidad: {}", r.identity.join(" | "));
                }
                if let Some(v) = &r.firmware {
                    println!("  firmware:  {v}");
                }
                if let Some(b) = r.battery {
                    println!("  batería:   {b} %");
                }
                if let Some(u) = &r.ui_pack {
                    println!("  pack UI:   {u}");
                }
                println!("  GPS:       {}", r.gps.as_deref().unwrap_or("sin firmware"));
                if let Some(c) = r.custom_caps_label() {
                    println!("  mods Fogg: {c}");
                }
                if let Some(v) = &r.fogg_version {
                    println!("  Fogg:      {v}");
                }
                if let Some(i) = &r.rcsp {
                    println!(
                        "  RCSP:      autenticado; versión {:?}, SDK {:?}, {} copia(s), {}cargador, {}actualización pendiente, vid/pid {:?}",
                        i.version,
                        i.sdk,
                        if i.double_backup { 2 } else { 1 },
                        if i.need_loader { "con " } else { "sin " },
                        if i.mandatory { "" } else { "sin " },
                        i.vid_pid
                    );
                }
                for n in &r.notes {
                    println!("  nota: {n}");
                }
            }
            "read" | "write" => {
                let key = num(arg(2)) as u16;
                let data = pos.get(3).map(|s| unhex(s)).unwrap_or_default();
                if arg(0) == "write" {
                    if let Some(why) = dangerous(key, &data).filter(|_| !yes) {
                        fail(format!("{key:04X}: {why}. Si es lo que quieres, añade --yes"));
                    }
                }
                let mut w = open(arg(1), log).await;
                w.session().await.unwrap_or_else(|e| fail(e));
                let op = if arg(0) == "read" { sma::OP_READ } else { sma::OP_WRITE };
                let f = w.request(key, op, &data).await.unwrap_or_else(|e| fail(e));
                w.disconnect().await;
                println!("{:04X} op {:02X}: {}", f.key, f.op, link::hex(&f.data));
            }
            "send" => {
                let kind = arg(2);
                let path = arg(3);
                let (key, file) = if kind == "image" || kind == "imagen" {
                    let img = image::open(path).unwrap_or_else(|e| fail(format!("{path}: {e}")));
                    let resized = img.resize_exact(300, 300, image::imageops::FilterType::Lanczos3).to_rgba8();
                    let blob = jlufw::uipack::encode(
                        &jlufw::dial::Image { w: 300, h: 300, rgba: resized.into_raw() },
                        jlufw::uipack::Kind::Rgb565Rle,
                    )
                    .unwrap_or_else(|e| fail(e));
                    let ks = (jlufw::uipack::Kind::Rgb565Rle.code() as u32) | ((blob.len() as u32) << 8);
                    let mut out = Vec::with_capacity(16 + blob.len());
                    out.extend_from_slice(b"IMG1");
                    out.extend_from_slice(&300u16.to_le_bytes());
                    out.extend_from_slice(&300u16.to_le_bytes());
                    out.extend_from_slice(&ks.to_le_bytes());
                    out.extend_from_slice(&0u32.to_le_bytes());
                    out.extend_from_slice(&blob);
                    eprintln!("imagen convertida a 300x300 RGB565-RLE: {} B", out.len());
                    (0x07F1u16, out)
                } else {
                    let key = sma::file_key(kind).unwrap_or_else(|| fail("tipo: dial, agps, font, ui, gps, image o una clave 07NN"));
                    let file = std::fs::read(path).unwrap_or_else(|e| fail(e));
                    if let Some(p) = ops::file_problem(key, &file) {
                        fail(format!("no se envía: {p}"));
                    }
                    (key, file)
                };
                let mut w = open(arg(1), log).await;
                w.session().await.unwrap_or_else(|e| fail(e));
                w.send_file(key, &file, bar).await.unwrap_or_else(|e| fail(e));
                w.disconnect().await;
                eprintln!("\nenviado ({} B a {key:04X})", file.len());
            }
            "crashdump" => {
                let mut w = open(arg(1), log).await;
                let d = ops::crash_dump(&mut w).await.unwrap_or_else(|e| fail(e));
                w.disconnect().await;
                std::fs::write(arg(2), &d).unwrap_or_else(|e| fail(e));
                println!("{} B → {}", d.len(), arg(2));
            }
            "mem" => {
                let region = match arg(2) {
                    "ext" => ops::MEM_EXTERNAL,
                    "int" => ops::MEM_INTERNAL,
                    "ram" => ops::MEM_RAM,
                    o => fail(format!("región {o}: ext, int o ram")),
                };
                let (start, len) = (num(arg(3)), num(arg(4)));
                dump_region(arg(1), log, region, start, len, std::path::Path::new(arg(5))).await;
            }
            "psram" => {
                let tries = pos.get(2).map(|s| num(s)).unwrap_or(1).max(1);
                let mut w = open(arg(1), log).await;
                w.session().await.unwrap_or_else(|e| fail(e));
                // The addresses below are the Thunder V006's.
                let id = w.request(0x023E, sma::OP_READ, &[]).await.unwrap_or_else(|e| fail(e));
                if !sma::printable(&id.data).iter().any(|s| s == "Kronos_Thunder_V006") {
                    fail("no es un Kronos_Thunder_V006: las direcciones no valen para este reloj");
                }
                for i in 0..tries {
                    let h = ops::psram_heap(&mut w).await.unwrap_or_else(|e| fail(e));
                    if h.end == 0 {
                        println!("[{i}] PSRAM {}; heap apagado (enciende la pantalla)", if h.present { "presente" } else { "no detectada" });
                    } else {
                        println!(
                            "[{i}] libre {} B, mínimo {} B; fin {:#09x}; buffers {:#09x} / {:#09x}; bloques vivos {}, reservas {}, liberaciones {}",
                            h.free, h.min_free, h.end, h.slide, h.screen, h.live, h.allocs, h.frees
                        );
                    }
                    if i + 1 < tries {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                }
                w.disconnect().await;
            }
            "xip" => {
                let step: u8 = match arg(2) {
                    "info" => 0,
                    "install" => 1,
                    "run" => 2,
                    o => fail(format!("paso {o}: info, install o run")),
                };
                if step == 2 && !yes {
                    fail("run salta a código en la flash externa: si el chip no lo admite, el reloj puede reiniciarse o colgarse. Repite con --yes");
                }
                let mut w = open(arg(1), log).await;
                w.session().await.unwrap_or_else(|e| fail(e));
                // The probe's addresses are the Thunder V006's.
                let id = w.request(0x023E, sma::OP_READ, &[]).await.unwrap_or_else(|e| fail(e));
                if !sma::printable(&id.data).iter().any(|s| s == "Kronos_Thunder_V006") {
                    fail("no es un Kronos_Thunder_V006");
                }
                let q: &[u8] = if step == 2 { &[2, 0xA5] } else { std::slice::from_ref(&step) };
                let f = w.request(0x07F3, sma::OP_READ, q).await.unwrap_or_else(|e| fail(e));
                w.disconnect().await;
                let d = f.data;
                println!("respuesta: {}", link::hex(&d));
                if d.len() < 2 {
                    fail("el reloj no lleva el mod «xip-probe» (contesta vacío a 07F3)");
                }
                let status = ["bien", "paso desconocido", "el sector no está en blanco", "sfc1 apagado",
                    "la ventana no muestra la sonda", "límites de PC inesperados", "el límite no se deja escribir",
                    "falta la confirmación"]
                    .get(d[0] as usize)
                    .copied()
                    .unwrap_or("?");
                println!("estado {}: {status}", d[0]);
                let word = |i: usize| d.get(2 + 4 * i..6 + 4 * i).map(|b| u32::from_be_bytes(b.try_into().unwrap()));
                if step == 0 && d.len() >= 51 {
                    println!("núcleo {}", word(0).unwrap());
                    for i in 0..3 {
                        println!("límite {i}: {:#010x} .. {:#010x}", word(2 + 2 * i).unwrap(), word(1 + 2 * i).unwrap());
                    }
                    println!("SFC1_CON {:#010x}", word(7).unwrap());
                    println!("sector: {}", ["en blanco", "sonda instalada", "otros datos"].get(d[34] as usize).unwrap_or(&"?"));
                    println!("driver:  {}", link::hex(&d[35..43]));
                    println!("ventana: {}", link::hex(&d[43..51]));
                } else if step == 1 {
                    if let Some(n) = word(0) {
                        println!("sonda de {n} B");
                    }
                } else if step == 2 && d.len() >= 22 {
                    let (inside, outside) = (word(1).unwrap(), word(2).unwrap());
                    println!("núcleo {}; límite que había: {:#010x} .. {:#010x}", word(0).unwrap(), word(3).unwrap(), word(4).unwrap());
                    println!("flash interna: {inside:#010x}\nflash externa: {outside:#010x}");
                    if d[0] == 0 {
                        println!("{}", if inside == outside && inside != 0 { "COINCIDEN: ejecuta desde la flash externa" } else { "NO coinciden" });
                    }
                }
            }
            "apps" => {
                let pkg = (arg(2) == "install").then(|| {
                    let d = std::fs::read(arg(3)).unwrap_or_else(|e| fail(format!("{}: {e}", arg(3))));
                    jlufw::fapp::Package::parse(&d).unwrap_or_else(|e| fail(e))
                });
                if arg(2) == "remove" && !yes {
                    fail("quita la app del reloj (sus datos se pierden). Repite con --yes");
                }
                let mut w = open(arg(1), log).await;
                w.session().await.unwrap_or_else(|e| fail(e));
                // The store's address range is the Thunder V006's.
                let id = w.request(0x023E, sma::OP_READ, &[]).await.unwrap_or_else(|e| fail(e));
                if !sma::printable(&id.data).iter().any(|s| s == "Kronos_Thunder_V006") {
                    fail("no es un Kronos_Thunder_V006");
                }
                let r: Result<(), String> = async {
                    match arg(2) {
                        "mem" => {
                            let m = ops::apps_memory(&mut w).await?;
                            println!("tienda {:#08x}..{:#08x}: {} KB, usados {} KB, libres {} KB", m.store_start, m.store_end, m.size() / 1024, m.used / 1024, m.free() / 1024);
                            println!("mayor app que cabe ahora: {} KB; apps instaladas: {}", m.largest / 1024, m.apps);
                            println!("PSRAM libre {} KB (mínimo {} KB; con la pantalla apagada no se mide); máximo por app {} KB", m.psram_free / 1024, m.psram_min / 1024, m.ram_max / 1024);
                            if m.running {
                                println!("hay una app abierta: instalar y quitar esperan a que se cierre");
                            }
                        }
                        "list" => {
                            let l = ops::apps_list(&mut w).await?;
                            if l.is_empty() {
                                println!("no hay apps instaladas");
                            }
                            for e in l {
                                println!("{:#08x}  {:<12}  id {:#010x}  v{}  {} KB  RAM {} B", e.addr, e.name, e.app_id, e.version, (e.total + 1023) / 1024, e.ram_size);
                            }
                        }
                        "install" => {
                            let p = pkg.as_ref().unwrap();
                            println!("{}: {} B, RAM {} B", p.name(), p.total(), p.ram_size);
                            let a = ops::apps_install(&mut w, p, bar).await?;
                            println!("\ninstalada en {a:#08x}");
                        }
                        "remove" => {
                            ops::apps_remove(&mut w, num(arg(3))).await?;
                            println!("quitada");
                        }
                        "data" => {
                            let d = std::fs::read(arg(4)).map_err(|e| format!("{}: {e}", arg(4)))?;
                            ops::apps_data(&mut w, num(arg(3)), &d, bar).await?;
                            println!("\ndatos enviados ({} B)", d.len());
                        }
                        o => return Err(format!("{o}: mem, list, install, remove o data")),
                    }
                    Ok(())
                }
                .await;
                w.disconnect().await;
                r.unwrap_or_else(|e| fail(e));
            }
            "backup" => {
                let mac = arg(1);
                let dir = std::path::Path::new(arg(2));
                std::fs::create_dir_all(dir).unwrap_or_else(|e| fail(format!("{}: {e}", dir.display())));
                let int_path = dir.join("internal_flash_2mb.bin");
                let ext_path = dir.join("external_flash_16mb.bin");
                eprintln!("[1/3] Volcando flash interna (2 MB)…");
                dump_region(mac, log, ops::MEM_INTERNAL, 0, 0x20_0000, &int_path).await;
                eprintln!("[2/3] Volcando flash externa (16 MB)…");
                dump_region(mac, log, ops::MEM_EXTERNAL, 0, 0x100_0000, &ext_path).await;
                eprintln!("[3/3] Extrayendo y verificando particiones de la flash externa…");
                let ext = std::fs::read(&ext_path).unwrap_or_else(|e| fail(format!("{}: {e}", ext_path.display())));
                extract_external_parts(&ext, dir);
                println!("copia completa lista en {}", dir.display());
            }
            c @ ("update" | "repair") => {
                let (mac, path) = if c == "update" { (Some(arg(1)), arg(2)) } else { (None, arg(1)) };
                let file = std::fs::read(path).unwrap_or_else(|e| fail(e));
                // The model the watch says it is; refused if the file is another model's.
                let mut product = None;
                if let Some(m) = mac {
                    let mut w = open(m, log).await;
                    let r = ops::info(&mut w).await.unwrap_or_else(|e| fail(e));
                    w.disconnect().await;
                    if let Some(b) = r.battery.filter(|b| *b < 20) {
                        fail(format!("batería al {b} %: el reloj se niega por debajo del 20 %"));
                    }
                    product = r.product();
                }
                let app = jlufw_ble::ufw::check(&file, product.as_deref().or(Some(jlufw_ble::ufw::THUNDER))).unwrap_or_else(|e| fail(format!("no se instala: {e}")));
                println!("fichero válido para {}: app.bin de {} B", product.as_deref().unwrap_or(jlufw_ble::ufw::THUNDER), app);
                if !yes {
                    fail("el reloj solo comprueba CRC: un firmware que no arranque no se recupera sin cable. Repite con --yes");
                }
                let r = ops::update(mac, file, product.as_deref(), log, |e| match e {
                    rcsp::Event::Ready => eprintln!("autenticado"),
                    rcsp::Event::Progress(stage, d, t) => {
                        eprint!("\r  {} ", if *stage == 1 { "paso 1/2 cargador " } else { "paso 2/2 firmware " });
                        bar(*d, *t)
                    }
                    rcsp::Event::Reconnect(_) => eprintln!("\nel reloj se reinicia en su cargador; buscándolo…"),
                    rcsp::Event::Done => eprintln!("\ninstalado; el reloj se reinicia"),
                    _ => {}
                })
                .await;
                if let Err(e) = r {
                    fail(format!("{e}\nsi el reloj se quedó en su cargador: jlufw ble repair {path} --yes"));
                }
            }
            o => fail(format!("orden desconocida: {o}\n{USAGE}")),
        }
    });
}
