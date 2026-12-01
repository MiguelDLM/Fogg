//! `jlufw` CLI — inspect, extract and rebuild JieLi `.ufw` firmware.
//!
//! Commands:
//!   jlufw info      <fw.ufw> [--key 0xB165]
//!   jlufw unpack    <fw.ufw> <out_dir> [--key 0xB165]
//!   jlufw pack      <orig.ufw> <edited_dir> <new.ufw> [--key 0xB165]
//!   jlufw detect-key <fw.ufw>
//!
//! If `--key` is omitted, the chip key is auto-detected (falling back to 0xB165).

use std::path::Path;
use std::process::exit;

mod ble_cmd;
mod mod_cmd;
mod uipack_cmd;

use jlufw::{diff_firmwares, pack, DiffRow, DiffStatus, Firmware, UnpackReport};

fn tick(b: bool) -> &'static str {
    if b { "ok" } else { "MISMATCH" }
}

fn parse_key(args: &[String]) -> Option<u16> {
    let i = args.iter().position(|a| a == "--key")?;
    let s = args.get(i + 1)?;
    let s = s.trim();
    let v = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16)
    } else {
        s.parse::<u32>()
    };
    v.ok().map(|v| v as u16)
}

/// Positional args with `--key V` pairs removed.
fn positionals(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if a == "--key" {
            skip = true;
            continue;
        }
        out.push(a.clone());
    }
    out
}

fn resolve_key(fw: &Firmware, args: &[String]) -> u16 {
    parse_key(args).unwrap_or_else(|| fw.chipkey())
}

fn print_report(r: &UnpackReport) {
    println!(
        "UFW: chip={} total_len={:#x} (file {:#x}) entries={} chipkey={:#06x}",
        r.chip, r.total, r.file_len, r.count, r.chipkey
    );
    println!("  header crc {}   list crc {}", tick(r.header_crc_ok), tick(r.list_crc_ok));
    println!("  members:");
    for m in &r.members {
        println!(
            "    [{:>2}] type={:#04x} off={:#09x} len={:>9} crc {:<8} {}",
            "", m.typ, m.off, m.len, tick(m.crc_ok), m.name
        );
    }
    println!("  flash.bin root:");
    for f in &r.flash_files {
        let c = f.crc_ok.map(tick).unwrap_or("-");
        println!("    attr={:#04x} off={:#09x} len={:>9} crc {:<8} {}", f.attr, f.off, f.len, c, f.name);
    }
    println!("  app area @ flash {:#x} (CPU 0x6000000):", r.app_base);
    for f in &r.app_files {
        let c = f.crc_ok.map(tick).unwrap_or("-");
        println!("    attr={:#04x} off={:#09x} len={:>9} crc {:<8} {}", f.attr, f.off, f.len, c, f.name);
    }
}

fn diff(a_path: &str, b_path: &str) {
    let fa = Firmware::open(a_path).unwrap_or_else(|e| fail(e));
    let fb = Firmware::open(b_path).unwrap_or_else(|e| fail(e));
    let rep = diff_firmwares(&fa, &fb).unwrap_or_else(|e| fail(e));
    println!("A {}  chip={} key={:#06x} {} B", a_path, rep.a_chip, rep.a_key, b_path);
    println!("B {}  chip={} key={:#06x}", b_path, rep.b_chip, rep.b_key);
    println!("  total A={:#x}  B={:#x}", rep.a_total, rep.b_total);

    fn print_rows(title: &str, rows: &[DiffRow]) {
        println!("\n[{title}]");
        for r in rows {
            match (r.status, r.a, r.b) {
                (DiffStatus::Same | DiffStatus::Diff, Some(x), Some(y)) => {
                    let tag = if r.status == DiffStatus::Same { "same" } else { "DIFF" };
                    println!(
                        "  {tag:<5} {:<16} A len={:<9} crc={:#06x}   B len={:<9} crc={:#06x}",
                        r.name, x.0, x.1, y.0, y.1
                    );
                }
                (DiffStatus::AOnly, Some(x), None) => {
                    println!("  A-ONLY {:<16} len={} crc={:#06x}", r.name, x.0, x.1);
                }
                (DiffStatus::BOnly, None, Some(y)) => {
                    println!("  B-ONLY {:<16} len={} crc={:#06x}", r.name, y.0, y.1);
                }
                _ => {}
            }
        }
    }

    print_rows("UFW members", &rep.ufw_members);
    print_rows("app area files", &rep.app_files);
}

fn usage() -> ! {
    eprintln!(
        "jlufw — JieLi .ufw firmware tool\n\n\
         USAGE:\n\
         \x20 jlufw info       <fw.ufw> [--key 0xB165]\n\
         \x20 jlufw unpack     <fw.ufw> <out_dir> [--key 0xB165]\n\
         \x20 jlufw pack       <orig.ufw> <edited_dir> <new.ufw> [--key 0xB165]\n\
         \x20 jlufw budget     <fw.ufw> [new_app.bin]\n\
         \x20 jlufw diff       <a.ufw> <b.ufw>\n\
         \x20 jlufw dial       <dial.bin> <out.ppm>      (faithful watchface render)\n\
         \x20 jlufw res        <pack.res> <out_dir>      (extract RU30 UI images)\n\
         \x20 jlufw view       <screen.view> <out.ppm>    (faithful app-screen render)\n\
         \x20 jlufw detect-key <fw.ufw>\n\
         \n\
         \x20 jlufw uipack info    <pack.bin>\n\
         \x20 jlufw uipack extract <pack.bin> <out_dir>            (every image as PNG)\n\
         \x20 jlufw uipack replace <pack.bin> <index> <img.png> <new.bin>\n\
         \x20 jlufw uipack map     <fw.ufw|app.bin> <out_dir> <pack.bin>...   (images this firmware uses)\n\
         \x20 jlufw uipack build   <fw.ufw|app.bin> <new.bin> <pack.bin>...   (pack at this firmware's offsets)\n\
         \n\
         \x20 jlufw fpatch make  <oem.ufw> <fogg.ufw> <variante> <salida.fpatch>   (parche Fogg sin bytes del fabricante)\n\
         \x20 jlufw fpatch apply <oem.ufw> <parche.fpatch> <salida.ufw>\n\
         \x20 jlufw fpatch info  <parche.fpatch>\n\
         \x20 jlufw fapp       <app.fapp> [dirección salida.bin]   (app Fogg: datos; con dirección, lo que se envía por 07F4)\n\
         \n\
         \x20 jlufw mod list   [--mods DIR]\n\
         \x20 jlufw mod build  <oem.ufw> <new.ufw> <mod>... [--set NAME=VALUE]... [--keep EN,ES]\n\
         \x20                  [--mods DIR] [--toolchain DIR]      (compile C mods into the OEM firmware)\n\n{}",
        ble_cmd::USAGE
    );
    exit(2);
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    exit(1);
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() {
        usage();
    }
    let cmd = argv[0].as_str();
    let rest = &argv[1..];
    let pos = positionals(rest);

    match cmd {
        "info" => {
            let fw = Firmware::open(&pos[0]).unwrap_or_else(|e| fail(e));
            let key = resolve_key(&fw, rest);
            let r = fw.analyze(key).unwrap_or_else(|e| fail(e));
            print_report(&r);
        }
        "unpack" => {
            if pos.len() < 2 {
                usage();
            }
            let fw = Firmware::open(&pos[0]).unwrap_or_else(|e| fail(e));
            let key = resolve_key(&fw, rest);
            let r = fw.unpack_to(Path::new(&pos[1]), key).unwrap_or_else(|e| fail(e));
            print_report(&r);
            println!("\nextracted to {}", &pos[1]);
        }
        "pack" => {
            if pos.len() < 3 {
                usage();
            }
            let fw = Firmware::open(&pos[0]).unwrap_or_else(|e| fail(e));
            let key = resolve_key(&fw, rest);
            let res = pack(Path::new(&pos[0]), Path::new(&pos[1]), Path::new(&pos[2]), key)
                .unwrap_or_else(|e| fail(e));
            println!(
                "wrote {} ({} bytes); changed: {}",
                &pos[2],
                res.out_len,
                if res.changed.is_empty() { "nothing".into() } else { res.changed.join(", ") }
            );
            println!("note: tail.bin / blimit.bin copied unchanged (not content integrity; see README)");
        }
        "budget" => {
            let fw = Firmware::open(&pos[0]).unwrap_or_else(|e| fail(e));
            let key = resolve_key(&fw, rest);
            let b = fw.budget(key).unwrap_or_else(|| fail("no app area found"));
            let kib = |n: u32| format!("{} B ({:.1} KiB)", n, n as f64 / 1024.0);
            println!("app.bin code budget (chipkey {:#06x}):", key);
            println!("  slot (max new app.bin) : {}", kib(b.app_slot));
            println!("  used by current app.bin: {}  ({:.1}% full)", kib(b.app_used), b.app_used as f64 * 100.0 / b.app_slot as f64);
            println!("  free padding in slot   : {}", kib(b.app_free));
            println!("  app_area_head declares : {}  (code + internal resources)", kib(b.area_len));
            if let Some(vm) = b.vm_off {
                println!("  VM (user data) at      : {:#x} from 0x6000000", vm);
            }
            if let Some(p) = pos.get(1) {
                match std::fs::metadata(p) {
                    Ok(m) => {
                        let n = m.len() as u32;
                        let fits = n <= b.app_slot;
                        println!("\n  new app.bin '{}': {}", p, kib(n));
                        if fits {
                            println!("  -> FITS. margin {} (pad to slot with 0xFF)", kib(b.app_slot - n));
                        } else {
                            println!("  -> DOES NOT FIT: over by {}. Remove code or re-layout flash.", kib(n - b.app_slot));
                        }
                    }
                    Err(e) => println!("\n  (could not stat {p}: {e})"),
                }
            }
        }
        "dial" => {
            if pos.len() < 2 {
                usage();
            }
            let bytes = std::fs::read(&pos[0]).unwrap_or_else(|e| fail(e));
            let d = jlufw::dial::Dial::parse(&bytes).unwrap_or_else(|| fail("not a recognizable dial .bin"));
            println!("dial: {} layers, screen {}x{}", d.layers.len(), d.screen, d.screen);
            for l in &d.layers {
                println!(
                    "  type={:#04x}{} x={} y={} {}x{} frames={} comp={} pivot=({},{}) decoded={}",
                    l.kind, if l.rgba_fmt { "+A" } else { "" }, l.x, l.y, l.w, l.h, l.frames, l.comp, l.ctx, l.cty, l.imgs.len()
                );
            }
            let img = d.render(10, 8, 30);
            // write PPM (P6, no deps) — opaque RGB
            let mut ppm = format!("P6\n{} {}\n255\n", img.w, img.h).into_bytes();
            for px in img.rgba.chunks(4) {
                ppm.extend_from_slice(&px[0..3]);
            }
            std::fs::write(&pos[1], &ppm).unwrap_or_else(|e| fail(e));
            println!("wrote {} ({}x{} PPM)", &pos[1], img.w, img.h);
        }
        "res" => {
            if pos.len() < 2 {
                usage();
            }
            let bytes = std::fs::read(&pos[0]).unwrap_or_else(|e| fail(e));
            let pack = jlufw::res::ResPack::parse(&bytes).unwrap_or_else(|| fail("not a RU30 .res pack"));
            std::fs::create_dir_all(&pos[1]).ok();
            println!("RU30 pack: {} images", pack.images.len());
            for (n, im) in pack.images.iter().enumerate() {
                // write RGBA PPM-like PAM (P7) for faithfulness incl. alpha
                let mut pam = format!(
                    "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
                    im.w, im.h
                )
                .into_bytes();
                pam.extend_from_slice(&im.img.rgba);
                let p = format!("{}/img_{:03}_{:#010x}.pam", &pos[1], n, im.id);
                let _ = std::fs::write(&p, &pam);
            }
            println!("extracted {} images to {}", pack.images.len(), &pos[1]);
        }
        "view" => {
            if pos.len() < 2 {
                usage();
            }
            let bytes = std::fs::read(&pos[0]).unwrap_or_else(|e| fail(e));
            let img = jlufw::view::decode_view(&bytes).unwrap_or_else(|| fail("not a RU21 .view with a decodable screen image"));
            // composite over white, write PPM
            let mut ppm = format!("P6\n{} {}\n255\n", img.w, img.h).into_bytes();
            for p in img.rgba.chunks(4) {
                let a = p[3] as u32;
                for c in 0..3 {
                    ppm.push(((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8);
                }
            }
            std::fs::write(&pos[1], &ppm).unwrap_or_else(|e| fail(e));
            println!("decoded screen {}x{} -> {}", img.w, img.h, &pos[1]);
        }
        "mod" => mod_cmd::run(rest),
        "ble" => ble_cmd::run(rest),
        "uipack" => uipack_cmd::run(&pos),
        "fpatch" => {
            use jlufw::fpatch;
            let rd = |p: &str| std::fs::read(p).unwrap_or_else(|e| fail(format!("{p}: {e}")));
            match pos.first().map(String::as_str) {
                Some("make") if pos.len() == 5 => {
                    let p = fpatch::make(&rd(&pos[1]), &rd(&pos[2]), &pos[3]).unwrap_or_else(|e| fail(e));
                    let b = p.to_bytes();
                    std::fs::write(&pos[4], &b).unwrap_or_else(|e| fail(e));
                    println!("{}: {} B, {} operaciones, {} B propios (literales); comprobado: reconstruye el mismo .ufw", pos[4], b.len(), p.ops.len(), p.literal_bytes());
                }
                Some("apply") if pos.len() == 4 => {
                    let p = fpatch::Patch::parse(&rd(&pos[2])).unwrap_or_else(|e| fail(e));
                    let out = p.apply(&rd(&pos[1])).unwrap_or_else(|e| fail(e));
                    std::fs::write(&pos[3], &out).unwrap_or_else(|e| fail(e));
                    println!("{}: {} B, SHA-256 {}", pos[3], out.len(), fpatch::hex(&fpatch::sha256(&out)));
                }
                Some("info") if pos.len() == 2 => {
                    let p = fpatch::Patch::parse(&rd(&pos[1])).unwrap_or_else(|e| fail(e));
                    println!("variante {}\noriginal  {}\nresultado {}\napp.bin {} B, {} operaciones, {} B propios",
                        p.name, fpatch::hex(&p.oem_sha256), fpatch::hex(&p.result_sha256), p.app_len, p.ops.len(), p.literal_bytes());
                }
                _ => usage(),
            }
        }
        "fapp" => {
            if pos.is_empty() {
                usage();
            }
            let d = std::fs::read(&pos[0]).unwrap_or_else(|e| fail(format!("{}: {e}", pos[0])));
            let p = jlufw::fapp::Package::parse(&d).unwrap_or_else(|e| fail(e));
            println!(
                "{}: id {:#010x} v{}, imagen {} B ({} B en la tienda), {} reubicaciones, RAM {} B",
                p.name(), p.app_id, p.version, p.image.len(), (p.total() + 0xFFF) & !0xFFF, p.relocs.len(), p.ram_size
            );
            if pos.len() >= 3 {
                let t = pos[1].trim_start_matches("0x");
                let addr = u32::from_str_radix(t, 16).unwrap_or_else(|_| fail(format!("dirección no válida: {}", pos[1])));
                let blob = p.install_blob(addr);
                std::fs::write(&pos[2], &blob).unwrap_or_else(|e| fail(e));
                println!("{} B para {addr:#x} -> {}", blob.len(), pos[2]);
            }
        }
        "diff" => {
            if pos.len() < 2 {
                usage();
            }
            diff(&pos[0], &pos[1]);
        }
        "detect-key" => {
            let fw = Firmware::open(&pos[0]).unwrap_or_else(|e| fail(e));
            match fw.detect_app_and_key() {
                Some((base, k)) => println!("chipkey={k:#06x}  app_base={base:#x}"),
                None => fail("could not detect chip key"),
            }
        }
        "-h" | "--help" | "help" => usage(),
        other => {
            eprintln!("unknown command: {other}");
            usage();
        }
    }
}
