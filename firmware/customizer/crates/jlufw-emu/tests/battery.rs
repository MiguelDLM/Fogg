//! How the OEM firmware turns the battery voltage into the percentage (docs/05 §3), run on the
//! original code: only the ADC read (`get_vbat_level`) is replaced.

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use jlufw::Firmware;
use jlufw_emu::watch::*;

const FW: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw"
);
const TC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../sdk-build/toolchain");
const GUI: u32 = 0x15_BBF0;
const CFG: u32 = 0x15_8058;
const CHARGE_BITS: u32 = 0x15_ACA0;
const PKT: u32 = 0x4F_4000;
const TICK: u32 = 0x0605_C0FE; // "cdTicksTimer", once a second
const LOOKUP: u32 = 0x0605_C094;

/// Centivolts at 0, 10 .. 100 % (0x60F0D36 on battery, 0x60F0D50 with the charger).
const BATTERY: [u32; 11] = [341, 362, 367, 370, 375, 380, 387, 395, 406, 417, 425];
const CHARGER: [u32; 11] = [348, 377, 383, 386, 389, 394, 400, 407, 417, 425, 430];

static VOLTS: AtomicU32 = AtomicU32::new(0);

fn vbat(c: &mut Core) -> Result<(), String> {
    c.r[0] = VOLTS.load(SeqCst);
    Ok(())
}

fn expected(t: &[u32; 11], v: u32) -> u32 {
    match t.iter().position(|&x| x >= v) {
        Some(0) => 0,
        Some(i) => 10 * (i as u32 - 1) + (v - t[i - 1]) * 10 / (t[i] - t[i - 1]),
        None => 100,
    }
}

fn watch() -> Option<Watch> {
    let fw = Firmware::open(FW).ok()?;
    let tc = jlufw_mods::find_toolchain(std::path::Path::new(TC))?;
    let app = fw.file_bytes("app", "app.bin", fw.chipkey())?;
    let cfg = fw.config_items(fw.chipkey());
    let mut w = Watch::new(&app, cfg.clone(), &tc.join("pi32v2/bin")).ok().or_else(|| Watch::new(&app, cfg.clone(), &tc).ok())?;
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    w.cpu.hooks.insert(0x0600_4AA6, vbat);
    Some(w)
}

fn byte(w: &mut Watch, a: u32) -> u32 {
    w.cpu.bytes(a, 1).unwrap()[0] as u32
}

/// Seconds until the shown percentage next changes, and the new value.
fn next_change(w: &mut Watch, limit: u32) -> Option<(u32, u32)> {
    let was = byte(w, GUI + 4);
    for s in 1..=limit {
        w.cpu.call(TICK, &[]).unwrap();
        if byte(w, GUI + 4) != was {
            return Some((s, byte(w, GUI + 4)));
        }
    }
    None
}

#[test]
fn voltage_table_filter_and_report() {
    let Some(mut w) = watch() else {
        eprintln!("SKIPPED: needs the OEM .ufw and the pi32v2 toolchain");
        return;
    };
    // The table, on every voltage from 3.30 to 4.40 V.
    for (charger, table) in [(0u8, &BATTERY), (1, &CHARGER)] {
        w.cpu.write(GUI + 6112, &[charger]).unwrap();
        for v in 330..=440 {
            VOLTS.store(v, SeqCst);
            let got = w.cpu.call(LOOKUP, &[]).unwrap();
            assert_eq!(got, expected(table, v), "charger {charger}, {v} cV");
        }
    }

    // From a cold start with nothing saved, on battery at 3.87 V.
    w.cpu.write(GUI + 6112, &[0]).unwrap();
    w.cpu.write(CHARGE_BITS, &[0]).unwrap();
    for a in [GUI + 4, GUI + 6, GUI + 572, GUI + 576, CFG + 5816] {
        w.cpu.write(a, &[0]).unwrap();
    }
    w.put(GUI + 576, 0);
    w.put(GUI + 580, 0);
    VOLTS.store(387, SeqCst);
    for _ in 0..10 {
        w.cpu.call(TICK, &[]).unwrap();
    }
    assert_eq!(byte(&mut w, GUI + 4), 60);

    // On battery the number only falls, one point per ten samples taken every 7 s.
    VOLTS.store(370, SeqCst);
    assert_eq!(next_change(&mut w, 100).map(|c| c.1), Some(59));
    assert_eq!(next_change(&mut w, 100), Some((70, 58)));
    VOLTS.store(420, SeqCst);
    assert_eq!(next_change(&mut w, 300), None);

    // Charging (state 2): it only rises, one point per ten samples taken every 2 s.
    w.cpu.write(GUI + 6112, &[1]).unwrap();
    w.cpu.write(CHARGE_BITS, &[4]).unwrap();
    VOLTS.store(400, SeqCst); // 60 % on the charger table: 2 points above
    assert_eq!(next_change(&mut w, 100).map(|c| c.1), Some(59));
    assert_eq!(next_change(&mut w, 100), Some((20, 60)));
    // 20 points or more above: it jumps to the table's value, plus one.
    VOLTS.store(417, SeqCst); // 80 %
    assert_eq!(next_change(&mut w, 100).map(|c| c.1), Some(81));
    // At the top it stops at 99: 100 comes from a 30-minute timer or the "full" state.
    VOLTS.store(440, SeqCst);
    while next_change(&mut w, 100).is_some() {}
    assert_eq!(byte(&mut w, GUI + 4), 99);
    w.cpu.write(CHARGE_BITS, &[16]).unwrap(); // state 4, full
    assert_eq!(next_change(&mut w, 100).map(|c| c.1), Some(100));

    // 0203: tens, never below 10; above 95 it says 100.
    w.cpu.hooks.insert(0x0600_1044, |c| {
        let (n, d) = (c.arg(0)? as usize, c.r[3]);
        let b = c.bytes(d, n)?;
        c.host.log.push(format!("TX{:04x}:{}", c.r[1] & 0xFFFF, b[0]));
        c.r[0] = 1;
        Ok(())
    });
    for (real, told) in [(3u8, 10u32), (19, 10), (47, 40), (59, 50), (60, 60), (95, 90), (96, 100)] {
        w.cpu.write(GUI + 4, &[real]).unwrap();
        let p = [0xABu8, 1, 0, 3, 0, 0, 0x02, 0x03, 0x10];
        w.cpu.write(PKT, &p).unwrap();
        w.put(GUI + 604, PKT);
        w.cpu.host.log.clear();
        w.cpu.call(0x0604_78D4, &[PKT, p.len() as u32]).unwrap();
        assert!(w.cpu.host.log.contains(&format!("TX0203:{told}")), "{real} -> {:?}", w.cpu.host.log);
    }
}

#[test]
fn adc_scaling_charge_events_update_check_and_charger_settings() {
    let Some(mut w) = watch() else {
        eprintln!("SKIPPED: needs the OEM .ufw and the pi32v2 toolchain");
        return;
    };
    // adc_value_to_voltage(bandgap, raw) = raw * (801 +- 3 * trim) / bandgap, in mV.
    for (trim, reference) in [(0u32, 801u32), (5, 816), (15, 846), (16 + 5, 786)] {
        w.put(GUI + 3096, trim << 27);
        assert_eq!(w.cpu.call(0x0600_4A12, &[300, 365]).unwrap(), 365 * reference / 300);
    }
    // The 16-entry ring of the battery channel: a write index, then the mean of what is not zero.
    let ring = GUI + 8422;
    w.cpu.write(ring, &[0; 34]).unwrap();
    for v in 0..20u32 {
        w.cpu.call(0x0603_CD0C, &[ring, 900 + v]).unwrap();
    }
    assert_eq!(w.cpu.call(0x0600_49A6, &[ring]).unwrap(), (904..920).sum::<u32>() / 16);

    // batterySelectorSetChargeState(0, event), then the state the tick reads.
    for (events, states) in [(&[4u32][..], &[1u32, 0][..]), (&[0], &[2, 2]), (&[0, 2], &[4, 4]), (&[5], &[3, 0])] {
        w.cpu.write(CHARGE_BITS, &[0]).unwrap();
        for &e in events {
            w.cpu.call(0x0604_05F6, &[0, e]).unwrap();
        }
        for &s in states {
            assert_eq!(w.cpu.call(0x0605_C05C, &[]).unwrap(), s, "events {events:?}");
        }
    }
    // The charger's settings, as the firmware's initialised data holds them.
    eprintln!("charger settings at SYS+486: {:02x?}", w.cpu.bytes(0x15_18B0 + 486, 16).unwrap());
}
