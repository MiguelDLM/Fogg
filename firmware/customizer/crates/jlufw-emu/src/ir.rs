//! Parse the pseudo-C that JieLi's `objdump` prints for pi32v2 into an executable form.

/// Register numbers: 0..=15 general, then these.
pub const SP: u8 = 16;
pub const RETS: u8 = 17;
pub const PSR: u8 = 18;
/// System registers we do not model: reads give 0, writes are dropped.
pub const SYS: u8 = 19;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Width {
    B,
    H,
    W,
    D,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Index {
    /// base + imm
    Imm(i32),
    /// base + (reg << n)
    Reg(u8, u8),
    /// use base, then base += imm / reg
    PostImm(i32),
    PostReg(u8),
    /// base += imm / reg, then use it
    PreImm(i32),
    PreReg(u8),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mem {
    pub width: Width,
    pub base: u8,
    pub index: Index,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    DivU,
    DivS,
    ModGuard,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Sar,
    /// `<>`: rotate right. The vendor compiler writes `(x >> 24) | (x << 8)` as `r0 = r0 <> 24` [L].
    Ror,
    /// Variable shift: left when positive, right when negative (`><`).
    Shift,
    FAdd,
    FSub,
    FMul,
    FDiv,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Expr {
    Reg(u8),
    /// r(n+1):r(n)
    Pair(u8),
    Imm(i64),
    Mem(Mem, bool),
    Not(Box<Expr>),
    Bin(Bin, Box<Expr>, Box<Expr>),
    /// a + b + c / a - b - !c
    AddC(Box<Expr>, Box<Expr>),
    SubC(Box<Expr>, Box<Expr>),
    Part(u8, &'static str, bool),
    Extract(Box<Expr>, Box<Expr>, Box<Expr>, bool),
    Func(&'static str, Vec<Expr>, &'static str),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Dst {
    Reg(u8),
    Pair(u8),
    Mem(Mem),
    Low(u8),
    High(u8),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Unsigned,
    Signed,
    /// bool: true when an unordered operand satisfies the comparison
    Float(bool),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cond {
    pub a: Expr,
    pub b: Expr,
    pub cmp: Cmp,
    pub kind: Kind,
    /// `--rN`: decrement first
    pub dec: Option<u8>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Op {
    Nop,
    Assign(Dst, Expr, /* sets carry */ bool),
    /// dst op= expr
    Modify(Dst, Bin, Expr),
    /// 64-bit multiply-accumulate: pair += / -= a*b
    Mac(u8, bool, Expr, Expr, bool),
    Insert(u8, Expr, Expr, Expr),
    Push(Vec<u8>),
    Pop(Vec<u8>),
    /// `{..} = [base+]` / `[base+] = {..}`, ascending; the flag is `++` (write-back)
    LoadMulti(Vec<u8>, u8, bool),
    StoreMulti(u8, Vec<u8>, bool),
    Goto(u32),
    GotoReg(u8),
    Branch(Cond, u32),
    /// Conditional block: (else_start or end, end)
    If(Cond, u32, u32),
    /// Zero-overhead loop over [start, end); count register or constant
    Rep(Result<u8, u32>, u32, u32),
    Call(u32),
    CallReg(u8),
    Ret,
    TableB(u8),
    TableH(u8),
    /// `testset`: the lock is always free
    TestSet,
    BranchEq(u32),
    Unsupported,
}

/// Block bounds found while sweeping the listing.
#[derive(Clone, Copy, Default, Debug)]
pub struct Block {
    pub els: u32,
    pub end: u32,
}

struct P<'a> {
    t: Vec<&'a str>,
    i: usize,
}

fn tokenize(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        let st = i;
        // Subtraction is always printed with spaces around it.
        let neg = c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit);
        if c.is_ascii_alphanumeric() || c == b'_' || neg {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else {
            const OPS: [&str; 22] = [
                "<<<=", ">>>=", "<<=", ">>=", "<<<", ">>>", "++=", "<<", ">>", "<>", "><", "<=", ">=", "==", "!=",
                "+=", "-=", "*=", "&=", "|=", "^=", "++",
            ];
            let l = OPS.iter().find(|o| s[i..].starts_with(**o)).map_or(1, |o| o.len());
            i += if s[i..].starts_with("--") { 2 } else { l };
        }
        out.push(&s[st..i]);
    }
    out
}

fn reg(t: &str) -> Option<u8> {
    match t {
        "sp" => return Some(SP),
        "rets" => return Some(RETS),
        "psr" => return Some(PSR),
        "cnum" | "icfg" | "reti" | "retx" | "rete" | "sr4" | "ssp" | "usp" | "cc" | "pc" => return Some(SYS),
        _ => {}
    }
    let n: u8 = t.strip_prefix('r')?.parse().ok()?;
    (n < 16).then_some(n)
}
fn pair(t: &str) -> Option<u8> {
    let (h, l) = t.split_once('_')?;
    let (h, l) = (reg(h)?, reg(l)?);
    (h == l + 1).then_some(l)
}
fn num(t: &str) -> Option<i64> {
    let (neg, u) = t.strip_prefix('-').map_or((false, t), |u| (true, u));
    let v = match u.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16).ok()?,
        None => u.parse().ok()?,
    };
    Some(if neg { -v } else { v })
}

impl<'a> P<'a> {
    fn peek(&self) -> &'a str {
        self.t.get(self.i).copied().unwrap_or("")
    }
    fn at(&self, k: usize) -> &'a str {
        self.t.get(self.i + k).copied().unwrap_or("")
    }
    fn next(&mut self) -> &'a str {
        let t = self.peek();
        self.i += 1;
        t
    }
    fn eat(&mut self, s: &str) -> Option<()> {
        (self.next() == s).then_some(())
    }
    fn end(&self) -> bool {
        self.i >= self.t.len()
    }

    fn mem(&mut self, width: Width) -> Option<Mem> {
        self.eat("[")?;
        let pre = self.peek() == "++";
        if pre {
            self.next();
        }
        let base = reg(self.next())?;
        let m = |index| Some(Mem { width, base, index });
        if pre {
            self.eat("=")?;
            let t = self.next();
            self.eat("]")?;
            return match reg(t) {
                Some(r) => m(Index::PreReg(r)),
                None => m(Index::PreImm(num(t)? as i32)),
            };
        }
        match self.next() {
            "]" => m(Index::Imm(0)),
            "+" => {
                let t = self.next();
                if let Some(r) = reg(t) {
                    let mut sh = 0;
                    if self.peek() == "<<" {
                        self.next();
                        sh = num(self.next())? as u8;
                    }
                    self.eat("]")?;
                    m(Index::Reg(r, sh))
                } else {
                    let v = num(t)? as i32;
                    self.eat("]")?;
                    m(Index::Imm(v))
                }
            }
            "++=" => {
                let t = self.next();
                self.eat("]")?;
                match reg(t) {
                    Some(r) => m(Index::PostReg(r)),
                    None => m(Index::PostImm(num(t)? as i32)),
                }
            }
            t if t.starts_with('-') => {
                let v = num(t)? as i32;
                self.eat("]")?;
                m(Index::Imm(v))
            }
            _ => None,
        }
    }

    fn suffix(&mut self) -> &'a str {
        if self.peek() == "(" && self.at(2) == ")" && reg(self.at(1)).is_none() && num(self.at(1)).is_none() {
            let s = self.at(1);
            self.i += 3;
            return s;
        }
        ""
    }

    fn term(&mut self) -> Option<Expr> {
        let t = self.peek();
        let w = match (t, self.at(1)) {
            ("[", _) => Some((Width::W, 0)),
            ("b", "[") => Some((Width::B, 1)),
            ("h", "[") => Some((Width::H, 1)),
            ("d", "[") => Some((Width::D, 1)),
            _ => None,
        };
        if let Some((w, skip)) = w {
            self.i += skip;
            let m = self.mem(w)?;
            let s = self.suffix();
            return Some(Expr::Mem(m, s == "s"));
        }
        if t == "~" {
            self.next();
            return Some(Expr::Not(Box::new(self.term()?)));
        }
        if t == "(" {
            self.next();
            let a = self.term()?;
            let e = if self.peek() == "<<" {
                self.next();
                Expr::Bin(Bin::Shl, Box::new(a), Box::new(self.term()?))
            } else {
                a
            };
            self.eat(")")?;
            return Some(e);
        }
        if self.at(1) == "(" && reg(t).is_none() && num(t).is_none() {
            return self.func();
        }
        self.next();
        if let Some(p) = pair(t) {
            return Some(Expr::Pair(p));
        }
        if let Some(r) = reg(t) {
            if self.peek() == "." {
                self.next();
                let part = match self.next() {
                    "l" => "l",
                    "h" => "h",
                    "b0" => "b0",
                    "b1" => "b1",
                    "b2" => "b2",
                    "b3" => "b3",
                    _ => return None,
                };
                let s = self.suffix();
                return Some(Expr::Part(r, part, s == "s"));
            }
            return Some(Expr::Reg(r));
        }
        Some(Expr::Imm(num(t)?))
    }

    fn func(&mut self) -> Option<Expr> {
        let name = self.next();
        self.eat("(")?;
        if name == "uextra" || name == "sextra" {
            let a = self.term()?;
            let f = |p: &mut Self| -> Option<Expr> {
                p.eat(",")?;
                p.next(); // p / l
                p.eat(":")?;
                let t = p.next();
                if let Some(r) = reg(t) {
                    // rN[hi:lo] bit field
                    p.eat("[")?;
                    let hi = num(p.next())?;
                    p.eat(":")?;
                    let lo = num(p.next())?;
                    p.eat("]")?;
                    let sh = Expr::Bin(Bin::Shr, Box::new(Expr::Reg(r)), Box::new(Expr::Imm(lo)));
                    return Some(Expr::Bin(Bin::And, Box::new(sh), Box::new(Expr::Imm((1 << (hi - lo + 1)) - 1))));
                }
                Some(Expr::Imm(num(t)?))
            };
            let (p, l) = (f(self)?, f(self)?);
            self.eat(")")?;
            return Some(Expr::Extract(Box::new(a), Box::new(p), Box::new(l), name == "sextra"));
        }
        if name == "copex" {
            // The maths coprocessor: copex(pair) (operation)
            let a = self.term()?;
            self.eat(")")?;
            self.eat("(")?;
            let n = num(self.next())?;
            self.eat(")")?;
            return Some(Expr::Func("copex", vec![a, Expr::Imm(n)], "s"));
        }
        const NAMES: [&str; 17] = [
            "itof", "utof", "ftoi", "ftou", "ftof", "abs", "smin", "smax", "umin", "umax", "fmin", "fmax", "rev8",
            "clz", "sat16", "sat8", "rev16",
        ];
        let name = NAMES.iter().find(|n| **n == name)?;
        let mut args = vec![self.term()?];
        while self.peek() == "," {
            self.next();
            args.push(self.term()?);
        }
        self.eat(")")?;
        let mode = match self.suffix() {
            "trunc" => "trunc",
            "floor" => "floor",
            "ceil" => "ceil",
            "round" => "round",
            "u" => "u",
            _ => "s",
        };
        Some(Expr::Func(name, args, mode))
    }

    fn rhs(&mut self) -> Option<Expr> {
        let a = self.term()?;
        if self.end() {
            return Some(a);
        }
        let op = self.next();
        let b = self.term()?;
        if self.at(1) == "c" && self.peek() == "+" && op == "+" {
            self.i += 2;
            return Some(Expr::AddC(Box::new(a), Box::new(b)));
        }
        if op == "-" && self.peek() == "-" && self.at(1) == "!" && self.at(2) == "c" {
            self.i += 3;
            return Some(Expr::SubC(Box::new(a), Box::new(b)));
        }
        let s = self.suffix();
        let bin = match (op, s) {
            ("+", "f") => Bin::FAdd,
            ("-", "f") => Bin::FSub,
            ("*", "f") => Bin::FMul,
            ("/", "f") => Bin::FDiv,
            ("+", _) => Bin::Add,
            ("-", _) => Bin::Sub,
            ("*", _) => Bin::Mul,
            ("/", "u") => Bin::DivU,
            ("/", _) => Bin::DivS,
            ("&", _) => Bin::And,
            ("|", _) => Bin::Or,
            ("^", _) => Bin::Xor,
            ("<<" | "<<<", _) => Bin::Shl,
            (">>", "s") => Bin::Sar,
            (">>", _) => Bin::Shr,
            (">>>", _) => Bin::Sar,
            ("<>", _) => Bin::Ror,
            ("><", _) => Bin::Shift,
            _ => return None,
        };
        if matches!(bin, Bin::Mul) && s == "s" {
            // Widening signed product; only meaningful with a pair destination.
            return self.end().then(|| Expr::Func("smull", vec![a, b], "s"));
        }
        if matches!(bin, Bin::Mul) && s == "u" {
            return self.end().then(|| Expr::Func("umull", vec![a, b], "u"));
        }
        self.end().then(|| Expr::Bin(bin, Box::new(a), Box::new(b)))
    }

    fn cond(&mut self, kw: &str) -> Option<Cond> {
        self.eat("(")?;
        let mut dec = None;
        let a = if self.peek() == "--" {
            self.next();
            let r = reg(self.next())?;
            dec = Some(r);
            Expr::Reg(r)
        } else if self.peek() == "(" {
            self.next();
            let x = self.term()?;
            self.eat("&")?;
            let y = self.term()?;
            self.eat(")")?;
            Expr::Bin(Bin::And, Box::new(x), Box::new(y))
        } else {
            self.term()?
        };
        let mut op = self.next();
        let mut uno = false;
        if op == "u" {
            uno = true;
            op = self.next();
        }
        let cmp = match op {
            "==" => Cmp::Eq,
            "!=" => Cmp::Ne,
            "<" => Cmp::Lt,
            "<=" => Cmp::Le,
            ">" => Cmp::Gt,
            ">=" => Cmp::Ge,
            _ => return None,
        };
        let b = self.term()?;
        self.eat(")")?;
        let kind = match kw {
            "if" => Kind::Unsigned,
            "ifs" => Kind::Signed,
            _ => Kind::Float(uno),
        };
        Some(Cond { a, b, cmp, kind, dec })
    }
}

/// `{rets, r7-r4}` → register list in ascending stack order.
fn reg_list(s: &str) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    for part in s.split(',').map(str::trim) {
        if let Some((a, b)) = part.split_once('-') {
            let (hi, lo) = (reg(a)?, reg(b)?);
            v.extend((lo..=hi).rev());
        } else if part == "pc" {
            v.push(RETS + 100); // marks a return
        } else {
            v.push(reg(part)?);
        }
    }
    v.reverse();
    Some(v)
}
pub const POP_PC: u8 = RETS + 100;

fn parse_dst(p: &mut P) -> Option<Dst> {
    let t = p.peek();
    if let Some(l) = pair(t) {
        p.next();
        return Some(Dst::Pair(l));
    }
    if let Some(r) = reg(t) {
        p.next();
        if p.peek() == "." {
            p.next();
            return match p.next() {
                "l" => Some(Dst::Low(r)),
                "h" => Some(Dst::High(r)),
                _ => None,
            };
        }
        return Some(Dst::Reg(r));
    }
    match p.term()? {
        Expr::Mem(m, _) => Some(Dst::Mem(m)),
        _ => None,
    }
}

/// Parse one instruction. `next` is the address right after it.
pub fn parse(text: &str, next: u32, block: Block) -> Op {
    parse_inner(text, next, block).unwrap_or(Op::Unsupported)
}

fn parse_inner(text: &str, next: u32, block: Block) -> Option<Op> {
    let text = text.trim();
    let rel = |t: &str| num(t).map(|v| next.wrapping_add(v as u32));
    // Multi-register forms.
    if let Some(s) = text.strip_prefix("[--sp] = ") {
        let s = s.trim_start_matches('{').trim_end_matches('}');
        if text.contains('{') || s == "rets" {
            return Some(Op::Push(reg_list(s)?));
        }
    }
    if let Some(s) = text.strip_suffix(" = [sp++]") {
        return Some(Op::Pop(reg_list(s.trim_start_matches('{').trim_end_matches('}'))?));
    }
    if let Some(s) = text.strip_prefix('{') {
        let (list, m) = s.split_once("} = [")?;
        if let Some(b) = m.strip_suffix("+]") {
            let wb = b.ends_with('+');
            return Some(Op::LoadMulti(reg_list(list)?, reg(b.trim_end_matches('+'))?, wb));
        }
        return None;
    }
    if let Some((m, list)) = text.split_once("+] = {") {
        let b = m.trim_start_matches('[');
        return Some(Op::StoreMulti(reg(b.trim_end_matches('+'))?, reg_list(list.trim_end_matches('}'))?, b.ends_with('+')));
    }

    let mut p = P { t: tokenize(text), i: 0 };
    match p.peek() {
        "nop" | "csync" | "ssync" | "idle" | "wfe" | "sevg" | "sevl" | "lockset" | "lockclr" | "cli" | "sti"
        | "btbclr" | "pfetch" | "flush" | "iflush" | "flushinv" => return Some(Op::Nop),
        "testset" => return Some(Op::TestSet),
        "rts" | "rtns" => return Some(Op::Ret),
        "goto" => {
            let t = p.at(1);
            return match reg(t) {
                Some(r) => Some(Op::GotoReg(r)),
                None => Some(Op::Goto(rel(t)?)),
            };
        }
        "call" | "callns" => {
            let t = p.at(1);
            return match reg(t) {
                Some(r) => Some(Op::CallReg(r)),
                None => Some(Op::Call(rel(t)?)),
            };
        }
        "tbb" => return Some(Op::TableB(reg(p.at(2))?)),
        "tbh" => return Some(Op::TableH(reg(p.at(2))?)),
        "ifeq" => return Some(Op::BranchEq(rel(p.at(2))?)),
        "if" | "ifs" | "iff" => {
            let kw = p.next();
            let c = p.cond(kw)?;
            return match p.next() {
                "goto" => Some(Op::Branch(c, rel(p.next())?)),
                "{" => Some(Op::If(c, block.els, block.end)),
                _ => None,
            };
        }
        "rep" => {
            p.next();
            let _bytes = p.next();
            let t = p.next();
            p.eat("{")?;
            let n = match reg(t) {
                Some(r) => Ok(r),
                None => Err(num(t)? as u32),
            };
            return Some(Op::Rep(n, next, block.end));
        }
        "pc" => return None,
        _ => {}
    }
    let dst = parse_dst(&mut p)?;
    let op = p.next();
    if op == "=" {
        // `pair = h[..]*h[..]`-style DSP forms fall through to None.
        let e = p.rhs()?;
        if !p.end() {
            return None;
        }
        // Every integer add/subtract sets the flags (checked over the whole image: the users of
        // `c` always sit right after one, whatever its encoding).
        let carry = matches!(dst, Dst::Reg(_))
            && matches!(e, Expr::Bin(Bin::Add | Bin::Sub, ..) | Expr::AddC(..) | Expr::SubC(..));
        return Some(Op::Assign(dst, e, carry));
    }
    if op == "<=" {
        // r0 <= insert(r1, p:8, l:8)
        p.eat("insert")?;
        p.eat("(")?;
        let a = p.term()?;
        let f = |p: &mut P| -> Option<Expr> {
            p.eat(",")?;
            p.next();
            p.eat(":")?;
            p.term()
        };
        let (pos, len) = (f(&mut p)?, f(&mut p)?);
        let Dst::Reg(r) = dst else { return None };
        return Some(Op::Insert(r, a, pos, len));
    }
    if let (Dst::Pair(l), "+=" | "-=") = (&dst, op) {
        let a = p.term()?;
        if p.peek() == "*" {
            p.next();
            let b = p.term()?;
            let s = p.suffix();
            return p.end().then_some(Op::Mac(*l, op == "-=", a, b, s != "u"));
        }
        return None;
    }
    let bin = match op {
        "+=" => Bin::Add,
        "-=" => Bin::Sub,
        "*=" => Bin::Mul,
        "&=" => Bin::And,
        "|=" => Bin::Or,
        "^=" => Bin::Xor,
        "<<=" | "<<<=" => Bin::Shl,
        ">>=" => Bin::Shr,
        ">>>=" => Bin::Sar,
        _ => return None,
    };
    let e = p.rhs_or_fmac(&dst, bin)?;
    if !p.end() {
        return None;
    }
    if let Expr::Bin(Bin::FMul, ..) = e {
        // r += a * b (f)
        let Dst::Reg(r) = dst else { return None };
        let f = if bin == Bin::Sub { Bin::FSub } else { Bin::FAdd };
        return Some(Op::Assign(Dst::Reg(r), Expr::Bin(f, Box::new(Expr::Reg(r)), Box::new(e)), false));
    }
    Some(Op::Modify(dst, bin, e))
}

impl P<'_> {
    fn rhs_or_fmac(&mut self, _d: &Dst, _b: Bin) -> Option<Expr> {
        self.rhs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Op {
        parse(s, 0x1000, Block::default())
    }

    #[test]
    fn forms() {
        assert_eq!(p("r0 = r1 + -1"), Op::Assign(Dst::Reg(0), Expr::Bin(Bin::Add, Box::new(Expr::Reg(1)), Box::new(Expr::Imm(-1))), true));
        assert_eq!(p("[--sp] = {rets, r5, r4}"), Op::Push(vec![4, 5, RETS]));
        assert_eq!(p("{pc, r7-r4} = [sp++]"), Op::Pop(vec![4, 5, 6, 7, POP_PC]));
        assert_eq!(p("goto -8"), Op::Goto(0xFF8));
        assert!(matches!(p("ifs (r0 > -1) goto 4"), Op::Branch(Cond { kind: Kind::Signed, cmp: Cmp::Gt, .. }, 0x1004)));
        assert!(matches!(p("r1 = [r0+r1<<2]"), Op::Assign(Dst::Reg(1), Expr::Mem(Mem { index: Index::Reg(1, 2), .. }, false), _)));
        assert!(matches!(p("r9 = r3 + r1 + c"), Op::Assign(_, Expr::AddC(..), true)));
        assert!(matches!(p("r7 = r13 - r5 - !c"), Op::Assign(_, Expr::SubC(..), true)));
        assert!(matches!(p("r0 = 0x1D2 - r0"), Op::Assign(_, Expr::Bin(Bin::Sub, ..), true)));
        assert!(matches!(p("[r2+0] &= ~(1 << r1)"), Op::Modify(Dst::Mem(_), Bin::And, Expr::Not(_))));
        assert!(matches!(p("iff (r0 u>= r1) goto 8"), Op::Branch(Cond { kind: Kind::Float(true), .. }, _)));
        assert!(matches!(p("r3_r2 += r5 * r5 (s)"), Op::Mac(2, false, ..)));
        assert!(matches!(p("d[sp+16] = r7_r6"), Op::Assign(Dst::Mem(Mem { width: Width::D, .. }), Expr::Pair(6), _)));
        assert!(matches!(p("if (--r1 != 0) goto -4"), Op::Branch(Cond { dec: Some(1), .. }, _)));
        assert!(matches!(p("r0 <= insert(r1, p:24, l:8)"), Op::Insert(0, ..)));
        assert!(matches!(p("r5 = ftoi(r3) (trunc)"), Op::Assign(_, Expr::Func("ftoi", _, "trunc"), _)));
        assert!(matches!(p("tbb [r10]"), Op::TableB(10)));
        // `<>` rotates right: the vendor clang writes (x >> 24) | (x << 8) as `r0 = r0 <> 24` and
        // (x << 24) | (x >> 8) as `r0 = r0 <> 8` [L]. It was taken as a left rotation until 2026-12-03,
        // which broke app-host's in_transfer() in the emulator only.
        assert!(matches!(p("r1 = r0 <> 24"), Op::Assign(Dst::Reg(1), Expr::Bin(Bin::Ror, ..), _)));
    }
}
