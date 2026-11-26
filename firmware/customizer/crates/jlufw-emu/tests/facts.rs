//! Every claim of `firmware/docs/` that can be executed, executed.

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const CFG: u32 = 0x15_8058;
const PKT: u32 = 0x4F_4000;

fn bare() -> Option<(Watch, Vec<u8>, Vec<(String, Vec<u8>)>)> {
    let fw = Firmware::open(FW).ok()?;
    let tc = std::fs::read_dir(TC).ok()?.flatten().map(|e| e.path().join("pi32v2/bin")).find(|p| p.is_dir())?;
    let app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
    let cfg = fw.config_items(fw.chipkey());
    let w = Watch::new(&app, cfg.clone(), &tc).unwrap();
    Some((w, app, cfg))
}

macro_rules! watch {
    () => {
        watch!(Clock::default())
    };
    ($clock:expr) => {{
        let Some((mut w, app, cfg)) = bare() else { return };
        w.cpu.host.clock = $clock;
        let (ext, _) = external_flash(&app, &cfg, &[], None);
        w.boot(ext, true).unwrap();
        w.tick(1500).unwrap();
        w.cpu.hooks.insert(0x0600_1044, reply);
        w
    }};
}

fn reply(c: &mut Core) -> Result<(), String> {
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    let s = b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    c.host.log.push(format!("TX{:04x}:{s}", c.r[1] & 0xFFFF));
    c.r[0] = 1;
    Ok(())
}

/// Send one frame to the firmware's dispatcher; the payload of its answer, in hex.
fn send(w: &mut Watch, key: u16, flag: u8, data: &[u8]) -> String {
    let len = data.len() as u16 + 3;
    let mut p = vec![0xAB, 1];
    p.extend(len.to_be_bytes());
    p.extend([0, 0]);
    p.extend(key.to_be_bytes());
    p.push(flag);
    p.extend(data);
    w.cpu.write(PKT, &[0xEE; 400]).unwrap(); // whatever the buffer held before
    w.cpu.write(PKT, &p).unwrap();
    w.cpu.host.log.clear();
    w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
    let t = format!("TX{key:04x}:");
    w.cpu.host.log.iter().find_map(|l| l.strip_prefix(&t).map(str::to_string)).unwrap_or_default()
}

#[test]
fn replies_match_a_real_watch() {
    // READ sweep of a Kronos Thunder, 2026-08-26 (docs/protocols/19): settings never touched by the phone.
    let mut w = watch!();
    for (k, v) in [
        (0x0204, "000006"),
        (0x0207, "00002710"),
        (0x020B, "01"),
        (0x0217, "000001"),
        (0x0218, "d0d0d000"),
        (0x0225, "01090015003c"),
        (0x023A, "00000fa0"),
        (0x023B, "01e0"),
        (0x0249, "0000000000000000"),
        (0x024E, "0000ffffffffffffffffffffffffffffffffffff"),
        (0x0263, "01"),
    ] {
        assert_eq!(send(&mut w, k, 0x10, &[]), v, "{k:04x}");
    }
    // Same list of languages (the first byte is the current one).
    assert!(send(&mut w, 0x024F, 0x10, &[]).ends_with("00000000120104051016171 81b1c1d1e24252829303100".replace(' ', "").as_str()));
    // Not implemented on the watch either.
    for k in [0x0237, 0x0254, 0x0255, 0x0268, 0x026A, 0x0270, 0x0278, 0x040B, 0x040E, 0x040F] {
        assert_eq!(send(&mut w, k, 0x10, &[]), "", "{k:04x}");
    }
}

#[test]
fn capability_block_answers_0301() {
    let mut w = watch!();
    let r = send(&mut w, 0x0301, 0x10, &[]);
    assert_eq!(r.len(), 2 * 177);
    // Health keys this watch says it has. 0x0506 is not one of them.
    assert!(r.starts_with("00ffffffff05ff05020503050405 0d05070505050e0509050b00".replace(' ', "").as_str()), "{r}");
    assert!(r.contains("0903fa63"), "AGPS type 9, I/O buffer 1018, watch face type 99");
}

#[test]
fn blood_pressure_is_pulse_and_seconds() {
    for hour in [0u32, 7, 12, 17] {
        for sec in [0i32, 13, 31, 47, 59] {
            for hr in [60i32, 72, 95, 120] {
                let Some((mut w, ..)) = bare() else { return };
                w.cpu.call(0x0601_3FAE, &[]).unwrap();
                let i16_at = |w: &Watch, o: u32| w.cpu.h(GUI + o).unwrap() as u16 as i16 as i32;
                let (mut fast, mut slow) = (i16_at(&w, 470), i16_at(&w, 472));
                assert_eq!((fast, slow), (75, 75));
                let ts = 1_699_920_000 + hour * 3600 + 2400 + sec as u32;
                for _ in 0..150 {
                    w.cpu.call(0x0602_3292, &[hr as u32, ts, 0x4F2000, 0x4F2002, 0x4F2004, 0x4F2006, 0x4F2008]).unwrap();
                    if (61..=99).contains(&hr) {
                        fast = (7 * fast + hr) >> 3;
                        slow = (15 * slow + hr) >> 4;
                    }
                }
                let j = i16_at(&w, 482);
                let rs = (sec >> 2) + 40 - sec % 11 + fast;
                let rd = sec / 3 - sec % 16 + slow;
                let mut sbp = (rs + ((105 - rs) >> 1)).clamp(90, 170);
                let dbp = (rd + ((80 - rd) >> 1)).clamp(60, 100);
                if sbp - dbp <= 30 {
                    sbp = dbp + 30;
                }
                let got = (w.cpu.h(0x4F2002).unwrap() as i32, w.cpu.h(0x4F2004).unwrap() as i32);
                assert_eq!(got, (sbp - 10 + 2 * j, dbp - 5 + j), "{hour} h {sec} s {hr} bpm");
                assert_eq!(w.cpu.h(0x4F2008).unwrap(), 0, "ready after 150 samples");
            }
        }
    }
}

#[test]
fn stress_is_a_line_on_the_pulse() {
    let Some((mut w, ..)) = bare() else { return };
    for hr in 30..=200u8 {
        let want = (hr.min(150) as i32 * 8 / 10 - 22 + 0).clamp(10, 99);
        let got = w.stress_for(hr).unwrap().unwrap() as i32;
        assert!((got - want).abs() <= 1, "{hr} bpm: {got} vs {want}");
    }
}

#[test]
fn distance_and_calories() {
    let mut w = watch!();
    for steps in [1000u32, 6420, 12_345] {
        w.set_steps(steps);
        w.tick(1100).unwrap();
        assert_eq!(w.get(CFG + 1420), steps * 170 * 48 / 10_000, "metres");
        assert_eq!(w.get(CFG + 1424), steps * 60 * 59 / 10 / 10, "calories");
    }
}

#[test]
fn software_pedometer_counts_walking() {
    let mut w = watch!();
    w.tick(10_000).unwrap();
    assert_eq!(w.get(0x16_597C), 0, "still");
    w.cpu.host.motion.cadence = 2.0;
    w.tick(60_000).unwrap();
    let n = w.get(0x16_597C);
    assert!((95..=120).contains(&n), "{n} of 120 steps");
}

#[test]
fn hour_format_0_is_24h() {
    let mut w = watch!();
    for (v, hours) in [(0u8, 24), (1, 12)] {
        send(&mut w, 0x020E, 0, &[v]);
        assert_eq!(w.cpu.b(CFG + 1062).unwrap(), v as u32);
        assert_eq!(w.cpu.call(0x0607_4B18, &[]).unwrap(), hours, "hours offered by the alarm picker");
    }
}

#[test]
fn short_weather_frame_overreads() {
    let mut w = watch!();
    let mut v2 = vec![26, 11, 25, 12, 0, 0];
    v2.extend([b'M'; 66]);
    v2.extend(1..=20u8);
    send(&mut w, 0x040C, 0, &v2);
    assert_eq!(w.cpu.bytes(CFG + 6028, 92).unwrap(), v2);
    send(&mut w, 0x0404, 0, &[0xA5; 16]);
    let m = w.cpu.bytes(CFG + 6028, 92).unwrap();
    assert_eq!(&m[..16], &[0xA5; 16]);
    assert!(m[16..].iter().all(|&b| b == 0xEE), "rest comes from past the end of the frame");
}

#[test]
fn file_transfers() {
    let file = |size: u32, off: u32, n: usize| {
        let mut d = vec![0u8];
        d.extend(size.to_be_bytes());
        d.extend(off.to_be_bytes());
        d.extend(vec![0xAA; n]);
        d
    };
    let code = |w: &mut Watch, k: u16, d: &[u8]| send(w, k, 0, d)[..2].to_string();
    for (k, max) in [(0x0701, 0xF_0000u32), (0x0702, 0x8_0000), (0x0704, 0x4000), (0x0708, 0x1_4000), (0x070E, 0x5_6000)] {
        let mut w = watch!();
        assert_eq!(code(&mut w, k, &file(max + 1, 0, 4)), "12", "{k:04x}: too big");
        assert_eq!(code(&mut w, k, &file(max, 0, 4)), "00", "{k:04x}");
    }
    let mut w = watch!();
    for k in [0x0706, 0x0707, 0x0709, 0x070B, 0x070C, 0x070D, 0x070F] {
        assert_eq!(code(&mut w, k, &file(100, 0, 4)), "11", "{k:04x}: not accepted");
    }
    // Blocks of 1018 bytes, in order; a repeat is acknowledged without writing, up to a point.
    let mut w = watch!();
    assert_eq!(code(&mut w, 0x0701, &file(5000, 0, 1018)), "00");
    assert_eq!(code(&mut w, 0x0701, &file(5000, 1018, 1018)), "00");
    assert_eq!(code(&mut w, 0x0701, &file(5000, 4000, 1000)), "13", "gap");
}

#[test]
fn a_downloaded_dial_is_number_7() {
    let mut w = watch!();
    assert_eq!((w.get(CFG + 1332), w.get(CFG + 1336)), (7, 0));
    let mut d = vec![0u8];
    d.extend(200u32.to_be_bytes());
    d.extend(0u32.to_be_bytes());
    d.extend([0u8; 200]);
    send(&mut w, 0x0701, 0, &d);
    assert_eq!((w.get(CFG + 1332), w.get(CFG + 1336)), (8, 7), "8 dials, the new one selected");
    assert_eq!(&w.cpu.host.ext[EXT_DIAL..EXT_DIAL + 200], &[0; 200], "always at the same place");
}

#[test]
fn workouts_share_a_store_with_an_old_key() {
    let mut w = watch!();
    let mut add = |w: &mut Watch| {
        for n in 1..=3u8 {
            let mut r = [n | 0x80; 128];
            r[..48].fill(n);
            w.cpu.write(0x4F_5000, &r).unwrap();
            w.cpu.call(0x0600_4792, &[0x15_4688 + 200, 0x4F_5000]).unwrap();
        }
    };
    add(&mut w);
    // The old key hands out the same 128-byte records in 48-byte pieces, 64 bytes apart: one piece
    // in two is the head of a record (same layout), the other is the middle of it.
    let old = send(&mut w, 0x0506, 0x10, &[]);
    let heads: Vec<&str> = (0..old.len() / 96).map(|i| &old[96 * i..96 * i + 2]).collect();
    assert_eq!(heads, ["01", "81", "02", "82", "03", "83"]);
    send(&mut w, 0x0506, 0x30, &[]);
    assert_eq!(send(&mut w, 0x050E, 0x10, &[]), "", "and confirming it empties the new key");
    // The other way round nothing is lost.
    add(&mut w);
    assert_eq!(send(&mut w, 0x050E, 0x10, &[]).len(), 2 * 384);
    send(&mut w, 0x050E, 0x30, &[]);
    assert_eq!(send(&mut w, 0x0506, 0x10, &[]), "");
}

#[test]
fn raw_sleep_is_readable() {
    let mut w = watch!();
    w.sleep_night(&(0..900).map(|m| if (180..660).contains(&m) { 0 } else { 30 }).collect::<Vec<_>>()).unwrap();
    let r = send(&mut w, 0x02FE, 0x10, &[]);
    assert_eq!(r.len(), 1800);
    assert_eq!(&r[2..6], "1e1e", "one byte a minute from 20:00 (the first goes to starting up)");
    assert_eq!(&r[2 * 300..2 * 300 + 4], "0000");
}

#[test]
fn factory_test_works_without_a_session() {
    let mut w = watch!();
    assert_eq!(send(&mut w, 0x0609, 0, &[1]), "01000006", "firmware version");
    assert_eq!(send(&mut w, 0x0609, 0, &[2]), "02000001", "UI pack version");
}

#[test]
fn notification_switches() {
    let mut w = watch!();
    // Written most significant byte first, read back least significant first.
    send(&mut w, 0x0214, 0, &[0x00, 0x00, 0x00, 0x40]);
    assert_eq!(w.get(CFG + 1432), 0x40, "bit 6 alone");
    assert_eq!(send(&mut w, 0x0214, 0x10, &[]), "40000000");
    // Bit n+1 belongs to entry n of this table of (iOS, Android) identifiers.
    let name = |w: &Watch, n: u32, os: u32| {
        let p = w.get(0x060F_CEF8 + 8 * n + 4 * os);
        String::from_utf8(w.cpu.cstr(p).unwrap()).unwrap()
    };
    assert_eq!(name(&w, 0, 1), "com.android.mobilephone");
    assert_eq!(name(&w, 5, 1), "com.whatsapp");
    assert_eq!(name(&w, 16, 1), "org.telegram.messenger");
}

thread_local!(static JOBS: std::cell::RefCell<Vec<Task>> = const { std::cell::RefCell::new(Vec::new()) });

fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}

#[test]
fn dial_elements_the_editor_does_not_know() {
    let dial = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../AM05_Kronos Thunder_7242.bin");
    let (Some((mut w, app, cfg)), Ok(mut d)) = (bare(), std::fs::read(dial)) else { return };
    let item = |d: &[u8], i: usize| (4 + 20 * i, d[4 + 20 * i + 14], d[4 + 20 * i + 15] & 0x7F);
    // Any strip of ten digits will do.
    let n = d[2] as usize;
    let i = (0..n).find(|&i| item(&d, i).1 == 10).expect("a strip of digits");
    let at = item(&d, i).0;
    let u32_at = |d: &[u8], o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let base = u32_at(&d, at);
    let idx = u16::from_le_bytes(d[at + 4..at + 6].try_into().unwrap()) as usize;
    let frame = |d: &[u8], k: usize| base + (0..k).map(|j| u32_at(d, 4 + 20 * n + 4 * (idx + j))).sum::<u32>();
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_AE68, record);
    w.cpu.store(CFG + 1062, 1, 0).unwrap(); // 24 h
    let tm = [0xEAu8, 7, 11, 25, 17, 48, 36, 0];
    w.cpu.write(0x15_7E48, &tm).unwrap();
    // Tens and units of hour and minute, one picture each.
    for (ty, digit) in [(0x27u8, 1usize), (0x28, 7), (0x29, 4), (0x2A, 8)] {
        d[at + 15] = d[at + 15] & 0x80 | ty;
        w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(&d);
        w.use_custom_dial().unwrap();
        JOBS.with(|j| j.borrow_mut().clear());
        w.redraw().unwrap();
        let want = EXT_WINDOW + EXT_DIAL as u32 + frame(&d, digit);
        JOBS.with(|j| {
            let j = j.borrow();
            let srcs: Vec<String> = j.iter().map(|t| format!("{:x}", t.w(88))).collect();
            assert!(j.iter().any(|t| t.w(88) == want), "type {ty:#x}: {want:x} not in {srcs:?}");
        });
    }
}

/// A dial of one element: `frames` blank 8×8 pictures under `ty`, at (100, 100).
fn one_element(ty: u8, frames: u8, b16: u8, b17: u8, b18: u8, b19: u8) -> Vec<u8> {
    let mut d = vec![0, 0, 1, 2];
    let head = 4 + 20 + 4 * frames as u32;
    d.extend(head.to_le_bytes());
    for v in [0u16, 8, 8, 100, 100] {
        d.extend(v.to_le_bytes());
    }
    d.extend([frames, ty, b16, b17, b18, b19]);
    d.extend((0..frames).flat_map(|_| 128u32.to_le_bytes())); // 8 × 8 × RGB565
    d.extend(vec![0x5A; 128 * frames as usize]);
    d
}

/// Which frame each drawn picture of that dial is, and where.
fn drawn(w: &mut Watch, d: &[u8]) -> Vec<(u32, i32)> {
    w.cpu.host.ext[EXT_DIAL..EXT_DIAL + d.len()].copy_from_slice(d);
    w.use_custom_dial().unwrap();
    frames_now(w, d)
}

fn frames_now(w: &mut Watch, d: &[u8]) -> Vec<(u32, i32)> {
    JOBS.with(|j| j.borrow_mut().clear());
    w.redraw().unwrap();
    let base = EXT_WINDOW + EXT_DIAL as u32 + u32::from_le_bytes(d[4..8].try_into().unwrap());
    JOBS.with(|j| {
        let j = j.borrow();
        j.iter().filter(|t| t.w(88) >= base && t.w(88) < base + 128 * 64).map(|t| ((t.w(88) - base) / 128, t.s(4))).collect()
    })
}

macro_rules! dial_watch {
    () => {{
        // Wednesday
        let mut w = watch!(Clock { year: 2026, month: 11, day: 25, hour: 17, min: 48, sec: 0 });
        w.cpu.hooks.insert(0x0600_AE68, record);
        w
    }};
}

#[test]
fn dial_weekday_starts_on_sunday() {
    let mut w = dial_watch!();
    assert_eq!(drawn(&mut w, &one_element(0x0D, 7, 9, 0, 0, 0))[0].0, 3, "Wednesday is the fourth picture");
}

#[test]
fn dial_animation_period_is_in_20_ms() {
    let mut w = dial_watch!();
    let d = one_element(0x17, 10, 9, 0, 10, 0);
    drawn(&mut w, &d);
    w.cpu.call(0x0606_2BEA, &[]).unwrap(); // what selecting a dial does
    assert_eq!(w.get(GUI + 607 * 4), 200, "byte 18 = 10 redraws every 200 ms");
}

#[test]
fn dial_goal_texts_and_gauges() {
    let mut w = dial_watch!();
    let frames = |v: Vec<(u32, i32)>| v.into_iter().map(|f| f.0).collect::<Vec<_>>();
    w.put(CFG + 1416, 6420);
    w.put(CFG + 84, 10_000);
    w.put(CFG + 1420, 5238);
    w.put(CFG + 5940, 4000);
    w.put(CFG + 1424, 227_268);
    w.put(CFG + 5936, 300_000);
    assert_eq!(frames(drawn(&mut w, &one_element(0x22, 11, 9, 0, 0, 0))), [6, 4, 2, 0, 10, 1, 0, 0, 0, 0], "6420/10000");
    assert_eq!(frames(drawn(&mut w, &one_element(0x24, 11, 9, 0, 0, 0))), [2, 2, 7, 10, 3, 0, 0], "227/300");
    assert_eq!(frames(drawn(&mut w, &one_element(0x23, 12, 9, 0, 0, 0))), [5, 10, 2, 11, 4, 10, 0], "5.2/4.0");
    assert_eq!(frames(drawn(&mut w, &one_element(0x1E, 11, 9, 0, 0, 0))), [6], "64 % of steps");
    assert_eq!(frames(drawn(&mut w, &one_element(0x1F, 11, 9, 0, 0, 0))), [10], "distance goal passed");
    assert_eq!(frames(drawn(&mut w, &one_element(0x20, 11, 9, 0, 0, 0))), [7], "75 % of calories");
    for (bpm, want) in [(50u32, 0), (60, 0), (85, 5), (110, 10), (200, 10)] {
        w.cpu.store(CFG + 1429, 1, bpm).unwrap();
        assert_eq!(frames(drawn(&mut w, &one_element(0x21, 11, 9, 0, 0, 0))), [want], "{bpm} bpm");
    }
    w.cpu.store(CFG + 72, 1, 1).unwrap();
    assert_eq!(frames(drawn(&mut w, &one_element(0x25, 2, 9, 0, 0, 0))), [1], "imperial unit");
}

#[test]
fn dial_weather_elements() {
    let mut w = dial_watch!();
    let frames = |v: &[(u32, i32)]| v.iter().map(|f| f.0).collect::<Vec<_>>();
    // Today's weather and a week's forecast, as the app sends them.
    let w2 = |cur: i8, hi: i8, lo: i8, code: u8| {
        let mut v = vec![cur as u8, hi as u8, lo as u8, code, 0, 12, 55, 10, 3, 2, 0, 7, 58, 0, 17, 52, 0, 41, 0, 0];
        v.truncate(20);
        v
    };
    let mut rt = vec![26, 11, 25, 17, 48, 0];
    rt.extend([0; 66]);
    let mut fc = rt.clone();
    rt.extend(w2(-4, 18, 7, 2));
    for i in 0..7 {
        fc.extend(w2(0, 18 - i, 7 - i, 1 + i as u8));
    }
    send(&mut w, 0x040C, 0, &rt);
    send(&mut w, 0x040D, 0, &fc);
    w.tick(1200).unwrap();
    w.cpu.write(0x15_7E48, &[0xEA, 7, 11, 25, 17, 48, 36, 0]).unwrap();
    assert_eq!(drawn(&mut w, &one_element(0x19, 22, 9, 0, 0, 0)), [(2, 100)], "condition code is the frame");
    assert_eq!(frames(&drawn(&mut w, &one_element(0x1A, 12, 9, 0, 0, 0))), [10, 4, 11], "-4 and the degree sign");
    // Forecast: byte 16 columns between the margins of bytes 18 and 19, whatever x says. Today first.
    assert_eq!(drawn(&mut w, &one_element(0x1B, 22, 3, 0, 50, 50)), [(1, 107), (2, 229), (3, 351)]);
    assert_eq!(frames(&drawn(&mut w, &one_element(0x1C, 12, 3, 0, 50, 50))), [1, 8, 11, 1, 7, 11, 1, 6, 11], "maxima");
    assert_eq!(frames(&drawn(&mut w, &one_element(0x1D, 7, 3, 0, 50, 50))), [3, 4, 5], "from Sunday");
    assert_eq!(frames(&drawn(&mut w, &one_element(0x1D, 8, 3, 0, 50, 50))), [0, 5, 6], "'today' first, then Sunday at 1");
    assert_eq!(frames(&drawn(&mut w, &one_element(0x26, 11, 9, 0, 0, 0))), [7, 4, 10], "74 %");
}

#[test]
fn the_watch_filter_only_touches_calls() {
    let shown = |mask: u32, category: u8, package: &str| -> Option<bool> {
        let (mut w, app, cfg) = bare()?;
        let (ext, _) = external_flash(&app, &cfg, &[], None);
        w.boot(ext, true).unwrap();
        w.tick(2500).unwrap();
        w.cpu.hooks.insert(0x0600_1044, reply);
        w.put(CFG + 1432, mask);
        let mut d = vec![category, 26, 11, 25, 10, 8, 0];
        for s in [package, "Title"] {
            let mut f = s.as_bytes().to_vec();
            f.resize(32, 0);
            d.extend(f);
        }
        d.extend(b"Hello\0");
        send(&mut w, 0x0401, 0, &d);
        w.tick(1500).unwrap();
        Some(w.window() != 0x15_20EC)
    };
    if bare().is_none() {
        return;
    }
    assert_eq!(shown(0, 127, "com.whatsapp"), Some(true), "messages always pass");
    assert_eq!(shown(0, 1, "com.whatsapp"), Some(false), "a call with its bit off does not");
    assert_eq!(shown(0x40, 1, "com.whatsapp"), Some(true));
    assert_eq!(shown(0, 1, "com.google.android.dialer"), Some(true), "nor is an unknown app filtered");
}

#[test]
fn a_workout_driven_by_the_phone() {
    let mut w = watch!();
    let state = |w: &Watch| w.get(SYS + 10644);
    let sent = |w: &Watch, k: &str| w.cpu.host.log.iter().any(|l| l.starts_with(k));
    send(&mut w, 0x0604, 0, &[7, 1]);
    w.tick(1000).unwrap();
    assert_eq!((state(&w), w.get(SYS + 10632), w.window()), (1, 7, 0x15_2154), "running, sport 7");
    w.cpu.host.log.clear();
    w.tick(20_000).unwrap();
    assert!(sent(&w, "TX0224:") && w.cpu.host.log.iter().any(|l| l.starts_with("TX0224:") && &l[15..17] == "48"), "pulse 72 pushed");
    // steps, metres, kcal, seconds, cadence, altitude, pressure, pace, speed; little endian
    let mut d = Vec::new();
    for v in [480u32, 700, 40] {
        d.extend(v.to_le_bytes());
    }
    for v in [240u16, 120, 650, 940] {
        d.extend(v.to_le_bytes());
    }
    d.extend([0; 8]);
    send(&mut w, 0x0223, 0, &d);
    assert_eq!((w.get(SYS + 10672), w.get(SYS + 10676), w.get(SYS + 10680)), (480, 700, 40_000));
    assert_eq!(w.get(SYS + 10652), 240_000, "ms");
    send(&mut w, 0x0604, 0, &[7, 4]);
    w.tick(500).unwrap();
    assert_eq!(state(&w), 1, "cannot stop while running");
    send(&mut w, 0x0604, 0, &[7, 3]);
    w.tick(500).unwrap();
    assert_eq!(state(&w), 3, "paused");
    send(&mut w, 0x0604, 0, &[7, 2]);
    w.tick(500).unwrap();
    assert_eq!(state(&w), 5, "resumed");
    w.cpu.host.log.clear();
    w.key(21, 1).unwrap();
    w.tick(500).unwrap();
    assert!(sent(&w, "TX0604:0703"), "paused on the watch: it tells the phone");
    send(&mut w, 0x0604, 0, &[7, 4]);
    w.tick(1000).unwrap();
    assert_eq!(state(&w), 4, "stopped");
    assert_eq!(send(&mut w, 0x050E, 0x10, &[]), "", "and it leaves no record on the watch");
}

#[test]
fn power_off_takes_a_zero() {
    let mut w = watch!();
    assert_eq!(send(&mut w, 0x0222, 0, &[1]), "", "acknowledged and ignored");
    assert_eq!(send(&mut w, 0x0222, 0, &[0]), "00", "accepted");
}

fn uart(c: &mut Core) -> Result<(), String> {
    let v = c.bytes(c.r[0], c.r[1] as usize)?;
    c.host.log.push(format!("UART{}", String::from_utf8_lossy(&v)));
    Ok(())
}

#[test]
fn the_phone_position_goes_to_the_gps_chip() {
    let mut w = watch!();
    w.cpu.hooks.insert(0x0601_B624, uart);
    let mut d = Vec::new();
    d.extend((-100.5f32).to_le_bytes());
    d.extend(20.25f32.to_le_bytes());
    d.extend(1000i16.to_le_bytes());
    send(&mut w, 0x0220, 0, &d);
    w.cpu.host.log.clear();
    w.cpu.call(0x0601_B792, &[16]).unwrap();
    assert!(w.cpu.host.log.iter().any(|l| l.starts_with("UART$AIDPOS,2015.000000,N,10030.000000,W,1000")), "{:?}", w.cpu.host.log);
}

#[test]
fn satellite_data_in_another_format_gives_nothing() {
    let mut w = watch!();
    w.cpu.hooks.insert(0x0601_B624, uart);
    for constellation in [0, 3, 5] {
        w.cpu.host.log.clear();
        w.cpu.call(0x0602_CCF8, &[constellation, 0x4301D]).unwrap();
        let sent: Vec<_> = w.cpu.host.log.iter().filter(|l| l.starts_with("UART")).collect();
        assert_eq!(sent, ["UART$AIDINFO\r\n"], "no ephemerides");
    }
}

#[test]
fn a_dial_needs_no_preamble_and_the_old_one_overwrote_settings() {
    let mut w = watch!();
    let file = [0u8, 0, 0, 0].repeat(300);
    let mut q = vec![0u8];
    q.extend((file.len() as u32).to_be_bytes());
    q.extend(0u32.to_be_bytes());
    q.extend(&file[..1018]);
    assert_eq!(&send(&mut w, 0x0701, 0, &q)[..2], "00", "the first block is taken as is");
    send(&mut w, 0x0202, 0, &[4]);
    assert_eq!(w.cpu.b(CFG + 83).unwrap(), 4, "time zone");
    send(&mut w, 0x021A, 0, &[0, 10, 0, 2, 3, 48, 0, 0, 5, 28]);
    assert_eq!(w.cpu.b(CFG + 1061).unwrap(), 28, "period tracking");
}

#[test]
fn sms_replies_take_create_and_five_at_most() {
    let mut w = watch!();
    let item = |id: u8, t: &str| {
        let mut x = vec![id];
        let mut s = t.as_bytes().to_vec();
        s.resize(60, 0);
        x.extend(s);
        x
    };
    let list: Vec<u8> = (1..=7u8).flat_map(|i| item(i, if i == 2 { "Llamo luego, ñ" } else { "OK" })).collect();
    send(&mut w, 0x0409, 0x40, &list[..122]);
    assert_eq!(w.cpu.b(0x15_9C80).unwrap(), 0, "RESET, as the original app sends it, only empties the list");
    send(&mut w, 0x0409, 0x20, &list);
    assert_eq!(w.cpu.b(0x15_9C80).unwrap(), 5, "seven sent, five kept");
    let slot = |n: u32| w.cpu.bytes(0x15_9A14 + 124 * n, 124).unwrap();
    assert_eq!(slot(1)[0], 2, "id first");
    let text: Vec<u16> = slot(1)[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    assert_eq!(String::from_utf16(&text).unwrap(), "Llamo luego, ñ", "UTF-8 in, UTF-16 kept");
}

#[test]
fn the_chosen_reply_goes_back_with_the_caller_number() {
    let mut w = watch!();
    let (gui, sys) = (0x15_BBF0u32, 0x15_18B0u32);
    let mut d = Vec::new();
    for id in [7u8, 9] {
        d.push(id);
        d.extend([b'x'; 60]);
    }
    send(&mut w, 0x0409, 0x20, &d);
    // What 0x60731A4 reads: replies on, connected, the incoming call, the row touched.
    w.cpu.write(gui + 214, &[1]).unwrap();
    let b = w.cpu.b(gui + 261).unwrap() as u8;
    w.cpu.write(gui + 261, &[b | 2]).unwrap();
    let call = 0x4F_8000u32;
    let number: Vec<u8> = "600123".encode_utf16().flat_map(|c| c.to_le_bytes()).chain([0, 0]).collect();
    w.cpu.write(call + 132, &number).unwrap();
    w.put(gui + 2804, call);
    for a in [gui + 348, sys + 9094, gui + 440] {
        w.cpu.write(a, &[0, 0]).unwrap();
    }
    w.put(sys + 9104, 104);
    w.cpu.host.log.clear();
    w.cpu.call(0x0607_31A4, &[]).unwrap();
    let tx: Vec<_> = w.cpu.host.log.iter().filter(|l| l.starts_with("TX0607")).collect();
    assert_eq!(tx, ["TX0607:09363030313233"], "id of the second row, then the number in ASCII, no padding");
}

#[test]
fn a_message_with_a_number_offers_the_replies() {
    let mut w = watch!();
    let mut r = vec![1u8];
    r.extend([b'x'; 60]);
    send(&mut w, 0x0409, 0x20, &r);
    // NOTIFICATION2: category, time, package, title and phone (32 B each), text.
    let mut d = vec![127u8, 26, 11, 26, 10, 8, 0];
    for s in ["com.android.mms", "Ana", "+34600123"] {
        let mut f = s.as_bytes().to_vec();
        f.resize(32, 0);
        d.extend(f);
    }
    d.extend(b"Hola\0");
    send(&mut w, 0x040A, 0, &d);
    w.tick(800).unwrap();
    let p = w.get(0x15_BBF0 + 2804);
    let b = w.cpu.bytes(p + 132, 64).unwrap();
    let u: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    assert_eq!(String::from_utf16_lossy(&u), "+34600123");
    assert_eq!(w.cpu.b(0x15_BBF0 + 214).unwrap(), 1, "replies shown");
}

#[test]
fn the_debug_log_is_text_in_64_byte_records() {
    let mut w = watch!();
    let fmt = 0x4F_8000;
    w.cpu.write(fmt, b"exitSleep -> %d, fallAsleep=%d, wakeup=%d\0").unwrap();
    w.cpu.call(0x0600_4814, &[fmt, 1, 1320, 1745]).unwrap();
    w.cpu.call(0x0600_4814, &[fmt, 2, 30, 400]).unwrap();
    let r = send(&mut w, 0x050B, 0x10, &[]);
    let b: Vec<u8> = (0..r.len() / 2).map(|i| u8::from_str_radix(&r[2 * i..2 * i + 2], 16).unwrap()).collect();
    assert_eq!(b.len(), 128);
    let line = |i: usize| String::from_utf8_lossy(&b[64 * i..64 * i + 64]).trim_end_matches('\0').to_string();
    assert_eq!(line(0), "01/01#10:08:01 exitSleep -> 1, fallAsleep=1320, wakeup=1745");
    assert!(line(1).ends_with("fallAsleep=30, wakeup=400"));
}
