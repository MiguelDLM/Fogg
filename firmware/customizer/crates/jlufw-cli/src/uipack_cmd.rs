//! `jlufw uipack …`: UI resource packs (external-flash image bank).

use std::path::Path;

use jlufw::dial::Image;
use jlufw::fw_ui::scan_external_descriptors;
use jlufw::uipack::{match_descriptors, rebuild_for_firmware, Entry, Quality, UiPack, Want};
use jlufw::Firmware;

use crate::{fail, usage};

fn save_png(path: &Path, img: &Image) {
    image::save_buffer(path, &img.rgba, img.w, img.h, image::ColorType::Rgba8)
        .unwrap_or_else(|e| fail(format!("{}: {e}", path.display())));
}

fn load_image(path: &str) -> Image {
    let i = image::open(path).unwrap_or_else(|e| fail(format!("{path}: {e}"))).to_rgba8();
    Image { w: i.width(), h: i.height(), rgba: i.into_raw() }
}

fn open_pack(path: &str) -> UiPack {
    UiPack::open(path).unwrap_or_else(|e| fail(format!("{path}: {e}")))
}

/// `app.bin` bytes from either a `.ufw` or an already extracted `app.bin`.
fn load_app(path: &str) -> Vec<u8> {
    if path.to_ascii_lowercase().ends_with(".ufw") {
        let fw = Firmware::open(path).unwrap_or_else(|e| fail(e));
        fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap_or_else(|| fail("no app.bin inside"))
    } else {
        std::fs::read(path).unwrap_or_else(|e| fail(e))
    }
}

fn file_name(i: usize, e: &Entry) -> String {
    format!("{i:04}_{:07x}_{}x{}_{:02x}.png", e.off, e.w, e.h, e.kind.code())
}

pub fn run(pos: &[String]) {
    let arg = |i: usize| pos.get(i).map(String::as_str).unwrap_or_else(|| usage());
    match arg(0) {
        "info" => info(&open_pack(arg(1))),
        "extract" => {
            let (p, dir) = (open_pack(arg(1)), Path::new(arg(2)));
            std::fs::create_dir_all(dir).unwrap_or_else(|e| fail(e));
            for (i, e) in p.entries.iter().enumerate() {
                let img = p.image(e).unwrap_or_else(|| fail(format!("image {i} does not decode")));
                save_png(&dir.join(file_name(i, e)), &img);
            }
            println!("extracted {} images to {}", p.entries.len(), dir.display());
        }
        "replace" => {
            let mut p = open_pack(arg(1));
            let i: usize = arg(2).parse().unwrap_or_else(|_| fail("index must be a number"));
            p.replace(i, &load_image(arg(3))).unwrap_or_else(|e| fail(e));
            std::fs::write(arg(4), &p.data).unwrap_or_else(|e| fail(e));
            println!("wrote {} (length and CRC updated)", arg(4));
        }
        "map" => map(&load_app(arg(1)), Path::new(arg(2)), &packs(pos)),
        "build" => {
            let strict = pos.iter().any(|a| a == "--strict");
            let pos: Vec<String> = pos.iter().filter(|a| *a != "--strict").cloned().collect();
            let pos = pos.as_slice();
            let wants = wants(&load_app(arg(1)));
            let packs = packs(pos);
            let first = packs.first().unwrap_or_else(|| usage());
            let refs: Vec<&UiPack> = packs.iter().collect();
            let (out, r) =
                rebuild_for_firmware(&wants, &refs, &first.name, &first.version, &first.build, strict);
            std::fs::write(arg(2), &out.data).unwrap_or_else(|e| fail(e));
            println!(
                "wrote {} ({} B): {} exact, {} similar, {} did not fit, {} missing (of {})",
                arg(2), out.data.len(), r.exact, r.similar, r.too_big, r.missing, wants.len()
            );
            if r.similar + r.too_big + r.missing > 0 {
                println!("NOT flashable: incomplete reconstruction, for simulation and design only.");
            }
        }
        _ => usage(),
    }
}

fn packs(pos: &[String]) -> Vec<UiPack> {
    if pos.len() < 4 {
        usage();
    }
    pos[3..].iter().map(|p| open_pack(p)).collect()
}

fn wants(app: &[u8]) -> Vec<Want> {
    let v: Vec<Want> = scan_external_descriptors(app).iter().map(|d| d.want()).collect();
    if v.is_empty() {
        fail("no UI pack descriptors found in app.bin");
    }
    v
}

fn info(p: &UiPack) {
    println!("UI pack '{}' version {} build {}", p.name, p.version, p.build);
    println!(
        "  {} B, crc {:#06x}: {}",
        p.data.len(),
        p.computed_crc(),
        match p.integrity() {
            Some(true) => "header ok",
            Some(false) => "HEADER MISMATCH",
            None => "header carries no length/CRC",
        }
    );
    println!("  {} images", p.entries.len());
    let gap: usize = p.gaps.iter().map(|g| g.1).sum();
    println!(
        "  {} uncompressed/unindexed regions, {gap} B ({:.1}%)",
        p.gaps.len(),
        gap as f64 * 100.0 / p.data.len() as f64
    );
}

fn map(app: &[u8], dir: &Path, packs: &[UiPack]) {
    let descs = scan_external_descriptors(app);
    let wants: Vec<Want> = descs.iter().map(|d| d.want()).collect();
    let refs: Vec<&UiPack> = packs.iter().collect();
    let m = match_descriptors(&wants, &refs);
    std::fs::create_dir_all(dir).unwrap_or_else(|e| fail(e));
    let mut csv = String::from("descriptor,ext_offset,w,h,kind,size,match,pack,pack_index\n");
    let mut n = [0usize; 4];
    for (d, m) in descs.iter().zip(&m) {
        let (q, pack, idx) = match m {
            Some(m) => {
                let p = &packs[m.pack];
                let e = &p.entries[m.entry];
                if let Some(img) = p.image(e) {
                    save_png(&dir.join(format!("{:06x}_{}x{}.png", d.desc_off, d.w, d.h)), &img);
                }
                let (i, s) = match m.quality {
                    Quality::InPlace => (0, "in-place"),
                    Quality::Exact => (1, "exact"),
                    Quality::Similar => (2, "similar"),
                };
                n[i] += 1;
                (s, p.name.as_str(), m.entry.to_string())
            }
            None => {
                n[3] += 1;
                ("missing", "", String::new())
            }
        };
        csv += &format!(
            "{:#08x},{:#x},{},{},{:#04x},{},{q},{pack},{idx}\n",
            d.desc_off, d.ext_offset, d.w, d.h, d.kind.code(), d.size
        );
    }
    std::fs::write(dir.join("map.csv"), csv).unwrap_or_else(|e| fail(e));
    println!(
        "{} descriptors: {} in place, {} exact, {} similar, {} missing -> {}",
        descs.len(), n[0], n[1], n[2], n[3], dir.display()
    );
}
