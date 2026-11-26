//! config <toolchain> <fw.ufw>: factory defaults of the settings block, as the firmware creates them.
use jlufw_emu::watch::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    let b = w.cpu.bytes(0x15_8058, 8732).unwrap();
    let mut i = 0;
    while i < b.len() {
        let mut j = i + 1;
        while j < b.len() && b[j] == b[i] { j += 1 }
        if j - i >= 12 { println!("{i:5}..{j:5}  {} × {:02x}", j - i, b[i]); i = j; continue; }
        let e = (i + 16).min(b.len());
        println!("{i:5}        {}", b[i..e].iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" "));
        i = e;
    }
}
