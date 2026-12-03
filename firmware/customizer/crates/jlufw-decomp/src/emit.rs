//! C text.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use crate::e::*;
use crate::simplify::{Role, Vars};
use crate::structure::A;

pub struct Sig {
    pub name: String,
    pub regs: Vec<u8>,
    pub nstk: u32,
    pub rets: Vec<u8>,
    pub varargs: bool,
}

pub struct Env<'a> {
    pub sigs: &'a HashMap<u32, Sig>,
    pub rom: &'a HashMap<u32, String>,
    pub cstr: &'a dyn Fn(u32) -> Option<String>,
    pub is_code: &'a dyn Fn(u32) -> bool,
}

pub fn ret_type(r: &[u8]) -> &'static str {
    if r.starts_with(&[0, 1]) {
        "u64"
    } else if r.contains(&0) {
        "u32"
    } else {
        "void"
    }
}
/// Returned registers beyond the C result.
pub fn extra(r: &[u8]) -> Vec<u8> {
    let skip = if r.starts_with(&[0, 1]) { 2 } else if r.contains(&0) { 1 } else { 0 };
    r[skip..].to_vec()
}

pub fn proto(s: &Sig, name: &str) -> String {
    let mut p: Vec<String> = s.regs.iter().map(|r| format!("u32 a{r}")).collect();
    p.extend((0..s.nstk).map(|i| format!("u32 k{i}")));
    p.extend(extra(&s.rets).iter().map(|r| format!("u32 *o{r}")));
    if p.is_empty() {
        p.push("void".into());
    }
    format!("{} {name}({})", ret_type(&s.rets), p.join(", "))
}

struct P<'a> {
    env: &'a Env<'a>,
    f: &'a Func,
    names: HashMap<Var, String>,
    out: String,
    n: usize,
}

const BASES: [(u32, u32, &str); 4] =
    [(0x158058, 0x158058 + 5704, "CFG"), (0x15BBF0, 0x15BBF0 + 15200, "GUI"), (0x1518B0, 0x157E48, "SYS"), (0x157E48, 0x157E80, "RTC")];

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '?' => o.push_str("\\?"),
            c if (c as u32) < 32 => {
                let _ = write!(o, "\\{:03o}", c as u32);
            }
            c => o.push(c),
        }
    }
    o
}

fn float_const(c: u32) -> String {
    let f = f32::from_bits(c);
    if f.is_finite() && (f == 0.0 || (1e-6..1e9).contains(&f.abs())) && f.to_bits() == c {
        let s = format!("{f:?}");
        format!("F({}f)", if s.contains(['.', 'e']) { s } else { s + ".0" })
    } else {
        format!("{c:#x}")
    }
}

impl P<'_> {
    fn name(&mut self, v: Var) -> String {
        if let Some(n) = self.names.get(&v) {
            return n.clone();
        }
        self.n += 1;
        let n = if self.f.wide.contains(&v) { format!("w{}", self.n) } else { format!("v{}", self.n) };
        self.names.insert(v, n.clone());
        n
    }
    fn c(&self, c: u32) -> String {
        if let Some(s) = (self.env.cstr)(c) {
            return format!("STR({c:#x}, \"{}\")", esc(&s));
        }
        if let Some(s) = self.env.sigs.get(&c) {
            return format!("FP({c:#x}, {})", s.name);
        }
        for (lo, hi, n) in BASES {
            if (lo..hi).contains(&c) {
                return if c == lo { n.into() } else { format!("{n} + {}", c - lo) };
            }
        }
        if c < 1000 {
            format!("{c}")
        } else if c > 0xFFFF_F000 {
            format!("-{}", c.wrapping_neg())
        } else if c < 100_000 && c % 10 == 0 {
            format!("{c}")
        } else {
            format!("{c:#x}")
        }
    }
    fn args(&mut self, v: &[E]) -> String {
        v.iter().map(|e| self.x(e, 0)).collect::<Vec<_>>().join(", ")
    }
    /// Precedence climbing; levels are C's, higher binds tighter.
    fn x(&mut self, e: &E, lvl: u8) -> String {
        let (s, l) = self.x0(e);
        if l < lvl {
            format!("({s})")
        } else {
            s
        }
    }
    fn x0(&mut self, e: &E) -> (String, u8) {
        match e {
            E::C(c) => {
                let s = self.c(*c);
                let l = if s.contains(" + ") { 10 } else if s.starts_with('-') { 12 } else { 15 };
                (s, l)
            }
            E::V(v) => (self.name(*v), 15),
            E::Frame(o) => {
                let k = o - self.f.low;
                if k == 0 {
                    ("fp".into(), 15)
                } else {
                    (format!("fp + {k}"), 10)
                }
            }
            E::Load(w, s, a) => {
                let a = self.x(a, 0);
                let m = match (w, s) {
                    (W::B, false) => "B",
                    (W::B, true) => "SB",
                    (W::H, false) => "H",
                    (W::H, true) => "SH",
                    (W::W, _) => "W",
                    (W::D, _) => "D",
                };
                (format!("{m}({a})"), 15)
            }
            E::Not(a) => (format!("~{}", self.x(a, 13)), 13),
            E::LNot(a) => (format!("!{}", self.x(a, 13)), 13),
            E::Lo(a) => (format!("(u32){}", self.x(a, 13)), 13),
            E::Hi(a) => (format!("HI32({})", self.x(a, 0)), 15),
            E::Pair(h, l) => (format!("PAIR({}, {})", self.x(h, 0), self.x(l, 0)), 15),
            E::Ext(a, p, l, s) => match (&**p, &**l) {
                (E::C(0), E::C(n @ (8 | 16))) => {
                    let t = if *s { "s" } else { "u" };
                    let inner = self.x(a, 13);
                    if *s {
                        (format!("(u32)(s{n}){inner}"), 13)
                    } else {
                        (format!("({t}{n}){inner}"), 13)
                    }
                }
                _ => {
                    let m = if *s { "SBITS" } else { "BITS" };
                    (format!("{m}({}, {}, {})", self.x(a, 0), self.x(p, 0), self.x(l, 0)), 15)
                }
            },
            E::Ins(o, v, p, l) => {
                (format!("SETBITS({}, {}, {}, {})", self.x(o, 0), self.x(v, 0), self.x(p, 0), self.x(l, 0)), 15)
            }
            E::FCmp(n, a, b) => {
                let (a, b) = (self.fx(a), self.fx(b));
                (format!("{n}({a}, {b})"), 15)
            }
            E::Func(n, v) => {
                if matches!(*n, "ftoi" | "ftou" | "fmin" | "fmax") || n.starts_with("fto") {
                    let a: Vec<String> = v.iter().map(|e| self.fx(e)).collect();
                    return (format!("{n}({})", a.join(", ")), 15);
                }
                (format!("{n}({})", self.args(v)), 15)
            }
            E::Bin64(op, a, b) => {
                let (n, sep) = match op {
                    Op::Add => (10, " + "),
                    Op::Sub => (10, " - "),
                    _ => (0, ""),
                };
                if n != 0 {
                    return (format!("{}{sep}{}", self.x64(a, n), self.x64(b, n + 1)), n);
                }
                let m = match op {
                    Op::Shl => "SHL64",
                    Op::Shr => "SHR64",
                    Op::Sar => "SAR64",
                    Op::DivU => "DIVU64",
                    _ => "DIVS64",
                };
                (format!("{m}({}, {})", self.x(a, 0), self.x(b, 0)), 15)
            }
            E::Bin(op, a, b) => self.bin(*op, a, b),
        }
    }
    fn x64(&mut self, e: &E, l: u8) -> String {
        match e {
            E::Pair(h, lo) if **h == E::C(0) => match **lo {
                E::C(c) => format!("(u64){c:#x}"),
                _ => format!("(u64){}", self.x(lo, 13)),
            },
            E::C(c) => format!("(u64){c:#x}"),
            e => self.x(e, l),
        }
    }
    fn fx(&mut self, e: &E) -> String {
        match e {
            E::C(c) => float_const(*c),
            e => self.x(e, 0),
        }
    }
    fn bin(&mut self, op: Op, a: &E, b: &E) -> (String, u8) {
        let simple = |s: &mut Self, sep: &str, l: u8| (format!("{} {sep} {}", s.x(a, l), s.x(b, l + 1)), l);
        match op {
            Op::Add => {
                if let E::C(c) = b {
                    if *c > 0xFFFF_0000 {
                        return (format!("{} - {}", self.x(a, 10), c.wrapping_neg()), 10);
                    }
                }
                simple(self, "+", 10)
            }
            Op::Sub => simple(self, "-", 10),
            Op::Mul => simple(self, "*", 11),
            Op::And => simple(self, "&", 6),
            Op::Or => simple(self, "|", 4),
            Op::Xor => simple(self, "^", 5),
            Op::Eq => simple(self, "==", 7),
            Op::Ne => simple(self, "!=", 7),
            Op::LAnd => simple(self, "&&", 3),
            Op::LOr => simple(self, "||", 2),
            Op::LtU | Op::LeU | Op::GtU | Op::GeU => {
                let s = ["<", "<=", ">", ">="][op as usize - Op::LtU as usize];
                simple(self, s, 8)
            }
            Op::LtS | Op::LeS | Op::GtS | Op::GeS => {
                let s = ["<", "<=", ">", ">="][op as usize - Op::LtS as usize];
                let f = |p: &mut Self, e: &E| match e {
                    E::C(c) => format!("{}", *c as i32),
                    e => format!("(s32){}", p.x(e, 13)),
                };
                let (x, y) = (f(self, a), f(self, b));
                (format!("{x} {s} {y}"), 8)
            }
            Op::DivU => match b {
                E::C(c) if *c != 0 => simple(self, "/", 11),
                _ => (format!("DIVU({}, {})", self.x(a, 0), self.x(b, 0)), 15),
            },
            Op::DivS => match b {
                E::C(c) if *c != 0 && *c != u32::MAX => (format!("(u32)((s32){} / {})", self.x(a, 13), *c as i32), 13),
                _ => (format!("DIVS({}, {})", self.x(a, 0), self.x(b, 0)), 15),
            },
            Op::Shl | Op::Shr => match b {
                E::C(c) if *c < 32 => simple(self, if op == Op::Shl { "<<" } else { ">>" }, 9),
                _ => (format!("{}({}, {})", if op == Op::Shl { "SHL" } else { "SHR" }, self.x(a, 0), self.x(b, 0)), 15),
            },
            Op::Sar => match b {
                E::C(c) if *c < 32 => (format!("(u32)((s32){} >> {c})", self.x(a, 13)), 13),
                _ => (format!("SAR({}, {})", self.x(a, 0), self.x(b, 0)), 15),
            },
            Op::Ror => (format!("ROR({}, {})", self.x(a, 0), self.x(b, 0)), 15),
            Op::Shift => (format!("SHIFT({}, {})", self.x(a, 0), self.x(b, 0)), 15),
            Op::FAdd | Op::FSub | Op::FMul | Op::FDiv => {
                let n = match op {
                    Op::FAdd => "fadd",
                    Op::FSub => "fsub",
                    Op::FMul => "fmul",
                    _ => "fdiv",
                };
                let (a, b) = (self.fx(a), self.fx(b));
                (format!("{n}({a}, {b})"), 15)
            }
        }
    }

    fn call(&mut self, c: &CallS) -> String {
        let mut args: Vec<String> = c.args.iter().map(|e| self.x(e, 0)).collect();
        match &c.tgt {
            Tgt::Addr(a) => {
                let sig = self.env.sigs.get(a);
                if let Some(s) = sig {
                    for r in extra(&s.rets) {
                        match c.rets.iter().find(|x| x.0 == r) {
                            Some((_, v)) => {
                                let n = self.name(*v);
                                args.push(format!("&{n}"));
                            }
                            None => args.push("0".into()),
                        }
                    }
                    let main = c.rets.iter().find(|x| x.0 == 0 || x.0 == 0x40);
                    let call = format!("{}({})", s.name, args.join(", "));
                    return match main {
                        Some((_, v)) => format!("{} = {call}", self.name(*v)),
                        None => call,
                    };
                }
                let name = self.env.rom.get(a).cloned().unwrap_or_else(|| format!("{a:#x}"));
                let wide = c.rets.iter().find(|x| x.0 == 0x40);
                let m = if wide.is_some() { "ROM64" } else { "ROM" };
                let t = if self.env.rom.contains_key(a) { format!("ROM_{name}") } else { name };
                let call = std::iter::once(t).chain(std::iter::once(args.len().to_string())).chain(args).collect::<Vec<_>>().join(", ");
                match c.rets.iter().find(|x| x.0 == 0 || x.0 == 0x40) {
                    Some((_, v)) => format!("{} = {m}({call})", self.name(*v)),
                    None => format!("{m}({call})"),
                }
            }
            Tgt::Ind(e) => {
                let t = self.x(e, 0);
                let wide = c.rets.iter().any(|x| x.0 == 0x40);
                let m = if wide { "CALL64" } else { "CALL" };
                let call = std::iter::once(t).chain(std::iter::once(args.len().to_string())).chain(args).collect::<Vec<_>>().join(", ");
                match c.rets.iter().find(|x| x.0 == 0 || x.0 == 0x40) {
                    Some((_, v)) => format!("{} = {m}({call})", self.name(*v)),
                    None => format!("{m}({call})"),
                }
            }
        }
    }

    fn stmt(&mut self, s: &S, ind: usize) {
        let pad = "    ".repeat(ind);
        let t = match s {
            S::Set(v, e) => {
                let n = self.name(*v);
                match e {
                    E::Bin(op @ (Op::Add | Op::Sub | Op::And | Op::Or | Op::Xor | Op::Mul), a, b) if **a == E::V(*v) => {
                        let (o, neg) = opeq(*op, b);
                        let r = match neg {
                            Some(k) => k.to_string(),
                            None => self.x(b, 0),
                        };
                        format!("{n} {o} {r};")
                    }
                    e => {
                        let r = if self.f.wide.contains(v) { self.x64(e, 0) } else { self.x(e, 0) };
                        format!("{n} = {r};")
                    }
                }
            }
            S::Store(w, a, v) => {
                let m = match w {
                    W::B => "B",
                    W::H => "H",
                    W::W => "W",
                    W::D => "D",
                };
                let at = self.x(a, 0);
                match v {
                    E::Bin(op @ (Op::Add | Op::Sub | Op::And | Op::Or | Op::Xor), x, b)
                        if **x == E::load(*w, false, a.clone()) =>
                    {
                        let (o, neg) = opeq(*op, b);
                        let r = match neg {
                            Some(k) => k.to_string(),
                            None => self.x(b, 0),
                        };
                        format!("{m}({at}) {o} {r};")
                    }
                    v => {
                        let r = if *w == W::D { self.x64(v, 0) } else { self.x(v, 0) };
                        format!("{m}({at}) = {r};")
                    }
                }
            }
            S::Call(c) => self.call(c) + ";",
            S::Asm(x) => format!("ASM(\"{}\");", esc(x)),
            _ => String::new(),
        };
        let _ = writeln!(self.out, "{pad}{t}");
    }

    fn body(&mut self, v: &[A], ind: usize) {
        let pad = "    ".repeat(ind);
        let mut i = 0;
        while i < v.len() {
            let a = &v[i];
            i += 1;
            match a {
                A::S(s) => self.stmt(s, ind),
                A::If(c, x, y) => {
                    let c = self.x(c, 0);
                    let _ = writeln!(self.out, "{pad}if ({c}) {{");
                    self.body(x, ind + 1);
                    let mut y = y;
                    // else-if chains
                    loop {
                        match &y[..] {
                            [] => {
                                let _ = writeln!(self.out, "{pad}}}");
                                break;
                            }
                            [A::If(c, x2, y2)] => {
                                let c = self.x(c, 0);
                                let _ = writeln!(self.out, "{pad}}} else if ({c}) {{");
                                self.body(x2, ind + 1);
                                y = y2;
                            }
                            _ => {
                                let _ = writeln!(self.out, "{pad}}} else {{");
                                self.body(y, ind + 1);
                                let _ = writeln!(self.out, "{pad}}}");
                                break;
                            }
                        }
                    }
                }
                A::Loop(x) => {
                    let _ = writeln!(self.out, "{pad}for (;;) {{\n{pad}    LOOP;");
                    self.body(x, ind + 1);
                    let _ = writeln!(self.out, "{pad}}}");
                }
                A::While(c, x) => {
                    let c = self.x(c, 0);
                    let _ = writeln!(self.out, "{pad}while ({c}) {{\n{pad}    LOOP;");
                    self.body(x, ind + 1);
                    let _ = writeln!(self.out, "{pad}}}");
                }
                A::DoWhile(x, c) => {
                    let _ = writeln!(self.out, "{pad}do {{\n{pad}    LOOP;");
                    self.body(x, ind + 1);
                    let c = self.x(c, 0);
                    let _ = writeln!(self.out, "{pad}}} while ({c});");
                }
                A::Switch(e, cases) => {
                    let e = self.x(e, 0);
                    let _ = writeln!(self.out, "{pad}switch ({e}) {{");
                    for (k, b) in cases {
                        for x in k {
                            let _ = writeln!(self.out, "{pad}case {x}:");
                        }
                        self.body(b, ind + 1);
                        if !matches!(b.last(), Some(A::Ret(_) | A::Goto(_) | A::Continue | A::Stop)) {
                            let _ = writeln!(self.out, "{pad}    break;");
                        }
                    }
                    let _ = writeln!(self.out, "{pad}}}");
                }
                A::Goto(b) => {
                    let _ = writeln!(self.out, "{pad}GOTO(L{b});");
                }
                A::Label(b) => {
                    let _ = writeln!(self.out, "L{b}:;");
                }
                A::Break => {
                    let _ = writeln!(self.out, "{pad}break;");
                }
                A::Continue => {
                    let _ = writeln!(self.out, "{pad}continue;");
                }
                A::Stop => {
                    let _ = writeln!(self.out, "{pad}STOP;");
                }
                A::Ret(v) => {
                    let r = &self.f.rets.clone();
                    let skip = r.len() - extra(r).len();
                    for (k, e) in extra(r).iter().zip(&v[skip..]) {
                        let e = self.x(e, 0);
                        let _ = writeln!(self.out, "{pad}if (o{k}) *o{k} = {e};");
                    }
                    let t = match ret_type(r) {
                        "u64" => {
                            let mut p = E::Pair(Box::new(v[1].clone()), Box::new(v[0].clone()));
                            crate::simplify::fold(&mut p);
                            format!("return {};", self.x64(&p, 0))
                        }
                        "u32" => format!("return {};", self.x(&v[0], 0)),
                        _ => "return;".into(),
                    };
                    let last = ind == 1 && i == v.len() && false;
                    if !last {
                        let _ = writeln!(self.out, "{pad}{t}");
                    }
                }
            }
        }
    }
}

fn opeq(op: Op, b: &E) -> (&'static str, Option<u32>) {
    match (op, b) {
        (Op::Add, E::C(c)) if *c > 0xFFFF_0000 => ("-=", Some(c.wrapping_neg())),
        (Op::Add, _) => ("+=", None),
        (Op::Sub, _) => ("-=", None),
        (Op::And, _) => ("&=", None),
        (Op::Or, _) => ("|=", None),
        (Op::Xor, _) => ("^=", None),
        _ => ("*=", None),
    }
}

/// The whole function as C.
pub fn function(f: &Func, vars: &Vars, ast: &[A], env: &Env) -> String {
    let sig = &env.sigs[&f.entry];
    let mut p = P { env, f, names: HashMap::new(), out: String::new(), n: 0 };
    for (v, r) in &vars.params {
        p.names.insert(
            *v,
            match r {
                Role::Reg(r) => format!("a{r}"),
                Role::Stack(i) => format!("k{i}"),
            },
        );
    }
    p.body(ast, 1);
    let body = std::mem::take(&mut p.out);
    let mut decl: BTreeSet<(usize, String)> = BTreeSet::new();
    let mut zero: BTreeSet<String> = BTreeSet::new();
    for (v, n) in &p.names {
        if vars.params.contains_key(v) {
            continue;
        }
        if vars.undef.contains(v) {
            zero.insert(n.clone());
        }
        decl.insert((n[1..].parse().unwrap_or(0), n.clone()));
    }
    let mut out = format!("{} {{\n", proto(sig, &format!("FN({}{})", sig.name, if sig.varargs { "__va" } else { "" })));
    for (t, pre) in [("u32", 'v'), ("u64", 'w')] {
        let l: Vec<String> = decl
            .iter()
            .filter(|d| d.1.starts_with(pre))
            .map(|d| if zero.contains(&d.1) { format!("{} = 0", d.1) } else { d.1.clone() })
            .collect();
        for c in l.chunks(14) {
            let _ = writeln!(out, "    {t} {};", c.join(", "));
        }
    }
    if body.contains("fp") && (f.mem || f.varargs) {
        let _ = writeln!(out, "    u32 fp = FRAME({});", -f.low);
    }
    out + &body + "}\n"
}
