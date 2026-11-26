//! Which instruction forms of a firmware the interpreter understands.
use std::collections::HashMap;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let app = std::fs::read(&a[2]).unwrap();
    let mut d = jlufw_emu::dis::Dis::new(a[1].as_ref(), vec![jlufw_emu::dis::Region { base: 0x6000120, bytes: app }]).unwrap();
    let (mut n, mut bad) = (0, HashMap::<String, (u32, u32)>::new());
    for (lo, hi) in [(0x6000120u32, 0x6092d00u32), (0x6109000, 0x616e63c)] {
        let mut pc = lo;
        while pc < hi {
            let Ok(i) = d.insn(pc) else { break };
            n += 1;
            if i.op == jlufw_emu::ir::Op::Unsupported {
                bad.entry(d.text(pc).to_string()).or_insert((0, pc)).0 += 1;
            }
            pc += i.size;
        }
    }
    let mut b: Vec<_> = bad.into_iter().collect();
    b.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
    println!("{n} insns, {} unsupported in {} texts", b.iter().map(|x| x.1 .0).sum::<u32>(), b.len());
    for (t, (c, p)) in b.iter().take(70) { println!("{c:6} {p:#x} {t}"); }
}
