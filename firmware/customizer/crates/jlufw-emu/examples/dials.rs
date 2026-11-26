//! dials <toolchain> <fw.ufw>: what each built-in watch face draws, as the jobs it sends the GPU.
//! Markdown on stdout.
use jlufw_emu::watch::*;
use std::cell::RefCell;
thread_local!(static JOBS: RefCell<Vec<Task>> = const { RefCell::new(Vec::new()) });
fn record(c: &mut Core) -> Result<(), String> {
    let b = c.bytes(c.r[1], 184)?;
    JOBS.with(|j| j.borrow_mut().push(Task(b)));
    c.r[0] = 1;
    Ok(())
}
fn jobs(w: &mut Watch, k: Clock) -> Vec<Task> {
    w.cpu.host.clock = k;
    // The once-a-second tick resynchronises the firmware's clock with the RTC.
    let mut tm = k.year.to_le_bytes().to_vec();
    tm.extend([k.month, k.day, k.hour, k.min, k.sec, 0]);
    w.cpu.write(0x15_7E48, &tm).unwrap();
    JOBS.with(|j| j.borrow_mut().clear());
    w.redraw().unwrap();
    JOBS.with(|j| j.take())
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    w.tick(2500).unwrap();
    w.set_steps(6420);
    w.tick(2000).unwrap();
    w.cpu.store(0x15_8058 + 1429, 1, 72).unwrap();
    w.cpu.hooks.insert(0x600_AE68, record);
    let base = Clock { year: 2026, month: 11, day: 25, hour: 10, min: 8, sec: 36 };
    for d in 0..7u32 {
        w.put(0x15_8058 + 334 * 4, d);
        let j = jobs(&mut w, base);
        // What each job depends on: change one input at a time and see whether it moves or changes image.
        let mut inputs: Vec<(&str, Vec<Task>)> = Vec::new();
        for (n, k) in [
            ("hora", Clock { hour: 21, ..base }),
            ("minuto", Clock { min: 47, ..base }),
            ("segundo", Clock { sec: 12, ..base }),
            ("día", Clock { day: 14, ..base }),
            ("mes", Clock { month: 3, ..base }),
        ] {
            inputs.push((n, jobs(&mut w, k)));
        }
        for (n, addr, len, v) in [
            ("pasos", 0x15_8058 + 1416, 4, 5731u32),
            ("distancia", 0x15_8058 + 1420, 4, 3_210),
            ("kcal", 0x15_8058 + 1424, 4, 345_678),
            ("pulso", 0x15_8058 + 1429, 1, 85),
            ("batería", GUI + 4, 1, 37),
            ("conexión", GUI + 2300, 1, 1),
            ("12/24 h", 0x15_8058 + 1062, 1, 1),
            ("idioma", 0x15_8058 + 1063, 1, 5),
        ] {
            let old = w.cpu.bytes(addr, len).unwrap();
            let cur = old.iter().rev().fold(0u32, |v, &b| v << 8 | b as u32);
            w.cpu.store(addr, len, if cur == v { v ^ 1 } else { v }).unwrap();
            let r = jobs(&mut w, base);
            w.cpu.write(addr, &old).unwrap();
            inputs.push((n, r));
        }
        println!("\n### Esfera {d} — {} elementos dibujados\n", j.len());
        println!("| # | Imagen (offset en pack UI) | Tamaño | Formato | Posición | Cambia con |\n|---|---|---|---|---|---|");
        for (i, t) in j.iter().enumerate() {
            let kind = t.w(160);
            let (off, pos) = (t.w(88).wrapping_sub(EXT_WINDOW + EXT_UI as u32), if t.0[12] & 0x20 != 0 {
                format!("giro {}° sobre ({},{}), pivote ({},{})", t.h(24), t.s(26), t.s(28), t.s(20), t.s(22))
            } else { format!("({},{})", t.s(4), t.s(6)) });
            let img = if kind == 1 && t.w(164) != 0 { format!("función de píxel `{:#x}`", t.w(164)) }
                else if kind == 3 { format!("relleno `{:#06x}`", t.w(88)) }
                else if t.w(88) < EXT_WINDOW { "copiada a RAM".into() } else { format!("`{off:#08x}`") };
            let fmt = match (t.w(152), t.0[12] & 4 != 0) { (8, true) => "RGBA RLE", (8, false) => "RGBA", (_, true) => "RGB565 RLE", _ => "RGB565" };
            // Same picture, place and angle somewhere in the other frame: this input does not touch it.
            let key = |x: &Task| (x.w(88), x.0[0..8].to_vec(), x.0[20..30].to_vec(), x.w(160));
            let deps: Vec<&str> =
                inputs.iter().filter(|(_, o)| !o.iter().any(|x| key(x) == key(t))).map(|x| x.0).collect();
            println!("| {i} | {img} | {}×{} | {fmt} | {pos} | {} |", t.h(0), t.h(2), deps.join(", "));
        }
    }
}
