//! protocol <toolchain> <fw.ufw>: send every BLE key to the firmware's own dispatcher and report
//! its reply, and for writes the RAM bytes that changed.
use jlufw_emu::watch::*;
const DISPATCH: u32 = 0x0604_78D4;
fn reply(c: &mut Core) -> Result<(), String> {
    // send(reply flag, key, flag, data, len)
    let (n, d) = (c.arg(0)? as usize, c.r[3]);
    let b = if n > 0 && d != 0 { c.bytes(d, n)? } else { vec![] };
    let s = format!("TX {:02x} {:04x} {:02x} [{}] {}", c.r[0], c.r[1] & 0xFFFF, c.r[2], n, hex(&b));
    c.host.log.push(s);
    c.r[0] = 1;
    Ok(())
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let fw = jlufw::Firmware::open(&a[2]).unwrap();
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).unwrap();
    let cfg = fw.config_items(fw.chipkey());
    let (ext, _) = external_flash(&app, &cfg, &[], None);
    let mut w = Watch::new(&app, cfg, a[1].as_ref()).unwrap();
    w.boot(ext, true).unwrap();
    w.tick(1500).unwrap();
    println!("init {:x} data {:x}", w.get(GUI + 596), w.get(GUI + 600));
    w.cpu.hooks.insert(0x600_1044, reply);
    let ram = w.cpu.ram.clone();
    let keys = (0x101..=0x101).chain(0x201..=0x27f).chain(0x2f0..=0x310).chain(0x401..=0x420).chain(0x501..=0x530).chain(0x601..=0x620).chain(0x701..=0x720);
    let only: Option<u32> = a.get(3).map(|s| u32::from_str_radix(s, 16).unwrap());
    for k in keys.filter(|k| only.is_none_or(|o| o == *k)) {
        let cases: Vec<(u8, Vec<u8>)> = vec![
            (0x10, vec![]),
            (0x00, (1..=200).collect()),
            (0x00, (1..=200).map(|x: u8| 255 - x).collect()),
            (0x20, (1..=200).collect()),
            (0x30, vec![1, 2, 3, 4]),
        ];
        for (flag, data) in cases {
            w.cpu.ram = ram.clone();
            w.cpu.host.log.clear();
            w.cpu.host.queue.clear();
            let len = data.len() as u32 + 3;
            let mut p = vec![0xAB, 1, (len >> 8) as u8, len as u8, 0, 0, (k >> 8) as u8, k as u8, flag];
            p.extend(&data);
            w.cpu.write(0x4F_4000, &p).unwrap();
            let r = w.cpu.call(DISPATCH, &[0x4F_4000, p.len() as u32]);
            let mut out = w.cpu.host.log.iter().filter(|l| l.starts_with("TX")).cloned().collect::<Vec<_>>().join(" | ");
            if let Err(e) = r {
                out += &format!(" FAULT {e}");
            }
            let mut ch = Vec::new();
            if flag != 0x10 {
                let n = &w.cpu.ram;
                let mut i = 0;
                // globals only: configuration, GUI state
                while i < 0x62000 {
                    if n[i] != ram[i] && !(0x3B000..0x3C100).contains(&i) {
                        let s = i;
                        while i < 0x62000 && i - s < 260 && (n[i] != ram[i] || n[i + 1] != ram[i + 1]) {
                            i += 1;
                        }
                        let va = 0x10_0000 + s as u32;
                        let name = match va {
                            0x158058..=0x15AC00 => format!("CFG+{}", va - 0x158058),
                            0x15BBF0..=0x161000 => format!("GUI+{}", va - GUI),
                            0x1518B0..=0x156000 => format!("SYS+{}", va - SYS),
                            _ => format!("{va:x}"),
                        };
                        ch.push(format!("{name}={}", hex(&n[s..i.min(s + 24)])));
                    } else {
                        i += 1;
                    }
                }
            }
            println!("{k:04x} {flag:02x} {} {} :: {}", data.first().copied().unwrap_or(0), out, ch.join(" ; "));
        }
    }
}
