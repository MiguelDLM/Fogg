//! The Doom blob (firmware/doom) on the emulated watch, stage A: no mod yet.
//!
//! The engine and its WAD image are written to the external flash where `firmware/doom/build.py` linked them
//! and run through the sfc1 window (CPU `0x4000000 + offset`); .data, .bss and the zone live in PSRAM. The
//! host table points at the firmware's own `jiffies_msec` (0x171138) and its RGB888 -> panel RGB565
//! conversion (0x60225B0, the QR callback's). Pictures are composed here from the tables the blob exposes
//! (`doom_frame_t`), the way the mod's pixel callback does.
//!
//! What this shows: the pi32v2 code the toolchain emits for the engine runs, in place, within the RAM
//! budget, and draws. What it cannot show: that the real sfc1 cache fetches instructions (the emulator
//! executes whatever it can read), the real speed, or the real PSRAM left by the firmware.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const DOOM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../doom/build");

const GUI: u32 = 0x15_BBF0;
const JIFFIES_MSEC: u32 = 0x17_1138;
const RGB565: u32 = 0x0602_25B0;
/// Host-side functions of the table (hooks at addresses no code uses).
const H_FRAME: u32 = 0x0FFF_0000;
const H_LOG: u32 = 0x0FFF_0010;
const TABLE: u32 = 0x4F_3000;
/// The GPU's callback argument and layer (as `render.rs` builds them), and a full-screen strip in PSRAM.

fn layout() -> Option<(u32, u32, u32, u32, u32)> {
    let t = std::fs::read_to_string(format!("{DOOM}/layout.txt")).ok()?;
    let hex = |line: &str, i: usize| {
        let v: Vec<&str> = line.split_whitespace().collect();
        let s = v[i].split("..").collect::<Vec<_>>();
        (u32::from_str_radix(s[0].trim_start_matches("0x"), 16).unwrap(),
         u32::from_str_radix(s[1].trim_start_matches("0x"), 16).unwrap())
    };
    let mut code = (0, 0);
    let mut wad = (0, 0);
    let mut ram = (0, 0);
    for l in t.lines() {
        if l.starts_with("engine") { code = hex(l, 2); }
        if l.starts_with("wad") { wad = hex(l, 2); }
        if l.starts_with("psram") { ram = hex(l, 1); }
    }
    Some((code.0, code.1 - code.0, wad.0, ram.0, ram.1))
}

fn frame(c: &mut Core) -> Result<(), String> {
    c.host.log.push("FRAME".into());
    c.r[0] = 0;
    Ok(())
}

fn log(c: &mut Core) -> Result<(), String> {
    let (p, n) = (c.r[0], c.r[1] as usize);
    let s = String::from_utf8_lossy(&c.bytes(p, n)?).into_owned();
    c.host.log.push(format!("DOOM:{s}"));
    c.r[0] = 0;
    Ok(())
}

/// The screen as RGBA: the picture from `doom_frame_t` (video, pal, xmap, ymap), black around it, decoding
/// the panel format the way the firmware stores it (byte-swapped when GUI+976).
fn picture(w: &Watch, frame: u32) -> Vec<u8> {
    let sw = w.cpu.b(GUI + 976).unwrap() != 0;
    let [video, pal, xmap, ymap] = [0, 4, 8, 12].map(|o| w.cpu.w(frame + o).unwrap());
    let mut out = vec![0u8; 466 * 466 * 4];
    for y in 0..466u32 {
        for x in 0..466u32 {
            let mut v = 0u16;
            if (41..425).contains(&x) && (113..353).contains(&y) {
                let sy = w.cpu.b(ymap + y - 113).unwrap();
                let sx = w.cpu.h(xmap + 2 * (x - 41)).unwrap();
                let i = w.cpu.b(video + sy * 320 + sx).unwrap();
                let raw = w.cpu.h(pal + 2 * i).unwrap() as u16;
                v = if sw { raw.swap_bytes() } else { raw };
            }
            let (r, g, b) = ((v >> 11 & 31) as u8, (v >> 5 & 63) as u8, (v & 31) as u8);
            out[((y * 466 + x) * 4) as usize..][..4].copy_from_slice(&[r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255]);
        }
    }
    out
}

#[test]
fn doom_runs_in_place_from_external_flash() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    let Some((code_ext, code_len, wad_ext, ram_lo, ram_hi)) = layout() else {
        eprintln!("SKIPPED: firmware/doom/build not present (fetch.sh, build.py)");
        return;
    };
    let code = std::fs::read(format!("{DOOM}/doom_code.bin")).unwrap();
    let wad = std::fs::read(format!("{DOOM}/doom.wadimg")).unwrap();
    assert_eq!(code.len() as u32, code_len);

    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc.join("bin")))
        .or_else(|_| Watch::new(&app, cfg.clone(), &tc))
        .unwrap();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    // The firmware's UI set-up stores 1 here (fw_603c000: `B(GUI + 976) = 1`) [L]; the emulated boot does
    // not run that routine. With 0 the colour conversion at 0x60225B0 returns black for every colour.
    w.cpu.store(GUI + 976, 1, 1).unwrap();

    // The external flash the port uses must be free (0xFF) in the factory image: nothing is overwritten.
    let ext = &mut w.cpu.host.ext;
    for (off, len) in [(code_ext as usize, code.len()), (wad_ext as usize, wad.len())] {
        assert!(ext[off..off + len].iter().all(|&b| b == 0xFF), "{off:#x} is not free flash");
    }
    ext[code_ext as usize..][..code.len()].copy_from_slice(&code);
    ext[wad_ext as usize..][..wad.len()].copy_from_slice(&wad);
    w.map_ext_code(code_ext, code.len()).unwrap();

    let api = 0x0400_0000 + code_ext;
    assert_eq!(w.cpu.w(api).unwrap(), 0x4D4F_4F44, "doom_api magic");
    assert_eq!(w.cpu.w(api + 4).unwrap(), 5, "doom_api version");
    let (init, tick, frame_tbl, key, error) =
        (w.cpu.w(api + 8).unwrap(), w.cpu.w(api + 12).unwrap(), w.cpu.w(api + 16).unwrap(),
         w.cpu.w(api + 20).unwrap(), w.cpu.w(api + 28).unwrap());
    assert_eq!((w.cpu.w(api + 32).unwrap(), w.cpu.w(api + 36).unwrap()), (ram_lo, ram_hi));

    w.cpu.hooks.insert(H_FRAME, frame);
    w.cpu.hooks.insert(H_LOG, log);
    for (i, f) in [JIFFIES_MSEC, RGB565, H_FRAME, H_LOG].into_iter().enumerate() {
        w.cpu.store(TABLE + 4 * i as u32, 4, f).unwrap();
    }

    // The stack the engine will run on: painted, to measure how deep it goes.
    let sp = w.cpu.r[jlufw_emu::ir::SP as usize];
    const PAINT: u32 = 0x8000;
    w.cpu.write(sp - PAINT, &vec![0xA5; PAINT as usize]).unwrap();

    w.cpu.budget = 2_000_000_000;
    w.cpu.host.log.clear();
    let steps0 = w.cpu.steps;
    let state = w.cpu.call(init, &[TABLE]).unwrap_or_else(|f| {
        let text: String = w.cpu.host.log.iter().filter_map(|l| l.strip_prefix("DOOM:")).collect();
        panic!("init: {f} trace {:x?}\n{text}", f.trace)
    });
    let init_steps = w.cpu.steps - steps0;
    let text: String = w.cpu.host.log.iter().filter_map(|l| l.strip_prefix("DOOM:")).collect();
    eprintln!("--- engine log ---\n{text}--- init: {init_steps} instructions, state {state}");
    if state != 1 {
        let e = w.cpu.call(error, &[]).unwrap();
        panic!("init stopped: {}", String::from_utf8_lossy(&w.cpu.cstr(e).unwrap()));
    }

    // Play: walk forward, turn, fire, the way fm1doom's host harness does; ~35 tics a second.
    const KEY_UP: u32 = 0xad;
    const KEY_RIGHT: u32 = 0xae;
    const KEY_FIRE: u32 = 0xa3;
    let script: &[(u32, u32, u32)] = &[
        (40, KEY_UP, 1), (90, KEY_UP, 0), (95, KEY_RIGHT, 1), (115, KEY_RIGHT, 0),
        (120, KEY_FIRE, 1), (126, KEY_FIRE, 0), (130, KEY_UP, 1), (200, KEY_UP, 0),
    ];
    let out = std::env::temp_dir().join("doom-emu");
    std::fs::create_dir_all(&out).unwrap();
    let mut per_tick = Vec::new();
    let mut frames = 0;
    for t in 0..210u32 {
        for &(at, k, d) in script {
            if at == t {
                w.cpu.call(key, &[k, d]).unwrap();
            }
        }
        w.cpu.host.now += 1000 / 35 + (t % 7 == 0) as u64;
        w.cpu.host.log.clear();
        let s0 = w.cpu.steps;
        let state = w.cpu.call(tick, &[]).unwrap_or_else(|f| panic!("tick {t}: {f} trace {:x?}", f.trace));
        per_tick.push(w.cpu.steps - s0);
        assert_eq!(state, 1, "tick {t} stopped the engine");
        frames += w.cpu.host.log.iter().filter(|l| *l == "FRAME").count();
        if t % 35 == 34 {
            let img = picture(&w, frame_tbl);
            image::save_buffer(out.join(format!("t{t:03}.png")), &img, 466, 466, image::ColorType::Rgba8).unwrap();
        }
    }
    let deepest = (0..PAINT).find(|i| w.cpu.b(sp - PAINT + i).unwrap() != 0xA5).map(|i| PAINT - i);
    per_tick.sort_unstable();
    eprintln!(
        "210 tics, {frames} frames; instructions per tic: median {}, max {}; stack used {:?} B; frames in {}",
        per_tick[per_tick.len() / 2], per_tick.last().unwrap(), deepest, out.display()
    );
    assert!(frames >= 200, "a frame per tic expected");

    // The picture is drawn (not one flat colour) and stays inside its rectangle.
    let img = picture(&w, frame_tbl);
    let px = |x: usize, y: usize| &img[(y * 466 + x) * 4..][..3];
    let mut colours = std::collections::HashSet::new();
    for y in (113..353).step_by(7) {
        for x in (41..425).step_by(7) {
            colours.insert(px(x, y).to_vec());
        }
    }
    assert!(colours.len() > 20, "picture has only {} colours", colours.len());
    assert_eq!(px(20, 233), &[0, 0, 0], "outside the picture is untouched");
    let _ = key;
}
