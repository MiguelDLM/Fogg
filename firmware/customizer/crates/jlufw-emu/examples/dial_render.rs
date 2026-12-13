//! dial_render <toolchain> <fw.ufw> <packs dir> <dial.bin> <out.png> [key=value ...]
//!
//! Draws a custom `.bin` dial with the real firmware and saves the frame (466×466 PNG).
//! Keys: `time=YYYY-MM-DDTHH:MM:SS`, `steps`, `hr`, `batt`, `h12=0|1`, `conn=0|1`, `tz=Q`, `zone=Q:Name`
//! (UTC offset and first world-clock city, quarter-hours), `ticks` (ms
//! to run after loading, so animations advance), `mods=a,b` (build these firmware/mods into the app
//! first; the watch then runs 92 s before drawing, past dial-ext's quiet period). Also prints the
//! GPU jobs (source address, position, size) so element placement can be checked without looking at
//! the picture.
use jlufw_emu::watch::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 6 {
        eprintln!("usage: dial_render <toolchain> <fw.ufw> <packs dir> <dial.bin> <out.png> [key=value ...]");
        std::process::exit(2);
    }
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    // mods=a,b: build these firmware/mods into the app first (e.g. mods=dial-ext).
    if let Some(list) = a[6..].iter().find_map(|kv| kv.strip_prefix("mods=")) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mods");
        let tc = std::path::Path::new(&a[1]).parent().and_then(|p| p.parent()).unwrap();
        let tc = jlufw_mods::find_toolchain(tc).expect("pi32v2 toolchain");
        let target = jlufw_mods::Target::load(&root.join("targets/thunder_v006.txt")).unwrap();
        let mods: Vec<_> = list.split(',').map(|m| jlufw_mods::Mod::load(&root.join(m)).unwrap()).collect();
        let work = std::env::temp_dir().join(format!("dial-render-mods-{}", std::process::id()));
        jlufw_mods::build(&mut app, &target, &mods, &["EN".into(), "ES".into()], &tc, &work).unwrap();
        let _ = std::fs::remove_dir_all(&work);
    }
    let packs: Vec<_> = ["G6_v0.2.2"]
        .iter()
        .filter_map(|p| jlufw::uipack::UiPack::open(format!("{}/{p}_UI.bin", a[3])).ok())
        .collect();
    let font = std::fs::read(format!("{}/GoNotoCurrent_4bpp_H51_Font.bin", a[3])).ok();
    let (ext, _) = external_flash(&app, &cfg, &packs.iter().collect::<Vec<_>>(), font.as_deref());
    let dial = std::fs::read(&a[4]).unwrap();
    assert!(dial.len() <= 0xF0000, "dial is {} bytes, the slot holds 983040", dial.len());

    let mut k = Clock { year: 2026, month: 12, day: 12, hour: 20, min: 38, sec: 45 };
    let (mut steps, mut hr, mut batt, mut h12, mut conn, mut ticks) = (8800u32, 72u32, 88u32, 1u32, 1u32, 0u64);
    // World clock: the watch's UTC offset and its first city (quarter-hours), for the second time zone.
    let (mut tz, mut zone_q, mut zone_name) = (4i8, 36i8, String::from("Tokyo"));
    for kv in &a[6..] {
        let (key, v) = kv.split_once('=').expect("key=value");
        match key {
            "time" => {
                let n: Vec<u32> = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
                k = Clock { year: n[0] as u16, month: n[1] as u8, day: n[2] as u8, hour: n[3] as u8, min: n[4] as u8, sec: n[5] as u8 };
            }
            "steps" => steps = v.parse().unwrap(),
            "hr" => hr = v.parse().unwrap(),
            "batt" => batt = v.parse().unwrap(),
            "h12" => h12 = v.parse().unwrap(),
            "conn" => conn = v.parse().unwrap(),
            "ticks" => ticks = v.parse().unwrap(),
            "tz" => tz = v.parse().unwrap(),
            "zone" => {
                let (q, n) = v.split_once(':').expect("zone=Q:Name");
                zone_q = q.parse().unwrap();
                zone_name = n.to_string();
            }
            "mods" => {}
            _ => panic!("unknown key {key}"),
        }
    }

    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    // dial-ext does nothing in its first 90 s after boot (QUIET_MS): wait it out.
    let modded = a[6..].iter().any(|kv| kv.starts_with("mods="));
    w.tick(if modded { 92_000 } else { 2500 }).unwrap();
    if !w.screen_on() {
        w.wake().unwrap();
        w.tick(500).unwrap();
    }
    w.set_steps(steps);
    w.tick(1000).unwrap();
    w.cpu.store(0x15_8058 + 1429, 1, hr).unwrap();
    w.cpu.store(GUI + 4, 1, batt).unwrap();
    w.cpu.store(0x15_8058 + 1062, 1, h12).unwrap();
    w.cpu.store(GUI + 2300, 1, conn).unwrap();
    const CFG: u32 = 0x15_8058;
    w.cpu.store(CFG + 83, 1, tz as u8 as u32).unwrap();
    w.cpu.store(GUI + 684, 4, (tz as i32 * 900_000) as u32).unwrap();
    for (i, (id, q, name)) in [(0x80u8, tz, "Local"), (1, zone_q, zone_name.as_str())].iter().enumerate() {
        let mut item = vec![0u8; 68];
        item[0] = *id;
        item[1] = *q as u8;
        for (k, u) in name.encode_utf16().take(31).enumerate() {
            item[4 + 2 * k..6 + 2 * k].copy_from_slice(&u.to_le_bytes());
        }
        w.cpu.write(CFG + 4338 + 68 * i as u32, &item).unwrap();
    }
    w.cpu.store(CFG + 4882, 1, 2).unwrap();
    // Boot skips the UI set-up that sets GUI+976 = 1; without it the colour converter is wrong.
    w.cpu.store(GUI + 976, 1, 1).unwrap();
    w.cpu.host.ext[EXT_DIAL..EXT_DIAL + dial.len()].copy_from_slice(&dial);
    w.cpu.host.clock = k;
    let mut tm = k.year.to_le_bytes().to_vec();
    tm.extend([k.month, k.day, k.hour, k.min, k.sec, 0]);
    w.cpu.write(0x15_7E48, &tm).unwrap();
    w.use_custom_dial().unwrap();
    if ticks > 0 {
        w.tick(ticks).unwrap();
    }
    w.take_frames();
    w.redraw().unwrap();
    let frames = w.take_frames();
    let frame = frames.last().expect("no frame drawn");
    image::save_buffer(&a[5], frame, 466, 466, image::ColorType::Rgba8).unwrap();
    println!("missing {:x?} unknown {:?}", w.cpu.host.gpu.missing, w.cpu.host.gpu.unknown);
}
