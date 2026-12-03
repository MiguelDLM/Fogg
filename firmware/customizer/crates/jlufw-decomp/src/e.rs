//! Expressions and statements, close to C.

pub type Var = u32;
/// Registers are variables 0..=15; these follow.
pub const CARRY: Var = 20;
pub const ZERO: Var = 21;
pub const OVER: Var = 22;
pub const NEG: Var = 23;
/// Temporaries made while lifting.
pub const TMP: Var = 1000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum W {
    B,
    H,
    W,
    D,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    DivU,
    DivS,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Sar,
    /// `<>`: rotate right (see jlufw_emu::ir::Bin::Ror).
    Ror,
    Shift,
    FAdd,
    FSub,
    FMul,
    FDiv,
    // comparisons, 0 or 1
    Eq,
    Ne,
    LtU,
    LeU,
    GtU,
    GeU,
    LtS,
    LeS,
    GtS,
    GeS,
    LAnd,
    LOr,
}

#[derive(Clone, PartialEq, Debug)]
pub enum E {
    C(u32),
    V(Var),
    /// Width, sign, address. `D` yields 64 bits.
    Load(W, bool, Box<E>),
    Bin(Op, Box<E>, Box<E>),
    /// 64-bit left operand, 32-bit (or 64-bit for Add/Sub) right one.
    Bin64(Op, Box<E>, Box<E>),
    /// hi:lo
    Pair(Box<E>, Box<E>),
    Lo(Box<E>),
    Hi(Box<E>),
    Not(Box<E>),
    LNot(Box<E>),
    /// value, position, length, signed
    Ext(Box<E>, Box<E>, Box<E>, bool),
    /// old, value, position, length
    Ins(Box<E>, Box<E>, Box<E>, Box<E>),
    /// float comparison: op name, unordered result
    FCmp(&'static str, Box<E>, Box<E>),
    Func(&'static str, Vec<E>),
    /// Address of a byte of the frame, relative to the stack pointer on entry.
    Frame(i32),
}

impl E {
    pub fn c(v: i64) -> E {
        E::C(v as u32)
    }
    pub fn bin(op: Op, a: E, b: E) -> E {
        E::Bin(op, Box::new(a), Box::new(b))
    }
    pub fn load(w: W, s: bool, a: E) -> E {
        E::Load(w, s, Box::new(a))
    }
    pub fn lo(a: E) -> E {
        E::Lo(Box::new(a))
    }
    pub fn hi(a: E) -> E {
        E::Hi(Box::new(a))
    }
    pub fn kids(&self) -> Vec<&E> {
        match self {
            E::C(_) | E::V(_) | E::Frame(_) => vec![],
            E::Load(_, _, a) | E::Lo(a) | E::Hi(a) | E::Not(a) | E::LNot(a) => vec![a],
            E::Bin(_, a, b) | E::Bin64(_, a, b) | E::Pair(a, b) | E::FCmp(_, a, b) => vec![a, b],
            E::Ext(a, b, c, _) => vec![a, b, c],
            E::Ins(a, b, c, d) => vec![a, b, c, d],
            E::Func(_, v) => v.iter().collect(),
        }
    }
    pub fn kids_mut(&mut self) -> Vec<&mut E> {
        match self {
            E::C(_) | E::V(_) | E::Frame(_) => vec![],
            E::Load(_, _, a) | E::Lo(a) | E::Hi(a) | E::Not(a) | E::LNot(a) => vec![a],
            E::Bin(_, a, b) | E::Bin64(_, a, b) | E::Pair(a, b) | E::FCmp(_, a, b) => vec![a, b],
            E::Ext(a, b, c, _) => vec![a, b, c],
            E::Ins(a, b, c, d) => vec![a, b, c, d],
            E::Func(_, v) => v.iter_mut().collect(),
        }
    }
    pub fn walk(&self, f: &mut dyn FnMut(&E)) {
        f(self);
        for k in self.kids() {
            k.walk(f);
        }
    }
    pub fn vars(&self, f: &mut dyn FnMut(Var)) {
        self.walk(&mut |e| {
            if let E::V(v) = e {
                f(*v)
            }
        });
    }
    /// Bottom-up rewrite.
    pub fn rewrite(&mut self, f: &mut dyn FnMut(&mut E)) {
        for k in self.kids_mut() {
            k.rewrite(f);
        }
        f(self);
    }
    pub fn has_load(&self) -> bool {
        let mut h = false;
        self.walk(&mut |e| h |= matches!(e, E::Load(..) | E::Func("UNDEF", _)));
        h
    }
    pub fn size(&self) -> usize {
        let mut n = 0;
        self.walk(&mut |_| n += 1);
        n
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Tgt {
    Addr(u32),
    Ind(E),
}

#[derive(Clone, PartialEq, Debug)]
pub struct CallS {
    /// Address of the instruction.
    pub at: u32,
    pub tgt: Tgt,
    /// Stack pointer at the call, relative to entry.
    pub sp: i32,
    /// Filled by the analysis: registers passed, stack words passed.
    pub regs: Vec<u8>,
    pub nstk: u32,
    pub args: Vec<E>,
    /// Registers whose value after the call is used, and the variables that get them.
    pub rets: Vec<(u8, Var)>,
    pub clobber: u32,
    pub tail: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum S {
    Set(Var, E),
    Store(W, E, E),
    Call(CallS),
    /// Callee-saved registers, by slot offset.
    Save(u8, i32),
    Restore(u8, i32),
    Asm(String),
}

impl S {
    pub fn exprs(&self) -> Vec<&E> {
        match self {
            S::Set(_, e) => vec![e],
            S::Store(_, a, v) => vec![a, v],
            S::Call(c) => {
                let mut v: Vec<&E> = c.args.iter().collect();
                if let Tgt::Ind(e) = &c.tgt {
                    v.push(e);
                }
                v
            }
            _ => vec![],
        }
    }
    pub fn exprs_mut(&mut self) -> Vec<&mut E> {
        match self {
            S::Set(_, e) => vec![e],
            S::Store(_, a, v) => vec![a, v],
            S::Call(c) => {
                let mut v: Vec<&mut E> = c.args.iter_mut().collect();
                if let Tgt::Ind(e) = &mut c.tgt {
                    v.push(e);
                }
                v
            }
            _ => vec![],
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum T {
    Jump(usize),
    If(E, usize, usize),
    Switch(E, Vec<usize>),
    /// Values of the returned registers, in `Func::rets` order.
    Ret(Vec<E>),
    /// After a call that the code never returns from, or an unknown end.
    Stop,
}

impl T {
    pub fn succs(&self) -> Vec<usize> {
        match self {
            T::Jump(b) => vec![*b],
            T::If(_, a, b) => vec![*a, *b],
            T::Switch(_, v) => {
                let mut v = v.clone();
                v.sort_unstable();
                v.dedup();
                v
            }
            _ => vec![],
        }
    }
    pub fn exprs(&self) -> Vec<&E> {
        match self {
            T::If(e, ..) | T::Switch(e, _) => vec![e],
            T::Ret(v) => v.iter().collect(),
            _ => vec![],
        }
    }
    pub fn exprs_mut(&mut self) -> Vec<&mut E> {
        match self {
            T::If(e, ..) | T::Switch(e, _) => vec![e],
            T::Ret(v) => v.iter_mut().collect(),
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub pc: u32,
    pub s: Vec<S>,
    pub t: T,
}

#[derive(Clone, Debug, Default)]
pub struct Func {
    pub entry: u32,
    pub blocks: Vec<Block>,
    /// Lowest stack offset used (negative).
    pub low: i32,
    /// The frame is addressed as memory.
    pub mem: bool,
    /// Incoming stack words read directly.
    pub nstk: u32,
    /// Takes the address of its incoming stack: variadic.
    pub varargs: bool,
    /// First variable argument register, when variadic.
    pub va: u8,
    pub insns: u32,
    pub uses: u32,
    /// Every register read before it is set.
    pub raw_uses: u32,
    pub clobber: u32,
    pub rets: Vec<u8>,
    pub saved: u32,
    /// Every return leaves a value in r0.
    pub sets_r0: bool,
    /// Results it can have: the low one, or both.
    pub can: u32,
    pub wide: std::collections::HashSet<Var>,
    pub pcs: Vec<u32>,
}

impl Func {
    pub fn preds(&self) -> Vec<Vec<usize>> {
        let mut p = vec![vec![]; self.blocks.len()];
        for (i, b) in self.blocks.iter().enumerate() {
            for s in b.t.succs() {
                p[s].push(i);
            }
        }
        p
    }
}
