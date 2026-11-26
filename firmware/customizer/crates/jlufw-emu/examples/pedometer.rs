//! pedometer <toolchain> <fw.ufw>: feed synthetic walking to the firmware's own step counter.
use jlufw_emu::watch::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    for (amp, hz) in [(0.0, 2.0), (0.1, 2.0), (0.2, 2.0), (0.35, 1.0), (0.35, 1.5), (0.35, 2.0), (0.35, 2.5), (0.35, 3.0), (0.8, 2.0), (0.8, 2.8)] {
        let mut w = Watch::new(&app, vec![], a[1].as_ref()).unwrap();
        let mut seen = vec![];
        let mut t = 0.0f64;
        for s in 0..60 {
            for _ in 0..25 {
                let g = 1.0 + amp * (2.0 * std::f64::consts::PI * hz * t).sin();
                let side = 0.3 * amp * (std::f64::consts::PI * hz * t).sin();
                let v = [side, 0.0, g].map(|x| (x * 256.0) as i32 as u32);
                w.cpu.call(0x605_B3F4, &v).unwrap();
                t += 0.04;
            }
            if s % 10 == 9 { seen.push(w.cpu.w(0x16_597C).unwrap()); }
        }
        println!("amp {amp} g, {hz} Hz (real: {} in 60 s): {seen:?}", hz * 60.0);
    }
}
