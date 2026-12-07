//! End-to-end test of the external-flash static image viewer (`0xF00000` + BLE `07F1`).
//! Sends a real RGB565-RLE image over simulated BLE `07F1`, opens the app replacing Blood
//! Pressure (`0x152598`), verifies rendering on the 466×466 screen and all 5 menu styles.

use jlufw::dial::Image;
use jlufw::uipack::{encode, Kind};
use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const TARGET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/targets/thunder_v006.txt");
const MOD_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mods/static-image");
const CFG: u32 = 0x15_8058;
const GUI: u32 = 0x15_BBF0;
const PKT: u32 = 0x4F_4000;
const MENU_WIN: u32 = 0x15_1F4C;
const BP_WIN: u32 = 0x15_2598;

fn sma_crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in d {
        c ^= b as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    c
}

fn sma_file_block(key: u16, file: &[u8], off: usize) -> Vec<u8> {
    let end = (off + 1018).min(file.len());
    let mut body = vec![(key >> 8) as u8, key as u8, 0x00, 0x00];
    body.extend_from_slice(&(file.len() as u32).to_be_bytes());
    body.extend_from_slice(&(off as u32).to_be_bytes());
    body.extend_from_slice(&file[off..end]);
    let crc = sma_crc16(&body);
    let mut f = vec![0xAB, 0x01];
    f.extend_from_slice(&(body.len() as u16).to_be_bytes());
    f.extend_from_slice(&crc.to_be_bytes());
    f.extend_from_slice(&body);
    f
}

fn capture_tx(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    c.r[0] = 1;
    Ok(())
}

fn build_img1_payload(w: u32, h: u32, rgba: Vec<u8>) -> Vec<u8> {
    let blob = encode(&Image { w, h, rgba }, Kind::Rgb565Rle).unwrap();
    let ks: u32 = (Kind::Rgb565Rle.code() as u32) | ((blob.len() as u32) << 8);
    let mut out = Vec::with_capacity(16 + blob.len());
    out.extend_from_slice(b"IMG1");
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    out.extend_from_slice(&ks.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&blob);
    out
}

#[test]
fn ext_image_receives_over_07f1_and_draws_on_watch() {
    let Ok(fw) = Firmware::open(FW) else {
        eprintln!("SKIPPED: OEM .ufw not present");
        return;
    };
    let Some(tc) = jlufw_mods::find_toolchain(std::path::Path::new(TC)) else {
        eprintln!("SKIPPED: pi32v2 toolchain not present");
        return;
    };
    if !std::path::Path::new(MOD_DIR).join("mod.txt").is_file() {
        eprintln!("SKIPPED: static-image mod not present");
        return;
    }

    let mut app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let target = jlufw_mods::Target::load(std::path::Path::new(TARGET)).unwrap();
    let m = jlufw_mods::Mod::load(std::path::Path::new(MOD_DIR)).unwrap();
    let work = std::env::temp_dir().join(format!("extimg-{}", std::process::id()));
    let rep = jlufw_mods::build(&mut app, &target, &[m], &["EN".into(), "ES".into()], &tc, &work).unwrap();
    eprintln!("static-image mod placed: {:?}, hooks: {}", rep.placed, rep.hooks.len());

    // Prepare synthetic 160x160 checkerboard test image (no external/personal image needed).
    let (iw, ih, rgba) = {
        let mut buf = vec![255u8; 160 * 160 * 4];
        for y in 0..160 {
            for x in 0..160 {
                if ((x / 16) + (y / 16)) % 2 == 0 {
                    let i = (y * 160 + x) * 4;
                    buf[i] = 10;
                    buf[i + 1] = 20;
                    buf[i + 2] = 30;
                }
            }
        }
        (160, 160, buf)
    };
    let file = build_img1_payload(iw, ih, rgba);
    eprintln!("IMG1 payload: {iw}x{ih}, {} B total", file.len());

    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin"))
        .ok()
        .or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())
        .unwrap();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_1044, capture_tx);

    // 0. Query 07FE custom capabilities ("FOGG" + format 2 + CAP_EXT_IMAGE 0x00000002 + Fogg 0.0.0, variant 0 = hand-built).
    {
        let mut body = vec![0x07, 0xFE, 0x10];
        let crc = sma_crc16(&body);
        let mut p = vec![0xAB, 0x01, 0x00, 0x03];
        p.extend_from_slice(&crc.to_be_bytes());
        p.append(&mut body);
        w.cpu.write(PKT, &p).unwrap();
        w.put(GUI + 604, PKT);
        w.cpu.host.log.clear();
        w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
        let tx = w.cpu.host.log.iter().find(|l| l.starts_with("TX07fe:")).expect("07FE reply");
        assert_eq!(tx, "TX07fe:464f4747020000000201d201d20008000000000000", "unexpected 07FE caps: {tx}");
    }

    // 1. Send image block-by-block over BLE key 07F1 (same framing as jlufw ble send 07F1).
    let mut off = 0usize;
    let mut blocks = 0usize;
    while off < file.len() {
        let pkt = sma_file_block(0x07F1, &file, off);
        w.cpu.write(PKT, &pkt).unwrap();
        w.put(GUI + 604, PKT);
        w.cpu.host.log.clear();
        w.cpu.call(0x0604_78D4, &[PKT, pkt.len() as u32]).unwrap();
        let tx = w.cpu.host.log.iter().find(|l| l.starts_with("TX07f1:")).expect("07F1 ack");
        assert!(tx.starts_with("TX07f1:00"), "block at {off} failed: {tx}");
        off = (off + 1018).min(file.len());
        blocks += 1;
    }
    eprintln!("Sent {blocks} BLE blocks over 07F1 ({} B) -> ext flash 0xF00000", file.len());
    assert_eq!(&w.cpu.host.ext[0x00F0_0000..0x00F0_0000 + file.len()], &file[..]);

    // 2. Verify all 5 menu styles render cleanly AND menu_open copied the 80x80 icon to 0xF80000.
    w.cpu.write(CFG + 1077, &[0]).unwrap();
    w.take_frames();
    w.load_window(MENU_WIN).unwrap();
    w.tick(200).unwrap();
    assert!(
        w.cpu.host.ext[0x00F8_0000..0x00F8_0040].iter().any(|&b| b != 0xFF),
        "menu_open must copy 80x80 icon into external flash 0xF80000"
    );
    for style in 0u8..5 {
        assert!(!w.take_frames().is_empty(), "menu style {style} must render");
        if style < 4 {
            w.key(21, 6).unwrap();
            w.tick(200).unwrap();
        }
    }

    // 3. Open our image app (slot 3 -> 0x152598), check white border and non-white image content.
    w.cpu.write(CFG + 1077, &[0]).unwrap();
    w.load_window(MENU_WIN).unwrap();
    w.tick(150).unwrap();
    w.open_item(Menu::Main, 3).unwrap();
    w.tick(400).unwrap();
    assert_eq!(w.window(), BP_WIN);
    let frames = w.take_frames();
    assert!(!frames.is_empty());
    let last = frames.last().unwrap();
    // Corner (10, 10) must be white (quiet zone).
    let corner = &last[(10 * 466 + 10) * 4..][..3];
    assert!(corner[0] > 240 && corner[1] > 240 && corner[2] > 240, "expected white border, got {corner:?}");
    // Inside the centered image region, there must be dark/colored pixels from the decoded image.
    let mut non_white = 0usize;
    for y in 120..346 {
        for x in 120..346 {
            let p = &last[(y * 466 + x) * 4..][..3];
            if p[0] < 200 || p[1] < 200 || p[2] < 200 {
                non_white += 1;
            }
        }
    }
    eprintln!("Rendered image non-white pixels in center: {non_white}");
    assert!(non_white > 1000, "image did not draw in center (non_white={non_white})");

    // 4. Back key returns to main menu.
    w.key(21, 1).unwrap();
    w.tick(300).unwrap();
    assert_eq!(w.window(), MENU_WIN);
}
