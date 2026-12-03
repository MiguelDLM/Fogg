//! Machine code to [`Func`].

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use jlufw_emu::dis::Dis;
use jlufw_emu::ir::{self, Bin, Cmp, Cond, Dst, Expr, Index, Kind, Mem, Op as I, Width, POP_PC, PSR, RETS, SP, SYS};

use crate::e::*;

pub struct Lifter<'a> {
    pub dis: &'a mut Dis,
    pub entries: &'a HashSet<u32>,
    /// Code ranges.
    pub code: &'a [(u32, u32)],
    /// Reads the image, for jump tables.
    pub read: &'a dyn Fn(u32) -> u8,
}

type Key = u64;
const REPK: u64 = 1 << 32;
const TAILK: u64 = 1 << 33;

struct Ctx<'f> {
    f: &'f mut Func,
    out: Vec<S>,
    sp: i32,
    tmp: &'f mut Var,
    /// Address of the instruction, for calls.
    at: u32,
}

fn width(w: Width) -> W {
    match w {
        Width::B => W::B,
        Width::H => W::H,
        Width::W => W::W,
        Width::D => W::D,
    }
}

impl Ctx<'_> {
    fn tmp(&mut self, e: E, wide: bool) -> E {
        let v = *self.tmp;
        *self.tmp += 1;
        if wide {
            self.f.wide.insert(v);
        }
        self.out.push(S::Set(v, e));
        E::V(v)
    }
    fn reg(&self, r: u8) -> E {
        match r {
            SP => E::Frame(self.sp),
            RETS => E::Func("RETADDR", vec![]),
            PSR => [(CARRY, 1), (ZERO, 2), (NEG, 3)].iter().fold(E::V(OVER), |e, (v, n)| {
                E::bin(Op::Or, e, E::bin(Op::Shl, E::V(*v), E::C(*n)))
            }),
            SYS => E::C(0),
            r => E::V(r as Var),
        }
    }
    fn low(&mut self, off: i32) {
        self.f.low = self.f.low.min(off);
    }
    /// Effective address, with base updates emitted.
    fn addr(&mut self, m: &Mem) -> Result<E, String> {
        let base = self.reg(m.base);
        let add = |b: E, i: i32| match b {
            E::Frame(o) => E::Frame(o + i),
            b if i == 0 => b,
            b => E::bin(Op::Add, b, E::c(i as i64)),
        };
        if m.base == SP && !matches!(m.index, Index::Imm(_) | Index::Reg(..)) {
            return Err("pila con posincremento".into());
        }
        Ok(match m.index {
            Index::Imm(i) => add(base, i),
            Index::Reg(r, s) => {
                let x = if s == 0 { self.reg(r) } else { E::bin(Op::Shl, self.reg(r), E::C(s as u32)) };
                E::bin(Op::Add, base, x)
            }
            Index::PostImm(_) | Index::PostReg(_) => {
                let t = self.tmp(base, false);
                let n = match m.index {
                    Index::PostImm(i) => add(t.clone(), i),
                    Index::PostReg(r) => E::bin(Op::Add, t.clone(), self.reg(r)),
                    _ => unreachable!(),
                };
                self.out.push(S::Set(m.base as Var, n));
                t
            }
            Index::PreImm(_) | Index::PreReg(_) => {
                let n = match m.index {
                    Index::PreImm(i) => add(base, i),
                    Index::PreReg(r) => E::bin(Op::Add, base, self.reg(r)),
                    _ => unreachable!(),
                };
                self.out.push(S::Set(m.base as Var, n));
                self.tmp(E::V(m.base as Var), false)
            }
        })
    }
    fn note_frame(&mut self, a: &E) {
        if let E::Frame(o) = a {
            let o = *o;
            self.low(o);
        }
    }
    /// Value and whether it is 64 bits wide.
    fn ex(&mut self, e: &Expr) -> Result<(E, bool), String> {
        Ok(match e {
            Expr::Reg(r) => (self.reg(*r), false),
            Expr::Pair(l) => (E::Pair(Box::new(self.reg(*l + 1)), Box::new(self.reg(*l))), true),
            Expr::Imm(i) => (E::c(*i), false),
            Expr::Mem(m, s) => {
                let a = self.addr(m)?;
                self.note_frame(&a);
                (E::load(width(m.width), *s, a), m.width == Width::D)
            }
            Expr::Not(x) => {
                let (x, w) = self.ex(x)?;
                (E::Not(Box::new(x)), w)
            }
            Expr::Bin(op, a, b) => {
                let wide = matches!(**a, Expr::Pair(_));
                let (x, _) = self.ex(a)?;
                let (y, yw) = self.ex(b)?;
                let y = if yw { E::lo(y) } else { y };
                let o = binop(*op)?;
                if wide {
                    if !matches!(o, Op::Shl | Op::Shr | Op::Sar | Op::DivU | Op::DivS) {
                        return Err("operación de 64 bits no prevista".into());
                    }
                    (E::Bin64(o, Box::new(x), Box::new(y)), true)
                } else {
                    (E::bin(o, x, y), false)
                }
            }
            Expr::AddC(a, b) => {
                let (x, y) = (self.ex(a)?.0, self.ex(b)?.0);
                (E::bin(Op::Add, E::bin(Op::Add, x, y), E::V(CARRY)), false)
            }
            Expr::SubC(a, b) => {
                let (x, y) = (self.ex(a)?.0, self.ex(b)?.0);
                (E::bin(Op::Sub, E::bin(Op::Sub, x, y), E::bin(Op::Xor, E::V(CARRY), E::C(1))), false)
            }
            Expr::Part(r, p, s) => {
                let (pos, len) = match *p {
                    "l" => (0, 16),
                    "h" => (16, 16),
                    "b0" => (0, 8),
                    "b1" => (8, 8),
                    "b2" => (16, 8),
                    _ => (24, 8),
                };
                (E::Ext(Box::new(self.reg(*r)), Box::new(E::C(pos)), Box::new(E::C(len)), *s), false)
            }
            Expr::Extract(a, p, l, s) => {
                let (a, p, l) = (self.ex(a)?.0, self.ex(p)?.0, self.ex(l)?.0);
                (E::Ext(Box::new(a), Box::new(p), Box::new(l), *s), false)
            }
            Expr::Func("copex", args, _) => {
                let (x, n) = (self.ex(&args[0])?.0, self.ex32(&args[1])?);
                (E::Func("copex", vec![x, n]), true)
            }
            Expr::Func(n, args, mode) => {
                let mut v = Vec::new();
                for a in args {
                    let (x, w) = self.ex(a)?;
                    v.push(if w { E::lo(x) } else { x });
                }
                let name: &'static str = match (*n, *mode) {
                    ("ftoi", "floor") => "ftoi_floor",
                    ("ftoi", "ceil") => "ftoi_ceil",
                    ("ftoi", "round") => "ftoi_round",
                    ("ftou", "floor") => "ftou_floor",
                    ("ftou", "ceil") => "ftou_ceil",
                    ("ftou", "round") => "ftou_round",
                    ("ftof", "floor") => "floorf_",
                    ("ftof", "ceil") => "ceilf_",
                    ("ftof", "round") => "roundf_",
                    ("ftof", _) => "truncf_",
                    ("sat16", "u") => "satu16",
                    ("sat8", "u") => "satu8",
                    (n, _) => n,
                };
                (E::Func(name, v), matches!(*n, "smull" | "umull"))
            }
        })
    }
    fn ex32(&mut self, e: &Expr) -> Result<E, String> {
        let (x, w) = self.ex(e)?;
        Ok(if w { E::lo(x) } else { x })
    }
    /// Operands of an add/sub that sets the flags, held so the result can overwrite them.
    fn carry(&mut self, e: &Expr) -> Result<E, String> {
        let (sub, withc, a, b) = match e {
            Expr::Bin(Bin::Add, a, b) => (false, false, a, b),
            Expr::Bin(Bin::Sub, a, b) => (true, false, a, b),
            Expr::AddC(a, b) => (false, true, a, b),
            Expr::SubC(a, b) => (true, true, a, b),
            _ => return Err("acarreo no previsto".into()),
        };
        let (x, y) = (self.ex32(a)?, self.ex32(b)?);
        Ok(self.sum(sub, withc, x, y))
    }
    fn sum(&mut self, sub: bool, withc: bool, x: E, y: E) -> E {
        if let (E::Frame(o), E::C(c), false) = (&x, &y, withc) {
            // The address of a local.
            let o = if sub { o.wrapping_sub(*c as i32) } else { o.wrapping_add(*c as i32) };
            return E::Frame(o);
        }
        let (op, c) = if sub { (Op::Sub, Op::GeU) } else { (Op::Add, Op::LtU) };
        let cin = if withc {
            E::V(CARRY)
        } else {
            E::C(sub as u32)
        };
        // Held: the destination may be one of the operands.
        let over = E::Func(if sub { "sub_over" } else { "add_over" }, vec![x.clone(), y.clone(), cin.clone()]);
        let v = if withc {
            let r = if sub { E::bin(op, E::bin(op, x.clone(), y.clone()), E::bin(Op::Xor, cin.clone(), E::C(1))) } else { E::bin(op, E::bin(op, x.clone(), y.clone()), cin.clone()) };
            let n = if sub { "subc_carry" } else { "addc_carry" };
            let t = self.tmp(r, false);
            self.out.push(S::Set(OVER, over));
            self.out.push(S::Set(CARRY, E::Func(n, vec![x, y, cin])));
            t
        } else {
            let r = self.tmp(E::bin(op, x.clone(), y.clone()), false);
            self.out.push(S::Set(OVER, over));
            let cc = if sub { E::bin(c, x, y) } else { E::bin(c, r.clone(), x) };
            self.out.push(S::Set(CARRY, cc));
            r
        };
        self.out.push(S::Set(NEG, E::bin(Op::Shr, v.clone(), E::C(31))));
        self.out.push(S::Set(ZERO, E::bin(Op::Eq, v.clone(), E::C(0))));
        v
    }
    fn assign(&mut self, d: &Dst, v: E, wide: bool) -> Result<(), String> {
        match d {
            Dst::Reg(SYS | PSR) => {}
            Dst::Reg(SP) => match v {
                E::Frame(o) => {
                    self.sp = o;
                    self.low(o);
                }
                E::Bin(Op::Add, a, b) => match (*a, *b) {
                    (E::Frame(o), E::C(c)) => {
                        self.sp = o + c as i32;
                        let s = self.sp;
                        self.low(s);
                    }
                    _ => return Err("sp dinámico".into()),
                },
                _ => return Err("sp dinámico".into()),
            },
            Dst::Reg(RETS) => return Err("escribe rets".into()),
            Dst::Reg(r) => self.out.push(S::Set(*r as Var, if wide { E::lo(v) } else { v })),
            Dst::Pair(l) => match v {
                E::Pair(h, lo) => {
                    let (a, b) = (self.tmp(*lo, false), self.tmp(*h, false));
                    self.out.push(S::Set(*l as Var, a));
                    self.out.push(S::Set(*l as Var + 1, b));
                }
                v if wide => {
                    let t = self.tmp(v, true);
                    self.out.push(S::Set(*l as Var, E::lo(t.clone())));
                    self.out.push(S::Set(*l as Var + 1, E::hi(t)));
                }
                // A 32-bit value into a pair: an immediate, extended as the interpreter does.
                E::C(c) => {
                    self.out.push(S::Set(*l as Var, E::C(c)));
                    self.out.push(S::Set(*l as Var + 1, E::C(0)));
                }
                v => {
                    self.out.push(S::Set(*l as Var, v));
                    self.out.push(S::Set(*l as Var + 1, E::C(0)));
                }
            },
            Dst::Low(r) | Dst::High(r) => {
                let pos = if matches!(d, Dst::Low(_)) { 0 } else { 16 };
                let old = self.reg(*r);
                let v = if wide { E::lo(v) } else { v };
                self.out.push(S::Set(*r as Var, E::Ins(Box::new(old), Box::new(v), Box::new(E::C(pos)), Box::new(E::C(16)))));
            }
            Dst::Mem(m) => {
                let v = if m.base < 16 && !matches!(m.index, Index::Imm(_) | Index::Reg(..)) {
                    // The base changes: the value is read first.
                    self.tmp(v, wide)
                } else {
                    v
                };
                let a = self.addr(m)?;
                self.note_frame(&a);
                let v = match (m.width == Width::D, wide) {
                    (true, true) => v,
                    (true, false) => E::Pair(Box::new(E::C(0)), Box::new(v)),
                    (false, true) => E::lo(v),
                    (false, false) => v,
                };
                self.out.push(S::Store(width(m.width), a, v));
            }
        }
        Ok(())
    }
    fn cond(&mut self, c: &Cond) -> Result<E, String> {
        if let Some(r) = c.dec {
            self.out.push(S::Set(r as Var, E::bin(Op::Sub, E::V(r as Var), E::C(1))));
        }
        let (a, b) = (self.ex32(&c.a)?, self.ex32(&c.b)?);
        Ok(match c.kind {
            Kind::Float(uno) => {
                let n = match (c.cmp, uno) {
                    (Cmp::Eq, false) => "feq",
                    (Cmp::Ne, false) => "fne",
                    (Cmp::Lt, false) => "flt",
                    (Cmp::Le, false) => "fle",
                    (Cmp::Gt, false) => "fgt",
                    (Cmp::Ge, false) => "fge",
                    (Cmp::Eq, true) => "fueq",
                    (Cmp::Ne, true) => "fune",
                    (Cmp::Lt, true) => "fult",
                    (Cmp::Le, true) => "fule",
                    (Cmp::Gt, true) => "fugt",
                    (Cmp::Ge, true) => "fuge",
                };
                E::FCmp(n, Box::new(a), Box::new(b))
            }
            k => {
                let s = k == Kind::Signed;
                let op = match (c.cmp, s) {
                    (Cmp::Eq, _) => Op::Eq,
                    (Cmp::Ne, _) => Op::Ne,
                    (Cmp::Lt, false) => Op::LtU,
                    (Cmp::Le, false) => Op::LeU,
                    (Cmp::Gt, false) => Op::GtU,
                    (Cmp::Ge, false) => Op::GeU,
                    (Cmp::Lt, true) => Op::LtS,
                    (Cmp::Le, true) => Op::LeS,
                    (Cmp::Gt, true) => Op::GtS,
                    (Cmp::Ge, true) => Op::GeS,
                };
                E::bin(op, a, b)
            }
        })
    }
    fn call(&mut self, tgt: Tgt, tail: bool) {
        self.out.push(S::Call(CallS {
            at: self.at,
            tgt,
            sp: self.sp,
            regs: vec![],
            nstk: 0,
            args: vec![],
            rets: vec![],
            clobber: 0,
            tail,
        }));
    }
    /// Everything that is not control flow.
    fn exec(&mut self, op: &I) -> Result<(), String> {
        match op {
            I::Nop | I::TestSet => {
                if matches!(op, I::TestSet) {
                    self.out.push(S::Set(ZERO, E::C(0)));
                }
            }
            I::Assign(Dst::Reg(r), e, true) if *r < 16 => {
                // The flags need the operands before the destination changes.
                let v = self.carry(e)?;
                self.out.push(S::Set(*r as Var, v));
            }
            I::Assign(d, e, _) => {
                let (v, w) = self.ex(e)?;
                self.assign(d, v, w)?;
            }
            I::Modify(d, b, e) => {
                let o = binop(*b)?;
                match d {
                    Dst::Mem(m) => {
                        let y = self.ex32(e)?;
                        let a = self.addr(m)?;
                        self.note_frame(&a);
                        let w = width(m.width);
                        if w == W::D {
                            return Err("modificar 64 bits en memoria".into());
                        }
                        self.out.push(S::Store(w, a.clone(), E::bin(o, E::load(w, false, a), y)));
                    }
                    Dst::Pair(l) => {
                        let y = self.ex32(e)?;
                        if !matches!(o, Op::Shl | Op::Shr | Op::Sar | Op::DivU | Op::DivS) {
                            return Err("operación de 64 bits no prevista".into());
                        }
                        let x = E::Pair(Box::new(self.reg(*l + 1)), Box::new(self.reg(*l)));
                        self.assign(d, E::Bin64(o, Box::new(x), Box::new(y)), true)?;
                    }
                    Dst::Reg(SP) => {
                        let y = self.ex32(e)?;
                        let E::C(c) = y else { return Err("sp dinámico".into()) };
                        self.sp += if o == Op::Sub { -(c as i32) } else { c as i32 };
                        let s = self.sp;
                        self.low(s);
                    }
                    Dst::Reg(r) if *r < 16 => {
                        let y = self.ex32(e)?;
                        let x = E::V(*r as Var);
                        let v = match o {
                            Op::Add => self.sum(false, false, x, y),
                            Op::Sub => self.sum(true, false, x, y),
                            o => E::bin(o, x, y),
                        };
                        self.out.push(S::Set(*r as Var, v));
                    }
                    _ => return Err("modificación no prevista".into()),
                }
            }
            I::Mac(l, neg, a, b, signed) => {
                let (x, y) = (self.ex32(a)?, self.ex32(b)?);
                let p = E::Func(if *signed { "smull" } else { "umull" }, vec![x, y]);
                let acc = E::Pair(Box::new(self.reg(*l + 1)), Box::new(self.reg(*l)));
                let o = if *neg { Op::Sub } else { Op::Add };
                self.assign(&Dst::Pair(*l), E::Bin64(o, Box::new(acc), Box::new(p)), true)?;
            }
            I::Insert(r, a, p, l) => {
                let (a, p, l) = (self.ex32(a)?, self.ex32(p)?, self.ex32(l)?);
                let old = self.reg(*r);
                self.out.push(S::Set(*r as Var, E::Ins(Box::new(old), Box::new(a), Box::new(p), Box::new(l))));
            }
            I::Push(list) => {
                self.sp -= 4 * list.len() as i32;
                let s = self.sp;
                self.low(s);
                for (i, r) in list.iter().enumerate() {
                    if *r < 16 {
                        self.out.push(S::Save(*r, s + 4 * i as i32));
                    }
                }
            }
            I::Pop(list) => {
                for (i, r) in list.iter().enumerate() {
                    if *r < 16 {
                        self.out.push(S::Restore(*r, self.sp + 4 * i as i32));
                    }
                }
                self.sp += 4 * list.len() as i32;
            }
            I::LoadMulti(list, b, wb) => {
                let base = self.reg(*b);
                let t = if matches!(base, E::Frame(_)) { base } else { self.tmp(base, false) };
                let at = |i: usize| match &t {
                    E::Frame(o) => E::Frame(o + 4 * i as i32),
                    t if i == 0 => t.clone(),
                    t => E::bin(Op::Add, t.clone(), E::C(4 * i as u32)),
                };
                for (i, r) in list.iter().enumerate() {
                    let a = at(i);
                    self.note_frame(&a);
                    if *r < 16 {
                        self.out.push(S::Set(*r as Var, E::load(W::W, false, a)));
                    }
                }
                if *wb && !list.contains(b) {
                    let v = at(list.len());
                    self.assign(&Dst::Reg(*b), v, false)?;
                }
            }
            I::StoreMulti(b, list, wb) => {
                let base = self.reg(*b);
                let t = if matches!(base, E::Frame(_)) { base } else { self.tmp(base, false) };
                let at = |i: usize| match &t {
                    E::Frame(o) => E::Frame(o + 4 * i as i32),
                    t if i == 0 => t.clone(),
                    t => E::bin(Op::Add, t.clone(), E::C(4 * i as u32)),
                };
                for (i, r) in list.iter().enumerate() {
                    let a = at(i);
                    self.note_frame(&a);
                    let v = self.reg(*r);
                    self.out.push(S::Store(W::W, a, v));
                }
                if *wb {
                    let v = at(list.len());
                    self.assign(&Dst::Reg(*b), v, false)?;
                }
            }
            I::Call(t) => self.call(Tgt::Addr(*t), false),
            I::CallReg(r) => {
                let e = self.reg(*r);
                self.call(Tgt::Ind(e), false);
            }
            _ => return Err("instrucción no prevista".into()),
        }
        Ok(())
    }
}

fn binop(b: Bin) -> Result<Op, String> {
    Ok(match b {
        Bin::Add => Op::Add,
        Bin::Sub => Op::Sub,
        Bin::Mul => Op::Mul,
        Bin::DivU => Op::DivU,
        Bin::DivS => Op::DivS,
        Bin::And => Op::And,
        Bin::Or => Op::Or,
        Bin::Xor => Op::Xor,
        Bin::Shl => Op::Shl,
        Bin::Shr => Op::Shr,
        Bin::Sar => Op::Sar,
        Bin::Ror => Op::Ror,
        Bin::Shift => Op::Shift,
        Bin::FAdd => Op::FAdd,
        Bin::FSub => Op::FSub,
        Bin::FMul => Op::FMul,
        Bin::FDiv => Op::FDiv,
        Bin::ModGuard => return Err("operación no prevista".into()),
    })
}

/// Pure register results can execute first in a parallel pair.
fn first_ok(op: &I) -> bool {
    matches!(
        op,
        I::Assign(Dst::Reg(_) | Dst::Pair(_) | Dst::Low(_) | Dst::High(_), ..)
            | I::Modify(Dst::Reg(_) | Dst::Pair(_), ..)
            | I::Insert(..)
    )
}

impl Lifter<'_> {
    fn is_code(&self, a: u32) -> bool {
        self.code.iter().any(|(lo, hi)| (*lo..*hi).contains(&a))
    }

    /// Targets of a jump table that starts at `next`.
    fn table(&self, next: u32, half: bool, max: usize) -> Result<Vec<u32>, String> {
        let mut v = Vec::new();
        let mut min = u32::MAX;
        let step = if half { 2 } else { 1 };
        let mut p = next;
        while p < min && v.len() < max {
            let o = if half {
                (self.read)(p) as u32 | ((self.read)(p + 1) as u32) << 8
            } else {
                (self.read)(p) as u32
            };
            let t = next + 2 * o;
            if !self.is_code(t) || t <= p {
                break;
            }
            min = min.min(t);
            v.push(t);
            p += step;
        }
        if v.is_empty() {
            return Err("tabla de saltos vacía".into());
        }
        Ok(v)
    }

    pub fn lift(&mut self, entry: u32) -> Result<Func, String> {
        let mut f = Func { entry, ..Default::default() };
        let mut tmp: Var = TMP;
        // Structured regions seen so far: if-blocks (start, else, end) and loops (start, end, count).
        let mut ifs: Vec<(u32, u32, u32)> = Vec::new();
        let mut reps: Vec<(u32, u32, Result<u8, u32>, Var)> = Vec::new();
        struct N {
            s: Vec<S>,
            t: TK,
            sp: i32,
        }
        enum TK {
            J(Key),
            I(E, Key, Key),
            S(E, Vec<Key>),
            R,
        }
        let mut nodes: BTreeMap<Key, N> = BTreeMap::new();
        let mut sp_in: HashMap<Key, i32> = HashMap::new();
        let mut q: VecDeque<Key> = VecDeque::new();
        sp_in.insert(entry as Key, 0);
        q.push_back(entry as Key);
        let mut leaders: HashSet<Key> = HashSet::from([entry as Key]);
        let mut tails: HashMap<Key, u32> = HashMap::new();
        while let Some(k) = q.pop_front() {
            if nodes.contains_key(&k) {
                continue;
            }
            if nodes.len() > 20000 {
                return Err("demasiado grande".into());
            }
            let sp = sp_in[&k];
            let flow = |at: u32, n: u32, ifs: &[(u32, u32, u32)], reps: &[(u32, u32, Result<u8, u32>, Var)]| -> Key {
                // The end of a loop body wins; a conditional block may end there too.
                for (s, e, _, _) in reps {
                    if *e == n && (*s..*e).contains(&at) {
                        return REPK | *s as u64;
                    }
                }
                for (s, els, end) in ifs {
                    if *els == n && *els != *end && (*s..*els).contains(&at) {
                        for (rs, re, _, _) in reps {
                            if re == end && (*rs..*re).contains(&at) {
                                return REPK | *rs as u64;
                            }
                        }
                        return *end as Key;
                    }
                }
                n as Key
            };
            let mut c = Ctx { f: &mut f, out: vec![], sp, tmp: &mut tmp, at: 0 };
            let t: TK;
            if k & REPK != 0 && k & TAILK == 0 {
                let (s, e, n, cnt) = *reps.iter().find(|r| r.0 as u64 == k & 0xFFFF_FFFF).ok_or("bucle perdido")?;
                let v = match n {
                    Ok(r) => r as Var,
                    Err(_) => cnt,
                };
                c.out.push(S::Set(v, E::bin(Op::Sub, E::V(v), E::C(1))));
                // Leaving the loop continues wherever the enclosing block goes.
                let outer: Vec<_> = reps.iter().filter(|r| r.0 != s).cloned().collect();
                let next = flow(s, e, &ifs, &outer);
                t = TK::I(E::bin(Op::Ne, E::V(v), E::C(0)), s as Key, next);
                leaders.insert(s as Key);
                leaders.insert(next);
            } else if k & TAILK != 0 {
                let target = tails[&k];
                c.at = (k & 0xFFFF_FFFF) as u32;
                c.call(Tgt::Addr(target), true);
                t = TK::R;
            } else {
                let at = k as u32;
                if !self.is_code(at) {
                    return Err(format!("sale del código en {at:#x}"));
                }
                let i = self.dis.insn(at)?;
                f_pc(c.f, at);
                c.at = at;
                let mut next = at + i.size;
                let mut op = i.op.clone();
                let mut pend: Option<(Vec<S>, i32)> = None;
                if i.parallel {
                    // Both halves read the state before the bundle: run the first on the side and
                    // commit its registers after the second.
                    let j = self.dis.insn(next)?;
                    if !first_ok(&i.op) {
                        return Err(format!("par no previsto en {at:#x}"));
                    }
                    f_pc(c.f, next);
                    let mut side = Vec::new();
                    std::mem::swap(&mut c.out, &mut side);
                    c.exec(&i.op).map_err(|m| format!("{m} en {at:#x}"))?;
                    let first = std::mem::replace(&mut c.out, side);
                    // Register writes become temporaries now and registers later. Address updates
                    // (post-increment) happen at once, as in the interpreter.
                    let n = first.len();
                    let keep = match &i.op {
                        I::Assign(Dst::Pair(_), ..) | I::Modify(Dst::Pair(_), ..) => 2,
                        _ => 1,
                    };
                    let mut commit = Vec::new();
                    for (x, s) in first.into_iter().enumerate() {
                        match s {
                            S::Set(v, e) if x + keep >= n && v < 16 => {
                                let t = c.tmp(e, false);
                                commit.push(S::Set(v, t));
                            }
                            s => c.out.push(s),
                        }
                    }
                    pend = Some((commit, c.sp));
                    c.at = next;
                    next += j.size;
                    op = j.op.clone();
                }
                let finish = |c: &mut Ctx, pend: Option<(Vec<S>, i32)>| {
                    if let Some((v, _)) = pend {
                        c.out.extend(v);
                    }
                };
                let here = at;
                match &op {
                    I::Goto(tg) => {
                        finish(&mut c, pend);
                        if *tg != entry && self.entries.contains(tg) || *tg == entry && c.sp != 0 {
                            c.call(Tgt::Addr(*tg), true);
                            t = TK::R;
                        } else if !self.is_code(*tg) {
                            c.call(Tgt::Addr(*tg), true);
                            t = TK::R;
                        } else {
                            leaders.insert(*tg as Key);
                            t = TK::J(*tg as Key);
                        }
                    }
                    I::GotoReg(r) => {
                        let e = c.reg(*r);
                        let e = if pend.is_some() { c.tmp(e, false) } else { e };
                        finish(&mut c, pend);
                        c.call(Tgt::Ind(e), true);
                        t = TK::R;
                    }
                    I::Ret => {
                        finish(&mut c, pend);
                        t = TK::R;
                    }
                    I::Pop(l) if l.contains(&POP_PC) => {
                        c.exec(&op).map_err(|m| format!("{m} en {here:#x}"))?;
                        finish(&mut c, pend);
                        t = TK::R;
                    }
                    I::Branch(cd, tg) => {
                        let e = c.cond(cd)?;
                        let e = if pend.is_some() { c.tmp(e, false) } else { e };
                        finish(&mut c, pend);
                        let tk = if (*tg != entry && self.entries.contains(tg)) || !self.is_code(*tg) {
                            let key = TAILK | c.at as u64;
                            tails.insert(key, *tg);
                            key
                        } else {
                            *tg as Key
                        };
                        let nk = flow(here, next, &ifs, &reps);
                        leaders.insert(tk);
                        leaders.insert(nk);
                        t = TK::I(e, tk, nk);
                    }
                    I::BranchEq(tg) => {
                        finish(&mut c, pend);
                        let nk = flow(here, next, &ifs, &reps);
                        leaders.insert(*tg as Key);
                        leaders.insert(nk);
                        t = TK::I(E::bin(Op::Ne, E::V(ZERO), E::C(0)), *tg as Key, nk);
                    }
                    I::If(cd, els, end) => {
                        if *end == 0 {
                            return Err(format!("bloque sin cerrar en {here:#x}"));
                        }
                        let e = c.cond(cd)?;
                        let e = if pend.is_some() { c.tmp(e, false) } else { e };
                        finish(&mut c, pend);
                        if !ifs.contains(&(next, *els, *end)) {
                            ifs.push((next, *els, *end));
                        }
                        // The false side jumps to `els`; when that is the end of a loop body it
                        // still counts as reaching the end.
                        let fk = if *els == *end { flow(here, *els, &[], &reps) } else { *els as Key };
                        leaders.insert(next as Key);
                        leaders.insert(fk);
                        t = TK::I(e, next as Key, fk);
                    }
                    I::Rep(n, start, end) => {
                        if *end == 0 {
                            return Err(format!("bucle sin cerrar en {here:#x}"));
                        }
                        finish(&mut c, pend);
                        let cnt = if let Some(r) = reps.iter().find(|r| r.0 == *start) {
                            r.3
                        } else {
                            let v = *c.tmp;
                            *c.tmp += 1;
                            reps.push((*start, *end, *n, v));
                            v
                        };
                        leaders.insert(*start as Key);
                        match n {
                            Ok(r) => {
                                let ek = flow(here, *end, &ifs, &[]);
                                leaders.insert(ek);
                                t = TK::I(E::bin(Op::Eq, E::V(*r as Var), E::C(0)), ek, *start as Key);
                            }
                            Err(0) => {
                                let ek = flow(here, *end, &ifs, &[]);
                                leaders.insert(ek);
                                t = TK::J(ek);
                            }
                            Err(k) => {
                                c.out.push(S::Set(cnt, E::C(*k)));
                                t = TK::J(*start as Key);
                            }
                        }
                    }
                    I::TableB(r) | I::TableH(r) => {
                        let e = c.reg(*r);
                        let e = if pend.is_some() { c.tmp(e, false) } else { e };
                        finish(&mut c, pend);
                        let half = matches!(op, I::TableH(_));
                        // The range check is right before: `if (index > N) goto`.
                        let mut max = 512;
                        for (p, n) in nodes.range(at.saturating_sub(40) as Key..at as Key).rev() {
                            if let TK::I(E::Bin(op @ (Op::GtU | Op::GeU), _, b), ..) = &n.t {
                                if let (E::C(c), true) = (&**b, *p < at as Key) {
                                    max = (*c as usize + (*op == Op::GtU) as usize).clamp(1, 512);
                                    break;
                                }
                            }
                        }
                        let tg = self.table(next, half, max)?;
                        let e = if half { E::bin(Op::Shr, e, E::C(1)) } else { e };
                        for x in &tg {
                            leaders.insert(*x as Key);
                        }
                        t = TK::S(e, tg.into_iter().map(|x| x as Key).collect());
                    }
                    I::Unsupported if matches!(self.dis.text(c.at), "rti" | "rte" | "rtx") => {
                        finish(&mut c, pend);
                        t = TK::R;
                    }
                    I::Unsupported => {
                        let from = nodes.iter().filter(|(_, n)| match &n.t { TK::J(a) => *a == k, TK::I(_, a, b) => *a == k || *b == k, TK::S(_, v) => v.contains(&k), _ => false }).map(|n| format!("{:x}", n.0)).collect::<Vec<_>>().join(" ");
                        return Err(format!("instrucción desconocida en {here:#x} (desde {from}): {}", self.dis.text(c.at)));
                    }
                    I::Call(_) | I::CallReg(_) => {
                        // Registers written in parallel with a call are its arguments.
                        let tgt = match &op {
                            I::Call(x) => Tgt::Addr(*x),
                            I::CallReg(r) => {
                                let e = c.reg(*r);
                                Tgt::Ind(if pend.is_some() { c.tmp(e, false) } else { e })
                            }
                            _ => unreachable!(),
                        };
                        finish(&mut c, pend);
                        c.call(tgt, false);
                        t = TK::J(flow(here, next, &ifs, &reps));
                    }
                    op => {
                        if matches!(op, I::Nop) {
                            let x = self.dis.text(c.at).to_string();
                            if x != "nop" {
                                c.out.push(S::Asm(x));
                            }
                        }
                        c.exec(op).map_err(|m| format!("{m} en {here:#x}: {}", self.dis.text(here)))?;
                        finish(&mut c, pend);
                        t = TK::J(flow(here, next, &ifs, &reps));
                    }
                }
            }
            let (out, sp2) = (std::mem::take(&mut c.out), c.sp);
            let succ: Vec<Key> = match &t {
                TK::J(a) => vec![*a],
                TK::I(_, a, b) => vec![*a, *b],
                TK::S(_, v) => v.clone(),
                _ => vec![],
            };
            for s in succ {
                match sp_in.get(&s) {
                    Some(v) if *v != sp2 => return Err(format!("pila incoherente en {s:#x}")),
                    Some(_) => {}
                    None => {
                        sp_in.insert(s, sp2);
                    }
                }
                q.push_back(s);
            }
            nodes.insert(k, N { s: out, t, sp: sp2 });
        }
        f.insns = f.pcs.len() as u32;
        // Basic blocks: follow plain jumps until a leader.
        let mut npred: HashMap<Key, u32> = HashMap::new();
        for n in nodes.values() {
            match &n.t {
                TK::J(a) => *npred.entry(*a).or_default() += 1,
                TK::I(_, a, b) => {
                    *npred.entry(*a).or_default() += 1;
                    *npred.entry(*b).or_default() += 1;
                }
                TK::S(_, v) => v.iter().for_each(|a| *npred.entry(*a).or_default() += 1),
                _ => {}
            }
        }
        for (k, n) in &npred {
            if *n > 1 {
                leaders.insert(*k);
            }
        }
        let mut index: HashMap<Key, usize> = HashMap::new();
        let mut order: Vec<Key> = nodes.keys().copied().filter(|k| leaders.contains(k)).collect();
        order.sort_by_key(|k| (*k != entry as Key, *k & 0xFFFF_FFFF, *k >> 32));
        for (i, k) in order.iter().enumerate() {
            index.insert(*k, i);
        }
        for k in &order {
            let mut s = Vec::new();
            let mut cur = *k;
            let t = loop {
                let n = &nodes[&cur];
                let _ = n.sp;
                s.extend(n.s.iter().cloned());
                match &n.t {
                    TK::J(a) if leaders.contains(a) => break T::Jump(index[a]),
                    TK::J(a) => cur = *a,
                    TK::I(e, a, b) => break T::If(e.clone(), index[a], index[b]),
                    TK::S(e, v) => break T::Switch(e.clone(), v.iter().map(|a| index[a]).collect()),
                    TK::R => break T::Ret(vec![]),
                }
            };
            f.blocks.push(Block { pc: (*k & 0xFFFF_FFFF) as u32, s, t });
        }
        let _ = ir::SP;
        Ok(f)
    }
}

fn f_pc(f: &mut Func, pc: u32) {
    f.pcs.push(pc);
}
