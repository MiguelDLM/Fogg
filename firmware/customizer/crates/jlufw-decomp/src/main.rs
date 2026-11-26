//! `jlufw-decomp <pi32v2/bin> <firmware.ufw> <out dir> [names.tsv]`: the firmware as C.
//! With `--test N`, N runs per function are also written for the C++ check.

mod analyze;
mod e;
mod emit;
mod lift;
mod simplify;
mod structure;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::rc::Rc;

use e::*;
use jlufw_emu::cpu::{made_up, mix, Cpu, Probe, Site};
use jlufw_emu::dis::{Dis, Region};
use jlufw_emu::ir::{Dst, Expr, Op as I, POP_PC};

const APP: u32 = 0x600_0120;
/// Code as it runs: flash twice (tables in between) and RAM.
const CODE: [(u32, u32); 3] = [(0x600_0120, 0x609_2D00), (0x610_9000, 0x616_E63C), (0x17_10E0, 0x17_C904)];
const RAM_CODE: (u32, usize, usize) = (0x17_10E0, 0x17_E310, 0xB824);
const RAM_DATA: (u32, usize, usize) = (0x14_8040, 0x16_E51C, 0xFDF4);
const SP0: u32 = 0x12_0000;

struct Image {
    app: Vec<u8>,
}

impl Image {
    fn at(&self, a: u32) -> Option<usize> {
        for (va, off, len) in [RAM_CODE, RAM_DATA] {
            if a >= va && ((a - va) as usize) < len {
                return Some(off + (a - va) as usize);
            }
        }
        let o = a.checked_sub(APP)? as usize;
        (o < self.app.len()).then_some(o)
    }
    fn byte(&self, a: u32) -> u8 {
        self.at(a).map_or(0, |o| self.app[o])
    }
    /// A printable string that starts here.
    fn cstr(&self, a: u32) -> Option<String> {
        if !(0x609_2D00..0x610_9000).contains(&a) && !(0x610_9000..0x611_0000).contains(&a) && !(0x14_8040..0x15_8000).contains(&a) {
            return None;
        }
        let o = self.at(a)?;
        let mut s = String::new();
        for b in &self.app[o..(o + 400).min(self.app.len())] {
            match b {
                0 if s.len() >= 2 => return Some(s),
                0x20..=0x7E | b'\n' | b'\r' | b'\t' | 0x1B => s.push(*b as char),
                _ => return None,
            }
        }
        None
    }
}

fn is_code(a: u32) -> bool {
    a & 1 == 0 && CODE.iter().any(|(lo, hi)| (*lo..*hi).contains(&a))
}

fn ident(s: &str) -> String {
    let mut o: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if o.starts_with(|c: char| c.is_ascii_digit()) {
        o.insert(0, '_');
    }
    o
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let test = args.iter().position(|a| a == "--test").map_or(0, |i| args[i + 1].parse::<u32>().unwrap());
    let pos: Vec<&String> = args.iter().take_while(|a| !a.starts_with("--")).collect();
    let (tool, ufw, out) = (Path::new(pos[0]), pos[1], Path::new(pos[2]));
    let fw = jlufw::Firmware::open(ufw.as_str()).expect("ufw");
    let app = fw.file_bytes("app", "app.bin", fw.chipkey()).expect("app.bin");
    let img = Image { app };
    let mk = || {
        Dis::new(
            tool,
            vec![
                Region { base: APP, bytes: img.app.clone() },
                Region { base: RAM_CODE.0, bytes: img.app[RAM_CODE.1..RAM_CODE.1 + RAM_CODE.2].to_vec() },
            ],
        )
        .expect("objdump")
    };
    let mut dis = mk();

    // ---- where functions start
    let mut entries: HashSet<u32> = HashSet::new();
    let mut taken: HashSet<u32> = HashSet::new();
    let mut linear: BTreeMap<u32, bool> = BTreeMap::new(); // address -> previous instruction ends a function
    let mut unsup: HashMap<u32, ()> = HashMap::new();
    let mut consts: BTreeSet<u32> = BTreeSet::new();
    for (lo, hi) in CODE {
        let mut pc = lo;
        let mut end = true;
        while pc < hi {
            let Ok(i) = dis.insn(pc) else {
                pc += 2;
                end = true;
                continue;
            };
            linear.insert(pc, end);
            if matches!(i.op, I::Unsupported | I::Nop) {
                unsup.insert(pc, ());
            }
            end = match &i.op {
                I::Ret | I::Goto(_) | I::GotoReg(_) | I::Unsupported => true,
                I::Pop(l) => l.contains(&POP_PC),
                _ => false,
            };
            match &i.op {
                I::Call(t) if is_code(*t) => {
                    entries.insert(*t);
                }
                I::Assign(Dst::Reg(_), Expr::Imm(v), _) if is_code(*v as u32) => {
                    consts.insert(*v as u32);
                }
                _ => {}
            }
            pc += i.size.max(2);
        }
    }
    let mut words: BTreeSet<u32> = BTreeSet::new();
    for o in (0..img.app.len() - 4).step_by(4) {
        let v = u32::from_le_bytes(img.app[o..o + 4].try_into().unwrap());
        let here = APP + o as u32;
        if is_code(v) && !CODE[..2].iter().any(|(lo, hi)| (*lo..*hi).contains(&here)) {
            words.insert(v);
        }
    }
    for v in consts.union(&words) {
        if linear.get(v) == Some(&true) || entries.contains(v) {
            entries.insert(*v);
            taken.insert(*v);
        }
    }

    // ---- lift
    let read = |a: u32| img.byte(a);
    let mut funcs: BTreeMap<u32, Func> = BTreeMap::new();
    let mut failed: BTreeMap<u32, String> = BTreeMap::new();
    let mut lift_one = |e: u32, entries: &HashSet<u32>, funcs: &mut BTreeMap<u32, Func>, failed: &mut BTreeMap<u32, String>| {
        match (lift::Lifter { dis: &mut dis, entries, code: &CODE, read: &read }).lift(e) {
            Ok(f) => {
                funcs.insert(e, f);
            }
            Err(m) => {
                failed.insert(e, m);
            }
        }
    };
    for e in entries.iter().copied().collect::<BTreeSet<u32>>() {
        lift_one(e, &entries, &mut funcs, &mut failed);
    }
    // Code nobody reaches, after the end of something: functions that are only jumped to, or dead.
    // In address order, so that a function claims its own tails first.
    let mut covered: HashSet<u32> = funcs.values().flat_map(|f| f.pcs.iter().copied()).collect();
    for (pc, end) in &linear {
        if !*end || covered.contains(pc) || entries.contains(pc) || matches!(unsup.get(pc), Some(())) {
            continue;
        }
        lift_one(*pc, &entries, &mut funcs, &mut failed);
        if let Some(f) = funcs.get(pc) {
            covered.extend(f.pcs.iter().copied());
        }
    }
    // Data decoded as code rarely lifts to anything; what nothing refers to and is tiny is dropped.
    let n_failed = failed.len();

    // ---- names
    let mut names: HashMap<u32, String> = HashMap::new();
    let mut whence: HashMap<u32, (String, String)> = HashMap::new();
    let mut used: HashMap<String, u32> = HashMap::new();
    if let Some(p) = pos.get(3) {
        for l in std::fs::read_to_string(p.as_str()).unwrap().lines() {
            let mut it = l.split('\t');
            let (Some(a), Some(n)) = (it.next(), it.next()) else { continue };
            let Ok(a) = u32::from_str_radix(a.trim_start_matches("0x"), 16) else { continue };
            let rest: Vec<&str> = it.collect();
            whence.insert(a, (rest.first().unwrap_or(&"").to_string(), rest.get(2).unwrap_or(&"").to_string()));
            let n = ident(n);
            let k = used.entry(n.clone()).or_default();
            *k += 1;
            names.insert(a, if *k > 1 { format!("{n}_{a:x}") } else { n });
        }
    }
    let mut rom: HashMap<u32, String> = HashMap::new();
    if let Some(p) = pos.get(4) {
        for l in std::fs::read_to_string(p.as_str()).unwrap().lines() {
            if let Some((a, n)) = l.split_once('\t') {
                rom.insert(u32::from_str_radix(a.trim_start_matches("0x"), 16).unwrap(), ident(n));
            }
        }
    }
    let arity: HashMap<u32, u32> = [
        (0x1FD70, 4), (0x1FD74, 3), (0x1FD78, 3), (0x1FD7C, 3), (0x1FD80, 3), (0x1FD84, 2), (0x1FD88, 2), (0x1FD8C, 1),
        (0x1FD90, 3), (0x1FD94, 2), (0x1FD98, 2), (0x1FD9C, 4), (0x1FDA0, 4), (0x1FDA4, 4), (0x1FDA8, 2), (0x1FDAC, 2),
        (0x1FDB0, 2), (0x1FDD0, 2), (0x1FDD4, 3), (0x1FDEC, 0),
    ]
    .into();

    // ---- analysis
    let cstr = |a: u32| img.cstr(a);
    // Pieces of functions that could not be lifted look like functions nobody calls that expect
    // callee-saved registers or somebody else's stack.
    let mut pieces: Vec<u32> = Vec::new();
    let mut funcs = loop {
        let mut prog = analyze::Program { funcs: funcs.clone(), taken: taken.clone(), rom: arity.clone(), cstr: &cstr };
        prog.run();
        // What is reached from the entry point and from stored pointers is certainly code.
        let mut reached: HashSet<u32> = HashSet::new();
        let mut st: Vec<u32> = taken.iter().copied().chain([0x600_0120]).collect();
        while let Some(a) = st.pop() {
            if !reached.insert(a) {
                continue;
            }
            if let Some(f) = funcs.get(&a) {
                for s in f.blocks.iter().flat_map(|b| b.s.iter()) {
                    if let S::Call(CallS { tgt: Tgt::Addr(t), .. }) = s {
                        st.push(*t);
                    }
                }
            }
        }
        let bad: Vec<u32> = prog
            .funcs
            .iter()
            .filter(|(a, f)| !reached.contains(a) && (f.raw_uses & 0xFFF0 & !f.saved != 0 || f.varargs || f.nstk > 12 || f.blocks.iter().any(|b| b.s.iter().any(|s| matches!(s, S::Store(_, E::Frame(o), _) if *o >= 0)))))
            .map(|(a, _)| *a)
            .collect();
        if bad.is_empty() {
            if let Ok(t) = std::env::var("TRACE") {
                for x in t.split(' ') {
                    let (a, r) = x.split_once(':').unwrap();
                    prog.trace(u32::from_str_radix(a, 16).unwrap(), r.parse().unwrap());
                    println!();
                }
            }
            break prog.funcs;
        }
        for a in bad {
            funcs.remove(&a);
            pieces.push(a);
        }
    };
    println!("{} pieces dropped", pieces.len());
    let sigs: HashMap<u32, emit::Sig> = funcs
        .iter()
        .map(|(a, f)| {
            let name = names.get(a).cloned().unwrap_or_else(|| format!("sub_{a:x}"));
            let regs = if f.varargs { (0..4).filter(|r| *r >= f.va || f.raw_uses >> r & 1 != 0).collect() } else { (0..16).filter(|r| f.uses >> r & 1 != 0).collect() };
            (*a, emit::Sig { name, regs, nstk: f.nstk, rets: f.rets.clone(), varargs: f.varargs })
        })
        .collect();
    let env = emit::Env { sigs: &sigs, rom: &rom, cstr: &cstr, is_code: &is_code };
    let _ = env.is_code;

    // ---- call sites for the check, before simplification drops anything
    let mut sites: HashMap<u32, Site> = HashMap::new();
    for f in funcs.values() {
        for b in &f.blocks {
            for s in &b.s {
                if let S::Call(c) = s {
                    sites.insert(c.at, Site { args: c.regs.clone(), nstk: c.nstk, clobber: c.clobber, tail: c.tail, stop: b.t == T::Stop && matches!(b.s.last(), Some(S::Call(x)) if x.at == c.at) });
                }
            }
        }
    }
    let sites = Rc::new(sites);

    // ---- C
    std::fs::create_dir_all(out).unwrap();
    let mut text: BTreeMap<u32, String> = BTreeMap::new();
    let rets_of = |sigs: &HashMap<u32, emit::Sig>, c: &CallS| -> Vec<u8> {
        match &c.tgt {
            Tgt::Addr(a) => match sigs.get(a) {
                Some(s) => s.rets.clone(),
                None => c.rets.iter().map(|r| r.0).collect::<BTreeSet<u8>>().into_iter().chain([]).collect::<Vec<u8>>().into_iter().collect(),
            },
            _ => c.rets.iter().map(|r| r.0).collect(),
        }
    };
    let (mut gotos, mut insns) = (0usize, 0u32);
    for (a, f) in funcs.iter_mut() {
        insns += f.insns;
        let vars = simplify::run(f, &|c| {
            let mut v = rets_of(&sigs, c);
            // r1 alone means the 64-bit result of something external.
            let own = matches!(&c.tgt, Tgt::Addr(a) if sigs.contains_key(a));
            if v == [1] && !own {
                v = vec![0, 1];
            }
            v
        });
        let ast = structure::structure(f);
        let c = emit::function(f, &vars, &ast, &env);
        gotos += c.matches("GOTO(").count();
        text.insert(*a, c);
    }
    std::fs::write(out.join("fw.h"), include_str!("fw.h")).unwrap();

    // Files of about 64 KB of code, by address.
    let mut files: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for a in text.keys() {
        files.entry(a >> 14 << 14).or_default().push(*a);
    }
    let mut protos = String::from("#pragma once\n#include \"fw.h\"\n");
    for (x, n) in rom.iter().collect::<BTreeMap<_, _>>() {
        let _ = writeln!(protos, "#define ROM_{n} {x:#x}u");
    }
    for (a, s) in sigs.iter().collect::<BTreeMap<_, _>>() {
        let p = if s.varargs {
            format!("{} {}(u32 a{}, ...)", emit::ret_type(&s.rets), s.name, s.regs.first().copied().unwrap_or(0))
        } else {
            emit::proto(s, &s.name)
        };
        let _ = writeln!(protos, "{p}; /* {a:#x} */");
    }
    std::fs::write(out.join("functions.h"), protos).unwrap();
    for (base, v) in &files {
        let mut t = String::from("#include \"functions.h\"\n");
        for a in v {
            let f = &funcs[a];
            let _ = writeln!(t, "\n/* {a:#x}, {} instructions */", f.insns);
            t.push_str(&text[a]);
        }
        std::fs::write(out.join(format!("fw_{base:07x}.c")), t).unwrap();
    }
    // One line per function: where its name comes from, and the words of its strings.
    let mut tsv = String::from("address\tname\tname_from\tmodule\tinstructions\tstrings\n");
    for (a, t) in &text {
        let mut words: Vec<String> = Vec::new();
        for s in t.split("STR(0x").skip(1) {
            let Some(q) = s.split_once(", \"").map(|x| x.1) else { continue };
            let lit: String = q.chars().take_while(|c| *c != '"').collect();
            let lit = lit.replace("\\033", "");
            let w: String = lit
                .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if w.len() >= 4 && !words.contains(&w) {
                words.push(w);
            }
        }
        let (from, module) = whence.get(a).cloned().unwrap_or_default();
        let from = if names.contains_key(a) { from } else { String::new() };
        let _ = writeln!(tsv, "{a:x}\t{}\t{from}\t{module}\t{}\t{}", sigs[a].name, funcs[a].insns, words.join(" "));
    }
    std::fs::write(out.join("functions.tsv"), tsv).unwrap();
    let covered: HashSet<u32> = funcs.values().flat_map(|f| f.pcs.iter().copied()).collect();
    let total = linear.len();
    println!(
        "{} functions, {} not lifted; {} instructions of {} covered ({:.1} %); {insns} lifted, {gotos} gotos",
        funcs.len(),
        n_failed,
        linear.keys().filter(|p| covered.contains(p)).count(),
        total,
        100.0 * linear.keys().filter(|p| covered.contains(p)).count() as f64 / total as f64
    );
    let mut why: BTreeMap<String, u32> = BTreeMap::new();
    let mut log = String::new();
    for (a, m) in &failed {
        let k = m.split(" en 0x").next().unwrap().to_string();
        *why.entry(k).or_default() += 1;
        let _ = writeln!(log, "{a:#x}\t{m}");
    }
    std::fs::write(out.join("not_lifted.tsv"), log).unwrap();
    for (k, n) in why {
        println!("  {n:5} {k}");
    }
    if test > 0 {
        write_tests(out, test, &funcs, &sigs, &text, &rom, &sites, &img, mk());
    }
}

#[allow(clippy::too_many_arguments)]
fn write_tests(
    out: &Path,
    runs: u32,
    funcs: &BTreeMap<u32, Func>,
    sigs: &HashMap<u32, emit::Sig>,
    text: &BTreeMap<u32, String>,
    rom: &HashMap<u32, String>,
    sites: &Rc<HashMap<u32, Site>>,
    img: &Image,
    dis: Dis,
) {
    let dir = out.join("check");
    std::fs::create_dir_all(&dir).unwrap();
    let mut flash = vec![0u8; (APP - 0x600_0000) as usize];
    flash.extend_from_slice(&img.app);
    let real = Rc::new(vec![
        (0x600_0000u32, flash),
        (RAM_CODE.0, img.app[RAM_CODE.1..RAM_CODE.1 + RAM_CODE.2].to_vec()),
    ]);
    std::fs::write(dir.join("flash.bin"), &real[0].1).unwrap();
    std::fs::write(dir.join("ram.bin"), &real[1].1).unwrap();
    let mut cpu: Cpu<()> = Cpu::new(dis, vec![], ());
    let mut cases = String::new();
    let mut cov: HashMap<u32, HashSet<u32>> = HashMap::new();
    let (mut n, mut lim) = (0u32, 0u32);
    let mut dicts: Vec<Rc<Vec<u32>>> = Vec::new();
    let (mut exercised, mut all, mut table) = (0usize, 0usize, String::new());
    let list: Vec<u32> = funcs.keys().copied().collect();
    for (idx, a) in list.iter().enumerate() {
        let f = &funcs[a];
        let dict = Rc::new(dictionary(f));
        dicts.push(dict.clone());
        let mut seen: HashSet<u32> = HashSet::new();
        let mut good: HashSet<u32> = HashSet::new();
        for k in 0..runs {
            let seed = mix(a ^ 0x5555, k) & !7 | k & 7;
            let mut regs = [0u32; 16];
            for (r, v) in regs.iter_mut().enumerate() {
                *v = if f.uses >> r & 1 != 0 || f.varargs && r < 4 { made_up(seed, 0x4000_0000 + r as u32, &dict) } else { 0 };
            }
            let mut p = Probe { seed, mem: HashMap::new(), sites: sites.clone(), real: real.clone(), dict: dict.clone(), log: vec![], calls: 0, stopped: false, seen: std::mem::take(&mut seen) };
            let stk: Vec<u32> = (0..f.nstk).map(|i| made_up(seed, 0x4100_0000 + i, &dict)).collect();
            for (i, v) in stk.iter().enumerate() {
                for (j, b) in v.to_le_bytes().iter().enumerate() {
                    p.mem.insert(SP0 + 4 * i as u32 + j as u32, *b);
                }
            }
            let (mut p, r, res) = cpu.run_probe(*a, regs, SP0, 6000, p);
            // Only runs that finish are compared.
            if res.is_ok() {
                good.extend(p.seen.drain());
            }
            if res.is_err() {
                lim += 1;
                continue;
            }
            n += 1;
            if std::env::var("DUMP").is_ok_and(|x| x == format!("{a:x}")) {
                let mut m: Vec<_> = p.mem.iter().filter(|(a, _)| !(SP0 - 0x10000..SP0).contains(*a)).collect();
                m.sort();
                for (x, b) in m {
                    eprintln!("{seed} {x:x} {b:x}");
                }
                for v in &p.log {
                    eprintln!("{seed} log {v:x}");
                }
                eprintln!("{seed} r {:x} {:x}", r[0], r[1]);
            }
            let lh = p.log.iter().fold(7u32, |h, v| mix(h, *v));
            let hi = if f.varargs { SP0 } else { SP0 + 256 };
            let mh = p
                .mem
                .iter()
                .filter(|(a, _)| !(SP0 - 0x10000..hi).contains(*a))
                .fold(0u32, |h, (a, b)| h.wrapping_add(mix(*a, *b as u32)));
            let rh = if p.stopped { 3 } else { f.rets.iter().fold(3u32, |h, x| mix(h, r[*x as usize])) };
            let _ = write!(cases, "{idx} {seed} {} {lh} {mh} {rh}", p.log.len());
            for (i, v) in regs.iter().enumerate() {
                if sigs[a].regs.contains(&(i as u8)) {
                    let _ = write!(cases, " {v}");
                }
            }
            for v in &stk {
                let _ = write!(cases, " {v}");
            }
            cases.push('\n');
            cov.entry(*a).or_default().insert(k);
        }
        let hit = f.pcs.iter().filter(|p| good.contains(p)).count();
        exercised += hit;
        all += f.pcs.len();
        let _ = writeln!(table, "{a:x}\t{}\t{}\t{hit}", sigs[a].name, f.pcs.len());
    }
    std::fs::write(dir.join("cases.txt"), cases).unwrap();
    // Stubs for every function, then the functions in chunks.
    let mut h = String::from(include_str!("fw_test.h"));
    for (a, n) in rom {
        let _ = writeln!(h, "#define ROM_{n} {a:#x}u");
    }
    for (a, s) in sigs.iter().collect::<BTreeMap<_, _>>() {
        let t = emit::ret_type(&s.rets);
        let ret = match t {
            "u64" => "return retv(0) | (u64)retv(1) << 32;",
            "u32" => "return retv(0);",
            _ => "",
        };
        if s.varargs {
            let _ = writeln!(h, "template <class... T> {t} {}(T... a) {{ stub({a:#x}u, {{(u32)a...}}); {ret} }}", s.name);
            continue;
        }
        let mut args: Vec<String> = s.regs.iter().map(|r| format!("a{r}")).collect();
        args.extend((0..s.nstk).map(|i| format!("k{i}")));
        let mut body = format!("stub({a:#x}u, {{{}}}); ", args.join(", "));
        for r in emit::extra(&s.rets) {
            let _ = write!(body, "if (o{r}) *o{r} = retv({r}); ");
        }
        let _ = writeln!(h, "inline {} {{ {body}{ret} }}", emit::proto(s, &s.name));
    }
    h.push_str("}\n");
    std::fs::write(dir.join("fw_test.h"), h).unwrap();
    let chunk = 120;
    let mut make = String::from("CXXFLAGS = -std=c++17 -O1 -w -fno-strict-aliasing -fwrapv\nOBJS =");
    for (c, v) in list.chunks(chunk).enumerate() {
        let mut t = String::from("#include \"fw_test.h\"\nnamespace fw {\n");
        for a in v {
            t.push_str(&text[a]);
        }
        let _ = writeln!(t, "#define CASE(n) extern \"C\" void run_##n(const u32 *a, u32 *r)");
        for (i, a) in v.iter().enumerate() {
            let s = &sigs[a];
            let na = s.regs.len() + s.nstk as usize;
            let mut args: Vec<String> = (0..na).map(|i| format!("a[{i}]")).collect();
            let ex = emit::extra(&s.rets);
            args.extend(ex.iter().map(|r| format!("r + {r}")));
            let call = format!("def_{}{}({})", s.name, if s.varargs { "__va" } else { "" }, args.join(", "));
            let body = match emit::ret_type(&s.rets) {
                "u64" => format!("u64 v = {call}; r[0] = (u32)v; r[1] = (u32)(v >> 32);"),
                "u32" => format!("r[0] = {call};"),
                _ => format!("{call};"),
            };
            let _ = writeln!(t, "CASE({}) {{ {body} }}", c * chunk + i);
        }
        t.push_str("}\n");
        std::fs::write(dir.join(format!("c{c}.cpp")), t).unwrap();
        let _ = write!(make, " c{c}.o");
    }
    let _ = writeln!(make, " main.o\ncheck: $(OBJS)\n\tg++ -o $@ $(OBJS)\n%.o: %.cpp fw_test.h\n\tg++ $(CXXFLAGS) -c $< -o $@");
    std::fs::write(dir.join("Makefile"), make).unwrap();
    let mut m = String::from(include_str!("check_main.cpp"));
    for i in 0..list.len() {
        let _ = writeln!(m, "extern \"C\" void run_{i}(const uint32_t *, uint32_t *);");
    }
    m.push_str("namespace fw {\n");
    for (i, d) in dicts.iter().enumerate() {
        let v: Vec<String> = d.iter().map(|x| format!("{x}u")).collect();
        let _ = writeln!(m, "static const u32 d{i}[] = {{{}}};", if v.is_empty() { "0".into() } else { v.join(",") });
    }
    m.push_str("const Fn table[] = {\n");
    for (i, a) in list.iter().enumerate() {
        let f = &funcs[a];
        let mask: u32 = f.rets.iter().map(|r| 1u32 << r).sum();
        let _ = writeln!(m, "{{run_{i}, {a:#x}u, {}, {mask}, {}, d{i}, {}}},", sigs[a].regs.len() + f.nstk as usize, f.varargs as u32, dicts[i].len());
    }
    m.push_str("};\nconst u32 ntable = sizeof table / sizeof *table;\n}\nint main(int c, char **v) { return fw::run(c, v); }\n");
    std::fs::write(dir.join("main.cpp"), m).unwrap();
    std::fs::write(dir.join("exercised.tsv"), table).unwrap();
    println!("{exercised} of {all} instructions exercised ({:.1} %)", 100.0 * exercised as f64 / all as f64);
    println!("{n} runs of {} functions ({lim} over the limit)", cov.len());
}

/// Constants compared with, and bits tested.
fn dictionary(f: &Func) -> Vec<u32> {
    let mut d: BTreeSet<u32> = BTreeSet::new();
    let mut look = |e: &E| {
        e.walk(&mut |e| {
            if let E::Bin(op, a, b) = e {
                if (Op::Eq as usize..=Op::GeS as usize).contains(&(*op as usize)) || *op == Op::And {
                    for x in [a, b] {
                        if let E::C(c) = **x {
                            d.insert(c);
                        }
                    }
                }
            }
        })
    };
    for b in &f.blocks {
        b.s.iter().for_each(|s| s.exprs().into_iter().for_each(&mut look));
        b.t.exprs().into_iter().for_each(&mut look);
    }
    for b in &f.blocks {
        if let T::Switch(_, v) = &b.t {
            d.extend(0..v.len() as u32);
        }
    }
    d.into_iter().collect()
}
